// `workspace.gc` (`fin workspace gc`, `finisherd workspace gc`; plan 7G Task 11, Decision 13,
// OD5; Gitea #502).
//
// **Candidates** (each rule's age raised, never lowered, by `olderMs`; no file any commit on any
// branch named, in `workspace/` or `assets/`, is ever one):
// - `session`: the files of an **ended** session's folder `workspace/<s>/` that are not
//   registered (no committed placement has their BLAKE3); a session whose row was removed
//   (delete, the 90-day sweep) counts as ended while its tombstone stands (#731, `tombstones.ts`);
//   a folder that is neither (`unknown`: a sync peer's, a person's own) never has a candidate;
// - `shared`: `workspace/shared/look/` and `workspace/shared/qa/` files older than 7 days;
// - `placement`: placements under `assets/` that **no commit ever named** (no `committedAt`, and
//   no `asset.add`/`asset.update` of any commit on any branch names the path: the commit lands
//   before the mark, #502), placed 24 h ago or more; and `assets/` files with no placement row
//   that are a placed copy by name and content (`<stem>-<16 hex>[.<ext>]`, the hex the start
//   of the file's BLAKE3: a row write that failed, #502), 24 h old;
// - `staging`: `.finisher/tmp/place/` leftovers (an interrupted placing's native copy may
//   write one after its cleanup, #502), an hour old.
// Never: `workspace/shared/exports/` or any other `shared/` folder, a live session's folder (not
// even read), a subfolder of `assets/` (not even read), anything outside `workspace/`, `assets/`
// and the staging folder. With `session`: that ended session's files and its own
// never-committed placements only. The trees are read whole within one budget (`GC_SCAN_MAX`
// files a listing; `more` once spent) and the candidates capped after filtering, so a large set
// of non-candidates never hides the ones past it; only row-less candidates are hashed.
//
// **The list.** A dry run lists the candidates (at most `WORKSPACE_LIST_MAX`, `more` past it)
// and keeps the list per project for `LIST_TTL_MS` since it was made or last read, under its hash
// (SHA-256 of the project and each file's kind, path, identity and placement row time),
// answering `{hash, count, bytes, paths: the first 50}`. A deletion sends that list back whole and
// nothing else (the list carries its scope): it is what an agent's card shows (the
// built-in `builtin.workspace-gc` ask, `rules-gc.ts`; the card's arguments, and so the grant, are the list). The
// list is checked at stage 4, after the scope checks (`gcListRefusal`, before any rule: `listRequired`, `listExpired`,
// `listMismatch`), so a card only ever shows a list the server made, and again here; the server
// deletes exactly the kept list, never a fresh listing: a file added since stays.
//
// **Races.** Deletion holds the project's workspace lock (placing's place-and-record step and
// the commit handler's placement marks and existence check take it too; a placing's staging
// file, in flight outside the lock, is never listed) and checks each file again under it: its
// session still ended (`resumed`), no commit named it since (`committed`), its placement row as
// listed (`changed`: placed again, or a row new for a row-less copy), and fin-node's
// `workspaceRemove` removes it relative to its folder's handle only while it is the regular file
// listed, inode change time included (`changed`; `busy` on Windows for a file another process
// holds open; `failed` for any other I/O error, that file only). A folder swapped for a link
// meanwhile deletes nothing outside it. A removed placement's row goes. Then the folders the
// deletion emptied go, deepest first, each only while empty (`gc-folders.ts`, #668; a tombstoned
// session's own folder too, #731; and a tombstoned folder that held no file at the listing, with
// its empty subfolders, which a dry run counts in `folders`), and each tombstone of the project whose folder is gone is
// dropped. One audit row per deletion: count, bytes, skipped, folders (no paths).
//
// **At a delete** (`agent.session.delete {gcWorkspace}`, #731): `sessionWorkspaceGc` lists the
// deleted session's folder (`session`) and deletes that list in the same call, through the same
// candidates, lock, re-checks, removal and audit; a person asked for it in that call, so no
// separate list-first step (the RPC is a session driver's only).
import { createHash } from "node:crypto";
import { lstat, readdir } from "node:fs/promises";
import { join } from "node:path";
import { GC_LIST_PATHS, type GcList, type GcSkipReason, type Principal, WORKSPACE_DIR, WORKSPACE_LIST_MAX, type WorkspaceGcPayload, type WorkspaceGcSuccess } from "@finisher/contracts";
import { type TreeFile, type TreeIdentity, workspaceRemove, workspaceScan } from "@finisher/fin-node";
import { Effect } from "effect";
import type { FinError } from "@finisher/contracts";
import { attempt, finError } from "../../errors.ts";
import type { TrustedRoot } from "../../project-root.ts";
import { callerSession, checkSession, folderState, mtimeMs, placementsAt, rootFor, type WorkspaceDeps } from "./list.ts";
import { foldersBefore, removeBareRoots, removeEmptied, SHARED_GC } from "./gc-folders.ts";
import { PLACED_NAME, STAGING_DIR } from "./place.ts";

const HOUR = 3_600_000;
/** Each rule's age (module docs). */
export const GC_AGES = { session: 0, shared: 7 * 24 * HOUR, placement: 24 * HOUR, staging: HOUR } as const;
/** How long a listed gc may be deleted: a card's 30 minutes and a margin for the repeat. */
export const LIST_TTL_MS = 35 * 60_000;
/** Kept lists per project at most (its oldest dropped; another project's never). */
const LISTS_MAX = 64;
/** The most files one gc reads from a tree: candidates are picked from all of them, then capped (review 5). */
export const GC_SCAN_MAX = 1_000_000;

export type GcKind = keyof typeof GC_AGES;

export interface GcEntry {
  readonly kind: GcKind;
  readonly id: TreeIdentity;
  readonly session?: string;
  /** A placement's row `at` when listed; `null`: the copy had no row (review 2). */
  readonly rowAt?: number | null;
}

/** A list as the server made it: every field set. */
export interface FullList {
  readonly hash: string;
  readonly count: number;
  readonly bytes: number;
  readonly paths: readonly string[];
}

export interface Listing {
  readonly projectId: string;
  readonly list: FullList;
  readonly entries: readonly GcEntry[];
  readonly more: boolean;
  /** The tombstoned session folders that held no file at the listing (#731 review): a deletion removes them. */
  readonly empty: readonly string[];
  /** The request's `olderMs` (the shared folders' age rule at deletion, #668). */
  readonly olderMs?: number;
  /** When it was made, or last read (a hash-only dry run, a deletion's check: review 12). */
  at: number;
}

/**
 * The lists dry runs made, per project and by hash, for `LIST_TTL_MS` since they were made or
 * last read (in memory: a restart lists again). Each project keeps at most `LISTS_MAX`, so one
 * project's dry runs never evict another's approved list.
 */
export class GcLists {
  readonly #byProject = new Map<string, Map<string, Listing>>();

  /** Keeps `l` (the newest of its project), first dropping every expired list and empty project (re-review 7). */
  put(l: Listing): void {
    for (const [project, lists] of this.#byProject) {
      for (const [hash, kept] of lists) if (l.at - kept.at > LIST_TTL_MS) lists.delete(hash);
      if (lists.size === 0) this.#byProject.delete(project);
    }
    let lists = this.#byProject.get(l.projectId);
    if (lists === undefined) this.#byProject.set(l.projectId, (lists = new Map()));
    lists.delete(l.list.hash);
    lists.set(l.list.hash, l);
    while (lists.size > LISTS_MAX) lists.delete(lists.keys().next().value as string);
  }

  /** The kept list, its time refreshed; `undefined` once expired. */
  get(hash: string, projectId: string, now: number): Listing | undefined {
    const lists = this.#byProject.get(projectId);
    const l = lists?.get(hash);
    if (l === undefined) return undefined;
    if (now - l.at > LIST_TTL_MS) {
      lists!.delete(hash);
      return undefined;
    }
    l.at = now;
    return l;
  }

  drop(projectId: string, hash: string): void {
    const lists = this.#byProject.get(projectId);
    lists?.delete(hash);
    if (lists?.size === 0) this.#byProject.delete(projectId);
  }

  /** How many lists are kept (of one project): tests. */
  size(projectId?: string): number {
    if (projectId !== undefined) return this.#byProject.get(projectId)?.size ?? 0;
    return [...this.#byProject.values()].reduce((n, m) => n + m.size, 0);
  }
}

export interface GcDeps extends WorkspaceDeps {
  readonly lists: GcLists;
}

export type GcRequest = typeof WorkspaceGcPayload.Type;

/** The hash of a list: what it holds, file by file (module docs). */
function hashOf(projectId: string, entries: readonly GcEntry[]): string {
  const h = createHash("sha256").update(`fin/workspace-gc/v1\n${projectId}\n`);
  for (const e of entries) h.update(`${e.kind}\0${e.id.path}\0${e.id.dev}\0${e.id.ino}\0${e.id.size}\0${e.id.mtimeNs}\0${e.id.ctimeNs}\0${e.rowAt ?? ""}\n`);
  return `sha256:${h.digest("hex")}`;
}

const identity = (f: TreeFile): TreeIdentity => ({ path: f.path, dev: f.dev, ino: f.ino, size: f.size, mtimeNs: f.mtimeNs, ctimeNs: f.ctimeNs });

/** The folders directly under `workspace/` (no link): names only, each scanned beneath the root. */
async function workspaceFolders(root: TrustedRoot): Promise<string[]> {
  const entries = await readdir(join(root.real, WORKSPACE_DIR), { withFileTypes: true }).catch(() => []);
  return entries.filter((e) => e.isDirectory()).map((e) => e.name).sort();
}

/** The candidates of the project now (module docs), sorted by path. */
export function candidates(deps: WorkspaceDeps, root: TrustedRoot, req: GcRequest): Effect.Effect<{ entries: GcEntry[]; more: boolean; empty: string[] }, FinError> {
  return Effect.gen(function* () {
    const now = deps.now();
    const older = Math.max(0, req.olderMs ?? 0);
    const old = (kind: GcKind, at: number) => {
      const age = Math.max(GC_AGES[kind], older);
      return age === 0 || now - at >= age;
    };
    const only = req.session === undefined ? undefined : yield* attempt(async () => checkSession(req.session!));
    // Read before the listing: a record any commit made names its files for ever.
    const committed = yield* deps.committedPaths(req.projectId);
    const placements = deps.placements.list(req.projectId);
    const isCommitted = (path: string) => committed.has(path) || deps.placements.get(req.projectId, path)?.committedAt !== undefined;
    // Registered: the content of a placement some commit named.
    const named = new Set(placements.filter((p) => isCommitted(p.path)).map((p) => p.path));
    const { hashes, sizes } = yield* attempt(() => placementsAt(root, placements, named));
    const out: GcEntry[] = [];
    const empty: string[] = [];
    let truncated = false;
    // One read budget for the whole listing (re-review 3): each tree reads what is left of it.
    let budget = deps.scanMax ?? GC_SCAN_MAX;
    const scan = (dir: string, o: { sizes?: readonly number[]; depth?: number; hashPaths?: readonly string[] } = {}) =>
      Effect.gen(function* () {
        if (budget <= 0) {
          truncated = true;
          return { files: [] as TreeFile[], truncated: true };
        }
        const r = yield* attempt(() =>
          workspaceScan(root.real, dir, o.sizes ?? [], budget, { dev: root.dev, ino: root.ino }, { ...(o.depth === undefined ? {} : { depth: o.depth }), ...(o.hashPaths === undefined ? {} : { hashPaths: o.hashPaths }) }),
        );
        budget -= r.files.length;
        truncated ||= r.truncated;
        return r;
      });
    // Only the trees that may hold candidates are read (a live session's never).
    const folders = only === undefined ? yield* Effect.promise(() => workspaceFolders(root)) : [only];
    for (const name of folders) {
      // An ended or tombstoned session's folder only; never a live or unknown one (#731).
      const state = name === "shared" ? "unknown" : folderState(deps, req.projectId, name);
      if (state !== "ended" && state !== "tombstoned") continue;
      const tree = yield* scan(`${WORKSPACE_DIR}/${name}`, { sizes });
      if (state === "tombstoned" && tree.files.length === 0 && !tree.truncated) empty.push(name);
      for (const f of tree.files) {
        if (committed.has(f.path) || (f.blake3 !== undefined && hashes.has(f.blake3))) continue;
        if (old("session", mtimeMs(f))) out.push({ kind: "session", id: identity(f), session: name });
      }
    }
    if (only === undefined) {
      for (const sub of SHARED_GC) {
        for (const f of (yield* scan(`${WORKSPACE_DIR}/shared/${sub}`)).files) {
          if (!committed.has(f.path) && old("shared", mtimeMs(f))) out.push({ kind: "shared", id: identity(f) });
        }
      }
    }
    // `assets/`'s own files only: a placed copy is never in a subfolder (an image sequence's).
    const rows = new Map(placements.map((p) => [p.path, p]));
    const assets = (yield* scan("assets", { depth: 1 })).files.filter((f) => !isCommitted(f.path));
    // A copy with no row counts only when its name's hash is its content's (review 8): only those files are hashed.
    const rowless = new Set(only === undefined ? assets.filter((f) => !rows.has(f.path) && PLACED_NAME.test(f.path.slice(7)) && old("placement", mtimeMs(f))).map((f) => f.path) : []);
    const hashed = new Map<string, TreeFile>();
    if (rowless.size > 0) for (const f of (yield* scan("assets", { depth: 1, hashPaths: [...rowless] })).files) hashed.set(f.path, f);
    for (const f of assets) {
      const row = rows.get(f.path);
      if (row !== undefined) {
        if ((only === undefined || row.sessionId === only) && old("placement", row.at)) out.push({ kind: "placement", id: identity(f), rowAt: row.at });
        continue;
      }
      if (!rowless.has(f.path)) continue;
      const again = hashed.get(f.path);
      const hex = PLACED_NAME.exec(f.path.slice(7))?.[1];
      if (again?.ino === f.ino && again.blake3 !== undefined && hex !== undefined && again.blake3.startsWith(hex)) out.push({ kind: "placement", id: identity(f), rowAt: null });
    }
    if (only === undefined) {
      // A staging file a placing still uses is no leftover, however old (#668).
      const inFlight = deps.lock.inFlight(req.projectId);
      for (const f of (yield* scan(STAGING_DIR)).files) if (!inFlight.has(f.path.slice(STAGING_DIR.length + 1)) && old("staging", mtimeMs(f))) out.push({ kind: "staging", id: identity(f) });
    }
    out.sort((a, b) => (a.id.path < b.id.path ? -1 : a.id.path > b.id.path ? 1 : 0));
    return { entries: out.slice(0, WORKSPACE_LIST_MAX), more: out.length > WORKSPACE_LIST_MAX || truncated, empty };
  });
}

/** A new list of the project's candidates, kept for a deletion. */
function listNow(deps: GcDeps, root: TrustedRoot, req: GcRequest): Effect.Effect<Listing, FinError> {
  return Effect.map(candidates(deps, root, req), ({ entries, more, empty }) => {
    const list = {
      hash: hashOf(req.projectId, entries),
      count: entries.length,
      bytes: entries.reduce((n, e) => n + e.id.size, 0),
      paths: entries.slice(0, GC_LIST_PATHS).map((e) => e.id.path),
    };
    const listing: Listing = { projectId: req.projectId, list, entries, more, empty, ...(req.olderMs === undefined ? {} : { olderMs: req.olderMs }), at: deps.now() };
    deps.lists.put(listing);
    return listing;
  });
}

const expired = (hash: string) =>
  finError("INVALID_REQUEST", "the gc list is no longer kept: list again", { field: "list", hash, reason: "listExpired" }, "fin workspace gc (it lists again; a person approves the new list)");

const mismatch = (hash: string) =>
  finError("INVALID_REQUEST", "the gc list sent is not the one the server made", { field: "list", hash, reason: "listMismatch" }, "send the list as fin workspace gc --dry-run answered it, or run fin workspace gc");

const needsList = () =>
  finError("INVALID_REQUEST", "a gc deletes a list a dry run made", { field: "list", reason: "listRequired" }, "fin workspace gc (it lists first, then deletes that list)");

const sameSummary = (sent: GcList, kept: FullList) =>
  sent.count === kept.count && sent.bytes === kept.bytes && Array.isArray(sent.paths) && sent.paths.length === kept.paths.length && sent.paths.every((p, i) => p === kept.paths[i]);

const answer = (l: Listing, deleted: string[], skipped: WorkspaceGcSuccess["skipped"], bytes: number, dryRun: boolean, folders = 0): WorkspaceGcSuccess => ({
  list: l.list,
  deletedFiles: deleted,
  skipped,
  bytes,
  foldersTotal: folders,
  ...(dryRun ? { dryRun: true as const } : {}),
  ...(l.more ? { more: true as const } : {}),
});

/** Deletes the kept list `l` under the workspace lock (module docs, "Races"). */
function deleteList(deps: GcDeps, p: Principal, root: TrustedRoot, l: Listing): Effect.Effect<WorkspaceGcSuccess, FinError> {
  return deps.lock.with(
    l.projectId,
    Effect.gen(function* () {
      // Another deletion of this list ran first (it waited on the same lock): it is used up (re-review 8).
      if (deps.lists.get(l.list.hash, l.projectId, deps.now()) !== l) return yield* Effect.fail(expired(l.list.hash));
      const committed = yield* deps.committedPaths(l.projectId);
      const skipped: Array<{ path: string; reason: GcSkipReason }> = [];
      const go: GcEntry[] = [];
      for (const e of l.entries) {
        const row = e.kind === "placement" ? deps.placements.get(l.projectId, e.id.path) : undefined;
        const reason: GcSkipReason | undefined =
          e.kind === "session" && !ended(folderState(deps, l.projectId, e.session!))
            ? "resumed"
            : committed.has(e.id.path) || row?.committedAt !== undefined
              ? "committed"
              : // Placed again since the listing (its `at` moved), or a row new for a row-less copy (review 2).
                e.kind === "placement" && (row?.at ?? null) !== e.rowAt
                ? "changed"
                : undefined;
        if (reason === undefined) go.push(e);
        else skipped.push({ path: e.id.path, reason });
      }
      // The folders this deletion may empty, their times read before any file goes (#668).
      const age = Math.max(GC_AGES.shared, l.olderMs ?? 0);
      const allowed = yield* attempt(() => foldersBefore(root, go, (at) => deps.now() - at >= age));
      const results = go.length === 0 ? [] : yield* attempt(() => workspaceRemove(root.real, go.map((e) => e.id), { dev: root.dev, ino: root.ino }));
      const deleted: string[] = [];
      const removed: GcEntry[] = [];
      let bytes = 0;
      go.forEach((e, i) => {
        const r = results[i];
        if (r === "removed") {
          removed.push(e);
          deleted.push(e.id.path);
          bytes += e.id.size;
          if (e.kind === "placement") deps.placements.forget(l.projectId, e.id.path);
        } else skipped.push({ path: e.id.path, reason: r === "busy" || r === "failed" ? r : "changed" });
      });
      // A folder's removal failing is no file's: the answer stands with what went.
      const emptied = yield* Effect.promise(() => removeEmptied(root, removed, allowed, (s) => folderState(deps, l.projectId, s)).catch(() => 0));
      // The tombstoned folders that held no file (#731 review): still tombstoned, each with its empty subfolders.
      const bare = l.empty.filter((s) => folderState(deps, l.projectId, s) === "tombstoned");
      const folders = emptied + (yield* Effect.promise(() => removeBareRoots(root, bare).catch(() => 0)));
      yield* Effect.promise(() => dropGone(deps, root, l.projectId).catch(() => undefined));
      deps.lists.drop(l.projectId, l.list.hash);
      deps.audited?.(p, { projectId: l.projectId, count: deleted.length, bytes, skipped: skipped.length, folders });
      skipped.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
      return answer(l, deleted, skipped, bytes, false, folders);
    }),
  );
}

const ended = (s: string) => s === "ended" || s === "tombstoned";

/** Drops each tombstone of the project whose folder is gone (#731): nothing left to collect. */
async function dropGone(deps: WorkspaceDeps, root: TrustedRoot, projectId: string): Promise<void> {
  const t = deps.tombstones;
  if (t === undefined) return;
  for (const s of t.list(projectId)) {
    const gone = await lstat(join(root.real, WORKSPACE_DIR, s)).then(
      () => false,
      (e: NodeJS.ErrnoException) => e.code === "ENOENT",
    );
    if (gone) t.drop(projectId, s);
  }
}

/**
 * `agent.session.delete {gcWorkspace}` (#731, module docs): the deleted session `session`'s
 * folder listed and that list deleted at once, for the person `p` who asked in the same call.
 */
export function sessionWorkspaceGc(deps: GcDeps, p: Principal, projectId: string, session: string): Effect.Effect<WorkspaceGcSuccess, FinError> {
  return Effect.gen(function* () {
    const root = yield* attempt(() => rootFor(deps, projectId));
    const l = yield* listNow(deps, root, { projectId, session });
    return yield* deleteList(deps, p, root, l);
  });
}

/**
 * The refusal of a gc whose list is not one the server made and still keeps (review 7): the
 * chain asks it at stage 4, before any rule, so a card only ever shows a server-made list; the
 * handler asks again. A dry run naming an unkept hash is `listExpired` too.
 */
export function gcListRefusal(deps: Pick<GcDeps, "lists" | "now">, req: GcRequest): FinError | undefined {
  if (req.dryRun === true) return req.list !== undefined && deps.lists.get(req.list.hash, req.projectId, deps.now()) === undefined ? expired(req.list.hash) : undefined;
  if (req.list === undefined) return needsList();
  const l = deps.lists.get(req.list.hash, req.projectId, deps.now());
  if (l === undefined) return expired(req.list.hash);
  return sameSummary(req.list, l.list) ? undefined : mismatch(req.list.hash);
}

/** `workspace.gc` for `p` (module docs). */
export function workspaceGc(deps: GcDeps, p: Principal, req: GcRequest): Effect.Effect<WorkspaceGcSuccess, FinError> {
  return Effect.gen(function* () {
    yield* attempt(async () => callerSession(deps, p, req.projectId));
    const root = yield* attempt(() => rootFor(deps, req.projectId));
    const refused = gcListRefusal(deps, req);
    if (refused !== undefined) return yield* Effect.fail(refused);
    if (req.dryRun === true) {
      // A hash alone shows a kept list again; anything else lists anew.
      const kept = req.list === undefined ? undefined : deps.lists.get(req.list.hash, req.projectId, deps.now());
      const l = kept ?? (yield* listNow(deps, root, req));
      // `folders`: the emptied tombstoned session folders a deletion of this list removes (#731 review).
      return answer(l, l.entries.map((e) => e.id.path), [], l.list.bytes, true, l.empty.length);
    }
    return yield* deleteList(deps, p, root, deps.lists.get(req.list!.hash, req.projectId, deps.now())!);
  });
}
