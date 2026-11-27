// The server's record of vetted originals (6E Task 25, OD2; spec 6 §26.7): the originals this
// server probed itself, so a later refresh of a changed file (Tasks 26–29) knows which paths it
// chose to trust. Kept in `control.db` (chain `media`), never in a project, as `agent/trust.ts`
// keeps project trust: a project folder opened, copied, imported, merged, pulled or recovered
// brings no rows, and neither does a raw commit without a probe.
//
// - **The probe ledger** (in memory, at most `PROBE_LEDGER_MAX` entries, each for
//   `PROBE_LEDGER_TTL_MS`): `asset.probe` notes `(projectId, location, fingerprint, principal)`
//   with the file's canonical path and identity after a probe that passed the chain's reach
//   check; the commit consumes it. A probe for another project, by another principal, of
//   another fingerprint or older than 10 minutes vets nothing. The location is the root the
//   file is under among the server's roots (`roots`, `media/roots.ts`, arch-schema9 Tasks 7
//   and 9), which `asset.probe` answers: a new linked folder stays pending in the entry, and
//   the commit gate registers it for the first commit that names it (`claimFolders`,
//   `linked-folders.ts`, for any principal: a folder grants nothing); an entry that expires or
//   is never consumed drops its pending id, and a commit naming an id no entry holds and no row
//   maps is refused (`ASSET_ROOT_UNMAPPED`: probe the file again). Choosing and minting is one
//   synchronous step against the ledger as it is then, and the pending folder chosen is reserved
//   at once, so probes at once in one new folder share its id (review of batch 2, B1); each probe
//   holding it counts, so none drops it under another still in flight.
//   The file and each root that may hold it are read as they are spelled now (`liveSources`);
//   a file whose real path has no UTF-8 spelling gets no root (its string names a sibling).
//   Without the server's roots nothing is noted (a probe answers no location).
// - **A row is written** when a client's `tx.commit` (the handler after the commit) holds an
//   `asset.add`, or an `asset.update` (7G Task 9), whose `(location, fingerprint)` match a
//   ledger entry of the committing principal for that project; the row keeps the file's
//   canonical absolute path (server-local). Such an op without a match drops the asset's row
//   (its file is no longer one this server vetted). A refresh moves the row to the new
//   fingerprint (`refreshed`, Tasks 27–28).
// - **A row is dropped** when any record removes its asset (`asset.remove`, the undo of an
//   `asset.add`, a revert): `recorded`, from the registry's `onCommitted`.
// - **`lastUnconfinedSessionAt`** (server-wide: an unconfined shell can reach any file): stamped
//   when an agent session starts or takes a prompt while its sandbox is not enforced (the
//   runtime's `unconfinedOf`), and at start when the last run left such a session live.
import { stat } from "node:fs/promises";
import { isBusy, ORIGINAL_FS } from "./original-fs.ts";
import type { DatabaseSync, StatementSync } from "node:sqlite";
import type { FinError, Principal } from "@finisher/contracts";
import type { AssetLocation, CommittedTx } from "@finisher/core-types";
import { Effect } from "effect";
import { canonicalPath, canonicalPathUtf8, realPathUtf8 } from "../chain/resolve.ts";
import { ulid } from "../control/ulid.ts";
import { finError, toFinError } from "../errors.ts";
// The `media` chain registers there (its migration 0002 is the linked folders).
import "./linked-folders.ts";
import type { FolderActor, LinkedFolders, PendingFolder } from "./linked-folders.ts";
import { asLocation, chooseRoot, locationGrammarError, liveSources, locationOf, locationPath, projectRoots, type RootChoice, type RootSources } from "./roots.ts";

/** How long a probe can be consumed by a commit: 10 minutes. */
export const PROBE_LEDGER_TTL_MS = 10 * 60_000;
/** The most probes the ledger holds; the oldest go first. */
export const PROBE_LEDGER_MAX = 4096;
/** The ops whose `location` and `fingerprint` record an asset's original. */
export const VETTED_OPS: ReadonlySet<string> = new Set(["asset.add", "asset.update"]);

export type VettedBy = "person" | "agent" | "mcp" | "system";
export type VettedHow = "probe" | "refresh";

/** A file's identity: device and inode (volume serial and file index on Windows), decimal. */
export interface FileId {
  readonly dev: string;
  readonly ino: string;
}

export interface VettedRow {
  readonly projectId: string;
  readonly asset: string;
  /** Canonical, as `locate` resolves it. */
  readonly path: string;
  readonly fileId: FileId;
  readonly fingerprint: string;
  readonly vettedAt: number;
  readonly by: VettedBy;
  readonly how: VettedHow;
  /** Fingerprints a person declined or undid: never refreshed to on its own (Tasks 28–29). */
  readonly declined: ReadonlyArray<string>;
}

/** Who vetted, from the principal that probed and committed; `undefined`: nobody this record trusts. */
export function vettedBy(p: Pick<Principal, "kind"> | undefined): VettedBy | undefined {
  // kind-classifier: principal kind → who vetted
  switch (p?.kind) {
    case "agent":
    case "mcp":
      return p.kind;
    case "console":
    case "local":
    case "device":
      return "person";
    default:
      return undefined;
  }
}

const principalKey = (p: Pick<Principal, "kind" | "id">): string => `${p.kind}:${p.id}`;

/** Who registers a folder a commit with no principal (the server's own) names. */
const SERVER_ACTOR = { kind: "system", id: "server" } as const;

/** A location as a ledger key: its root's kind and id and its path. */
export const locationKey = (l: AssetLocation): string => JSON.stringify([l.root.kind, (l.root as { id?: unknown }).id ?? null, l.path]);

/** A probe the ledger holds. */
export interface Probed {
  readonly key: string;
  readonly fileId: FileId;
  readonly at: number;
  /** The file's canonical absolute path (the vetted row's). */
  readonly path: string;
  /** The root the file is under, which the location names. */
  readonly root: RootChoice;
}

/** Where `asset.probe` found a file: its canonical path and the root it is under (the answer's `location`). */
export interface ProbedFile {
  readonly path: string;
  readonly root: RootChoice;
}

/** `asset.probe`'s recent probes, consumed by the commit that adds what was probed. */
export class ProbeLedger {
  readonly #entries = new Map<string, Probed>();
  /** Folders probes in flight chose and hold (`reserve`), by id, with how many hold each. */
  readonly #reserved = new Map<string, { readonly folder: PendingFolder; at: number; holds: number }>();
  /** Told when the pending folders change (`onPendingChange`), and their ids then. */
  readonly #listeners = new Set<() => void>();
  #pendingKey = "";
  readonly clock: () => number;
  readonly ttlMs: number;
  readonly max: number;

  constructor(clock: () => number = Date.now, ttlMs: number = PROBE_LEDGER_TTL_MS, max: number = PROBE_LEDGER_MAX) {
    this.clock = clock;
    this.ttlMs = ttlMs;
    this.max = max;
  }

  static key(projectId: string, location: AssetLocation, fingerprint: string, principal: string): string {
    return JSON.stringify([projectId, locationKey(location), fingerprint, principal]);
  }

  note(projectId: string, file: ProbedFile, fingerprint: string, principal: Pick<Principal, "kind" | "id">, fileId: FileId): void {
    this.#prune();
    const key = ProbeLedger.key(projectId, locationOf(file.root), fingerprint, principalKey(principal));
    this.#entries.delete(key);
    this.#entries.set(key, { key, fileId, at: this.clock(), path: file.path, root: file.root });
    for (const k of this.#entries.keys()) {
      if (this.#entries.size <= this.max) break;
      this.#entries.delete(k);
    }
    this.#changed();
  }

  /** The probe, once: the entry is consumed. */
  take(projectId: string, location: AssetLocation, fingerprint: string, principal: Pick<Principal, "kind" | "id">): Probed | undefined {
    this.#prune();
    const key = ProbeLedger.key(projectId, location, fingerprint, principalKey(principal));
    const e = this.#entries.get(key);
    this.#entries.delete(key);
    this.#changed();
    return e;
  }

  /** The linked folders live entries (and probes still choosing: `reserve`) hold and no commit registered yet, each once. */
  pending(): PendingFolder[] {
    this.#prune();
    return [...this.#pendingNow().values()];
  }

  /**
   * Calls `changed` whenever the pending folders change (#761: the plugin roots' signal, so a
   * pending folder is a redaction root at once): one a probe reserves or notes, one whose last
   * holder is released, taken or evicted, and one that expired, seen when the ledger is next
   * used. Answers the unsubscribe. A listener must not throw: one that does is skipped (the
   * others still hear of it), so it never fails the probe that changed the ledger, nor leaks
   * a reservation.
   */
  onPendingChange(changed: () => void): () => void {
    if (this.#listeners.size === 0) this.#pendingKey = this.#keyNow();
    const mine = () => changed();
    this.#listeners.add(mine);
    return () => void this.#listeners.delete(mine);
  }

  #pendingNow(): Map<string, PendingFolder> {
    const out = new Map<string, PendingFolder>();
    for (const r of this.#reserved.values()) out.set(r.folder.id, r.folder);
    for (const e of this.#entries.values()) if (e.root.kind === "folder" && e.root.pending !== undefined) out.set(e.root.pending.id, e.root.pending);
    return out;
  }

  #keyNow(): string {
    return [...this.#pendingNow().keys()].sort().join(",");
  }

  /** After a change to the entries or reservations: the listeners hear of it when the pending folders differ. */
  #changed(): void {
    if (this.#listeners.size === 0) return;
    const key = this.#keyNow();
    if (key === this.#pendingKey) return;
    this.#pendingKey = key;
    for (const f of this.#listeners) {
      try {
        f();
      } catch {
        // A listener's failure is its own (`onPendingChange`).
      }
    }
  }

  /** The pending folder `id`, while a live entry or reservation holds it. */
  pendingFolder(id: string): PendingFolder | undefined {
    return this.pending().find((f) => f.id === id);
  }

  /**
   * A pending folder a probe in flight chose (minted, or reused from another probe's): pending
   * from now (in the same tick as the mint, so a concurrent probe below it reuses it: review of
   * batch 2, B1) while any probe holds it, each until its `release` (after its entry, if any,
   * took the folder over), or until it expires. Counted (polish b): a minter that notes nothing
   * cannot drop it under a probe that reused it and is still in flight.
   */
  reserve(folder: PendingFolder): void {
    const r = this.#reserved.get(folder.id);
    if (r === undefined) this.#reserved.set(folder.id, { folder, at: this.clock(), holds: 1 });
    else {
      r.holds += 1;
      r.at = this.clock();
    }
    this.#changed();
  }

  /** A probe that held `id` is done: the reservation goes with its last holder (an entry that took the folder over keeps it). */
  release(id: string): void {
    const r = this.#reserved.get(id);
    if (r === undefined) return;
    r.holds -= 1;
    if (r.holds <= 0) this.#reserved.delete(id);
    this.#changed();
  }

  get size(): number {
    this.#prune();
    return this.#entries.size;
  }

  #prune(): void {
    const now = this.clock();
    let pruned = false;
    for (const [k, e] of this.#entries) if (now - e.at > this.ttlMs || now < e.at) pruned = this.#entries.delete(k);
    for (const [k, r] of this.#reserved) if (now - r.at > this.ttlMs || now < r.at) pruned = this.#reserved.delete(k);
    if (pruned) this.#changed();
  }
}

interface Row {
  projectId: string;
  asset: string;
  path: string;
  dev: string;
  ino: string;
  fingerprint: string;
  vettedAt: number;
  vettedBy: VettedBy;
  how: VettedHow;
  declined: string;
}

const rowOf = (r: Row): VettedRow => ({
  projectId: r.projectId,
  asset: r.asset,
  path: r.path,
  fileId: { dev: r.dev, ino: r.ino },
  fingerprint: r.fingerprint,
  vettedAt: r.vettedAt,
  by: r.vettedBy,
  how: r.how,
  declined: JSON.parse(r.declined) as string[],
});

const field = (v: unknown, k: string): unknown => (v !== null && typeof v === "object" ? (v as Record<string, unknown>)[k] : undefined);

/** A regular file's identity, `undefined` for anything else or when it cannot be read. */
export async function fileIdOf(path: string): Promise<FileId | undefined> {
  try {
    const st = await ORIGINAL_FS.call(path, () => stat(path, { bigint: true }));
    return st.isFile() ? { dev: String(st.dev), ino: String(st.ino) } : undefined;
  } catch (e) {
    if (isBusy(e)) throw e;
    return undefined;
  }
}

export interface VettedOptions {
  readonly clock?: () => number;
  readonly ledger?: ProbeLedger;
  readonly log?: (message: string) => void;
  /** Where a consumed probe's pending folder is registered. */
  readonly folders?: LinkedFolders;
  /** The project's folder and the libraries, for the root of a probed file (with `folders`). */
  readonly roots?: (projectId: string) => Pick<RootSources, "project" | "libraries"> | undefined;
}

export class VettedOriginals {
  readonly ledger: ProbeLedger;
  readonly #clock: () => number;
  readonly #log: (message: string) => void;
  readonly #folders: LinkedFolders | undefined;
  readonly #roots: VettedOptions["roots"];
  readonly #get: StatementSync;
  readonly #list: StatementSync;
  readonly #put: StatementSync;
  readonly #drop: StatementSync;
  readonly #holds: StatementSync;

  constructor(db: DatabaseSync, opts: VettedOptions = {}) {
    this.#clock = opts.clock ?? Date.now;
    this.ledger = opts.ledger ?? new ProbeLedger(this.#clock);
    this.#log = opts.log ?? (() => undefined);
    this.#folders = opts.folders;
    this.#roots = opts.roots;
    this.#get = db.prepare("SELECT * FROM vetted_originals WHERE projectId = ? AND asset = ?");
    this.#list = db.prepare("SELECT * FROM vetted_originals WHERE projectId = ? ORDER BY asset");
    this.#put = db.prepare(
      `INSERT INTO vetted_originals (projectId, asset, path, dev, ino, fingerprint, vettedAt, vettedBy, how, declined)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
       ON CONFLICT (projectId, asset) DO UPDATE SET path = excluded.path, dev = excluded.dev, ino = excluded.ino,
         fingerprint = excluded.fingerprint, vettedAt = excluded.vettedAt, vettedBy = excluded.vettedBy, how = excluded.how, declined = excluded.declined`,
    );
    this.#drop = db.prepare("DELETE FROM vetted_originals WHERE projectId = ? AND asset = ?");
    this.#holds = db.prepare("SELECT 1 FROM vetted_originals WHERE projectId = ? AND fingerprint = ? LIMIT 1");
  }

  /** Whether a probe this server ran recorded `fingerprint` for any asset of `projectId` (one project's rows). */
  holds(projectId: string, fingerprint: string): boolean {
    return this.#holds.get(projectId, fingerprint) !== undefined;
  }

  get(projectId: string, asset: string): VettedRow | undefined {
    const r = this.#get.get(projectId, asset) as Row | undefined;
    return r === undefined ? undefined : rowOf(r);
  }

  list(projectId: string): VettedRow[] {
    return (this.#list.all(projectId) as unknown as Row[]).map(rowOf);
  }

  drop(projectId: string, asset: string): void {
    this.#drop.run(projectId, asset);
  }

  /** A person kept the old file (Task 28): `fingerprint` is never refreshed to on its own; `false` with no row. */
  decline(projectId: string, asset: string, fingerprint: string): boolean {
    const r = this.get(projectId, asset);
    if (r !== undefined && !r.declined.includes(fingerprint)) this.#write({ ...r, declined: [...r.declined, fingerprint] });
    return r !== undefined;
  }

  /** A refresh committed (Tasks 27–28): the row moves to the new file's fingerprint and identity. */
  refreshed(projectId: string, asset: string, to: { readonly path: string; readonly fileId: FileId; readonly fingerprint: string; readonly by: VettedBy }): void {
    this.#write({ projectId, asset, ...to, vettedAt: this.#clock(), how: "refresh", declined: this.get(projectId, asset)?.declined ?? [] });
  }

  /**
   * `asset.probe` succeeded for `principal`: the file's canonical path and the root it is under
   * among the server's roots (module docs), which the probe answers; the probe joins the ledger
   * (a regular file only). Without the server's roots, or when nothing was noted (not a regular
   * file now, or a root could not be read: logged), `undefined`: the answer names no location,
   * so no id is handed out that no entry holds. A file name no location can hold fails the probe
   * (`INVALID_REQUEST {field: "path", reason}`: rename the file).
   */
  noteProbe(principal: Principal | undefined, projectId: string, path: string, fingerprint: string): Effect.Effect<ProbedFile | undefined, FinError> {
    if (principal === undefined) return Effect.succeed(undefined);
    return Effect.tryPromise({
      try: async () => {
        const chosen = await this.#rootOf(projectId, path);
        if (chosen === undefined) return undefined;
        const { file } = chosen;
        // This probe holds its pending folder (`#rootOf` reserved it) until it is done.
        const held = file.root.kind === "folder" ? file.root.pending?.id : undefined;
        try {
          const fileId = await fileIdOf(path);
          if (fileId === undefined) return undefined;
          this.ledger.note(projectId, file, fingerprint, principal, fileId);
          return file;
        } finally {
          if (held !== undefined) this.ledger.release(held);
        }
      },
      catch: toFinError,
    });
  }

  /** The file's root (module docs); a pending folder chosen (minted or reused) is reserved for this probe, which releases it. */
  async #rootOf(projectId: string, path: string): Promise<{ readonly file: ProbedFile } | undefined> {
    const known = this.#roots?.(projectId);
    const folders = this.#folders;
    if (known === undefined || folders === undefined) return undefined;
    let file: string;
    let sources: RootSources;
    const before = this.ledger.pending();
    const listed = folders.list();
    try {
      // Read now, and refused without a UTF-8 spelling (its string names a sibling); each root
      // that may hold the file read now too (a registry keeps the spelling it was added with).
      const [real, project] = await Promise.all([canonicalPathUtf8(path), canonicalPathUtf8(known.project)]);
      file = real;
      sources = await liveSources(file, { project, libraries: known.libraries, folders: listed, pending: before }, realPathUtf8);
    } catch (e) {
      this.#log(`media: no root was chosen for a probed file: ${e instanceof Error ? e.message : String(e)}`);
      return undefined;
    }
    // From here to the mint is one synchronous step (review of batch 2, B1): the folders other
    // probes minted or registered while this one read the disk are seen (minted from canonical
    // paths, so taken as they are), and a folder minted here is reserved before any other probe
    // can run.
    const seen = new Set([...before, ...listed].map((f) => f.id));
    const isFresh = (f: { readonly id: string }): boolean => !seen.has(f.id);
    const now = { ...sources, folders: [...sources.folders, ...folders.list().filter(isFresh)], pending: [...(sources.pending ?? []), ...this.ledger.pending().filter(isFresh)] };
    const root = chooseRoot(file, now, () => ulid());
    if (root.kind === "folder" && root.pending !== undefined) this.ledger.reserve(root.pending);
    return { file: { path: file, root } };
  }

  /**
   * After a client's `tx.commit` by `principal`: each `VETTED_OPS` op whose location and
   * fingerprint the same principal probed for this project vets its asset (a person, agent or
   * MCP principal: `vettedBy`; the folder a probe chose is registered for any); any other drops
   * the asset's row. Never fails the commit (it has landed): a failure is logged, and vets nothing.
   */
  committed(projectId: string, principal: Principal | undefined, c: CommittedTx): Effect.Effect<void> {
    return Effect.promise(async () => {
      try {
        await this.#vet(projectId, principal, c);
      } catch (e) {
        this.#log(`media: the vetted-originals record was not updated for a commit: ${e instanceof Error ? e.message : String(e)}`);
      }
    });
  }

  /**
   * Before a commit (the registry's commit gate, `wiring.ts`: every `tx.commit`, a plugin
   * command's included): each linked folder an op's `location` names must lead somewhere here.
   * A registered one passes; a pending one a live entry or reservation holds, of any principal,
   * is registered now (a folder grants nothing, and registering before the commit keeps it from
   * expiring under it); any other (expired, minted before a restart, never minted here, or at a
   * root another folder took) is `ASSET_ROOT_UNMAPPED {asset, root}`, and nothing commits.
   * A location the structural check refuses (`locationGrammarError`: its path, or an id not a
   * lower-case ULID) claims nothing: the template gate or the engine refuses it as `INVALID_OP`
   * (re-review of batch 2, blocker).
   */
  claimFolders(tx: unknown, principal: Principal | undefined): Effect.Effect<void, FinError> {
    return this.#folderCheck(tx, principal ?? SERVER_ACTOR);
  }

  /** `claimFolders` for a dry run (`tx.commit {dryRun}`): the same refusals, and nothing is registered. */
  checkFolders(tx: unknown): Effect.Effect<void, FinError> {
    return this.#folderCheck(tx, undefined);
  }

  /** `claimFolders` (`by`: who registers a pending folder), or its read-only check (`by` unset). */
  #folderCheck(tx: unknown, by: FolderActor | undefined): Effect.Effect<void, FinError> {
    return Effect.try({
      try: () => {
        const folders = this.#folders;
        if (folders === undefined) return;
        const ops = field(tx, "ops");
        for (const op of Array.isArray(ops) ? (ops as unknown[]) : []) {
          const location = field(op, "location");
          const root = asLocation(location)?.root;
          const id = root?.kind === "folder" ? (root as { id?: unknown }).id : undefined;
          if (typeof id !== "string" || locationGrammarError(location) !== undefined || folders.get(id) !== undefined) continue;
          const pending = this.ledger.pendingFolder(id);
          // A dry run (`by` unset) leaves a live pending folder for the commit to register, and
          // refuses one whose root another id holds now, as the commit's `register` would.
          const done = pending === undefined ? undefined : by === undefined ? folders.wouldRegister(pending) : folders.register(pending, by);
          if (done === "added" || done === "known") continue;
          const asset = field(op, "id");
          throw finError("ASSET_ROOT_UNMAPPED", `the linked folder ${id} is not known to this server`, { ...(typeof asset === "string" ? { asset } : {}), root }, "probe the file again");
        }
      },
      catch: toFinError,
    });
  }

  /** Any record written (a commit or a history op): an asset it removed loses its row. */
  recorded(projectId: string, c: Pick<CommittedTx, "diff">): void {
    try {
      for (const ch of c.diff.changes) if (ch.kind === "asset" && ch.change === "removed") this.drop(projectId, ch.id);
    } catch (e) {
      this.#log(`media: the vetted-originals record was not updated for a record: ${e instanceof Error ? e.message : String(e)}`);
    }
  }

  async #vet(projectId: string, principal: Principal | undefined, c: CommittedTx): Promise<void> {
    const by = vettedBy(principal);
    const taken = new Map<string, Probed | undefined>();
    for (const op of c.tx.ops as unknown[]) {
      const kind = field(op, "op");
      if (typeof kind !== "string" || !VETTED_OPS.has(kind)) continue;
      const ref = field(op, "id");
      const asset = typeof ref === "string" && kind === "asset.add" ? (c.bindings[ref] ?? ref) : ref;
      if (typeof asset !== "string") continue;
      const location = asLocation(field(op, "location"));
      const fingerprint = field(op, "fingerprint");
      if (principal === undefined || location === undefined || typeof fingerprint !== "string") {
        this.drop(projectId, asset);
        continue;
      }
      // One probe vets every op of the tx naming that file (a batch adding it twice).
      const key = JSON.stringify([locationKey(location), fingerprint]);
      if (!taken.has(key)) taken.set(key, this.ledger.take(projectId, location, fingerprint, principal));
      const probed = taken.get(key);
      if (probed === undefined) {
        // A replayed `txId` returns its committed tx again after its probe was used: the row it
        // vetted (the file there now, same fingerprint) stays; any other unprobed op drops the row.
        const had = this.get(projectId, asset);
        if (had === undefined || had.fingerprint !== fingerprint || had.path !== (await this.#pathOf(projectId, location))) this.drop(projectId, asset);
        continue;
      }
      if (probed.root.kind === "folder" && probed.root.pending !== undefined) this.#folders?.register(probed.root.pending, principal);
      if (by === undefined) this.drop(projectId, asset);
      else this.#write({ projectId, asset, path: probed.path, fileId: probed.fileId, fingerprint, vettedAt: this.#clock(), by, how: "probe", declined: this.get(projectId, asset)?.declined ?? [] });
    }
  }

  /**
   * The canonical path `location` leads to under the server's roots now, `undefined` when it leads
   * nowhere or cannot be read now (a stalled volume, #218: the row it would keep is dropped, fail closed).
   */
  async #pathOf(projectId: string, location: AssetLocation): Promise<string | undefined> {
    return this.#pathNow(projectId, location).catch(() => undefined);
  }

  async #pathNow(projectId: string, location: AssetLocation): Promise<string | undefined> {
    const known = this.#roots?.(projectId);
    if (known === undefined) return undefined;
    const folders = Object.fromEntries((this.#folders?.list() ?? []).map((f) => [f.id, f.root]));
    const abs = locationPath(projectRoots(known.project, { libraries: Object.fromEntries(known.libraries.map((l) => [l.id, l.root])), folders }), location);
    return abs === undefined ? undefined : canonicalPath(abs);
  }

  #write(r: VettedRow): void {
    this.#put.run(r.projectId, r.asset, r.path, r.fileId.dev, r.fileId.ino, r.fingerprint, r.vettedAt, r.by, r.how, JSON.stringify(r.declined));
  }
}

const LAST_UNCONFINED = "lastUnconfinedSessionAt";

/**
 * The agent sessions live while their sandbox is not enforced, and the server-wide
 * `lastUnconfinedSessionAt` (Task 27's condition 3: no unconfined session since vetting).
 */
export class UnconfinedSessions {
  readonly #db: DatabaseSync;
  readonly #clock: () => number;

  constructor(db: DatabaseSync, clock: () => number = Date.now) {
    this.#db = db;
    this.#clock = clock;
  }

  /** A session started or took a prompt unconfined: it is live unconfined, stamped now. */
  seen(sessionId: string): void {
    const now = this.#clock();
    this.#db.prepare("INSERT INTO unconfined_live (sessionId, since) VALUES (?, ?) ON CONFLICT (sessionId) DO NOTHING").run(sessionId, now);
    this.#stamp(now);
  }

  /** The session's instance closed. */
  ended(sessionId: string): void {
    this.#db.prepare("DELETE FROM unconfined_live WHERE sessionId = ?").run(sessionId);
  }

  /** At start: a session the last run left live unconfined may have outlived it; stamped now. */
  atStart(): void {
    const left = this.#db.prepare("SELECT count(*) AS n FROM unconfined_live").get() as { n: number };
    if (left.n === 0) return;
    this.#stamp(this.#clock());
    this.#db.prepare("DELETE FROM unconfined_live").run();
  }

  /** The last time an unconfined session was live: now while one still is. */
  lastAt(): number | undefined {
    const live = this.#db.prepare("SELECT count(*) AS n FROM unconfined_live").get() as { n: number };
    return live.n > 0 ? this.#clock() : lastUnconfinedSessionAt(this.#db);
  }

  #stamp(at: number): void {
    this.#db.prepare("INSERT INTO media_state (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = max(value, excluded.value)").run(LAST_UNCONFINED, at);
  }
}

/** When an agent session last ran unconfined on this server (ms), if ever. */
export function lastUnconfinedSessionAt(db: DatabaseSync): number | undefined {
  const r = db.prepare("SELECT value FROM media_state WHERE key = ?").get(LAST_UNCONFINED) as { value: number } | undefined;
  return r?.value;
}
