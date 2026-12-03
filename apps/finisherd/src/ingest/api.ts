// The remote-ingest sessions (plan 2026-11-28-remote-ingest Task 5, arch §20): what
// `ingest.begin|resume|status|list|cancel` do, over the session store (`store.ts`), the staging
// file (fin-node `ingestOpen`/`ingestDiscard`) and the session's capability token (`tokens.ts`).
// The chunk route (Task 6), the finish (Task 7) and the sweeper and revoke path (Task 8) end
// sessions through `end` and check tokens through `check`; `asset.probe` takes a placed file's
// hash through `placedHash` (Task 7).
//
// - **Who.** Only a paired device that is still live (Decision 5): the chain refuses any other
//   principal (`only: "pairedDevices"`), and every call here refuses it again.
// - **Ownership.** A session is its device's: another device's, an unknown id and an ended
//   session's token are one `INGEST_NOT_FOUND {session}`, the same bytes for each.
// - **`begin`, in order:** the device; the project's folder inside the device's roots
//   (`projectFolder`, before the handler is called); the name, NFC, placeable once sanitised
//   (`ingestPlacedName`, else `INGEST_PLACE_REFUSED {reason: name}`); a file of the same hash
//   already placed in the project and still those bytes on disk (by `fp2`): `{kind: "existing"}`;
//   the same device's open (or placing) session of the same project and hash: that session,
//   with a fresh token, looked up again inside the transaction below; else the limits (`quota.ts`: open-session counts and the disk headroom, no byte cap,
//   Owner decision 3) and the insert in one control.db transaction, then the staging file, the
//   token, the sync notice and the audit row.
// - **The token** lives as long as its session (Decision 1): `end` drops it, as `resume` and a
//   repeated `begin` replace it and a revocation drops it (`dropWhere`, `Tickets.onDrop`).
import type { FinError, IngestBeginRequest, IngestResultValue, Principal } from "@finisher/contracts";
import { isDevice } from "@finisher/contracts";
import { Effect } from "effect";
import { lstat } from "node:fs/promises";
import { join } from "node:path";
import type { Audit } from "../control/audit.ts";
import type { ControlStore } from "../control/db.ts";
import { pathNotAllowed, projectIdUnknown } from "../chain/fixes.ts";
import { type ChainProjects, indexedProjectDir, inside, realPathUtf8, rootsOf } from "../chain/resolve.ts";
import { credentialRevoked } from "../auth/revoke.ts";
import { finError, toFinError } from "../errors.ts";
import { ulid } from "../diagnostics.ts";
import { countRefusal, headroomRefusal, type IngestLimits, type Volume } from "./quota.ts";
import { sameStat } from "../media/hash-marks.ts";
import type { IngestEnd, IngestRowError, IngestSessionRow, IngestStore, PlacedFile } from "./store.ts";
import type { IngestTokens } from "./tokens.ts";

const HOUR_MS = 3_600_000;
const DAY_MS = 24 * HOUR_MS;

export interface IngestApiDeps {
  readonly control: Pick<ControlStore, "tx">;
  readonly store: IngestStore;
  readonly tokens: IngestTokens;
  /** `<server-data>/ingest`: owner-only, no link. */
  readonly stagingDir: string;
  /** `server.ingest` now, every field filled. */
  readonly settings: () => IngestLimits;
  readonly now: () => number;
  /** A new session id (lower-case, `IngestSessionIdSchema`); a lower-cased ULID by default. */
  readonly newId?: () => string;
  readonly volume: (path: string) => Promise<Volume>;
  /** The storage kind of a project folder: `local`, `network`, `sync:<provider>`. */
  readonly storageOf: (dir: string) => Promise<string>;
  /** The project folder's identity, compared on the open handle at placement. */
  readonly rootIdentity: (dir: string) => Promise<{ readonly dev: bigint; readonly ino: bigint }>;
  /** The `fp2:` fingerprint of the file at `path` beneath `root`, opened without following a link. */
  readonly fingerprintAt: (root: string, path: string) => Promise<string>;
  /** fin-node `ingestPlacedName`: throws `INGEST_PLACE_REFUSED {reason: name}`. */
  readonly placedName: (name: string, contentHash: string) => string;
  readonly staging: {
    readonly open: (dir: string, sessionId: string, bytes: number) => Promise<void>;
    readonly discard: (dir: string, sessionId: string) => Promise<void>;
    /** fin-node `ingestResume`: reopens a session's staging at its committed offset (after a restart). */
    readonly resume?: (dir: string, sessionId: string, bytes: number, offset: number) => Promise<number>;
  };
  /** Whether the device with this id is paired and not revoked. */
  readonly deviceLive: (id: string) => boolean;
  readonly audit: Pick<Audit, "append">;
  readonly log?: (message: string) => void;
}

/** `ingest.begin`'s answer (`IngestBeginSuccess`). */
export type BeginAnswer =
  | {
      readonly kind: "session";
      readonly session: string;
      readonly offset: number;
      readonly chunkBytes: number;
      readonly token: string;
      readonly expiresAt: number;
      readonly sessionExpiresAt: number;
      readonly syncNotice?: { readonly kind: "syncUpload"; readonly provider: string; readonly bytes: number };
    }
  | { readonly kind: "existing"; readonly placed: { readonly location: IngestResultValue["location"]; readonly path: string; readonly fingerprint: string; readonly contentHash: string } };

type AuditKind = "ingest.begin" | "ingest.done" | "ingest.failed" | "ingest.expired" | "ingest.cancel";

/** The one answer to a session that is not the caller's, not there, or ended for its token. */
export const ingestNotFound = (session: string): FinError =>
  finError("INGEST_NOT_FOUND", "no such upload session", { session }, "Begin the upload again with `ingest.begin`; it resumes a session of the same file if one is open.");

const notADevice = (tag: string, p: Principal): FinError =>
  finError("SCOPE_DENIED", `${tag} is for a paired device`, { tag, principal: p.kind, reason: "principalKind", allowed: ["device"] }, "Upload from a paired device (the app); on the server's own machine, import the file by its path.");

const STATUS_OF_END: Record<Exclude<IngestEnd, "done">, IngestRowError> = {
  failed: { code: "INTERNAL", message: "the upload failed" },
  cancelled: { code: "CANCELLED", message: "the upload was cancelled" },
  expired: { code: "INGEST_EXPIRED", message: "the upload expired before it finished" },
};

/**
 * The folder of `projectId` while `principal` reaches it: canonical, and inside the device's
 * allowed roots (cp §5.7, as `project.open`'s `dir` check; the chain checked a reopened project's
 * recorded folder already). The finish asks again (Task 7): the device may have lost reach.
 */
export function reachableFolder(principal: Principal, projectId: string, projects: ChainProjects, tag: string): Effect.Effect<string, FinError> {
  return Effect.gen(function* () {
    const open = projects.dirOf(projectId);
    const recorded = open === undefined ? yield* indexedProjectDir(projects, projectId) : yield* Effect.promise(() => realPathUtf8(open).catch(() => undefined));
    if (recorded === undefined) return yield* Effect.fail(projectIdUnknown(projectId));
    const roots = (yield* rootsOf(principal, projects)) ?? [];
    if (!roots.some((r) => inside(recorded, r))) return yield* Effect.fail(pathNotAllowed(tag, recorded));
    return recorded;
  });
}

/** The folder of `projectId` for a device's `ingest.begin` (`reachableFolder`), the project then opened if it is not (`ensure`). */
export function projectFolder(principal: Principal, projectId: string, projects: ChainProjects & { readonly ensure: (id: string) => Effect.Effect<void, FinError> }): Effect.Effect<string, FinError> {
  return Effect.tap(reachableFolder(principal, projectId, projects, "ingest.begin"), () => projects.ensure(projectId));
}

const tryAsync = <A>(f: () => Promise<A>): Effect.Effect<A, FinError> => Effect.tryPromise({ try: f, catch: toFinError });

export class IngestApi {
  readonly #d: IngestApiDeps;
  readonly #newId: () => string;
  /** Sessions whose row is written and whose staging is being made (a `begin` in flight). */
  readonly #opening = new Set<string>();

  constructor(deps: IngestApiDeps) {
    this.#d = deps;
    this.#newId = deps.newId ?? (() => ulid(deps.now()).toLowerCase());
  }

  /** The caller as a live device, or its refusal: the first check of every `ingest.*` call. */
  device(tag: string, p: Principal): Effect.Effect<string, FinError> {
    return this.#device(tag, p);
  }

  #device(tag: string, p: Principal): Effect.Effect<string, FinError> {
    if (!isDevice(p)) return Effect.fail(notADevice(tag, p));
    return this.#d.deviceLive(p.id) ? Effect.succeed(p.id) : Effect.fail(credentialRevoked());
  }

  #own(tag: string, p: Principal, session: string): Effect.Effect<IngestSessionRow, FinError> {
    return Effect.flatMap(this.#device(tag, p), (device) => {
      const row = this.#d.store.own(session, device);
      return row === undefined ? Effect.fail(ingestNotFound(session)) : Effect.succeed(row);
    });
  }

  #expiries(row: Pick<IngestSessionRow, "createdAt" | "touchedAt">): { expiresAt: number; sessionExpiresAt: number } {
    const s = this.#d.settings();
    const sessionExpiresAt = row.createdAt + s.maxAgeDays * DAY_MS;
    return { expiresAt: Math.min(row.touchedAt + s.idleHours * HOUR_MS, sessionExpiresAt), sessionExpiresAt };
  }

  #audit(kind: AuditKind, row: Pick<IngestSessionRow, "id" | "device" | "projectId" | "bytes">, failure?: IngestRowError): void {
    this.#d.audit.append({
      kind,
      principal: { kind: "device", id: row.device },
      outcome: kind === "ingest.failed" || kind === "ingest.expired" ? "failed" : "ok",
      ...(failure === undefined ? {} : { code: failure.code }),
      details: { sessionId: row.id, deviceId: row.device, projectId: row.projectId, bytes: row.bytes },
    });
  }

  /** The placed file of this hash still in the project, with its bytes (by `fp2`); a stale row is dropped. */
  async #existing(projectId: string, dir: string, contentHash: string): Promise<BeginAnswer | undefined> {
    for (const placed of this.#d.store.placedByHash(projectId, contentHash)) {
      const abs = join(dir, ...placed.path.split("/"));
      let fp: string;
      try {
        fp = await this.#d.fingerprintAt(dir, abs);
      } catch (e) {
        const code = (e as { code?: unknown }).code;
        if (code === "FILE_NOT_FOUND" || code === "ENOENT") this.#d.store.dropPlaced(projectId, placed.path);
        continue;
      }
      if (fp !== placed.fingerprint) {
        this.#d.store.dropPlaced(projectId, placed.path);
        continue;
      }
      return { kind: "existing", placed: { location: { root: { kind: "project" }, path: placed.path }, path: abs, fingerprint: fp, contentHash } };
    }
    return undefined;
  }

  #sessionAnswer(row: IngestSessionRow, token: string, syncNotice?: string): BeginAnswer {
    const provider = syncNotice?.startsWith("sync:") === true ? syncNotice.slice("sync:".length) : undefined;
    return {
      kind: "session",
      session: row.id,
      offset: row.offset,
      chunkBytes: row.chunkBytes,
      token,
      ...this.#expiries(row),
      ...(provider === undefined ? {} : { syncNotice: { kind: "syncUpload" as const, provider, bytes: row.bytes } }),
    };
  }

  /** `ingest.begin` into the project `project` (its folder checked by `projectFolder`). */
  begin(p: Principal, req: IngestBeginRequest, project: { readonly id: string; readonly dir: string }): Effect.Effect<BeginAnswer, FinError> {
    const d = this.#d;
    const self = this;
    return Effect.gen(function* () {
      const device = yield* self.#device("ingest.begin", p);
      const name = req.name.normalize("NFC");
      yield* Effect.try({ try: () => d.placedName(name, req.contentHash), catch: toFinError });
      const existing = yield* tryAsync(() => self.#existing(project.id, project.dir, req.contentHash));
      if (existing !== undefined) return existing;
      const storage = yield* tryAsync(() => d.storageOf(project.dir).catch(() => "local"));
      // The same device's open session of this file (or one being placed: a fresh token for it
      // takes no chunks, which is harmless) answers before the probes; looked up again below.
      const resumed = d.store.openFor(device, project.id, req.contentHash);
      if (resumed !== undefined) return self.#sessionAnswer(resumed, d.tokens.mint(p, resumed.id), storage);
      const [staging, destination, identity] = yield* tryAsync(() => Promise.all([d.volume(d.stagingDir), d.volume(project.dir), d.rootIdentity(project.dir)]));
      const settings = d.settings();
      const id = self.#newId();
      // The session lookup, the caps and the insert in one transaction: nothing between them (the
      // reads above are done), so two begins racing for the last free byte, or of the same file,
      // are decided here, one after the other. A begin that loses the same-file race answers the
      // winner's session (made nothing yet: the staging file comes after).
      const decided = d.control.tx((): { readonly refused: FinError } | { readonly resumed: IngestSessionRow } | undefined => {
        const open = d.store.openFor(device, project.id, req.contentHash);
        if (open !== undefined) return { resumed: open };
        const use = d.store.reserved(device);
        const refusal = countRefusal({ device: use.device.sessions, server: use.server.sessions }) ?? headroomRefusal({ settings, staging, destination, unwritten: d.store.unwritten(), bytes: req.bytes });
        if (refusal !== undefined) return { refused: refusal };
        d.store.insert({ id, device, projectId: project.id, name, bytes: req.bytes, contentHash: req.contentHash, mtimeMs: req.mtimeMs ?? null, chunkBytes: settings.chunkBytes, rootIdentity: JSON.stringify({ dev: String(identity.dev), ino: String(identity.ino) }) });
        return undefined;
      });
      if (decided !== undefined && "resumed" in decided) return self.#sessionAnswer(decided.resumed, d.tokens.mint(p, decided.resumed.id), storage);
      if (decided !== undefined) return yield* Effect.fail(decided.refused);
      self.#opening.add(id);
      const opened = yield* Effect.exit(tryAsync(() => d.staging.open(d.stagingDir, id, req.bytes)).pipe(Effect.ensuring(Effect.sync(() => self.#opening.delete(id)))));
      if (opened._tag === "Failure") {
        d.store.end(id, "failed", { error: { code: "IO_ERROR", message: "the staging file could not be made" } });
        return yield* Effect.failCause(opened.cause);
      }
      const row = d.store.get(id)!;
      self.#audit("ingest.begin", row);
      return self.#sessionAnswer(row, d.tokens.mint(p, id), storage);
    });
  }

  /** `ingest.resume`: a fresh token for the caller's open session; the old one dies. */
  resume(p: Principal, session: string) {
    return Effect.flatMap(this.#own("ingest.resume", p, session), (row) => {
      if (row.state === "expired") return Effect.fail(finError("INGEST_EXPIRED", "the upload expired before it finished", { session }, "Begin the upload again with `ingest.begin`."));
      if (row.state !== "open" && row.state !== "placing") return Effect.fail(ingestNotFound(session));
      return Effect.succeed({ session: row.id, offset: row.offset, chunkBytes: row.chunkBytes, token: this.#d.tokens.mint(p, row.id), ...this.#expiries(row) });
    });
  }

  /** `ingest.status`: `cancelled` and `expired` show as `failed` with their code. */
  status(p: Principal, session: string) {
    return Effect.map(this.#own("ingest.status", p, session), (row) => {
      const base = { offset: row.offset, bytes: row.bytes };
      if (row.state === "open" || row.state === "placing") return { state: row.state, ...base };
      if (row.state === "done") return { state: "done" as const, ...base, ...(row.result === null ? {} : { result: row.result }) };
      const e = row.error ?? STATUS_OF_END[row.state];
      return { state: "failed" as const, ...base, error: { code: e.code, message: e.message } };
    });
  }

  /** `ingest.list`: the caller's own sessions, of one project or all. */
  list(p: Principal, projectId?: string) {
    return Effect.map(this.#device("ingest.list", p), (device) => ({
      sessions: this.#d.store.list(device, projectId).map((r) => ({
        session: r.id,
        projectId: r.projectId,
        name: r.name,
        state: r.state === "open" || r.state === "placing" || r.state === "done" ? r.state : ("failed" as const),
        offset: r.offset,
        bytes: r.bytes,
        contentHash: r.contentHash,
        createdAt: r.createdAt,
        ...this.#expiries(r),
      })),
    }));
  }

  /**
   * `ingest.cancel`: an open session ends, its token dies and its staging is deleted at once.
   * A placing session is not cancelled, it finishes; an ended one is left: `cancelled: false`.
   */
  cancel(p: Principal, session: string) {
    return Effect.flatMap(this.#own("ingest.cancel", p, session), (row) =>
      row.state !== "open" ? Effect.succeed({ session, cancelled: false }) : Effect.map(Effect.promise(() => this.end(session, "cancelled")), (cancelled) => ({ session, cancelled })),
    );
  }

  /**
   * Ends an open or placing session (Tasks 6–8 and `cancel`): the row (guarded: an ended one
   * never changes; `done` records the placed file with it), its token, its staging (but
   * `done`'s, which its placement removed) and the audit row. False when it had ended already. A staging removal that fails is logged and
   * left to the start sweep.
   */
  async end(session: string, state: "done", extra: { readonly result: IngestResultValue; readonly placed?: PlacedFile }): Promise<boolean>;
  async end(session: string, state: "failed", extra: { readonly error: IngestRowError }): Promise<boolean>;
  async end(session: string, state: "cancelled" | "expired", extra?: { readonly error?: IngestRowError }): Promise<boolean>;
  async end(session: string, state: IngestEnd, extra: { readonly result?: IngestResultValue; readonly placed?: PlacedFile; readonly error?: IngestRowError } = {}): Promise<boolean> {
    const d = this.#d;
    // `done` and the placed file's record in one transaction: an ended row records nothing.
    const done = () => d.control.tx(() => d.store.end(session, "done", { result: extra.result! }) && (extra.placed === undefined || d.store.putPlaced(extra.placed), true));
    const ended = state === "done" ? done() : state === "failed" ? d.store.end(session, "failed", { error: extra.error! }) : d.store.end(session, state, extra.error === undefined ? {} : { error: extra.error });
    d.tokens.dropSession(session);
    if (!ended) return false;
    const row = d.store.get(session)!;
    const kind: AuditKind = state === "done" ? "ingest.done" : state === "cancelled" ? "ingest.cancel" : state === "expired" ? "ingest.expired" : "ingest.failed";
    this.#audit(kind, row, state === "failed" ? extra.error : state === "expired" ? STATUS_OF_END.expired : undefined);
    if (state !== "done") {
      await d.staging.discard(d.stagingDir, session).catch((e: unknown) => d.log?.(`ingest: the staging of an ended session was not removed (${toFinError(e).code})`));
    }
    return true;
  }

  /**
   * Removes the staging of a session that ended while a chunk request held it (the chunk route,
   * once the request is over): `end`'s discard was refused then (`INGEST_BUSY`). Nothing for an
   * open, placing or done session (a done one's placement took the file). Idempotent.
   */
  async discardEnded(session: string): Promise<void> {
    const state = this.#d.store.get(session)?.state;
    if (state === undefined || state === "open" || state === "placing" || state === "done") return;
    await this.#d.staging.discard(this.#d.stagingDir, session).catch((e: unknown) => this.#d.log?.(`ingest: the staging of an ended session was not removed (${toFinError(e).code})`));
  }

  /** Whether `begin` is making this session's staging now (its row is written, its file not yet): the start sweep leaves it. */
  opening(session: string): boolean {
    return this.#opening.has(session);
  }

  /** The open or placing session a chunk request's token is good for (Task 6); `undefined` for any other. */
  check(token: string, session: string): IngestSessionRow | undefined {
    const grant = this.#d.tokens.resolve(token, session);
    if (grant === undefined || !this.#d.deviceLive(grant.device)) return undefined;
    const row = this.#d.store.own(session, grant.device);
    return row?.state === "open" || row?.state === "placing" ? row : undefined;
  }

  /**
   * Reopens an open session's staging file in this process at the row's offset (the chunk route,
   * when fin-node no longer holds it: after a restart). What lies past the offset is cut.
   */
  async reopen(row: Pick<IngestSessionRow, "id" | "bytes" | "offset">): Promise<void> {
    const resume = this.#d.staging.resume;
    if (resume === undefined) throw ingestNotFound(row.id);
    await resume(this.#d.stagingDir, row.id, row.bytes, row.offset);
  }

  /**
   * A chunk `[from, to)` was written and synced (the chunk route): the row's offset moves, and
   * when every byte is there the session is `placing`. `undefined` when the row did not move (it
   * ended meanwhile, or is not at `from`): the chunk is not acknowledged.
   */
  chunkWritten(session: string, from: number, to: number): "open" | "placing" | undefined {
    const d = this.#d;
    return d.control.tx(() => {
      if (!d.store.advance(session, from, to)) return undefined;
      const row = d.store.get(session);
      if (row === undefined || to < row.bytes) return "open" as const;
      return d.store.toPlacing(session) ? ("placing" as const) : undefined;
    });
  }

  /**
   * The upload's hash of the file at `path` (`asset.probe`'s seam, Task 7): a file a session placed
   * in `projectId` whose `fp2` is `fingerprint` and whose stat is still the one recorded at its
   * placement (`sameStat`: size, mtime, device and inode; read without following a link). Any
   * change, or no record: `undefined`, and the probe hashes as for any file.
   */
  async placedHash(projectId: string, path: string, fingerprint: string): Promise<string | undefined> {
    const rows = this.#d.store.placedByFingerprint(projectId, fingerprint);
    if (rows.length === 0) return undefined;
    const s = await lstat(path, { bigint: true }).catch(() => undefined);
    if (s === undefined || !s.isFile()) return undefined;
    // Windows: only the volume serial's low 32 bits count (fin-probe's `FolderId::same`): Node may report it 64 bits wide.
    const dev = (d: string | bigint) => String(process.platform === "win32" ? BigInt(d) & 0xffff_ffffn : BigInt(d));
    const now = { size: Number(s.size), mtimeNs: String(s.mtimeNs), dev: dev(s.dev), ino: String(s.ino) };
    return rows.find((r) => sameStat({ size: r.bytes, mtimeNs: r.mtimeNs, dev: dev(r.dev), ino: r.ino }, now))?.contentHash;
  }

  /**
   * Ends every open and placing session of a revoked device (Task 8, inside `revokeDevice`,
   * synchronously): the rows `failed {DEVICE_REVOKED}`, their tokens dropped, audited. Answers
   * the ids, whose requests and staging the caller ends (an ended row never advances again).
   */
  endDevice(device: string): string[] {
    const error = { code: "DEVICE_REVOKED", message: "the device was unpaired" };
    const ids = this.#d.store.endDevice(device, "failed", error);
    for (const id of ids) {
      this.#d.tokens.dropSession(id);
      const row = this.#d.store.get(id);
      if (row !== undefined) this.#audit("ingest.failed", row, error);
    }
    return ids;
  }

  /** Drops the tokens of revoked principals (`Tickets.onDrop`); their sessions end in the revoke path (Task 8). */
  dropWhere(pred: (p: Principal) => boolean): number {
    return this.#d.tokens.dropWhere(pred);
  }
}
