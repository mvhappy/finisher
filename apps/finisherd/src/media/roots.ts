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
// - **`locationPath`**: where a location leads under `Roots`, as an absolute path, for the
//   checks and probes TypeScript makes itself (the chain's reach, a reprobe, a feed's codec);
//   fin-node's `media/roots.rs` is what reads originals. `legacy` is schema 8's string from the
//   project folder; an unmapped root, or a path the grammar refuses, leads nowhere.
// - **`locationPathProblem`**: a twin of `fin-core`'s `check_location_path` (the relative path
//   grammar, Windows' names included), with its reasons in its order, so a choice is never one
//   the op would refuse; both read `crates/fin-core/src/model/asset_location_vectors.json`.
// - **`liveSources`**, before the choice: each root as the filesystem spells it now. A registry
//   keeps the spelling a root had when it was added, and a volume that ignores case (or
//   normalisation) may spell it otherwise after a rename (second review of batch 2, blocker 2).
//   Only a root that could hold the file in some spelling (`mayHold`: NFC and lower case alike)
//   is read again, once per call; one that cannot be read (offline, gone, no UTF-8 spelling) is
//   skipped, and every other is left unread, so an offline share is never touched by a probe
//   elsewhere. Not caught: a root whose spelling went stale otherwise (a folder above it is a
//   link now); its files get a new folder, never another root's.
//
// Canonical paths compare exactly, case and all (on Windows with `\` as `/` and the drive
// letter upper-cased, which libuv's realpath spells either way): every side is a native real
// path (`fs.promises.realpath`, fin-node's `std::fs::canonicalize`), which spells each
// component as the filesystem does, so a case-insensitive folder has one spelling and a
// case-sensitive one (NTFS allows them) its own. A library file is still read only through its
// catalogued row (5D Decision 47): a root names a folder and grants nothing.
import { isAbsolute, join, posix, win32 } from "node:path";
import type { AssetLocation } from "@finisher/core-types";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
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

/** The server's roots other than a project's folder: the same for every project. */
export type RootDirs = Omit<Roots, "project">;

/** The project folder alone (no library or linked folder mapped). */
export const projectRoots = (project: string, dirs: RootDirs = { libraries: {}, folders: {} }): Roots => ({ project, libraries: dirs.libraries, folders: dirs.folders });

const own = (m: Readonly<Record<string, string>>, id: unknown): string | undefined => (typeof id === "string" && Object.hasOwn(m, id) ? m[id] : undefined);

/** `v` when it has a location's shape (a root kind and a string path), else `undefined`. */
export function asLocation(v: unknown): AssetLocation | undefined {
  if (typeof v !== "object" || v === null) return undefined;
  const { root, path } = v as { root?: unknown; path?: unknown };
  const kind = typeof root === "object" && root !== null ? (root as { kind?: unknown }).kind : undefined;
  if (typeof path !== "string" || typeof kind !== "string") return undefined;
  return v as AssetLocation;
}

/** Where `loc` leads under `roots`, absolute (module docs); `undefined` for an unmapped root or a path the grammar refuses. */
export function locationPath(roots: Roots, loc: unknown): string | undefined {
  const l = asLocation(loc);
  if (l === undefined) return undefined;
  // A Windows drive-relative path (`C:foo`, #619) names the drive's own working folder: it leads
  // nowhere (joined under the project it would read as a file there).
  if (l.root.kind === "legacy") return l.path === "" || (WIN && /^[A-Za-z]:(?![\\/])/.test(l.path)) ? undefined : isAbsolute(l.path) ? l.path : join(roots.project, l.path);
  if (locationPathProblem(l.path) !== undefined) return undefined;
  const id = (l.root as { id?: unknown }).id;
  const kind: string = l.root.kind;
  // A kind this server does not know is unmapped, never read as a folder (review of batch 2).
  const dir = kind === "project" ? roots.project : kind === "library" ? own(roots.libraries, id) : kind === "folder" ? own(roots.folders, id) : undefined;
  return dir === undefined ? undefined : join(dir, l.path);
}

/** A library or linked-folder id as `fin-core` accepts it: a lower-case ULID (`is_lower_ulid`). */
export const isLowerUlid = (id: unknown): boolean => typeof id === "string" && /^[0-7][0-9a-hjkmnp-tv-z]{25}$/.test(id);

/**
 * `INVALID_OP {asset?, field, reason}` when `loc` is a location (not `legacy`) that `fin-core`'s
 * structural check refuses (`AssetLocation::check`): a library or folder id that is not a
 * lower-case ULID (`location.root.id`, `notUlid`), or a path the grammar refuses
 * (`location.path`). A bad record, never an unmapped root.
 */
export function locationGrammarError(loc: unknown, asset?: string): FinError | undefined {
  const l = asLocation(loc);
  if (l === undefined || l.root.kind === "legacy") return undefined;
  const at = asset === undefined ? {} : { asset };
  if ((l.root.kind === "library" || l.root.kind === "folder") && !isLowerUlid((l.root as { id?: unknown }).id)) {
    return finError("INVALID_OP", "invalid asset location: location.root.id (notUlid)", { ...at, field: "location.root.id", reason: "notUlid" }, "name a library or linked folder by the id the server gave it");
  }
  const reason = locationPathProblem(l.path);
  if (reason === undefined) return undefined;
  return finError("INVALID_OP", `invalid asset location: location.path (${reason})`, { ...at, field: "location.path", reason }, locationPathFix(reason));
}

/** The names no location may hold: fixed by renaming (`fin-core`'s `invalid`, same text). */
const RENAME_REASONS: ReadonlySet<string> = new Set(["colon", "windowsChar", "trailingDotOrSpace", "reservedName"]);

/** The fix of a path refusal, per reason, as `fin-core`'s (`asset_location.rs` `invalid`). */
export function locationPathFix(reason: string): string {
  return RENAME_REASONS.has(reason)
    ? "rename the file or folder: a name may not hold `:`, `<`, `>`, `\"`, `|`, `?` or `*`, end in `.` or a space, or be a Windows device name (CON, PRN, AUX, NUL, CONIN$, CONOUT$, COM0-9, LPT0-9)"
    : "give a path relative to the root, its components joined by `/`, without `.`, `..`, `\\` or control characters";
}

/** The file of an asset's model JSON `a` under `roots` (its `location`), `undefined` when it leads nowhere or `roots` is unknown. */
export const assetPath = (a: unknown, roots: Roots | undefined): string | undefined =>
  roots === undefined || typeof a !== "object" || a === null ? undefined : locationPath(roots, (a as { location?: unknown }).location);

/** Where a project's roots come from: the registry's `rootsOf`, else (a test's registry) its folder alone. */
export interface RootsSource {
  dirOf(projectId: string): string | undefined;
  readonly rootsOf?: ((projectId: string) => Roots | undefined) | undefined;
}

/** The roots of `projectId` (`RootsSource`), `undefined` while its folder is not known. */
export function rootsOfProject(r: RootsSource, projectId: string): Roots | undefined {
  if (r.rootsOf !== undefined) return r.rootsOf(projectId);
  const dir = r.dirOf(projectId);
  return dir === undefined ? undefined : projectRoots(dir);
}

/**
 * The file of asset `asset` (its model JSON `a`) of `projectId`, or `ORIGINALS_MISSING {asset,
 * reason: "unmapped", root}` when its location leads to no folder here (arch D40); a path the
 * grammar refuses is `INVALID_OP` (`locationGrammarError`).
 */
export function assetFile(r: RootsSource, projectId: string, asset: string, a: unknown): Effect.Effect<string, FinError> {
  const path = assetPath(a, rootsOfProject(r, projectId));
  if (path !== undefined) return Effect.succeed(path);
  const location = (a as { location?: unknown } | null)?.location;
  const bad = locationGrammarError(location, asset);
  if (bad !== undefined) return Effect.fail(bad);
  const root = asLocation(location)?.root ?? null;
  return Effect.fail(finError("ORIGINALS_MISSING", `the original of asset ${asset} is offline: its folder is not mapped on this server`, { asset, reason: "unmapped", root }, "map the library or linked folder on this server under the same id, or relink the asset"));
}

/** The location a record names for a root chosen at probe. */
export function locationOf(c: RootChoice): AssetLocation {
  return { root: c.kind === "project" ? { kind: "project" } : { kind: c.kind, id: c.id }, path: c.path };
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
  if (path.includes(":")) return "colon";
  if (/[<>"|?*]/.test(path)) return "windowsChar";
  if (parts.some((c) => c.endsWith(".") || c.endsWith(" "))) return "trailingDotOrSpace";
  if (parts.some(isReservedName)) return "reservedName";
  return undefined;
}

/** `fin-core`'s `is_reserved_name`: a Windows device name (`CONIN$` and `CONOUT$` too) in any ASCII case, before its first `.` and any trailing spaces. */
function isReservedName(component: string): boolean {
  const name = (component.split(".")[0] ?? "").replace(/ +$/, "").replace(/[a-z]/g, (c) => c.toUpperCase());
  return /^(?:CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:COM|LPT)[0-9\u00b9\u00b2\u00b3])$/.test(name);
}

const WIN = process.platform === "win32";

/** `p` with `/` separators and an upper-case drive letter on Windows, and no trailing separator. */
function unified(p: string, win: boolean): string {
  const u = win ? p.replace(/\\/g, "/").replace(/^[a-z](?=:)/, (d) => d.toUpperCase()) : p;
  return u.length > 1 ? u.replace(/\/+$/, "") : u;
}

/** The components of `file` strictly below `root`, both spelled by `spell`, `undefined` when it is not below it. */
function belowAs(root: string, file: string, spell: (p: string) => string): string[] | undefined {
  const r = spell(root);
  const f = spell(file);
  const prefix = r.endsWith("/") ? r : `${r}/`;
  if (f.length <= prefix.length || !f.startsWith(prefix)) return undefined;
  return f.slice(prefix.length).split("/");
}

/** The components of `file` below `root` (both canonical: compared case-exact), `undefined` when it is not below it. */
const below = (root: string, file: string, win: boolean): string[] | undefined => belowAs(root, file, (p) => unified(p, win));

/**
 * Whether `root`, spelled as it was stored, may name a folder that holds `file` (canonical) on
 * a volume that ignores case or normalisation: compared NFC and lower case. Over-inclusive on
 * purpose: the root's real path decides (`liveSources`).
 */
export function mayHold(root: string, file: string, win: boolean = WIN): boolean {
  return belowAs(root, file, (p) => unified(p, win).normalize("NFC").toLowerCase()) !== undefined;
}

/**
 * `s` with each root that may hold `file` (`mayHold`) at its real path now (`real`, strict: the
 * chain's `realPathUtf8`), read once per spelling; a root `real` refuses is skipped, and so is
 * every root that cannot hold the file, unread (module docs). The project folder is kept as
 * given (the caller reads it with the file).
 */
export async function liveSources(file: string, s: RootSources, real: (p: string) => Promise<string>, win: boolean = WIN): Promise<RootSources> {
  const read = new Map<string, Promise<string | undefined>>();
  const now = (root: string): Promise<string | undefined> => {
    let r = read.get(root);
    if (r === undefined) {
      r = mayHold(root, file, win) ? real(root).catch(() => undefined) : Promise.resolve(undefined);
      read.set(root, r);
    }
    return r;
  };
  const live = async <T extends { readonly root: string }>(xs: ReadonlyArray<T>): Promise<T[]> => {
    const roots = await Promise.all(xs.map((x) => now(x.root)));
    return xs.flatMap((x, i) => (roots[i] === undefined ? [] : [{ ...x, root: roots[i] }]));
  };
  const [libraries, folders, pending] = await Promise.all([live(s.libraries), live(s.folders), live(s.pending ?? [])]);
  return { project: s.project, libraries, folders, pending };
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
    throw finError("INVALID_REQUEST", `path: the file's name cannot be stored (${problem})`, { field: "path", reason: problem }, "Rename the file: no control character, backslash, unpaired surrogate or any of `:`, `<`, `>`, `\"`, `|`, `?` and `*`, no `.` or space at the end, and no Windows device name (CON, PRN, AUX, NUL, CONIN$, CONOUT$, COM0-9, LPT0-9).");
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
