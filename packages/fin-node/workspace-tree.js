// A project folder's server-owned trees listed with each file's identity, and files removed
// relative to an open folder handle (plan 7G Task 11) over crates/fin-node/src/workspace_tree.rs;
// types in `workspace-tree.d.ts`.
import { call, native } from "./native.js";

/** The regular files under `dir` beneath `root`; see `workspace-tree.d.ts`. */
export async function workspaceScan(root, dir, hashSizes, max, expect, options) {
  return JSON.parse(await call(native.workspaceScan(root, dir, hashSizes, max, expect, options)));
}

/** Removes the listed files that still are what was listed; see `workspace-tree.d.ts`. */
export async function workspaceRemove(root, files, expect) {
  return JSON.parse(await call(native.workspaceRemove(root, JSON.stringify(files), expect)));
}

/** Removes each of `folders` while it is empty; see `workspace-tree.d.ts`. */
export async function workspaceRemoveFolders(root, folders, expect) {
  return JSON.parse(await call(native.workspaceRemoveFolders(root, JSON.stringify(folders), expect)));
}
