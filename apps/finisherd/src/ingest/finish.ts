// The finish of an upload (plan 2026-11-28-remote-ingest Task 7, arch §20): a session whose last
// byte came (`placing`) is placed write-once in its project's `sources/` and answered as a
// location, or fails and its staging is deleted.
//
// - **In order:** the device still paired (a revoked one's session fails, `CREDENTIAL_REVOKED`);
//   the project folder inside the device's allowed roots again (`reachableFolder`, which reaches
//   a closed project inside the project or library roots too). Out of reach while the project is
//   closed, the finish waits (owner question 8: its folder counts among the roots only while
//   open; the session stays `placing` until the project opens, `opened`, or the sweeper expires
//   it); out of reach while open fails (`PATH_NOT_ALLOWED`: the device lost reach, or the project
//   moved). Then the destination volume's free
//   space when it is not the staging's (`destinationRefusal`, `INGEST_QUOTA {reason: disk}`);
//   then fin-node `ingestFinish` with a fresh `.~fin-<ulid>.tmp` recorded in the row first
//   (whole hash, kind and its limit, root identity, `sources` by handle, the move or copy, the
//   write-once place). Placed: `done` with the result (Protocol item 4) and the placed file's
//   stat (read by fin-node from the handle it placed through) in `ingest_placed`, in one
//   transaction (`IngestApi.end`). Refused: `failed {code}`, the staging discarded,
//   `ingest.failed` audited.
// - **A restart** finishes every `placing` row again (`restart`). This process holds no staging
//   for it, so `ingestResume(bytes)` reopens the staged file and rebuilds its hash first; when the
//   staged file is gone because the finish had moved it to the row's `tempName` (same volume),
//   `ingestFinishFromTemp` places that temporary through the `sources` handle, or answers the
//   content-named file it already became. A copy cut off on another volume leaves its temporary
//   behind: the next finish takes a fresh name, and Task 8's start sweep removes the old one.
// - **One finish per session at a time**; the row decides: a session that ended meanwhile (a
//   cancel, a revocation, an expiry) is left as it ended, a placement it lost to is never `done`,
//   and a file that placement created is removed again (`ingestRemovePlaced`, through the
//   `sources` handle, only while the name is still that file and no session recorded it).
import { join } from "node:path";
import type { FinError, IngestResultValue, Principal } from "@finisher/contracts";
import type { IngestFinishRequest, IngestLeftRequest, IngestPlaced, IngestRootIdentity } from "@finisher/fin-node";
import { Effect } from "effect";
import type { ChainProjects } from "../chain/resolve.ts";
import { ulid } from "../control/ulid.ts";
import { credentialRevoked } from "../auth/revoke.ts";
import { toFinError } from "../errors.ts";
import { type IngestApi, ingestNotFound, reachableFolder } from "./api.ts";
import { destinationRefusal, type IngestLimits, type Volume } from "./quota.ts";
import type { IngestSessionRow, IngestStore, PlacedFile } from "./store.ts";

/** fin-node's calls the finish makes (a test wraps them). */
export interface IngestNative {
  readonly finish: (request: IngestFinishRequest) => Promise<IngestPlaced>;
  readonly fromTemp: (request: IngestLeftRequest) => Promise<IngestPlaced>;
  readonly resume: (dir: string, sessionId: string, bytes: number, offset: number) => Promise<number>;
  readonly discard: (dir: string, sessionId: string) => Promise<void>;
  readonly removePlaced: (projectRoot: string, rootIdentity: IngestRootIdentity, name: string, placed: IngestRootIdentity) => Promise<boolean>;
}

export interface IngestFinisherDeps {
  readonly api: Pick<IngestApi, "end" | "discardEnded">;
  readonly store: Pick<IngestStore, "get" | "live" | "setTempName" | "placed">;
  /** `<server-data>/ingest`. */
  readonly stagingDir: string;
  readonly settings: () => IngestLimits;
  readonly volume: (path: string) => Promise<Volume>;
  /** The project's folder, canonical, while the device `device` reaches it (`reachOf`). */
  readonly reach: (device: string, projectId: string) => Effect.Effect<string, FinError>;
  /** Whether the project is open here: a closed one out of reach waits (owner question 8). */
  readonly projectOpen: (projectId: string) => boolean;
  /** Whether the device with this id is paired and not revoked. */
  readonly deviceLive: (id: string) => boolean;
  readonly native: IngestNative;
  /** The temporary's name, `.~fin-<ULID>.tmp`; a fresh ULID by default. */
  readonly newTempName?: () => string;
  readonly log?: (message: string) => void;
}

/** The device `id` as the chain sees a device (its roots are its kind's, not its scopes'). */
const deviceOf = (id: string): Principal => ({ kind: "device", id, scopes: [], projects: "*", branches: "*", human: true });

/** `IngestFinisherDeps.reach` over the chain's projects: the folder inside the device's roots. */
export const reachOf =
  (projects: ChainProjects) =>
  (device: string, projectId: string): Effect.Effect<string, FinError> =>
    reachableFolder(deviceOf(device), projectId, projects, "ingest.finish");

/** The root identity recorded at begin (`{dev, ino}` as decimal strings). */
const identityOf = (row: IngestSessionRow) => {
  const { dev, ino } = JSON.parse(row.rootIdentity) as { dev: string; ino: string };
  return { dev: BigInt(dev), ino: BigInt(ino) };
};

export class IngestFinisher {
  readonly #d: IngestFinisherDeps;
  /** The finish running per session. */
  readonly #running = new Map<string, Promise<void>>();
  /** Sessions whose staging this process wrote to its end (their hash is live in fin-node). */
  readonly #fresh = new Set<string>();

  constructor(deps: IngestFinisherDeps) {
    this.#d = deps;
  }

  /** The chunk route wrote a session's last byte: its finish starts. Resolves once it ran or waits. */
  placing(session: string): Promise<void> {
    this.#fresh.add(session);
    return this.#start(session);
  }

  /** At start: every `placing` row is finished again (a restart cut it off). */
  async restart(): Promise<void> {
    const rows = (() => {
      try {
        return this.#d.store.live();
      } catch (e) {
        this.#d.log?.(`ingest: the placing uploads were not read (${toFinError(e).code})`);
        return [];
      }
    })();
    await Promise.all(rows.flatMap((r) => (r.state === "placing" ? [this.#start(r.id)] : [])));
  }

  /** A project opened here: the finishes of its sessions that waited go on. */
  opened(projectId: string): void {
    // Called inside the registry's open: nothing here may fail it.
    try {
      for (const r of this.#d.store.live(projectId)) if (r.state === "placing") void this.#start(r.id);
    } catch (e) {
      this.#d.log?.(`ingest: the placing uploads of an opened project were not read (${toFinError(e).code})`);
    }
  }

  #start(session: string): Promise<void> {
    const running = this.#running.get(session);
    if (running !== undefined) return running;
    const run = this.#run(session)
      .catch((e: unknown) => this.#d.log?.(`ingest: a finish stopped (${toFinError(e).code})`))
      .finally(() => this.#running.delete(session));
    this.#running.set(session, run);
    return run;
  }

  async #run(session: string): Promise<void> {
    const d = this.#d;
    const row = d.store.get(session);
    if (row?.state !== "placing") return;
    const fail = (e: FinError) => this.#fail(session, e);
    if (!d.deviceLive(row.device)) return void (await fail(credentialRevoked()));
    const reached = await Effect.runPromise(Effect.result(d.reach(row.device, row.projectId)));
    if (reached._tag === "Failure") {
      // Out of reach because the project is closed: wait for it to open (owner question 8).
      if (reached.failure.code === "PATH_NOT_ALLOWED" && !d.projectOpen(row.projectId)) return;
      return void (await fail(reached.failure));
    }
    const dir = reached.success;
    let placed: IngestPlaced;
    try {
      const [staging, destination] = await Promise.all([d.volume(d.stagingDir), d.volume(dir)]);
      const full = destinationRefusal(d.settings(), staging, destination, row.bytes);
      if (full !== undefined) return void (await fail(full));
      placed = await this.#place(row, dir);
    } catch (e) {
      return void (await fail(toFinError(e)));
    }
    this.#fresh.delete(session);
    await this.#done(row, dir, placed);
  }

  /**
   * Ends the session `failed {code}` (its staging discarded); `false` when it had ended already
   * (a revocation or an expiry while this finish held the staging, so its discard was refused
   * then: it is done now, Task 8).
   */
  async #fail(session: string, e: FinError): Promise<boolean> {
    this.#fresh.delete(session);
    const details = e.details === null || typeof e.details !== "object" ? {} : { details: e.details as Record<string, unknown> };
    if (await this.#d.api.end(session, "failed", { error: { code: e.code, message: e.message, ...details } })) return true;
    await this.#d.api.discardEnded(session).catch((x: unknown) => this.#d.log?.(`ingest: an ended upload's staging was not removed (${toFinError(x).code})`));
    return false;
  }

  /** The placement: from the staged file (rebuilt first after a restart), or from the temporary it was moved to. */
  async #place(row: IngestSessionRow, dir: string): Promise<IngestPlaced> {
    const d = this.#d;
    const rootIdentity = identityOf(row);
    if (!this.#fresh.has(row.id)) {
      const resumed = await d.native.resume(d.stagingDir, row.id, row.bytes, row.bytes).then(
        () => true,
        (e: unknown) => {
          if (toFinError(e).code !== "INGEST_NOT_FOUND" || row.tempName === null) throw e;
          return false;
        },
      );
      if (!resumed) {
        const placed = await d.native.fromTemp({ projectRoot: dir, rootIdentity, expected: row.contentHash, name: row.name, tempName: row.tempName! });
        // The staging folder a crash left (empty: its file was moved).
        await d.native.discard(d.stagingDir, row.id).catch((e: unknown) => d.log?.(`ingest: a staging folder was not removed (${toFinError(e).code})`));
        return placed;
      }
      this.#fresh.add(row.id);
    }
    const tempName = d.newTempName?.() ?? `.~fin-${ulid().toUpperCase()}.tmp`;
    if (!d.store.setTempName(row.id, tempName)) throw ingestNotFound(row.id);
    return d.native.finish({ dir: d.stagingDir, sessionId: row.id, expected: row.contentHash, projectRoot: dir, rootIdentity, name: row.name, tempName });
  }

  /**
   * `done`, with the placed file and its stat (the probe's hash seed). A device revoked meanwhile
   * fails the session instead; a session that ended meanwhile stays as it ended. Either way the
   * file this placement created is taken back.
   */
  async #done(row: IngestSessionRow, dir: string, placed: IngestPlaced): Promise<void> {
    const d = this.#d;
    const path = `sources/${placed.name}`;
    const abs = join(dir, "sources", placed.name);
    const result: IngestResultValue = { location: { root: { kind: "project" }, path }, path: abs, fingerprint: placed.fingerprint, contentHash: placed.contentHash, bytes: placed.bytes, displayName: row.name };
    const file: PlacedFile = { projectId: row.projectId, path, contentHash: placed.contentHash, fingerprint: placed.fingerprint, bytes: placed.bytes, mtimeNs: placed.mtimeNs, dev: placed.dev, ino: placed.ino, displayName: row.name };
    const live = d.deviceLive(row.device);
    if (live && (await d.api.end(row.id, "done", { result, placed: file }))) return;
    if (!live) await this.#fail(row.id, credentialRevoked());
    // Lost: the file it created goes, unless a session recorded it meanwhile (the same bytes).
    if (!placed.created || d.store.placed(row.projectId, path) !== undefined) return;
    await d.native.removePlaced(dir, identityOf(row), placed.name, { dev: BigInt(placed.dev), ino: BigInt(placed.ino) }).catch((e: unknown) => d.log?.(`ingest: a lost placement was not removed (${toFinError(e).code})`));
  }
}
