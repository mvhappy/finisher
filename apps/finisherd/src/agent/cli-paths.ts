// The one guard on the paths a CLI's own file tools name (spec §7.4, §8.6.2; plan 7D Task 19;
// owner decision 2026-11-15: Claude Code keeps its own file tools, and until the sandbox profile
// is validated the CLI's home is guarded by this check, not by the OS). It replaced the
// bypass-by-bypass fixes of reviews 7D-1 and 7D-2 with one design:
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
//    component).
// 3. **Containment both ways** (`cliHomeDenied`): a target inside a root of the CLI's home is
//    denied, by its CLI spelling and by its kernel path; a search or list root (Glob's and Grep's
//    `path`, LS's, Glob's own pattern root) that is an **ancestor** of a root is denied too
//    (`rg --hidden` walks into it). A Glob pattern's root is its literal prefix (resolved against
//    its base); one with `..` at or after its first wildcard segment can reach anywhere and is
//    denied. The explicit exceptions (`CliHomeRule.read`: `skills/`, `plugins/`,
//    `projects/<encoded workspace>/`; `.write`: that folder's `memory/`) are an allow-list
//    applied **after** resolution, to the kernel path only.
// 4. Comparisons fold case on macOS and Windows and, on macOS, Unicode to NFC (APFS opens either).
// The plan/Q3a write checks use the same normalisation (`insideAsOpened`).
// **What remains** (spec §8.6.3, §8.6.4): a link swapped between this decision and the CLI's
// open (a TOCTOU race); under `unconfined: "cli"` (O5) the agent's confined shell is no longer
// asked for each command, so it may plant or swap a workspace link unasked. Narrow: Finisher's
// shell has no `readOnlyHint`, so the CLI runs it serially, and the launcher kills its
// descendants when the command ends.
// Only `realpath`/`lstat` are called (never an open or a read): `test/support/cli-home-spy.ts`.
import { lstatSync, realpathSync } from "node:fs";
import { posix, win32 } from "node:path";
import type { CliHomeRule } from "./cli-home.ts";

/** The longest path a request may name, raw or normalised (Linux's `PATH_MAX`; the CLI's `KT` limit). */
export const PATH_MAX = 4096;

const pathOf = (platform: NodeJS.Platform) => (platform === "win32" ? win32 : posix);

/**
 * 2.1.321's `P(e, r)` (module docs, point 1) against `cwd` with `homedir()` = `home`: the path
 * the CLI opens, or null where `P` throws (a NUL byte).
 */
export function cliResolve(raw: string, cwd: string, home: string, platform: NodeJS.Platform = process.platform): string | null {
  if (raw.includes("\0")) return null;
  const path = pathOf(platform);
  const n = raw.trim();
  if (n === "") return path.normalize(cwd);
  if (n === "~") return home;
  if (n.startsWith("~/")) return path.join(home, n.slice(2));
  // `q7`: `o + ":" + (s || "\\").replaceAll("/", "\\")` with `s = e.slice(2)`.
  const o = platform === "win32" && /^\/[a-z]\//i.test(n) ? `${n[1]!.toUpperCase()}:${(n.slice(2) || "\\").replaceAll("/", "\\")}` : n;
  if (path.isAbsolute(o)) return path.normalize(o);
  return path.resolve(cwd, o);
}

/** A spelling that looks like the home but that the CLI does not expand (module docs, point 2). */
export function homeLike(trimmed: string): boolean {
  return /^(\$\{?HOME\}?|%(USERPROFILE|HOMEPATH|HOMEDRIVE|HOME)%|~(?!\/|$))/i.test(trimmed);
}

/**
 * The kernel's view of `p` (absolute, already normalised): the `realpath` of its longest existing
 * prefix, the rest as written; null where it cannot be resolved (module docs, point 2): any error
 * but a missing component, or a component that exists only as a dangling link.
 */
export function kernelPath(p: string, platform: NodeJS.Platform = process.platform): string | null {
  const path = pathOf(platform);
  const rest: string[] = [];
  let cur = p;
  for (;;) {
    try {
      const real = realpathSync.native(cur);
      return rest.length === 0 ? real : path.join(real, ...rest.reverse());
    } catch (e) {
      if ((e as { code?: unknown }).code !== "ENOENT") return null;
      try {
        lstatSync(cur);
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
export function kernelWalk(text: string, cwd: string, platform: NodeJS.Platform = process.platform): string | null {
  const path = pathOf(platform);
  try {
    const rootLen = path.isAbsolute(text) ? path.parse(text).root.length : 0;
    let cur = realpathSync.native(rootLen > 0 ? text.slice(0, rootLen) : cwd);
    let missing = false;
    for (const c of text.slice(rootLen).split(platform === "win32" ? /[\\/]+/ : /\/+/)) {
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
        link = lstatSync(next).isSymbolicLink();
      } catch (e) {
        if ((e as { code?: unknown }).code !== "ENOENT") return null;
        missing = true;
        cur = next;
        continue;
      }
      cur = link ? realpathSync.native(next) : next;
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

/**
 * The platform whose path functions resolve against this host's file system: `platform` where
 * it is this host's family (always, outside tests that stub it for folding), else the host's.
 */
const hostOf = (platform: NodeJS.Platform): NodeJS.Platform => ((platform === "win32") === (process.platform === "win32") ? platform : process.platform);

/** `raw` normalised (module docs, points 1 and 2), or null: deny. `home` is the CLI process's `HOME`, if known. */
export function spell(raw: unknown, cwd: string, home: string | undefined, platform: NodeJS.Platform = process.platform): Spelled | null {
  if (typeof raw !== "string" || raw.length > PATH_MAX) return null;
  const t = raw.trim();
  if (homeLike(t) || (home === undefined && (t === "~" || t.startsWith("~/")))) return null;
  const host = hostOf(platform);
  const cli = cliResolve(raw, cwd, home ?? "", host);
  if (cli === null || cli.length > PATH_MAX) return null;
  const real = kernelPath(cli, host);
  if (real === null) return null;
  // The text as written (trimmed, `~` expanded), walked by the kernel where it holds `..`.
  const text = t === "~" ? (home ?? "") : t.startsWith("~/") ? pathOf(host).join(home ?? "", t.slice(2)) : t;
  if (!/(^|[\\/])\.\.([\\/]|$)/.test(text)) return { cli, real };
  const walked = kernelWalk(text, cwd, host);
  return walked === null ? null : { cli, real, walked };
}

const fold = (platform: NodeJS.Platform) =>
  platform === "darwin" ? (x: string) => x.normalize("NFC").toLowerCase() : platform === "win32" ? (x: string) => x.toLowerCase() : (x: string) => x;

/** `p` is `dir` or inside it, both absolute (folded as `fold`; this host's path functions). */
export function within(p: string, dir: string, platform: NodeJS.Platform = process.platform): boolean {
  const path = pathOf(hostOf(platform));
  const f = fold(platform);
  const rel = path.relative(f(dir), f(p));
  return rel === "" || (!rel.startsWith("..") && !path.isAbsolute(rel));
}

/** The workspace as the CLI's cwd: its real path (the sandbox starts the CLI there), else as written. */
export function realCwd(workspace: string): string {
  try {
    return realpathSync.native(workspace);
  } catch {
    return workspace;
  }
}

/** How a guarded tool uses each of its path fields. */
type Use = "read" | "write" | "search";

/** The guarded tools (`permissions.ts` `CLI_HOME_TOOLS`) and their fields (module docs, point 3). */
const FIELDS: Readonly<Record<string, Readonly<Record<string, Use>>>> = {
  Read: { file_path: "read" },
  Edit: { file_path: "write" },
  Write: { file_path: "write" },
  MultiEdit: { file_path: "write" },
  NotebookEdit: { notebook_path: "write" },
  Glob: { path: "search" },
  Grep: { path: "search" },
  LS: { path: "search" },
};

/** The tools whose search root defaults to the cwd (Glob's and Grep's `getPath`). */
const SEARCHES_CWD = new Set(["Glob", "Grep"]);

/** Whether a guarded `tool`'s path fields are in this module's table. */
export const guarded = (tool: string): boolean => Object.hasOwn(FIELDS, tool);

const field = (input: unknown, key: string): unknown => (input !== null && typeof input === "object" && !Array.isArray(input) ? (input as Record<string, unknown>)[key] : undefined);

/**
 * A Glob pattern's root (module docs, point 3): its literal prefix (the segments before the first
 * wildcard segment), absolute or resolved against `base`, spelled as a path; null where it
 * cannot be bounded (`..` at or after a wildcard segment, a NUL) or does not normalise: deny.
 */
function globRoot(pattern: string, base: string, cwd: string, home: string | undefined, platform: NodeJS.Platform): Spelled | null {
  const t = pattern.trim();
  if (t === "") return spell(base, cwd, home, platform);
  const segments = t.split(hostOf(platform) === "win32" ? /[\\/]+/ : /\/+/);
  const first = segments.findIndex((s) => /[*?[\]{}]/.test(s));
  if (first >= 0 && segments.slice(first).some((s) => s.includes(".."))) return null;
  const literal = first < 0 ? t : segments.slice(0, first).join("/") || (t.startsWith("/") ? "/" : ".");
  const path = pathOf(hostOf(platform));
  // A pattern starting with the home's spelling is read as the home (fail closed, `spell`).
  if (path.isAbsolute(literal) || literal === "~" || literal.startsWith("~") || homeLike(literal)) return spell(literal, cwd, home, platform);
  return spell(path.join(base, literal), cwd, home, platform);
}

/**
 * Whether the request of guarded `tool` with `input` reaches the CLI's home outside its
 * exceptions (module docs, point 3): every path field and Glob's pattern, normalised once.
 */
export function cliHomeDenied(rule: CliHomeRule, workspace: string, tool: string, input: unknown, platform: NodeJS.Platform = process.platform): boolean {
  const fields = FIELDS[tool];
  if (fields === undefined) return false;
  const cwd = realCwd(workspace);
  const inHome = (p: string) => rule.roots.some((r) => within(p, r, platform));
  const above = (p: string) => rule.roots.some((r) => within(r, p, platform));
  const excepted = (real: string, use: Use) => (use === "write" ? rule.write : [...rule.read, ...rule.write]).some((a) => within(real, a, platform));
  const denies = (s: Spelled | null, use: Use) => {
    if (s === null) return true;
    const views = s.walked === undefined ? [s.cli, s.real] : [s.cli, s.real, s.walked];
    if (use === "search" && views.some(above)) return true;
    return views.some(inHome) && !(excepted(s.real, use) && (s.walked === undefined || excepted(s.walked, use)));
  };
  let searchBase: string | undefined = SEARCHES_CWD.has(tool) ? cwd : undefined;
  for (const [key, use] of Object.entries(fields)) {
    const v = field(input, key);
    if (v === undefined || v === null) continue;
    const s = spell(v, cwd, rule.home, platform);
    if (denies(s, use)) return true;
    if (use === "search") searchBase = s!.cli;
  }
  if (searchBase !== undefined && denies(spell(searchBase, cwd, rule.home, platform), "search")) return true;
  if (tool === "Glob") {
    const pattern = field(input, "pattern");
    if (pattern !== undefined && (typeof pattern !== "string" || denies(globRoot(pattern, searchBase ?? cwd, cwd, rule.home, platform), "search"))) return true;
  }
  return false;
}

/**
 * The plan/Q3a write check (`permissions.ts`): whether `raw`, as the CLI opens it, lies inside
 * `workspace` (its real path), and with `resolved` by its kernel path too; false where it does not
 * normalise (`spell`).
 */
export function insideAsOpened(workspace: string, raw: unknown, home: string | undefined, resolved: boolean, platform: NodeJS.Platform = process.platform): boolean {
  let cwd: string;
  try {
    cwd = realpathSync.native(workspace);
  } catch {
    // A workspace that cannot be resolved: textually as written, never by its kernel path.
    if (resolved) return false;
    cwd = workspace;
  }
  const s = spell(raw, cwd, home, platform);
  return s !== null && within(s.cli, cwd, platform) && (!resolved || (within(s.real, cwd, platform) && (s.walked === undefined || within(s.walked, cwd, platform))));
}
