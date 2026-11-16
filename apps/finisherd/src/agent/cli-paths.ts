// The one guard on the paths a CLI's own file tools name (spec §7.4, §8.6.2; plan 7D Task 19;
// final owner decision 2026-11-15: Claude Code keeps its own file tools, protected by two layers —
// the OS sandbox for everything outside the workspace and the CLI home, and this guard inside the
// granted home; where the session runs unconfined this guard is the only protection, point 3c).
// It replaced the bypass-by-bypass fixes of reviews 7D-1 and 7D-2 with one design:
//
// 1. **Normalise exactly as Claude Code 2.1.321 does, before any check** (`cliResolve`, ported
//    read-only from the installed bundle): its path helper `P(e, r)`:
//    - a NUL byte is refused (`J4n`, `NullBytePathError`);
//    - the text is `trim()`med (`let n=e.trim()`); an empty one is the cwd (`normalize`);
//    - `~` is `homedir()` and `~/…` is `join(homedir(), …)` (only these two: `~\`, `~user` and
//      `$HOME` are not expanded); `homedir()` is the CLI process's `HOME` (`cliEnv`);
//    - on Windows `/x/…` becomes `X:\…` (`q7`, called only when `/^\/[a-z]\//i` matches);
//    - an absolute path is `normalize`d, anything else `resolve`d against the cwd: `.` and `..`
//      are taken textually, before any link.
//    Read, Edit, Write and NotebookEdit open `X_(path)` (`P` twice, refused when unstable); their
//    `backfillObservableInput` rewrites the request's path the same way only up to 4096
//    characters (`KT`), so a longer one reaches `can_use_tool` raw while the tool still opens
//    `X_` of it. Glob and Grep search `ht(path)` (`P`), or the cwd without one (`getPath`).
//    Then the **kernel's view** (`kernelPath`): the `realpath` of the longest existing prefix of
//    that path and the rest as written, so a link anywhere resolves as the open will; and, for a
//    path with `..` in it, the kernel's walk of the text as written too (`kernelWalk`: each
//    link followed before the `..` after it), in case anything opens it unnormalised.
// 2. **Fail closed** (`spell` answers null, which denies): a path that is not a string, holds a
//    NUL, is longer than `PATH_MAX` (raw or normalised), starts with a spelling that looks like
//    the home but that the CLI does not expand (`$HOME`, `${HOME}`, `%USERPROFILE%`, `~\`,
//    `~user`: treated as reaching the home), names `~` while no CLI home is known, or cannot be
//    resolved (a loop, a dangling link, `EACCES`, a file in the middle, `..` past a missing
//    component). **A per-process path** (review 7D-4): anything under `/proc` (`/proc/self/…`,
//    `/proc/thread-self/…`, `/proc/<pid>/…`), `/dev/fd/…` or `/dev/std*`, as the CLI spells it, as
//    the kernel resolves it, or as any link on the way names it (`readlink`), resolves in the
//    process that opens it: this check runs in `finisherd`, whose cwd, fds and threads are not
//    the CLI's, so it would judge another target than the CLI opens. (The kernel, not the CLI,
//    maps `/proc/self/cwd` and `/proc/self/fd/N` to the opening process; 2.1.321's Read lets
//    `/proc/self/fd/N` and `/dev/fd/N` through — review 7D opt2 nit.)
//    **On Windows** (review 7D-3 S2), where sessions run `direct` and this check is
//    the only guard: UNC and device paths (`\\server\…`, `\\localhost\c$\…`, `\\?\`, `\\.\`),
//    drive-relative ones (`C:foo`), a component ending in a dot or a space, NTFS stream syntax
//    (`:` past the drive: `::$DATA`, `:stream`) and 8.3 short names (`~<digit>`). **On a
//    case-insensitive file system** (macOS, Windows): a character whose case folds outside
//    simple lower-casing (`ß`, the Kelvin sign, `ſ`, `ς`, `İ`), since the file system's own
//    folding may equate it with another name; every other comparison folds case
//    (`toLowerCase`) and, on macOS, Unicode to NFC (APFS opens either form).
// 3. **Containment both ways** (`cliHomeVerdict`): a target inside a guarded root is denied, by
//    its CLI spelling and by its kernel path; so is a search or list root (Glob's and Grep's
//    `path`, LS's, Glob's own pattern root) that is an **ancestor** of a root (`rg --hidden`
//    walks into it). A Glob pattern's root is its literal prefix (an absolute pattern's base
//    wins over `path`), resolved against its base; a pattern with no wildcard searches its
//    `dirname` at any depth (2.1.321's `xar`, review 7D opt2 S1), and one with `..` at or after
//    its first wildcard segment can reach anywhere and is denied. The roots are **every known
//    CLI home**, whatever the session's harness (review 7D-3 S1, review 7D opt2 B1/S5,
//    `cli-home.ts` `knownHomes`): `~/.claude`, `~/.codex`, the Anthropic store
//    (`ANTHROPIC_CONFIG_DIR`/`$XDG_CONFIG_HOME/anthropic`/`~/.config/anthropic`), the per-OS
//    state paths, and the homes `CLAUDE_CONFIG_DIR`/`CODEX_HOME` name, with `~/.claude.json`
//    matched as a name prefix (its `.tmp.<pid>.<hex>` staging file).
// 3a. **Identities too** (review 7D-5, codex-o S1; codexo-2 G1; opus-r3 S4/S5; codexo-3 B1/S1;
//    `cli-inventory.ts`). A secret that is a symlink is refused at its target too, whatever that
//    file's link count, before the exceptions; and a guarded name whose link leads into an
//    exception is refused by that name (every spelling in a root must be excepted):
//    a hardlink alias has a secret file's inode but a path outside every root. The guard knows the
//    inodes (`nlink > 1`) of the secret files — the fixed-name ones and those in the few folders
//    whose names it cannot know — and refuses a regular file sharing one, wherever it lies (inside
//    a read exception included); a search the path check allows scans its root (links not
//    followed, bounded) for one. Fail closed: an inventory it could not build in full refuses
//    every in-scope decision (point 3d). A swap after the decision is the race of spec §8.6.4
//    trade-off 8.
// 3d. **Incomplete fails closed** (review 7D codexo-5, `cli-inventory.ts`): an inventory that could
//    not read, resolve or list a credential folder or secret in full (unreadable, a link loop, a
//    folder past its own budget, a `stat` error) refuses every decision with a path in scope
//    (`incomplete`): whatever it missed could be a hardlink, a link to any file, or a folder of them.
// 3b. **Unconfined** (owner decision 2026-11-15, `CliHomeRule.protected`): the `agent` profile's
//    deny-read list, as written and resolved, less the session's own folders, is judged like a root
//    (`protected`), and `<server-data>/auth/` joins the inventory.
// 3c. **Confined** (final owner decision 2026-11-15, `cli-home-rule.ts` `ruleFor`): with the CLI
//    process under the launcher and its grant, the OS refuses every other home, store and folder,
//    so the roots are the CLI home's own (`OwnScope`: its roots, its state paths on this OS, the
//    Anthropic store it resolves) and identities are judged only inside them (`identityWithin`): a
//    workspace alias is readable by the agent's own confined shell anyway. The roots of point 3 —
//    every known home, every OS's state paths, the credential variables — and point 3b apply
//    while unconfined (Windows, O5's CLI process, `direct`).
//    The explicit exceptions (`CliHomeRule.read`: `skills/`,
//    `plugins/`, `projects/<encoded workspace>/`; `.write`: that folder's `memory/`) are an
//    allow-list applied **after** resolution, to the kernel path only: a link inside an
//    exception that leads out of it is denied (`linkOut`, review 7D-3 S4: the safe option, an
//    accepted trade-off of spec §8.6.4; the deny message says so).
// 4. WebFetch takes a URL, not a path: 2.1.321 refuses one whose host has no dot (`kDr`), so a
//    `file:` URL never reads a local file; this guard also denies any scheme but http and https
//    (`scheme`). Skill takes a name from the CLI's own catalog, never a path: not guarded.
// The plan/Q3a write checks use the same normalisation (`insideAsOpened`). Path and file-system
// functions are injectable (`PathEnv`), so the Windows and macOS branches are tested on Linux.
// **What remains** (spec §8.6.3, §8.6.4): a link swapped between this decision and the CLI's
// open (a TOCTOU race); under `unconfined: "cli"` (O5) the agent's confined shell is no longer
// asked for each command, so it may plant or swap a workspace link unasked. Narrow: Finisher's
// shell has no `readOnlyHint`, so the CLI runs it serially, and the launcher kills its
// descendants when the command ends.
// Only `realpath`/`lstat` are called (never an open or a read): `test/support/cli-home-spy.ts`.
import { lstatSync, opendirSync, readlinkSync, realpathSync, statSync } from "node:fs";
import { type PlatformPath, posix, win32 } from "node:path";
import { aliasOf, type FileId, foldOf, guards, type Inventory, inventory, scanForAlias, scanForNames } from "./cli-inventory.ts";
import { byName, credentialComponent } from "./cli-secrets.ts";
import { pathForPlatform as pathOf } from "./platform-path.ts";
import type { CliHomeRule } from "./cli-home.ts";

/** The longest path a request may name, raw or normalised (Linux's `PATH_MAX`; the CLI's `KT` limit). */
export const PATH_MAX = 4096;


/** The OS the CLI runs on (its spelling and folding rules) and the functions that resolve paths there. */
export interface PathEnv {
  readonly platform: NodeJS.Platform;
  readonly path: PlatformPath;
  /** `fs.realpathSync.native`: throws with `code` where it cannot resolve. */
  realpath(p: string): string;
  /** `fs.lstatSync`: throws with `code` where nothing is there. */
  lstat(p: string): { isSymbolicLink(): boolean };
  /** `fs.readlinkSync`: a link's own text (its target is never opened). */
  readlink(p: string): string;
  /**
   * `fs.statSync(…, {bigint})`: a file's identity (volume + inode), link count, kind and stamp;
   * `null` where nothing is there (`ENOENT`, `ENOTDIR`); throws on any other failure (`EACCES`),
   * which the inventory counts as incomplete (review 7D opus-r3 nit).
   */
  fileId(p: string): FileId | null;
  /**
   * A directory's entries, read lazily so a consumer that stops early allocates no more (review
   * 7D codexo-2 N1). `null` when the path is not a directory or cannot be opened. The entries
   * never follow a link (`rg --hidden`'s walk).
   */
  readdir(p: string): Iterable<{ readonly name: string; readonly isDir: boolean; readonly isSymbolicLink: boolean }> | null;
}

/** The platform whose path functions resolve against this host's file system. */
const hostOf = (platform: NodeJS.Platform): NodeJS.Platform => ((platform === "win32") === (process.platform === "win32") ? platform : process.platform);

const hosts = new Map<NodeJS.Platform, PathEnv>();
/** This host's file system, folding and spelling as `platform`'s (production: always this host's); one per platform, so the inventory's cache holds. */
export function hostEnv(platform: NodeJS.Platform = process.platform): PathEnv {
  let e = hosts.get(platform);
  if (e === undefined) hosts.set(platform, (e = makeHostEnv(platform)));
  return e;
}

function makeHostEnv(platform: NodeJS.Platform): PathEnv {
  return {
    platform,
    path: pathOf(hostOf(platform)),
    realpath: (p) => realpathSync.native(p),
    lstat: (p) => lstatSync(p),
    readlink: (p) => readlinkSync(p),
    fileId: (p) => {
      try {
        const st = statSync(p, { bigint: true });
        // The volume serial + file id on Windows, device + inode on Unix: one identity either way.
        const dev = st.dev;
        const ino = (st as unknown as { ino: bigint; fileIndex?: bigint }).fileIndex ?? st.ino;
        const key = `${dev}:${ino}`;
        return { key, dev: String(dev), nlink: Number(st.nlink), isFile: st.isFile(), stamp: `${key}:${st.nlink}:${st.mtimeNs}:${st.size}` };
      } catch (e) {
        const code = (e as NodeJS.ErrnoException).code;
        if (code === "ENOENT" || code === "ENOTDIR") return null;
        throw e;
      }
    },
    readdir: (p) => {
      let dir: ReturnType<typeof opendirSync>;
      try {
        dir = opendirSync(p);
      } catch {
        return null;
      }
      return (function* () {
        try {
          for (let e = dir.readSync(); e !== null; e = dir.readSync()) yield { name: e.name, isDir: e.isDirectory(), isSymbolicLink: e.isSymbolicLink() };
        } finally {
          dir.closeSync();
        }
      })();
    },
  };
}

const envOf = (e: NodeJS.Platform | PathEnv | undefined): PathEnv => (e === undefined || typeof e === "string" ? hostEnv(e) : e);

/**
 * 2.1.321's `P(e, r)` (module docs, point 1) against `cwd` with `homedir()` = `home`: the path
 * the CLI opens, or null where `P` throws (a NUL byte).
 */
export function cliResolve(raw: string, cwd: string, home: string, platform: NodeJS.Platform | PathEnv = process.platform): string | null {
  if (raw.includes("\0")) return null;
  const env = typeof platform === "string" ? { platform, path: pathOf(platform) } : platform;
  const { path } = env;
  const n = raw.trim();
  if (n === "") return path.normalize(cwd);
  if (n === "~") return home;
  if (n.startsWith("~/")) return path.join(home, n.slice(2));
  // `q7`: `o + ":" + (s || "\\").replaceAll("/", "\\")` with `s = e.slice(2)`.
  const o = env.platform === "win32" && /^\/[a-z]\//i.test(n) ? `${n[1]!.toUpperCase()}:${(n.slice(2) || "\\").replaceAll("/", "\\")}` : n;
  if (path.isAbsolute(o)) return path.normalize(o);
  return path.resolve(cwd, o);
}

/** A spelling that looks like the home but that the CLI does not expand (module docs, point 2). */
export function homeLike(trimmed: string): boolean {
  return /^(\$\{?HOME\}?|%(USERPROFILE|HOMEPATH|HOMEDRIVE|HOME)%|~(?!\/|$))/i.test(trimmed);
}

/** A Windows spelling refused outright (module docs, point 2): UNC/device, drive-relative, trailing dot or space, streams, 8.3 names. */
export function windowsRefused(trimmed: string): boolean {
  if (/^[\\/]{2}/.test(trimmed) || /^[A-Za-z]:(?![\\/])/.test(trimmed)) return true;
  if (trimmed.slice(/^[A-Za-z]:/.test(trimmed) ? 2 : 0).includes(":")) return true;
  return trimmed.split(/[\\/]+/).some((c) => (c !== "." && c !== ".." && /[. ]$/.test(c)) || /~\d/.test(c));
}

/** A character whose case folds outside simple lower-casing (module docs, point 2). */
export function foldsOddly(s: string): boolean {
  for (const c of s) {
    if (c.charCodeAt(0) < 0x80) continue;
    const lower = c.toLowerCase();
    const full = c.toUpperCase().toLowerCase();
    if (lower !== full || [...lower].length !== 1 || /[\x00-\x7f]/.test(lower)) return true;
  }
  return false;
}

const caseInsensitive = (platform: NodeJS.Platform) => platform === "darwin" || platform === "win32";

/** A path that resolves per process (module docs, point 2): under `/proc`, `/dev/fd`, or `/dev/std*`. */
export function perProcess(p: string, env: PathEnv): boolean {
  if (env.platform === "win32") return false;
  const n = posix.normalize(p);
  return /^\/(proc|dev\/fd)(\/|$)/.test(n) || /^\/dev\/std(in|out|err)(\/|$)/.test(n);
}

/**
 * Whether walking `text` (absolute, `..` taken after each link as the kernel takes it) passes
 * through a per-process path: itself, or any link's target on the way (each read with
 * `readlink`); null where it cannot be walked (a loop, any error but a missing component).
 */
export function throughPerProcess(text: string, env: PathEnv, hops = 0): boolean | null {
  if (env.platform === "win32") return false;
  if (hops > 40) return null;
  if (perProcess(text, env)) return true;
  const comps = text.split("/").filter((c) => c !== "");
  let cur = "/";
  for (let i = 0; i < comps.length; i++) {
    const c = comps[i]!;
    if (c === ".") continue;
    if (c === "..") {
      cur = posix.dirname(cur);
      continue;
    }
    const next = posix.join(cur, c);
    let link: boolean;
    try {
      link = env.lstat(next).isSymbolicLink();
    } catch (e) {
      return (e as { code?: unknown }).code === "ENOENT" ? false : null;
    }
    if (link) {
      let t: string;
      try {
        t = env.readlink(next);
      } catch {
        return null;
      }
      const target = posix.isAbsolute(t) ? t : posix.join(cur, t);
      if (perProcess(target, env)) return true;
      return throughPerProcess([target, ...comps.slice(i + 1)].join("/"), env, hops + 1);
    }
    cur = next;
  }
  return false;
}

/**
 * The kernel's view of `p` (absolute, already normalised): the `realpath` of its longest existing
 * prefix, the rest as written; null where it cannot be resolved (module docs, point 2): any error
 * but a missing component, or a component that exists only as a dangling link.
 */
export function kernelPath(p: string, platform: NodeJS.Platform | PathEnv = process.platform): string | null {
  const env = envOf(platform);
  const { path } = env;
  const rest: string[] = [];
  let cur = p;
  for (;;) {
    try {
      const real = env.realpath(cur);
      return rest.length === 0 ? real : path.join(real, ...rest.reverse());
    } catch (e) {
      if ((e as { code?: unknown }).code !== "ENOENT") return null;
      try {
        env.lstat(cur);
        return null;
      } catch {
        // Missing: its parent decides.
      }
      const up = path.dirname(cur);
      if (up === cur) return null;
      rest.push(path.basename(cur));
      cur = up;
    }
  }
}

/**
 * The kernel's walk of `text` (absolute or relative to `cwd`) as written (module docs, point 1):
 * each existing component's link followed in order, `..` taken after it, components past the
 * deepest existing one as written; null where it cannot be (a loop, a dangling link, `..` past a
 * missing component, any other error).
 */
export function kernelWalk(text: string, cwd: string, platform: NodeJS.Platform | PathEnv = process.platform): string | null {
  const env = envOf(platform);
  const { path } = env;
  try {
    const rootLen = path.isAbsolute(text) ? path.parse(text).root.length : 0;
    let cur = env.realpath(rootLen > 0 ? text.slice(0, rootLen) : cwd);
    let missing = false;
    for (const c of text.slice(rootLen).split(env.platform === "win32" ? /[\\/]+/ : /\/+/)) {
      if (c === "" || c === ".") continue;
      if (c === "..") {
        if (missing) return null;
        cur = path.dirname(cur);
        continue;
      }
      const next = path.join(cur, c);
      if (missing) {
        cur = next;
        continue;
      }
      let link: boolean;
      try {
        link = env.lstat(next).isSymbolicLink();
      } catch (e) {
        if ((e as { code?: unknown }).code !== "ENOENT") return null;
        missing = true;
        cur = next;
        continue;
      }
      cur = link ? env.realpath(next) : next;
    }
    return cur;
  } catch {
    return null;
  }
}

/** A path as the CLI opens it and as the kernel will resolve it (and walk its text, with `..`). */
export interface Spelled {
  readonly cli: string;
  readonly real: string;
  readonly walked?: string;
}

/** `raw` normalised (module docs, points 1 and 2), or null: deny. `home` is the CLI process's `HOME`, if known. */
export function spell(raw: unknown, cwd: string, home: string | undefined, platform: NodeJS.Platform | PathEnv = process.platform): Spelled | null {
  const env = envOf(platform);
  if (typeof raw !== "string" || raw.length > PATH_MAX) return null;
  const t = raw.trim();
  if (homeLike(t) || (home === undefined && (t === "~" || t.startsWith("~/")))) return null;
  if (env.platform === "win32" && windowsRefused(t)) return null;
  if (caseInsensitive(env.platform) && foldsOddly(t)) return null;
  const cli = cliResolve(raw, cwd, home ?? "", env);
  if (cli === null || cli.length > PATH_MAX) return null;
  // Per-process paths resolve in the CLI, not here (module docs, point 2).
  if (throughPerProcess(cli, env) !== false) return null;
  const real = kernelPath(cli, env);
  if (real === null) return null;
  // The text as written (trimmed, `~` expanded), walked by the kernel where it holds `..`.
  const text = t === "~" ? (home ?? "") : t.startsWith("~/") ? env.path.join(home ?? "", t.slice(2)) : t;
  if (!/(^|[\\/])\.\.([\\/]|$)/.test(text)) return { cli, real };
  if (env.platform !== "win32" && throughPerProcess(env.path.isAbsolute(text) ? text : `${cwd}/${text}`, env) !== false) return null;
  const walked = kernelWalk(text, cwd, env);
  return walked === null ? null : { cli, real, walked };
}

const fold = (platform: NodeJS.Platform) => (platform === "darwin" ? (x: string) => x.normalize("NFC").toLowerCase() : platform === "win32" ? (x: string) => x.toLowerCase() : (x: string) => x);

/** `p` is `dir` or inside it, both absolute (folded as `fold`), by whole segments (`..x` is a child). */
export function within(p: string, dir: string, platform: NodeJS.Platform | PathEnv = process.platform): boolean {
  const env = envOf(platform);
  const f = fold(env.platform);
  const rel = env.path.relative(f(dir), f(p));
  return rel === "" || (!/^\.\.(?:[\\/]|$)/.test(rel) && !env.path.isAbsolute(rel));
}

/** `p` lies in `prefix`'s folder under a name starting with `prefix`'s (`.claude.json*`), or below one. */
function prefixed(p: string, prefix: string, env: PathEnv): boolean {
  const f = fold(env.platform);
  const rel = env.path.relative(f(env.path.dirname(prefix)), f(p));
  const first = rel.split(/[\\/]/)[0] ?? "";
  return rel !== "" && !/^\.\.(?:[\\/]|$)/.test(rel) && !env.path.isAbsolute(rel) && first.startsWith(f(env.path.basename(prefix)));
}

/** The workspace as the CLI's cwd: its real path (the sandbox starts the CLI there), else as written. */
export function realCwd(workspace: string, platform: NodeJS.Platform | PathEnv = process.platform): string {
  try {
    return envOf(platform).realpath(workspace);
  } catch {
    return workspace;
  }
}

/** How a guarded tool uses each of its fields. */
type Use = "read" | "write" | "search" | "url";

/** The guarded tools (`permissions.ts` `CLI_HOME_TOOLS`) and their fields (module docs, points 3 and 4). */
const FIELDS: Readonly<Record<string, Readonly<Record<string, Use>>>> = {
  Read: { file_path: "read" },
  Edit: { file_path: "write" },
  Write: { file_path: "write" },
  MultiEdit: { file_path: "write" },
  NotebookEdit: { notebook_path: "write" },
  Glob: { path: "search" },
  Grep: { path: "search" },
  LS: { path: "search" },
  WebFetch: { url: "url" },
};

/** The tools whose search root defaults to the cwd (Glob's and Grep's `getPath`). */
const SEARCHES_CWD = new Set(["Glob", "Grep"]);

/** Whether `tool`'s fields are in this module's table. */
export const guarded = (tool: string): boolean => Object.hasOwn(FIELDS, tool);

const field = (input: unknown, key: string): unknown => (input !== null && typeof input === "object" && !Array.isArray(input) ? (input as Record<string, unknown>)[key] : undefined);

/**
 * A Glob pattern's root (module docs, point 3): its literal prefix (the segments before the first
 * wildcard segment), absolute or resolved against `base`, spelled as a path; null where it
 * cannot be bounded (`..` at or after a wildcard segment, a NUL) or does not normalise: deny.
 */
function globRoot(pattern: string, base: string, cwd: string, home: string | undefined, env: PathEnv): Spelled | null {
  const t = pattern.trim();
  if (t === "") return spell(base, cwd, home, env);
  const segments = t.split(env.platform === "win32" ? /[\\/]+/ : /\/+/);
  const first = segments.findIndex((s) => /[*?[\]{}]/.test(s));
  if (first >= 0 && segments.slice(first).some((s) => s.includes(".."))) return null;
  // No wildcard (review 7D opt2 S1): 2.1.321's `xar` searches `dirname` with the basename as a
  // slash-free glob that matches at any depth, so the search root is `dirname`, not the whole path.
  const literal = first < 0 ? env.path.dirname(t) || (t.startsWith("/") ? "/" : ".") : segments.slice(0, first).join("/") || (t.startsWith("/") ? "/" : ".");
  // A pattern starting with the home's spelling is read as the home (fail closed, `spell`).
  if (env.path.isAbsolute(literal) || literal.startsWith("~") || homeLike(literal)) return spell(literal, cwd, home, env);
  return spell(env.path.join(base, literal), cwd, home, env);
}

/** Why a request is denied (`cliHomeVerdict`), or false. */
export type CliHomeVerdict = false | "home" | "protected" | "linkOut" | "unresolvable" | "scheme" | "aliased" | "incomplete" | "unscannable";

/**
 * Whether the request of guarded `tool` with `input` reaches a guarded root outside its
 * exceptions (module docs, points 3 and 4), and why: every field and Glob's pattern, normalised once.
 */
export function cliHomeVerdict(rule: CliHomeRule, workspace: string, tool: string, input: unknown, platform: NodeJS.Platform | PathEnv = process.platform): CliHomeVerdict {
  // Every error path denies; nothing throws out of the guard (review 7D codexo-6 S3).
  try {
    return verdictOf(rule, workspace, tool, input, platform);
  } catch {
    return "unresolvable";
  }
}

function verdictOf(rule: CliHomeRule, workspace: string, tool: string, input: unknown, platform: NodeJS.Platform | PathEnv): CliHomeVerdict {
  const fields = FIELDS[tool];
  if (fields === undefined) return false;
  const env = envOf(platform);
  const cwd = realCwd(workspace, env);
  const prefixes = rule.prefixes ?? [];
  const guard = rule.protected;
  const inHome = (p: string) => rule.roots.some((r) => within(p, r, env)) || prefixes.some((x) => prefixed(p, x, env));
  const exceptions = (use: Use) => (use === "write" ? rule.write : [...rule.read, ...rule.write]);
  const excepted = (p: string, use: Use) => exceptions(use).some((a) => within(p, a, env)) && !(rule.readExcluded ?? []).some((x) => within(p, x, env));
  // The unconfined set (module docs, point 3b): its own exceptions, the session's own folders.
  const inGuard = (p: string) => guard !== undefined && guard.roots.some((r) => within(p, r, env));
  const guardExcepted = (p: string, use: Use) => guard !== undefined && (use === "write" ? guard.write : [...guard.read, ...guard.write]).some((a) => within(p, a, env));
  const above = (v: string) => [...rule.roots, ...prefixes, ...(rule.readExcluded ?? [])].some((r) => within(r, v, env));
  const aboveGuard = (v: string) => (guard?.roots ?? []).some((r) => within(r, v, env));
  const listed = [...rule.credentialDirs, ...(rule.protected?.dirs ?? [])];
  const f = foldOf(env.platform);
  // What the inventory walks (`cli-inventory.ts`): a whole folder; a top-level one's entries; and,
  // where its home classifies subfolders, every subfolder but the path-only ones.
  const growsListed = (v: string) =>
    listed.some((d) => {
      if (!within(v, d.dir, env)) return false;
      if (d.top !== true) return true;
      const rel = env.path.relative(d.dir, v);
      if (rel === "") return true;
      const first = rel.split(/[\\/]/)[0]!;
      if (first === rel) return true;
      let id: FileId | null;
      try {
        id = env.fileId(env.path.join(d.dir, first));
      } catch {
        return true;
      }
      // A new top-level entry, or under a file: what the listing would count.
      if (id === null || id.isFile) return true;
      return d.pathOnly !== undefined && !d.pathOnly.map(f).includes(f(first));
    });
  /** `v` lies in a guarded root and some component under it is a `.git` or a credential file name. */
  const namedSecret = (v: string) =>
    rule.roots.some((r) => {
      if (!within(v, r, env)) return false;
      const parts = env.path.relative(r, v).split(/[\\/]/).filter((c) => c !== "");
      return parts.some((c, i) => credentialComponent(byName(c), i === parts.length - 1));
    });
  // Built on first need, and cached (`cli-inventory.ts`).
  let inv: Inventory | undefined;
  const ids = () => (inv ??= inventory(rule, env));
  const judge = (s: Spelled | null, use: Use): CliHomeVerdict => {
    if (s === null) return "unresolvable";
    const views = s.walked === undefined ? [s.cli, s.real] : [s.cli, s.real, s.walked];
    const ok = (p: string | undefined, f: (p: string, use: Use) => boolean) => p === undefined || f(p, use);
    // The path check first (review 7D opus-r3 S4): a search above a root, or above a folder the
    // exceptions leave out (`plugins/data/`), walks into it; a path in a root outside its exceptions.
    if (use === "search" && views.some(above)) return "home";
    if (use === "search" && views.some(aboveGuard)) return "protected";
    // Every spelling inside a root must be excepted, not only the kernel path (review 7D codexo-3
    // B1): a guarded name (`.credentials.json`) that is a link into `skills/` is refused by its name.
    if (views.some(inHome) && !(excepted(s.real, use) && ok(s.walked, excepted) && views.every((v) => !inHome(v) || excepted(v, use)))) {
      return excepted(s.cli, use) && !excepted(s.real, use) ? "linkOut" : "home";
    }
    if (views.some(inGuard) && !(guardExcepted(s.real, use) && ok(s.walked, guardExcepted))) return "protected";
    // A write never lands in a walked folder (reviews 7D codexo-6 S2, codexo-8 S1): not inside a
    // whole one, not a new entry at a top-level one's top, not inside a subfolder the listing walks.
    if (use === "write" && views.some((v) => growsListed(v))) return "home";
    // Every `.git` and every credential file name under a CLI home, at any depth, read exceptions
    // included (review 7D codexo-8 B1); a search inside a home over a folder holding one.
    if (views.some(namedSecret)) return "home";
    if (use === "search" && views.some(inHome)) {
      const v = scanForNames(s.real, env);
      if (v !== false) return v;
    }
    // Then identities: a hardlink alias of a secret is refused even inside a read exception (a skill
    // file), and a search whose folder holds one, at any depth. Confined, only inside the home
    // (`identityWithin`, point 3c): elsewhere the OS and the agent's own shell read alike.
    const scope = rule.identityWithin;
    const inScope = (p: string) => scope === undefined || scope.some((r) => within(p, r, env));
    // A secret's symlink target, whatever its link count, before any exception (review 7D codexo-3
    // B1): the file itself, or a search above it.
    // An inventory that may have missed a secret fails every in-scope decision closed (point 3d).
    if (ids().incomplete.length > 0 && views.some(inScope)) return "incomplete";
    const targets = [...ids().targets].filter(inScope);
    if (targets.some((t) => views.some((v) => within(v, t, env) || (use === "search" && within(t, v, env))))) return "aliased";
    for (const v of views) {
      if (!inScope(v)) continue;
      const a = aliasOf(ids(), env, v);
      if (a !== false) return a;
    }
    if (use === "search" && inScope(s.real) && guards(ids())) {
      const a = scanForAlias(s.real, ids(), env);
      if (a !== false) return a;
    }
    return false;
  };
  let searchBase: string | undefined = SEARCHES_CWD.has(tool) ? cwd : undefined;
  for (const [key, use] of Object.entries(fields)) {
    const v = field(input, key);
    if (v === undefined || v === null) continue;
    if (use === "url") {
      if (typeof v !== "string" || !/^https?:\/\//i.test(v.trim())) return "scheme";
      continue;
    }
    const s = spell(v, cwd, rule.home, env);
    const verdict = judge(s, use);
    if (verdict !== false) return verdict;
    if (use === "search") searchBase = s!.cli;
  }
  if (searchBase !== undefined) {
    const verdict = judge(spell(searchBase, cwd, rule.home, env), "search");
    if (verdict !== false) return verdict;
  }
  if (tool === "Glob") {
    const pattern = field(input, "pattern");
    if (pattern !== undefined) {
      if (typeof pattern !== "string") return "unresolvable";
      const verdict = judge(globRoot(pattern, searchBase ?? cwd, cwd, rule.home, env), "search");
      if (verdict !== false) return verdict;
    }
  }
  return false;
}

/** `cliHomeVerdict` as a yes or no. */
export function cliHomeDenied(rule: CliHomeRule, workspace: string, tool: string, input: unknown, platform: NodeJS.Platform | PathEnv = process.platform): boolean {
  return cliHomeVerdict(rule, workspace, tool, input, platform) !== false;
}

/**
 * The plan/Q3a write check (`permissions.ts`): whether `raw`, as the CLI opens it, lies inside
 * `workspace` (its real path), and with `resolved` by its kernel path too; false where it does not
 * normalise (`spell`).
 */
export function insideAsOpened(workspace: string, raw: unknown, home: string | undefined, resolved: boolean, platform: NodeJS.Platform | PathEnv = process.platform): boolean {
  const env = envOf(platform);
  let cwd: string;
  try {
    cwd = env.realpath(workspace);
  } catch {
    // A workspace that cannot be resolved: textually as written, never by its kernel path.
    if (resolved) return false;
    cwd = workspace;
  }
  const s = spell(raw, cwd, home, env);
  return s !== null && within(s.cli, cwd, env) && (!resolved || (within(s.real, cwd, env) && (s.walked === undefined || within(s.walked, cwd, env))));
}
