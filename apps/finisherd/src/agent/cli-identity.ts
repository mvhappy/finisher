// The guard's identity layer (owner, 2026-11-16: the alias class; spec §7.4, §8.6.4 trade-off 10).
// Every exposure found so far was another name for a protected file — a hard link, a symbolic
// link, `/proc`, a firmlink, `/.vol/<dev>/<ino>`, a bind mount, a case or Unicode variant, a
// Windows short name or device path — and matching text keeps losing to new names. So file
// identity (`dev`+`ino` on Unix; volume serial + file id on Windows, the bigint `stat`) comes
// first and the path rules are the second layer:
// - **Files** (`cli-inventory.ts`): every file the inventory walks is protected by identity,
//   whatever its link count; a request whose target has one is refused, by any spelling.
// - **Folders** (`protectedFolders`): each guarded root (the CLI homes, the Anthropic store, the
//   unconfined deny-read roots), each top-level folder of a CLI home (path-only or walked), each
//   nested path-only folder (Codex's `.tmp/plugins/`, #793), each walked folder, and every
//   ancestor of a root up to the file-system root, each mapped to its own path. `rebase` walks a
//   request's path up to the first ancestor whose identity is one of them and answers that
//   folder's path with the rest appended: a bind mount or firmlink of a home (or
//   of an ancestor, for a search) is then judged by the path rules at the home's own path, so the
//   read exceptions stay allowed by any spelling and everything else is refused.
// - **Fail closed:** an identity that cannot be read (any `lstat` failure but a missing entry, or
//   an inode or device number of 0: a file system without stable file ids) refuses the request
//   (`unscannable`).
// - **Searches** (`searchCrossing`, review 7D codexo-16 A1): ripgrep crosses every mount in its
//   tree, so a mount there of a protected folder, an ancestor or a protected file refuses the
//   search: Linux by its mount table, darwin by a bounded scan of the tree's folders, Windows not
//   at all (ripgrep enters no junction or volume mount point).
// Residuals (spec §8.6.4 trade-off 10): a FUSE re-export (`bindfs`) of a protected folder, which
// shows its own identities; a folder below a home's top level inside a path-only
// folder (or below a deny-read root) reached by a bind mount or firmlink of its own (walked files
// are still protected by identity); a hard link of a file in a path-only folder or deny-read root
// (not walked, so no identity); an APFS clone (a copy with its own identity, out of scope as any
// copy); a network file system's identities are the server's file ids (0 fails closed); on ReFS
// Node reports a 64-bit index of the 128-bit id, so a truncation can only make two files share a
// key (a spurious refusal), never miss an alias (owed: the PC's check on a ReFS volume); a file
// swapped after the check (approval time against open time, trade-off 8). fin-node-free.
import { foldFor, type PathEnv } from "./cli-kernel.ts";

/** `p`'s own identity (`lstat`: a link's own, not its target's): null where nothing is there, `"error"` where it cannot be read, undefined where the env models none. */
export function ownId(env: PathEnv, p: string): string | null | "error" | undefined {
  let st: ReturnType<PathEnv["lstat"]>;
  try {
    st = env.lstat(p);
  } catch (e) {
    const code = (e as { code?: unknown }).code;
    return code === "ENOENT" || code === "ENOTDIR" ? null : "error";
  }
  if (st.dev === undefined || st.ino === undefined) return undefined;
  const dev = BigInt(st.dev), ino = BigInt(st.ino);
  return ino === 0n || dev === 0n ? "error" : `${dev}:${ino}`;
}

/** Each ancestor of `p`, from `p` itself up to the root. */
function* upFrom(p: string, env: PathEnv): Generator<string> {
  for (let cur = p; ; cur = env.path.dirname(cur)) {
    yield cur;
    if (env.path.dirname(cur) === cur) return;
  }
}

/**
 * The protected folders' identities, each mapped to its own path: `roots` (the rule lists each as
 * written and as resolved), `known` (a home's top-level folders and every walked one, as the
 * inventory found them), then every ancestor of a root. Where an identity cannot be read, `unreadable` names it.
 */
export function protectedFolders(roots: readonly string[], known: Iterable<readonly [string, string]>, env: PathEnv): { readonly at: Map<string, string>; readonly unreadable: string[] } {
  const at = new Map<string, string>();
  const unreadable: string[] = [];
  // Every identity from the check's own `lstat` answers (`oneCheck`): the inventory's walks have
  // read the roots and their ancestors already, so nothing is read twice (Windows PC run at
  // f206c76a). A root that is a link names its folder by its resolved spelling, which the rule
  // lists too; a root that is a file maps to itself (a request naming it by another spelling is
  // judged at the root's own path).
  const add = (p: string) => {
    let link = false;
    try {
      link = env.lstat(p).isSymbolicLink();
    } catch {
      // `ownId` below tells a missing entry from an unreadable one.
    }
    if (link) return;
    const key = ownId(env, p);
    if (key === "error") unreadable.push(p);
    else if (key !== null && key !== undefined && !at.has(key)) at.set(key, p);
  };
  // A root whose parent folder is not there is not there either: no read for it (most of the
  // other OSes' state paths on this one).
  const missing = (p: string) => {
    try {
      env.lstat(p);
      return false;
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      return code === "ENOENT" || code === "ENOTDIR";
    }
  };
  for (const r of roots) if (!missing(env.path.dirname(r))) add(r);
  for (const [key, p] of known) if (!at.has(key)) at.set(key, p);
  // The rule lists each root as written and as resolved (`cliHomeRule`), so both ancestries are here.
  const seen = new Set<string>();
  for (const r of roots) {
    for (const a of upFrom(env.path.dirname(r), env)) {
      if (seen.has(a)) break;
      seen.add(a);
      add(a);
    }
  }
  return { at, unreadable };
}

/**
 * `p` judged at a protected folder's own path: the deepest ancestor of `p` (itself included) whose
 * identity is a protected folder's, with the rest of `p` appended; `p` itself where none is;
 * `"error"` where an identity on the way cannot be read.
 */
export function rebase(p: string, folders: ReadonlyMap<string, string>, env: PathEnv): string | "error" {
  if (folders.size === 0) return p;
  for (const a of upFrom(p, env)) {
    const key = ownId(env, a);
    if (key === "error") return "error";
    if (key === undefined) return p;
    if (key === null) continue;
    const own = folders.get(key);
    if (own !== undefined) return a === p ? own : env.path.join(own, env.path.relative(a, p));
  }
  return p;
}

/** The version-control folders Claude Code's ripgrep leaves out of every search (2.1.321 `Xar`). */
const VCS = new Set([".git", ".svn", ".hg", ".bzr", ".jj", ".sl"]);
/** The most folders the darwin scan reads before failing closed (as the inventory's budget). */
const FOLDER_BUDGET = 50_000;

/**
 * Whether a recursive search of `root` would cross into another name for something protected
 * (review 7D codexo-16 A1): Claude Code's ripgrep crosses every mount in its tree (no
 * `--one-file-system`), never a symbolic link, and leaves version-control folders out. A mount
 * whose root is a protected folder, an ancestor of one (the folder map) or a protected file
 * (`isProtectedFile`) refuses the search, whatever the file's link count.
 * - **Linux:** the mount table (`/proc/self/mountinfo`, once per check): every mount point inside
 *   `root` is judged by its own identity, O(mounts); an unreadable table fails closed.
 * - **darwin:** the mount table fin-node reads (`getfsstat`, set by `cli-home.ts`), judged as on
 *   Linux, O(mounts); a table that cannot be read fails closed. Only where none is set (the guard
 *   loaded without fin-node: its tests, a guard-only load) are the search's folders read instead
 *   (directories only, links and version-control folders skipped, at most 50,000), each judged by
 *   identity; past the budget or on a read failure it fails closed.
 * - **Windows:** ripgrep enters no junction or volume mount point (Rust's `FileType::is_symlink`
 *   is true for every name-surrogate reparse point, and the walk follows no link): nothing to cross.
 * Hard links of a protected file in the tree are the inventory's `linked` scan's.
 */
export function searchCrossing(
  root: string,
  folders: ReadonlyMap<string, string>,
  isProtectedFile: (key: string) => boolean,
  env: PathEnv,
): false | "home" | "aliased" | "unscannable" {
  const judge = (p: string): false | "home" | "aliased" | "unscannable" => {
    const key = ownId(env, p);
    if (key === "error") return "unscannable";
    if (key === null || key === undefined) return false;
    return folders.has(key) ? "home" : isProtectedFile(key) ? "aliased" : false;
  };
  const fold = foldFor(env.platform);
  const inVcs = (rel: string) => rel.split(/[\\/]/).some((c) => VCS.has(fold(c)));
  if (env.platform === "linux" || (env.platform === "darwin" && env.mounts !== undefined)) {
    if (env.mounts === undefined) return false;
    let table: readonly string[];
    try {
      table = env.mounts();
    } catch {
      return "unscannable";
    }
    for (const at of table) {
      const rel = env.path.relative(root, at);
      if (rel === "" || rel.startsWith("..") || env.path.isAbsolute(rel) || inVcs(rel)) continue;
      const v = judge(at);
      if (v !== false) return v;
    }
    return false;
  }
  if (env.platform !== "darwin") return false;
  const budget = { n: FOLDER_BUDGET };
  const walk = (dir: string): false | "home" | "aliased" | "unscannable" => {
    const entries = env.readdir(dir);
    if (entries === null) return false;
    for (const e of entries) {
      if (!e.isDir || e.isSymbolicLink || VCS.has(fold(e.name))) continue;
      if (budget.n-- <= 0) return "unscannable";
      const child = env.path.join(dir, e.name);
      const v = judge(child);
      if (v !== false) return v;
      const below = walk(child);
      if (below !== false) return below;
    }
    return false;
  };
  try {
    return walk(root);
  } catch {
    return "unscannable";
  }
}
