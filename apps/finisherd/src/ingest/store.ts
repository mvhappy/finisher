// The remote-ingest session store (plan 2026-11-28-remote-ingest Task 4, arch §20):
// `control.db` chain `ingest` (`ingest_sessions`, `ingest_placed`; migration 0001). Importing
// it registers the chain. Plain reads and guarded writes, no policy: the RPCs (Task 5) check
// ownership, caps and headroom inside one `ControlStore.tx` with the insert, the chunk route
// (Task 6) advances the offset, the finish (Task 7) records what it placed, the sweeper (Task 8)
// expires and prunes.
//
// - **States.** `open` takes chunks; `placing` has every byte and is being verified and placed;
//   then `done`, `failed`, `cancelled` or `expired`, which never change again (`end` is guarded
//   on `open | placing`, so a revoke racing a chunk writer's `end` leaves the row as it ended).
//   `ingest.status` shows `cancelled` and `expired` rows as `failed` (the contract's four states).
// - **The offset only grows**, by a compare-and-set on the acknowledged prefix (`advance`): never
//   backwards, never past `bytes`, never on an ended or placing row. `touchedAt` moves with it.
// - **Reservations** are the declared size of every open and placing session (`reserved`): the
//   quota counts what a session may still write, not what it wrote. **Unwritten** is
//   Σ (`bytes` − `offset`) of the same rows: what the staging volume has still to absorb.
import type { DatabaseSync, StatementSync } from "node:sqlite";
import type { IngestResultValue } from "@finisher/contracts";
import { registerChain } from "../control/migrations.ts";
import { ingest0001 } from "../control/migrations/ingest/0001.ts";

registerChain("ingest", [ingest0001], { formatVersion: 1, minReaderVersion: 1 });

/** A session row's state: the contract's four (`IngestState`) and the two ends it shows as `failed`. */
export type IngestRowState = "open" | "placing" | "done" | "failed" | "cancelled" | "expired";

/** The states a session ends in. */
export type IngestEnd = Exclude<IngestRowState, "open" | "placing">;

/** Why a session ended other than `done`: a `FinError` code, its message (never a file name) and details. */
export interface IngestRowError {
  readonly code: string;
  readonly message: string;
  readonly details?: Record<string, unknown>;
}

/** What `ingest.begin` writes: the declared file, its owner and where it goes. */
export interface NewIngestSession {
  /** A ULID (`IngestSessionIdSchema`). */
  readonly id: string;
  /** The owning device's id. */
  readonly device: string;
  readonly projectId: string;
  /** The NFC client name: the asset's display name. */
  readonly name: string;
  readonly bytes: number;
  /** `blake3:` + 64 lower-case hex. */
  readonly contentHash: string;
  /** The file's modification time on the device, ms since the epoch (for display). */
  readonly mtimeMs?: number | null;
  /** The sniffed kind, once the first chunk's head is read. */
  readonly kind?: string | null;
  readonly chunkBytes: number;
  /** The project root's identity at begin (compared on the open handle at placement). */
  readonly rootIdentity: string;
}

export interface IngestSessionRow extends Required<NewIngestSession> {
  readonly offset: number;
  readonly tempName: string | null;
  readonly state: IngestRowState;
  readonly result: IngestResultValue | null;
  readonly error: IngestRowError | null;
  readonly createdAt: number;
  readonly touchedAt: number;
}

/** A file a session placed in a project's `sources/` (Task 7), with the stat its hash was read at. */
export interface PlacedFile {
  readonly projectId: string;
  /** `sources/<name>`, the location path. */
  readonly path: string;
  readonly contentHash: string;
  readonly fingerprint: string;
  readonly bytes: number;
  readonly mtimeNs: string;
  readonly dev: string;
  readonly ino: string;
  readonly displayName: string;
}

/** Open and placing sessions and their declared bytes. */
export interface IngestUse {
  readonly sessions: number;
  readonly bytes: number;
}

const COLUMNS = `id, device, projectId, name, bytes, contentHash, mtimeMs, kind, chunkBytes, "offset", rootIdentity, tempName, state, result, error, createdAt, touchedAt`;
const PLACED = "projectId, path, contentHash, fingerprint, bytes, mtimeNs, dev, ino, displayName";
const LIVE = "state IN ('open', 'placing')";

interface Raw extends Omit<IngestSessionRow, "result" | "error"> {
  readonly result: string | null;
  readonly error: string | null;
}

const toRow = (r: Raw): IngestSessionRow => ({
  ...r,
  result: r.result === null ? null : (JSON.parse(r.result) as IngestResultValue),
  error: r.error === null ? null : (JSON.parse(r.error) as IngestRowError),
});

// `node:sqlite` hands rows back as null-prototype objects: spread into plain ones.
const plain = <T>(r: unknown): T => ({ ...(r as object) }) as T;

export class IngestStore {
  readonly #clock: () => number;
  readonly #insert: StatementSync;
  readonly #get: StatementSync;
  readonly #own: StatementSync;
  readonly #openFor: StatementSync;
  readonly #list: StatementSync;
  readonly #live: StatementSync;
  readonly #liveProject: StatementSync;
  readonly #liveDevice: StatementSync;
  readonly #listProject: StatementSync;
  readonly #advance: StatementSync;
  readonly #toPlacing: StatementSync;
  readonly #tempName: StatementSync;
  readonly #kind: StatementSync;
  readonly #end: StatementSync;
  readonly #endDone: StatementSync;
  readonly #useDevice: StatementSync;
  readonly #useServer: StatementSync;
  readonly #unwritten: StatementSync;
  readonly #expired: StatementSync;
  readonly #prune: StatementSync;
  readonly #putPlaced: StatementSync;
  readonly #placed: StatementSync;
  readonly #placedByHash: StatementSync;
  readonly #placedByFingerprint: StatementSync;
  readonly #dropPlaced: StatementSync;
  readonly #projects: StatementSync;

  constructor(db: DatabaseSync, clock: () => number = Date.now) {
    this.#clock = clock;
    this.#insert = db.prepare(`INSERT INTO ingest_sessions (${COLUMNS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, NULL, 'open', NULL, NULL, ?, ?)`);
    this.#get = db.prepare(`SELECT ${COLUMNS} FROM ingest_sessions WHERE id = ?`);
    this.#own = db.prepare(`SELECT ${COLUMNS} FROM ingest_sessions WHERE id = ? AND device = ?`);
    this.#openFor = db.prepare(`SELECT ${COLUMNS} FROM ingest_sessions WHERE device = ? AND projectId = ? AND contentHash = ? AND ${LIVE}`);
    this.#list = db.prepare(`SELECT ${COLUMNS} FROM ingest_sessions WHERE device = ? ORDER BY createdAt, id`);
    this.#listProject = db.prepare(`SELECT ${COLUMNS} FROM ingest_sessions WHERE device = ? AND projectId = ? ORDER BY createdAt, id`);
    this.#live = db.prepare(`SELECT ${COLUMNS} FROM ingest_sessions WHERE ${LIVE} ORDER BY createdAt, id`);
    this.#liveProject = db.prepare(`SELECT ${COLUMNS} FROM ingest_sessions WHERE projectId = ? AND ${LIVE} ORDER BY createdAt, id`);
    this.#liveDevice = db.prepare(`SELECT id FROM ingest_sessions WHERE device = ? AND ${LIVE} ORDER BY createdAt, id`);
    this.#advance = db.prepare(
      `UPDATE ingest_sessions SET "offset" = ?, touchedAt = ? WHERE id = ? AND state = 'open' AND "offset" = ? AND ? > "offset" AND ? <= bytes AND ? - "offset" <= chunkBytes`,
    );
    this.#toPlacing = db.prepare(`UPDATE ingest_sessions SET state = 'placing', touchedAt = ? WHERE id = ? AND state = 'open' AND "offset" = bytes`);
    this.#tempName = db.prepare(`UPDATE ingest_sessions SET tempName = ? WHERE id = ? AND ${LIVE}`);
    this.#kind = db.prepare(`UPDATE ingest_sessions SET kind = ? WHERE id = ? AND ${LIVE}`);
    this.#end = db.prepare(`UPDATE ingest_sessions SET state = ?, error = ?, touchedAt = ? WHERE id = ? AND ${LIVE}`);
    this.#endDone = db.prepare(`UPDATE ingest_sessions SET state = 'done', result = ?, touchedAt = ? WHERE id = ? AND state = 'placing'`);
    this.#useDevice = db.prepare(`SELECT count(*) AS sessions, coalesce(sum(bytes), 0) AS bytes FROM ingest_sessions WHERE device = ? AND ${LIVE}`);
    this.#useServer = db.prepare(`SELECT count(*) AS sessions, coalesce(sum(bytes), 0) AS bytes FROM ingest_sessions WHERE ${LIVE}`);
    this.#unwritten = db.prepare(`SELECT coalesce(sum(bytes - "offset"), 0) AS n FROM ingest_sessions WHERE ${LIVE}`);
    this.#expired = db.prepare(`SELECT ${COLUMNS} FROM ingest_sessions WHERE ${LIVE} AND (touchedAt <= ? OR createdAt <= ?) ORDER BY createdAt, id`);
    this.#prune = db.prepare(`DELETE FROM ingest_sessions WHERE NOT ${LIVE} AND touchedAt < ?`);
    this.#putPlaced = db.prepare(
      `INSERT INTO ingest_placed (${PLACED}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (projectId, path) DO UPDATE SET ` +
        "contentHash = excluded.contentHash, fingerprint = excluded.fingerprint, bytes = excluded.bytes, mtimeNs = excluded.mtimeNs, " +
        "dev = excluded.dev, ino = excluded.ino, displayName = excluded.displayName",
    );
    this.#placed = db.prepare(`SELECT ${PLACED} FROM ingest_placed WHERE projectId = ? AND path = ?`);
    this.#placedByHash = db.prepare(`SELECT ${PLACED} FROM ingest_placed WHERE projectId = ? AND contentHash = ? ORDER BY path`);
    this.#placedByFingerprint = db.prepare(`SELECT ${PLACED} FROM ingest_placed WHERE projectId = ? AND fingerprint = ? ORDER BY path`);
    this.#projects = db.prepare("SELECT projectId, rootIdentity, max(createdAt) AS at FROM ingest_sessions GROUP BY projectId ORDER BY projectId"); // SQLite: the bare columns come from the max row
    this.#dropPlaced = db.prepare("DELETE FROM ingest_placed WHERE projectId = ? AND path = ?");
  }

  /**
   * Writes a new `open` session at offset 0. A second open session of the same device, project
   * and hash throws (the partial unique index): the caller looks with `openFor` first, inside
   * the transaction that checks the caps.
   */
  insert(s: NewIngestSession): void {
    const at = this.#clock();
    this.#insert.run(s.id, s.device, s.projectId, s.name, s.bytes, s.contentHash, s.mtimeMs ?? null, s.kind ?? null, s.chunkBytes, s.rootIdentity, at, at);
  }

  get(id: string): IngestSessionRow | undefined {
    const r = this.#get.get(id);
    return r === undefined ? undefined : toRow(plain<Raw>(r));
  }

  /** The session when `device` owns it; another device's is `undefined` (`INGEST_NOT_FOUND`). */
  own(id: string, device: string): IngestSessionRow | undefined {
    const r = this.#own.get(id, device);
    return r === undefined ? undefined : toRow(plain<Raw>(r));
  }

  /** The open or placing session of this device, project and hash, if any (a begin resumes it). */
  openFor(device: string, projectId: string, contentHash: string): IngestSessionRow | undefined {
    const r = this.#openFor.get(device, projectId, contentHash);
    return r === undefined ? undefined : toRow(plain<Raw>(r));
  }

  /** The device's own sessions, of one project or all, oldest first. */
  list(device: string, projectId?: string): IngestSessionRow[] {
    const rows = projectId === undefined ? this.#list.all(device) : this.#listProject.all(device, projectId);
    return rows.map((r) => toRow(plain<Raw>(r)));
  }

  /**
   * Every open and placing session, of all devices (the restart's `placing` re-run, the start
   * sweep, `env.reset`), or of one project, of all devices (closing it pauses them, an unknown
   * project fails them), oldest first.
   */
  live(projectId?: string): IngestSessionRow[] {
    const rows = projectId === undefined ? this.#live.all() : this.#liveProject.all(projectId);
    return rows.map((r) => toRow(plain<Raw>(r)));
  }

  /**
   * Ends every open and placing session of `device` (its revocation, synchronously inside the
   * revoke path) and answers the ids it ended, so the caller drops their tokens and sockets.
   */
  endDevice(device: string, state: Exclude<IngestEnd, "done">, error: IngestRowError): string[] {
    const ids = this.#liveDevice.all(device).map((r) => (r as { id: string }).id);
    return ids.filter((id) => this.#endLive(id, state, error));
  }

  /**
   * Moves an open session's acknowledged offset from `from` to `to` (a chunk was written and
   * fsynced) and touches it. False, and nothing written, unless the row is `open`, its offset is
   * `from`, `from < to ≤ bytes` and the step is at most `chunkBytes`.
   */
  advance(id: string, from: number, to: number): boolean {
    return Number(this.#advance.run(to, this.#clock(), id, from, to, to, to).changes) === 1;
  }

  /** `open` → `placing` once every declared byte is acknowledged. */
  toPlacing(id: string): boolean {
    return Number(this.#toPlacing.run(this.#clock(), id).changes) === 1;
  }

  /** Records the placement's temporary name before it is created (Task 7). */
  setTempName(id: string, tempName: string): boolean {
    return Number(this.#tempName.run(tempName, id).changes) === 1;
  }

  /** Records the kind the first chunk's head sniffed as. */
  setKind(id: string, kind: string): boolean {
    return Number(this.#kind.run(kind, id).changes) === 1;
  }

  /**
   * Ends an open or placing session: `done` (from `placing` only) with its result, `failed` with
   * its error, `cancelled` or `expired` with one optionally (`ingest.status` shows them as
   * `failed`, so Task 5 answers a code for each). False when the row is gone or already ended:
   * an ended session never changes again.
   */
  end(id: string, state: "done", extra: { readonly result: IngestResultValue }): boolean;
  end(id: string, state: "failed", extra: { readonly error: IngestRowError }): boolean;
  end(id: string, state: "cancelled" | "expired", extra?: { readonly error?: IngestRowError }): boolean;
  end(id: string, state: IngestEnd, extra: { readonly result?: IngestResultValue; readonly error?: IngestRowError } = {}): boolean {
    if (state === "done") return Number(this.#endDone.run(JSON.stringify(extra.result), this.#clock(), id).changes) === 1;
    return this.#endLive(id, state, extra.error);
  }

  #endLive(id: string, state: Exclude<IngestEnd, "done">, error: IngestRowError | undefined): boolean {
    return Number(this.#end.run(state, error === undefined ? null : JSON.stringify(error), this.#clock(), id).changes) === 1;
  }

  /** The open and placing sessions of `device` and of the whole server, and their declared bytes. */
  reserved(device: string): { readonly device: IngestUse; readonly server: IngestUse } {
    const use = (r: unknown): IngestUse => {
      const { sessions, bytes } = r as { sessions: number | bigint; bytes: number | bigint };
      return { sessions: Number(sessions), bytes: Number(bytes) };
    };
    return { device: use(this.#useDevice.get(device)), server: use(this.#useServer.get()) };
  }

  /** Σ (`bytes` − `offset`) of open and placing sessions: what the staging volume still has to take. */
  unwritten(): number {
    return Number((this.#unwritten.get() as { n: number | bigint }).n);
  }

  /** Open and placing sessions idle for `idleMs` (since their last chunk) or older than `maxAgeMs`. */
  expired(now: number, idleMs: number, maxAgeMs: number): IngestSessionRow[] {
    return this.#expired.all(now - idleMs, now - maxAgeMs).map((r) => toRow(plain<Raw>(r)));
  }

  /** Deletes ended sessions last touched before `before`; answers how many. Open and placing rows stay. */
  prune(before: number): number {
    return Number(this.#prune.run(before).changes);
  }

  /** Records (or, for the same path, replaces) a file a session placed. */
  putPlaced(p: PlacedFile): void {
    this.#putPlaced.run(p.projectId, p.path, p.contentHash, p.fingerprint, p.bytes, p.mtimeNs, p.dev, p.ino, p.displayName);
  }

  placed(projectId: string, path: string): PlacedFile | undefined {
    const r = this.#placed.get(projectId, path);
    return r === undefined ? undefined : plain<PlacedFile>(r);
  }

  /** The files placed in `projectId` with this content hash (a begin of known bytes), by path. */
  placedByHash(projectId: string, contentHash: string): PlacedFile[] {
    return this.#placedByHash.all(projectId, contentHash).map((r) => plain<PlacedFile>(r));
  }

  /** The files placed in `projectId` with this `fp2` fingerprint (the probe's hash seed, Task 7), by path. */
  placedByFingerprint(projectId: string, fingerprint: string): PlacedFile[] {
    return this.#placedByFingerprint.all(projectId, fingerprint).map((r) => plain<PlacedFile>(r));
  }

  /** Each project with a session row (live, or ended and not pruned yet), and the root identity its newest session recorded (the start sweep's temporaries). */
  projects(): Array<{ readonly projectId: string; readonly rootIdentity: string }> {
    return this.#projects.all().map((r) => {
      const { projectId, rootIdentity } = r as { projectId: string; rootIdentity: string };
      return { projectId, rootIdentity };
    });
  }

  dropPlaced(projectId: string, path: string): void {
    this.#dropPlaced.run(projectId, path);
  }
}
