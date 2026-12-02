// The lifecycle of upload sessions (plan 2026-11-28-remote-ingest Task 8, arch §20; Decision 4).
//
// - **The sweep** (at start and every `SWEEP_EVERY_MS`): a session idle past `idleHours` (since
//   its last chunk) or older than `maxAgeDays` is `expired` (audited `ingest.expired`), its token
//   dropped, its staging deleted, its reservation freed (an open or placing row is what reserves).
//   A project's being closed does not stop the clock (owner question 8: closing pauses, it does not
//   hold the reservation for good). A session whose project the server no longer knows (neither
//   open nor in the registry's index) fails `INGEST_NOT_FOUND`. Ended rows are kept
//   `KEEP_ENDED_MS` (7 days) for `ingest.status`, then deleted. Then the stale temporaries.
// - **The start sweep** also deletes staging folders with no live row, and fails `INGEST_EXPIRED`
//   an open row whose staging is gone. `wiring.ts` runs it after the finisher's restart, so a
//   `placing` row's temporary is decided first.
// - **Stale temporaries:** in the `sources/` of each project with a session row, every
//   `.~fin-*.tmp` unchanged for 10 minutes that is not a `placing` row's `tempName` goes
//   (fin-node `ingestSweepTemps`, through the folder's handle, never through a link): what a
//   finish cut off between its copy and its place left behind. Run with every sweep, so one
//   younger than 10 minutes at start goes on a later one. The placing rows' names are read
//   again for each project (a finish records its temporary at any time, and fin-node touches a
//   moved staging file first, so it never appears stale). A project's failure is logged and the
//   others go on; a folder that is no longer the recorded one (`rootMoved`) is logged once.
// - **Revocation** (`revoke`, called synchronously inside `revokeDevice`): the device's sessions
//   end (`IngestApi.endDevice`: rows `failed {DEVICE_REVOKED}`, tokens dropped), their chunk
//   requests in flight are cut (`IngestFlights.cut`, the socket destroyed), all before it
//   returns. Their staging goes after: at once when nothing holds it, else once the call holding
//   it settles (the chunk route's `discardEnded`, the finisher's lost finish); an ended row never
//   advances its offset or reaches `done`.
// - **Never through a link:** staging is deleted by fin-node `ingestDiscard`, which removes names
//   relative to their folder and removes a link at a session's name itself, never its target.
import { lstat, readdir } from "node:fs/promises";
import { join } from "node:path";
import type { IngestRootIdentity } from "@finisher/fin-node";
import { toFinError } from "../errors.ts";
import type { IngestApi } from "./api.ts";
import type { IngestFlights } from "./http.ts";
import type { IngestLimits } from "./quota.ts";
import type { IngestStore } from "./store.ts";

const HOUR_MS = 3_600_000;
const DAY_MS = 24 * HOUR_MS;
/** How often the sweep runs. */
export const SWEEP_EVERY_MS = 10 * 60_000;
/** How long an ended session's row is kept for `ingest.status`. */
export const KEEP_ENDED_MS = 7 * DAY_MS;
/** A session id as the server mints them (`IngestSessionIdSchema`): only these are staging folders. */
const SESSION_ID = /^[a-z0-9_-]{1,64}$/;

export interface IngestSweepDeps {
  readonly api: Pick<IngestApi, "end" | "endDevice" | "discardEnded" | "opening">;
  readonly store: Pick<IngestStore, "expired" | "live" | "prune" | "get" | "projects">;
  /** `<server-data>/ingest`. */
  readonly stagingDir: string;
  readonly settings: () => IngestLimits;
  readonly now: () => number;
  /** The chunk requests in flight (both listeners'). */
  readonly flights: Pick<IngestFlights, "cut">;
  /** Whether the server knows the project (open, or in the registry's index). */
  readonly projectKnown: (projectId: string) => boolean;
  /** The project's folder, canonical, while it can be found; `undefined` otherwise. */
  readonly projectFolder: (projectId: string) => Promise<string | undefined>;
  readonly native: {
    readonly discard: (dir: string, sessionId: string) => Promise<void>;
    readonly sweepTemps: (projectRoot: string, rootIdentity: IngestRootIdentity, keep: string[]) => Promise<string[]>;
  };
  readonly log?: (message: string) => void;
}

export class IngestSweeper {
  readonly #d: IngestSweepDeps;
  /** Projects whose folder was found replaced (`rootMoved`): logged once each. */
  readonly #moved = new Set<string>();

  constructor(deps: IngestSweepDeps) {
    this.#d = deps;
  }

  #warn(what: string, e: unknown): void {
    this.#d.log?.(`ingest: ${what} (${toFinError(e).code})`);
  }

  /** A device was revoked: its sessions end and their requests are cut, synchronously; their staging goes after. Answers how many ended. */
  revoke(device: string): number {
    const ids = this.#d.api.endDevice(device);
    for (const id of ids) {
      // A cut request releases its chunk, then removes the staging itself (the route's `finally`).
      if (!this.#d.flights.cut(id)) void this.#d.api.discardEnded(id).catch((e: unknown) => this.#warn("a revoked upload's staging was not removed", e));
    }
    return ids.length;
  }

  /** Expiry, unknown projects, pruning, stale temporaries (module docs). Never throws. */
  async sweep(): Promise<void> {
    const d = this.#d;
    try {
      const s = d.settings();
      const now = d.now();
      for (const row of d.store.expired(now, s.idleHours * HOUR_MS, s.maxAgeDays * DAY_MS)) await d.api.end(row.id, "expired");
      for (const row of d.store.live()) {
        if (d.projectKnown(row.projectId)) continue;
        await d.api.end(row.id, "failed", { error: { code: "INGEST_NOT_FOUND", message: "the upload's project is no longer known to this server", details: { session: row.id } } });
      }
      d.store.prune(now - KEEP_ENDED_MS);
    } catch (e) {
      this.#warn("the sweep of uploads stopped", e);
    }
    await this.#temps();
  }

  /** At start: staging without a live row, open rows without staging, then the sweep. Never throws. */
  async start(): Promise<void> {
    const d = this.#d;
    try {
      // The rows there are now: a session begun while this runs has its row before its staging,
      // and is judged by the next start, not half made.
      const before = new Set(d.store.live().map((r) => r.id));
      for (const name of await readdir(d.stagingDir)) {
        const state = d.store.get(name)?.state;
        if (state === "open" || state === "placing") continue;
        if (!SESSION_ID.test(name)) {
          d.log?.("ingest: an entry in the staging folder is not an upload's; left alone");
          continue;
        }
        await d.native.discard(d.stagingDir, name).catch((e: unknown) => this.#warn("an orphan staging folder was not removed", e));
      }
      for (const row of d.store.live()) {
        // A begin making its staging now (its row came first) is not judged.
        if (row.state !== "open" || !before.has(row.id) || d.api.opening(row.id)) continue;
        const data = await lstat(join(d.stagingDir, row.id, "data")).catch(() => undefined);
        if (data?.isFile() === true) continue;
        await d.api.end(row.id, "failed", { error: { code: "INGEST_EXPIRED", message: "the upload's staged bytes are gone", details: { session: row.id } } });
      }
    } catch (e) {
      this.#warn("the start sweep of uploads stopped", e);
    }
    await this.sweep();
  }

  /** The stale temporaries in `sources/` of each project with a session row, but the placing rows'. */
  async #temps(): Promise<void> {
    const d = this.#d;
    let projects: ReturnType<IngestSweepDeps["store"]["projects"]>;
    try {
      projects = d.store.projects();
    } catch (e) {
      return this.#warn("the temporaries were not swept", e);
    }
    for (const p of projects) {
      try {
        const dir = await d.projectFolder(p.projectId).catch(() => undefined);
        if (dir === undefined) continue;
        const { dev, ino } = JSON.parse(p.rootIdentity) as { dev: string; ino: string };
        const identity = { dev: BigInt(dev), ino: BigInt(ino) };
        // Read now, not before the other projects' scans: a finish records its name at any time.
        const keep = d.store.live(p.projectId).flatMap((r) => (r.state === "placing" && r.tempName !== null ? [r.tempName] : []));
        await d.native.sweepTemps(dir, identity, keep);
        this.#moved.delete(p.projectId);
      } catch (e) {
        const err = toFinError(e);
        const moved = err.code === "INGEST_PLACE_REFUSED" && (err.details as { reason?: unknown } | null)?.reason === "rootMoved";
        if (moved && this.#moved.has(p.projectId)) continue;
        if (moved) this.#moved.add(p.projectId);
        this.#warn("a project's temporaries were not swept", e);
      }
    }
  }
}
