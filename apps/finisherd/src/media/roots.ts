// The roots a record names (arch D40, plan arch-schema9 Task 7): a file's location is a root
// by kind and id and a path below it; absolute paths live only on this server (the project
// folder, `libraries` rows, `linked_folders` rows).
//
// - **`chooseRoot`**, at `asset.probe`: the deepest root that holds the file wins, a tie going
//   to the project folder, then a library, then a linked folder (the older first); a file under
//   none gets a new linked folder at its parent directory, minted here and carried by the probe
//   ledger as `pending` until a commit consumes it (`vetted.ts`). A probe below a folder another
//   live probe chose reuses that pending id, so files probed together share one folder. A path
//   below a root that the grammar refuses (a `\` or a control character in a folder's name)
//   falls back to a new folder at the parent; a file name it refuses has no location
//   (`INVALID_REQUEST {field: "path", reason}`).
// - **`rootsOf`**: the `Roots` JSON fin-node's `media/roots.rs` resolves a location with,
//   `{project, libraries: {id: dir}, folders: {id: dir}}`; a root it has no folder for is
//   `ASSET_ROOT_UNMAPPED {root}` there.
// - **`locationPathProblem`**: a twin of `fin-core`'s `check_location_path` (the relative path
//   grammar), with its reasons in its order, so a choice is never one the op would refuse.
//
// Canonical paths compare exactly, case and all (on Windows with `\` as `/`): every side is a
// native real path (`fs.promises.realpath`, fin-node's `std::fs::canonicalize`), which spells
// each component as the filesystem does, so a case-insensitive folder has one spelling and a
// case-sensitive one (NTFS allows them) its own. A library file is still read only through its
// catalogued row (5D Decision 47): a root names a folder and grants nothing.
import { posix, win32 } from "node:path";
import { ulid } from "../control/ulid.ts";
import { finError } from "../errors.ts";
import type { PendingFolder } from "./linked-folders.ts";

/** The longest relative path, in bytes (`fin-core`'s `MAX_LOCATION_PATH_BYTES`). */
export const MAX_LOCATION_PATH_BYTES = 4096;

export interface RootDir {
  readonly id: string;
  /** Canonical and absolute. */
  readonly root: string;
}

/** What a choice is made among: canonical folders (the project's too). */
export interface RootSources {
  readonly project: string;
  readonly libraries: ReadonlyArray<RootDir>;
  /** The registered linked folders, oldest first. */
  readonly folders: ReadonlyArray<RootDir>;
  /** Folders live probes chose and no commit has registered yet. */
  readonly pending?: ReadonlyArray<PendingFolder>;
}

/** Where a probed file is: a root, and its `/`-separated path below it. Server-local. */
export type RootChoice =
  | { readonly kind: "project"; readonly path: string }
  | { readonly kind: "library"; readonly id: string; readonly path: string }
  /** `pending`: the folder is not registered yet; the commit that consumes the probe writes it. */
  | { readonly kind: "folder"; readonly id: string; readonly path: string; readonly pending?: PendingFolder };

/** The folders fin-node resolves locations against (`media/roots.rs` `Roots`). */
export interface Roots {
  readonly project: string;
  readonly libraries: Readonly<Record<string, string>>;
  readonly folders: Readonly<Record<string, string>>;
}

/** Why `path` is not a relative location path (`fin-core`'s reasons), `undefined` when it is one. */
export function locationPathProblem(path: string): string | undefined {
  if (path.length === 0) return "empty";
  // A lone UTF-16 surrogate has no UTF-8 form: fin-core's path is a `str` and never holds one.
  if (!path.isWellFormed()) return "notUtf8";
  if (Buffer.byteLength(path, "utf8") > MAX_LOCATION_PATH_BYTES) return "tooLong";
  if (path.includes("\\")) return "backslash";
  // Rust's `char::is_control`: C0, DEL and C1.
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f-\u009f]/.test(path)) return "control";
  if (path.startsWith("/")) return "absolute";
  if (/^[A-Za-z]:/.test(path)) return "drivePrefix";
  const parts = path.split("/");
  if (parts.some((c) => c === "")) return "emptyComponent";
  if (parts.some((c) => c === "." || c === "..")) return "dotComponent";
  return undefined;
}

const WIN = process.platform === "win32";

/** The components of `file` below `root` (both canonical: compared case-exact), `undefined` when it is not below it. */
function below(root: string, file: string, win: boolean): string[] | undefined {
  const norm = (p: string): string => {
    const u = win ? p.replace(/\\/g, "/") : p;
    return u.length > 1 ? u.replace(/\/+$/, "") : u;
  };
  const r = norm(root);
  const f = norm(file);
  const prefix = r.endsWith("/") ? r : `${r}/`;
  if (f.length <= prefix.length || !f.startsWith(prefix)) return undefined;
  return f.slice(prefix.length).split("/");
}

/** A folder's depth: its components (a drive or `/` alone is 0). */
const depthOf = (root: string, win: boolean): number => root.split(win ? /[\\/]+/ : /\/+/).filter((c) => c !== "" && !(win && /^[A-Za-z]:$/.test(c))).length;

/**
 * The root of `file` (canonical, absolute) among `s` (module docs); `mint` names a new folder.
 * `win`: the path rules are Windows' (the host's unless a test says otherwise).
 */
export function chooseRoot(file: string, s: RootSources, mint: () => string = ulid, win: boolean = WIN): RootChoice {
  const { basename, dirname } = win ? win32 : posix;
  const found: Array<{ readonly depth: number; readonly rank: number; readonly choice: RootChoice }> = [];
  const consider = (root: string, rank: number, choice: (path: string) => RootChoice): void => {
    const parts = below(root, file, win);
    if (parts !== undefined) found.push({ depth: depthOf(root, win), rank, choice: choice(parts.join("/")) });
  };
  consider(s.project, 0, (path) => ({ kind: "project", path }));
  for (const l of s.libraries) consider(l.root, 1, (path) => ({ kind: "library", id: l.id, path }));
  for (const f of s.folders) consider(f.root, 2, (path) => ({ kind: "folder", id: f.id, path }));
  const registered = new Set(s.folders.map((f) => f.id));
  for (const p of s.pending ?? []) if (!registered.has(p.id)) consider(p.root, 3, (path) => ({ kind: "folder", id: p.id, path, pending: p }));
  // Deepest first, then by rank; the sort is stable, so folders keep their order (oldest first).
  const best = found.sort((a, b) => b.depth - a.depth || a.rank - b.rank)[0]?.choice;
  if (best !== undefined && locationPathProblem(best.path) === undefined) return best;
  const name = basename(file);
  const problem = locationPathProblem(name);
  if (problem !== undefined) {
    throw finError("INVALID_REQUEST", `path: the file's name cannot be stored (${problem})`, { field: "path", reason: problem }, "Rename the file without control characters, a backslash or an unpaired surrogate.");
  }
  const pending = { id: mint(), root: dirname(file) };
  return { kind: "folder", id: pending.id, path: name, pending };
}

/** The `Roots` JSON of `s` for fin-node (pending folders are not mapped until registered). */
export function rootsOf(s: Pick<RootSources, "project" | "libraries" | "folders">): Roots {
  return {
    project: s.project,
    libraries: Object.fromEntries(s.libraries.map((l) => [l.id, l.root])),
    folders: Object.fromEntries(s.folders.map((f) => [f.id, f.root])),
  };
}
