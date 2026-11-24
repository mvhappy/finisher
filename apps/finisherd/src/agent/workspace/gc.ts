// `workspace.gc` (`fin workspace gc`, `finisherd workspace gc`; plan 7G Task 11, Decision 13,
// OD5; Gitea #502).
//
// **Candidates** (each rule's age raised, never lowered, by `olderMs`):
// - `session`: the files of an **ended** session's folder `workspace/<s>/` that are not
//   registered (no committed placement has their BLAKE3);
// - `shared`: `workspace/shared/look/` and `workspace/shared/qa/` files older than 7 days;
// - `placement`: placements under `assets/` that **no commit ever named** (no `committedAt`, and
//   no `asset.add`/`asset.update` of any commit on any branch names the path: the commit lands
//   before the mark, #502), placed 24 h ago or more; and `assets/` files no placement row and no
//   commit names that look like a placed copy (`<stem>-<16 hex>[.<ext>]`, a row write that
//   failed, #502), 24 h old;
// - `staging`: `.finisher/tmp/place/` leftovers (an interrupted placing's native copy may
//   write one after its cleanup, #502), an hour old.
// Never: `workspace/shared/exports/` or any other `shared/` folder, a live session's folder, a
// file any commit named, anything outside `workspace/`, `assets/` and the staging folder. With
// `session`: that ended session's files and its own never-committed placements only.
//
// **The list.** A dry run lists the candidates (at most `WORKSPACE_LIST_MAX`, `more` past it)
// and keeps the list for `LIST_TTL_MS` under its hash (SHA-256 of the project and each file's
// kind, path and identity), answering `{hash, count, bytes, paths: the first 50}`. A deletion
// sends that list back whole: it is what an agent's card shows (the `default.workspace-gc`
// rule asks; the card's arguments, and so the grant, are the list), and the server deletes
// exactly the kept list after checking the summary sent is the one it made (`listMismatch`
// otherwise, `listExpired` once it is gone), never a fresh listing: a file added since stays.
//
// **Races.** Deletion holds the project's workspace lock (placing, the commit handler's
// placement marks and `agent.session.resume` take it too) and checks each file again under it:
// its session still ended (`resumed`), its placement still never committed by any record
// (`committed`), and fin-node's `workspaceRemove` removes it relative to its folder's handle
// only while it is the regular file listed (`changed`; `busy` on Windows for a file another
// process holds open). A folder swapped for a link meanwhile deletes nothing outside it. A
// removed placement's row goes. One audit row per deletion: count, bytes, skipped (no paths).
import { createHash } from "node:crypto";
import { GC_LIST_PATHS, type GcList, type GcSkipReason, type Principal, WORKSPACE_DIR, WORKSPACE_LIST_MAX, type WorkspaceGcPayload, type WorkspaceGcSuccess } from "@finisher/contracts";
import { type TreeFile, type TreeIdentity, workspaceRemove, workspaceScan } from "@finisher/fin-node";
import { Effect } from "effect";
import type { FinError } from "@finisher/contracts";
import { attempt, finError } from "../../errors.ts";
import type { TrustedRoot } from "../../project-root.ts";
import { callerSession, checkSession, mtimeMs, placementsAt, rootFor, sessionOf, type WorkspaceDeps } from "./list.ts";
import { STAGING_DIR } from "./place.ts";

const HOUR = 3_600_000;
/** Each rule's age (module docs). */
export const GC_AGES = { session: 0, shared: 7 * 24 * HOUR, placement: 24 * HOUR, staging: HOUR } as const;
/** How long a listed gc may be deleted: a card's 30 minutes and a margin for the repeat. */
export const LIST_TTL_MS = 35 * 60_000;
/** Kept lists at most (oldest dropped). */
const LISTS_MAX = 64;
/** What a placed copy is named (`place.ts`, fin-node's `assetPlace`): `<stem>-<blake3:16>[.<ext>]`. */
const PLACED_NAME = /^[A-Za-z0-9._-]{1,64}-[0-9a-f]{16}(?:\.[A-Za-z0-9]{1,16})?$/;
/** The `shared/` folders gc may clear. */
const SHARED_GC = new Set(["look", "qa"]);

export type GcKind = keyof typeof GC_AGES;

export interface GcEntry {
  readonly kind: GcKind;
  readonly id: TreeIdentity;
  readonly session?: string;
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
  readonly at: number;
}

/** The lists dry runs made, by hash, for `LIST_TTL_MS` (in memory: a restart lists again). */
export class GcLists {
  readonly #lists = new Map<string, Listing>();

  put(l: Listing): void {
    this.#lists.delete(l.list.hash);
    this.#lists.set(l.list.hash, l);
    while (this.#lists.size > LISTS_MAX) this.#lists.delete(this.#lists.keys().next().value as string);
  }

  get(hash: string, projectId: string, now: number): Listing | undefined {
    const l = this.#lists.get(hash);
    if (l === undefined || l.projectId !== projectId) return undefined;
    if (now - l.at > LIST_TTL_MS) {
      this.#lists.delete(hash);
      return undefined;
    }
    return l;
  }

  drop(hash: string): void {
    this.#lists.delete(hash);
  }
}

export interface GcDeps extends WorkspaceDeps {
  readonly lists: GcLists;
}

export type GcRequest = typeof WorkspaceGcPayload.Type;

const scanOf = (root: TrustedRoot, dir: string, sizes: readonly number[], max: number) =>
  attempt(() => workspaceScan(root.real, dir, sizes, max, { dev: root.dev, ino: root.ino }));

/** The hash of a list: what it holds, file by file (module docs). */
function hashOf(projectId: string, entries: readonly GcEntry[]): string {
  const h = createHash("sha256").update(`fin/workspace-gc/v1\n${projectId}\n`);
  for (const e of entries) h.update(`${e.kind}\0${e.id.path}\0${e.id.dev}\0${e.id.ino}\0${e.id.size}\0${e.id.mtimeNs}\n`);
  return `sha256:${h.digest("hex")}`;
}

const identity = (f: TreeFile): TreeIdentity => ({ path: f.path, dev: f.dev, ino: f.ino, size: f.size, mtimeNs: f.mtimeNs });

/** The candidates of the project now (module docs), sorted by path. */
export function candidates(deps: WorkspaceDeps, root: TrustedRoot, req: GcRequest): Effect.Effect<{ entries: GcEntry[]; more: boolean }, FinError> {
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
    // Enough for one list past the cap, from each tree.
    const max = WORKSPACE_LIST_MAX + 1;
    const ws = yield* scanOf(root, only === undefined ? WORKSPACE_DIR : `${WORKSPACE_DIR}/${only}`, sizes, max);
    for (const f of ws.files) {
      const parts = f.path.split("/");
      if (parts[1] === "shared") {
        if (only === undefined && parts.length > 3 && SHARED_GC.has(parts[2]!) && old("shared", mtimeMs(f))) out.push({ kind: "shared", id: identity(f) });
        continue;
      }
      const session = sessionOf(f.path);
      const s = session === undefined ? undefined : deps.session(session);
      if (s === undefined || s.projectId !== req.projectId || s.status !== "ended") continue;
      if (f.blake3 !== undefined && hashes.has(f.blake3)) continue;
      if (old("session", mtimeMs(f))) out.push({ kind: "session", id: identity(f), session: s.id });
    }
    const assets = yield* scanOf(root, "assets", [], max);
    for (const f of assets.files) {
      const parts = f.path.split("/");
      if (parts.length !== 2 || isCommitted(f.path)) continue;
      const row = deps.placements.get(req.projectId, f.path);
      if (row !== undefined ? (only === undefined || row.sessionId === only) && old("placement", row.at) : only === undefined && PLACED_NAME.test(parts[1]!) && old("placement", mtimeMs(f))) {
        out.push({ kind: "placement", id: identity(f) });
      }
    }
    if (only === undefined) {
      const staged = yield* scanOf(root, STAGING_DIR, [], max);
      for (const f of staged.files) if (old("staging", mtimeMs(f))) out.push({ kind: "staging", id: identity(f) });
    }
    out.sort((a, b) => (a.id.path < b.id.path ? -1 : a.id.path > b.id.path ? 1 : 0));
    return { entries: out.slice(0, WORKSPACE_LIST_MAX), more: out.length > WORKSPACE_LIST_MAX || ws.truncated || assets.truncated };
  });
}

/** A new list of the project's candidates, kept for a deletion. */
function listNow(deps: GcDeps, root: TrustedRoot, req: GcRequest): Effect.Effect<Listing, FinError> {
  return Effect.map(candidates(deps, root, req), ({ entries, more }) => {
    const list = {
      hash: hashOf(req.projectId, entries),
      count: entries.length,
      bytes: entries.reduce((n, e) => n + e.id.size, 0),
      paths: entries.slice(0, GC_LIST_PATHS).map((e) => e.id.path),
    };
    const listing: Listing = { projectId: req.projectId, list, entries, more, at: deps.now() };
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

const answer = (l: Listing, deleted: string[], skipped: WorkspaceGcSuccess["skipped"], bytes: number, dryRun: boolean): WorkspaceGcSuccess => ({
  list: l.list,
  deleted,
  skipped,
  bytes,
  ...(dryRun ? { dryRun: true as const } : {}),
  ...(l.more ? { more: true as const } : {}),
});

/** Deletes the kept list `l` under the workspace lock (module docs, "Races"). */
function deleteList(deps: GcDeps, p: Principal, root: TrustedRoot, l: Listing): Effect.Effect<WorkspaceGcSuccess, FinError> {
  return deps.lock.with(
    l.projectId,
    Effect.gen(function* () {
      const committed = yield* deps.committedPaths(l.projectId);
      const skipped: Array<{ path: string; reason: GcSkipReason }> = [];
      const go: GcEntry[] = [];
      for (const e of l.entries) {
        const reason: GcSkipReason | undefined =
          e.kind === "session" && deps.session(e.session!)?.status !== "ended"
            ? "resumed"
            : e.kind === "placement" && (committed.has(e.id.path) || deps.placements.get(l.projectId, e.id.path)?.committedAt !== undefined)
              ? "committed"
              : undefined;
        if (reason === undefined) go.push(e);
        else skipped.push({ path: e.id.path, reason });
      }
      const results = go.length === 0 ? [] : yield* attempt(() => workspaceRemove(root.real, go.map((e) => e.id), { dev: root.dev, ino: root.ino }));
      const deleted: string[] = [];
      let bytes = 0;
      go.forEach((e, i) => {
        const r = results[i];
        if (r === "removed") {
          deleted.push(e.id.path);
          bytes += e.id.size;
          if (e.kind === "placement") deps.placements.forget(l.projectId, e.id.path);
        } else skipped.push({ path: e.id.path, reason: r === "busy" ? "busy" : "changed" });
      });
      deps.lists.drop(l.list.hash);
      deps.audited?.(p, { projectId: l.projectId, count: deleted.length, bytes, skipped: skipped.length });
      skipped.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
      return answer(l, deleted, skipped, bytes, false);
    }),
  );
}

/** `workspace.gc` for `p` (module docs). */
export function workspaceGc(deps: GcDeps, p: Principal, req: GcRequest): Effect.Effect<WorkspaceGcSuccess, FinError> {
  return Effect.gen(function* () {
    yield* attempt(async () => callerSession(deps, p, req.projectId));
    const root = yield* attempt(() => rootFor(deps, req.projectId));
    if (req.dryRun === true) {
      // A hash alone shows a kept list again; anything else lists anew.
      const kept = req.list === undefined ? undefined : deps.lists.get(req.list.hash, req.projectId, deps.now());
      if (req.list !== undefined && kept === undefined) return yield* Effect.fail(expired(req.list.hash));
      const l = kept ?? (yield* listNow(deps, root, req));
      return answer(l, l.entries.map((e) => e.id.path), [], l.list.bytes, true);
    }
    if (req.list === undefined) return yield* Effect.fail(needsList());
    const l = deps.lists.get(req.list.hash, req.projectId, deps.now());
    if (l === undefined) return yield* Effect.fail(expired(req.list.hash));
    if (!sameSummary(req.list, l.list)) return yield* Effect.fail(mismatch(req.list.hash));
    return yield* deleteList(deps, p, root, l);
  });
}
