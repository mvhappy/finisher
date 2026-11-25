// The folders a `workspace gc` deletion emptied (#668), removed after its files under the same
// workspace lock, deepest first, each only while it is empty (fin-node `workspaceRemoveFolders`:
// relative to its parent folder's handle, never through a link; the system refuses a folder that
// is not empty, and a folder above one refused is not tried).
//
// Only the folders above a file this deletion removed, and only these:
// - below an ended session's own folder (`workspace/<session>/…/`), never the session's folder
//   itself (a resume uses it again), and none once the session is not ended any more; for a
//   session whose row was removed and tombstoned (#731: never resumed), its own folder too;
// - below `workspace/shared/look/` and `workspace/shared/qa/` (`SHARED_GC`), each only when its own
//   modification time, read before any file went, passes the shared rule's age (7 days, or the
//   request's `olderMs`).
// - a tombstoned session's folder that held no file at the listing (#731 review: one #668's gc
//   emptied while keeping its root), with its subfolders, deepest first (`removeBareRoots`).
// Never `workspace/`, `workspace/shared/` or a folder directly under it, `assets/` or anything in
// it, `.finisher/tmp/place/`, a live session's folders, or a folder this deletion did not empty.
import { lstat, readdir } from "node:fs/promises";
import { join } from "node:path";
import { WORKSPACE_DIR } from "@finisher/contracts";
import { workspaceRemoveFolders } from "@finisher/fin-node";
import type { TrustedRoot } from "../../project-root.ts";
import type { GcEntry } from "./gc.ts";
import type { FolderState } from "./list.ts";

/** The `shared/` folders gc may clear. */
export const SHARED_GC: ReadonlySet<string> = new Set(["look", "qa"]);

/** The folders above `e`'s file that may go if emptied (module docs), nearest first; `root`: a tombstoned session's own folder too. */
function above(e: GcEntry, root = false): string[] {
  const parts = e.id.path.split("/");
  if (parts[0] !== WORKSPACE_DIR) return [];
  // The folders that stay: `workspace/<session>` (unless tombstoned), or `workspace/shared/<look|qa>`.
  const floor = e.kind === "session" && parts[1] !== "shared" ? (root ? 1 : 2) : e.kind === "shared" && SHARED_GC.has(parts[2] ?? "") ? 3 : undefined;
  if (floor === undefined) return [];
  const out: string[] = [];
  for (let n = parts.length - 1; n > floor; n--) out.push(parts.slice(0, n).join("/"));
  return out;
}

/**
 * What the deletion of `go` may empty, read before any file goes: every folder above a session
 * file, and the shared folders above a shared file whose own time is `old`.
 */
export async function foldersBefore(root: TrustedRoot, go: readonly GcEntry[], old: (mtimeMs: number) => boolean): Promise<Set<string>> {
  const out = new Set<string>();
  const shared = new Set<string>();
  for (const e of go) for (const f of above(e, true)) (e.kind === "shared" ? shared : out).add(f);
  for (const f of shared) {
    const st = await lstat(join(root.real, f)).catch(() => undefined);
    if (st?.isDirectory() === true && old(st.mtimeMs)) out.add(f);
  }
  return out;
}

/**
 * Removes the folders of `allowed` above the files of `removed` (those this deletion removed),
 * deepest first, skipping a session no longer ended or tombstoned (`stateOf`, read now); a
 * tombstoned session's own folder goes too. Answers how many went.
 */
export async function removeEmptied(root: TrustedRoot, removed: readonly GcEntry[], allowed: ReadonlySet<string>, stateOf: (session: string) => FolderState): Promise<number> {
  const folders = new Set<string>();
  for (const e of removed) {
    const state = e.kind === "session" ? stateOf(e.session!) : undefined;
    if (state !== undefined && state !== "ended" && state !== "tombstoned") continue;
    for (const f of above(e, state === "tombstoned")) if (allowed.has(f)) folders.add(f);
  }
  if (folders.size === 0) return 0;
  const depth = (f: string) => f.split("/").length;
  const order = [...folders].sort((a, b) => depth(b) - depth(a) || (a < b ? 1 : a > b ? -1 : 0));
  const results = await workspaceRemoveFolders(root.real, order, { dev: root.dev, ino: root.ino });
  return results.filter((r) => r === "removed").length;
}

/** The folders beneath `rel` (no link entered), deepest first; the listing only proposes, the removal checks each. */
async function foldersBeneath(root: TrustedRoot, rel: string): Promise<string[]> {
  const out: string[] = [];
  const entries = await readdir(join(root.real, rel), { withFileTypes: true }).catch(() => []);
  for (const e of entries) if (e.isDirectory()) out.push(...(await foldersBeneath(root, `${rel}/${e.name}`)), `${rel}/${e.name}`);
  return out;
}

/**
 * Removes each tombstoned session folder of `sessions` (one that held no file at the listing)
 * with its subfolders, deepest first, each only while empty (a folder above one refused is not
 * tried, so one holding anything new stays); answers how many went.
 */
export async function removeBareRoots(root: TrustedRoot, sessions: readonly string[]): Promise<number> {
  let n = 0;
  for (const s of sessions) {
    const top = `${WORKSPACE_DIR}/${s}`;
    const results = await workspaceRemoveFolders(root.real, [...(await foldersBeneath(root, top)), top], { dev: root.dev, ino: root.ino });
    n += results.filter((r) => r === "removed").length;
  }
  return n;
}
