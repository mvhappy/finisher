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
//    (`:` past the drive: `::$DATA`, `:stream`) and 8.3 short names (`~<digit>`); a Glob
//    pattern in any of those forms (`globRootText`). A path rooted with no drive (`\`, `/x`) is
//    on the CLI cwd's drive or share, never finisherd's (#228), and refused where that cwd has
//    neither (`cwdDevice`: a `\\?\` or `\\.\` cwd). **On a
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
// The plan/Q3a write checks use the same normalisation (`insideAsOpened`). Both judge against the
// workspace captured at sandbox open (`session-workspace.ts`, #374): its real path is the CLI's
// cwd, never resolved again; only a request with no sandbox resolves its spelling per request.
// Path and file-system
// functions are injectable (`PathEnv`), so the Windows and macOS branches are tested on Linux.
// **What remains** (spec §8.6.3, §8.6.4): a link swapped between this decision and the CLI's
// open (a TOCTOU race); under `unconfined: "cli"` (O5) the agent's confined shell is no longer
// asked for each command, so it may plant or swap a workspace link unasked. Narrow: Finisher's
// shell has no `readOnlyHint`, so the CLI runs it serially, and the launcher kills its
// descendants when the command ends.
// Only `realpath`/`lstat` are called (never an open or a read): `test/support/cli-home-spy.ts`.
// **Off the event loop** (#288): everything here is synchronous and runs unchanged in the path
// worker (`path-worker.ts`, `path-job.ts`), which `permissions.ts` asks for this guard, its
// `inventoryWritable` folder and `insideAsOpened`, with a 1 s deadline that denies (a slow but
// alive home is denied rather than allowed slowly); a test's `PathEnv` runs it in-process.
import { type PlatformPath, posix, win32 } from "node:path";
import { envOf, foldFor, hostEnv, kernelPath, kernelWalk, oneCheck, withoutShared, type PathEnv, perProcess, throughPerProcess, traversal } from "./cli-kernel.ts";
import { aliasOf, type FileId, foldOf, guards, type Inventory, inventory, scanForAlias, scanForNames } from "./cli-inventory.ts";
import { rebase, searchCrossing } from "./cli-identity.ts";
import { byName, credentialComponent } from "./cli-secrets.ts";
import { overlapOf } from "./cli-overlap-core.ts";
import { pathForPlatform as pathOf } from "./platform-path.ts";
import type { CliHomeRule } from "./cli-home.ts";
import type { ScanDir } from "./cli-home-rule.ts";
import { workspaceCwd, type WorkspaceOf } from "./session-workspace.ts";

/** The longest path a request may name, raw or normalised (Linux's `PATH_MAX`; the CLI's `KT` limit). */
export const PATH_MAX = 4096;

export { hostEnv, kernelPath, kernelWalk, type PathEnv, perProcess, throughPerProcess, traversal } from "./cli-kernel.ts";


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
  if (path.isAbsolute(o)) return typeof cwdDevice(o, cwd, env) === "string" ? path.resolve(cwd, o) : path.normalize(o);
  return path.resolve(cwd, o);
}

/**
 * Windows: the drive (`C:`) or share (`\\srv\share`) of the CLI's cwd when `o` is rooted with no
 * drive (`\x`, `/`), where the kernel opens it in the CLI, not on finisherd's drive (#228: `/` from
 * a workspace on `C:` was judged on `D:\` in CI); undefined where `o` is not so rooted; **null**
 * where the cwd has neither (a `\\?\` or `\\.\` cwd): unknown, so `spell` refuses it.
 */
function cwdDevice(o: string, cwd: string, env: { readonly platform: NodeJS.Platform; readonly path: PlatformPath }): string | null | undefined {
  if (env.platform !== "win32" || !/^[\\/](?![\\/])/.test(o)) return undefined;
  const device = env.path.parse(cwd).root.replace(/[\\/]+$/, "");
  return /^(?:[A-Za-z]:|[\\/]{2}(?![?.](?:[\\/]|$))[^\\/]+[\\/]+[^\\/]+)$/.test(device) ? device : null;
}

/**
 * Windows: `text` (trimmed, `~` expanded) on the drive or share `cliResolve` opens it on (`q7`'s
 * `/x/`, `cwdDevice`), its `..` kept for the kernel's walk; elsewhere, or with no device, as written.
 */
function onCliDevice(text: string, cwd: string, env: PathEnv): string {
  if (env.platform !== "win32") return text;
  if (/^\/[a-z]\//i.test(text)) return `${text[1]!.toUpperCase()}:${text.slice(2).replaceAll("/", "\\")}`;
  const device = cwdDevice(text, cwd, env);
  return typeof device === "string" ? `${device}\\${text.slice(1)}` : text;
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

/** A path as the CLI opens it and as the kernel will resolve it (and walk its text, with `..`). */
export interface Spelled {
  readonly cli: string;
  readonly real: string;
  readonly walked?: string;
}

/**
 * Whether `spell` refuses `raw` before it touches the file system (module docs, point 2): too
 * long, a home-like spelling, `~` with no home, a Windows spelling refused outright, an odd case
 * fold. Pure.
 */
function refusedUnread(raw: string, home: string | undefined, env: { readonly platform: NodeJS.Platform }): boolean {
  if (raw.length > PATH_MAX) return true;
  const t = raw.trim();
  if (homeLike(t) || (home === undefined && (t === "~" || t.startsWith("~/")))) return true;
  if (env.platform === "win32" && windowsRefused(t)) return true;
  return caseInsensitive(env.platform) && foldsOddly(t);
}

/** `raw` normalised (module docs, points 1 and 2), or null: deny. `home` is the CLI process's `HOME`, if known. */
export function spell(raw: unknown, cwd: string, home: string | undefined, platform: NodeJS.Platform | PathEnv = process.platform): Spelled | null {
  const env = envOf(platform);
  if (typeof raw !== "string" || refusedUnread(raw, home, env)) return null;
  const t = raw.trim();
  // Windows: a rooted path with no drive from a cwd whose device cannot be told (`cwdDevice`).
  if (cwdDevice(t, cwd, env) === null) return null;
  const cli = cliResolve(raw, cwd, home ?? "", env);
  if (cli === null || cli.length > PATH_MAX) return null;
  // Per-process paths resolve in the CLI, not here (module docs, point 2): anywhere on the kernel's
  // walk, a link target's `..` applied after the links before it (review 7D codexo-10 A).
  if (throughPerProcess(cli, env) !== false) return null;
  if (env.platform !== "win32") {
    const walk = traversal(cli, env);
    if (walk === null || walk.some((p) => perProcess(p, env))) return null;
  }
  const real = kernelPath(cli, env);
  if (real === null) return null;
  // The text as written (trimmed, `~` expanded), walked by the kernel where it holds `..`.
  // Windows: on the drive or share the CLI opens it on, not finisherd's own (`onCliDevice`).
  const text = onCliDevice(t === "~" ? (home ?? "") : t.startsWith("~/") ? env.path.join(home ?? "", t.slice(2)) : t, cwd, env);
  if (!/(^|[\\/])\.\.([\\/]|$)/.test(text)) return { cli, real };
  if (env.platform !== "win32" && throughPerProcess(env.path.isAbsolute(text) ? text : `${cwd}/${text}`, env) !== false) return null;
  const walked = kernelWalk(text, cwd, env);
  return walked === null ? null : { cli, real, walked };
}

const fold = foldFor;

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

/** A workspace spelling as the CLI's cwd, resolved now: its real path, else as written (no captured workspace, `session-workspace.ts`). */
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

/** Codex's patch tool: every path of its `changes` is a write (`patchPaths`, #479). */
const PATCH_TOOL = "apply_patch";

/**
 * Every path of a Codex patch (`changes[].path`, `kind.move_path`); null when it names none, or
 * one that `spell` would read otherwise than Codex does (review #479 B1). Codex 0.167.0 takes a
 * patch path as written, resolved against the thread's cwd: it trims nothing (a trailing U+FEFF
 * or space stays in the name) and expands no `~`. `spell` follows Claude Code's `P` (`trim()`,
 * `~`), so such a path would be judged under another name than the one written: every caller (the
 * guard, the plan check, the path rules) denies a null. (`P`'s Windows `/x/` to `X:\` mapping is
 * not refused here: Windows sessions run direct, stream W1's.)
 */
export function patchPaths(input: unknown): unknown[] | null {
  const changes = field(input, "changes");
  if (!Array.isArray(changes) || changes.length === 0) return null;
  const out: unknown[] = [];
  for (const c of changes) {
    out.push(field(c, "path"));
    const move = field(field(c, "kind"), "move_path");
    if (move !== undefined && move !== null) out.push(move);
  }
  return out.every(asCodexWrites) ? out : null;
}

/** A patch path `spell` reads as Codex does (`patchPaths`); anything else (not text included) is false. */
const asCodexWrites = (v: unknown): boolean => typeof v === "string" && v !== "" && v === v.trim() && !v.startsWith("~");

/** The tools whose search root defaults to the cwd (Glob's and Grep's `getPath`). */
const SEARCHES_CWD = new Set(["Glob", "Grep"]);

/** The input fields the guard reads of `tool` (its table's; Glob's `pattern` and the patch's `changes` aside). */
export const guardFields = (tool: string): readonly string[] => Object.keys(FIELDS[tool] ?? {});

/** Whether `tool`'s fields are in this module's table. */
export const guarded = (tool: string): boolean => Object.hasOwn(FIELDS, tool) || tool === PATCH_TOOL;

const field = (input: unknown, key: string): unknown => (input !== null && typeof input === "object" && !Array.isArray(input) ? (input as Record<string, unknown>)[key] : undefined);

/**
 * A Glob pattern's root (module docs, point 3): its literal prefix (the segments before the first
 * wildcard segment), absolute or resolved against `base`, spelled as a path; null where it
 * cannot be bounded (`..` at or after a wildcard segment, a NUL) or does not normalise: deny.
 */
export function globRoot(pattern: string, base: string, cwd: string, home: string | undefined, env: PathEnv): Spelled | null {
  const text = globRootText(pattern, base, env);
  return text === null ? null : spell(text, cwd, home, env);
}

/**
 * The exact text `globRoot` spells (module docs, point 3), with no file system call: the
 * pattern's literal root joined to `base`, or the literal itself when absolute or home-like;
 * null where it cannot be bounded.
 */
function globRootText(pattern: string, base: string, env: { readonly platform: NodeJS.Platform; readonly path: PlatformPath }): string | null {
  const t = pattern.trim();
  if (t === "") return base;
  const win = env.platform === "win32";
  // Windows (#228): a UNC, device (`\\?\`: no wildcard) or drive-relative (`C:*`) pattern is spelled
  // whole, which `spell` refuses: split, it would lose its root and judge another folder.
  if (win && (/^[\\/]{2}/.test(t) || /^[A-Za-z]:(?![\\/])/.test(t))) return t;
  const rooted = win ? /^[\\/]/.test(t) : t.startsWith("/");
  const segments = t.split(win ? /[\\/]+/ : /\/+/);
  const first = segments.findIndex((s) => /[*?[\]{}]/.test(s));
  if (first >= 0 && segments.slice(first).some((s) => s.includes(".."))) return null;
  // No wildcard (review 7D opt2 S1): 2.1.321's `xar` searches `dirname` with the basename as a
  // slash-free glob that matches at any depth, so the search root is `dirname`, not the whole path.
  // Windows: a pattern rooted by `\` is rooted as one by `/` (`\**\auth.json` searches the drive's root).
  const literal = first < 0 ? env.path.dirname(t) || (rooted ? "/" : ".") : segments.slice(0, first).join("/") || (rooted ? "/" : ".");
  // A pattern starting with the home's spelling is read as the home (fail closed, `spell`).
  if (env.path.isAbsolute(literal) || literal.startsWith("~") || homeLike(literal)) return literal;
  return env.path.join(base, literal);
}

/** Why a request is denied (`cliHomeVerdict`), or false. */
export type CliHomeVerdict = false | "home" | "protected" | "linkOut" | "unresolvable" | "scheme" | "aliased" | "incomplete" | "unscannable" | "inventoryWritable" | "drift";

/**
 * Whether the request of guarded `tool` with `input` reaches a guarded root outside its
 * exceptions (module docs, points 3 and 4), and why: every field and Glob's pattern, normalised once.
 */
export function cliHomeVerdict(rule: CliHomeRule, workspace: WorkspaceOf, tool: string, input: unknown, platform: NodeJS.Platform | PathEnv = process.platform): CliHomeVerdict {
  // Every error path denies; nothing throws out of the guard (review 7D codexo-6 S3).
  try {
    return verdictOf(rule, workspace, tool, input, platform);
  } catch {
    return "unresolvable";
  }
}

function verdictOf(rule: CliHomeRule, workspace: WorkspaceOf, tool: string, input: unknown, platform: NodeJS.Platform | PathEnv): CliHomeVerdict {
  // Codex's `apply_patch` (#479): each change's `path` and `move_path` is a write; a patch that
  // names none, or a change without a path, does not normalise.
  const patch = tool === PATCH_TOOL ? patchPaths(input) : undefined;
  if (patch === null || patch?.some((v) => v === undefined || v === null)) return "unresolvable";
  const fields = FIELDS[tool];
  if (fields === undefined && patch === undefined) return false;
  const env = oneCheck(envOf(platform));
  // The captured real path; with no sandbox, the spelling resolved now (`session-workspace.ts`).
  const cwd = typeof workspace === "string" ? realCwd(workspace, env) : workspace.real;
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
  // where its home classifies subfolders, every subfolder but the path-only ones (a nested entry's
  // subfolder judged as a top-level listing of its own, #793).
  const growsTop = (d: Pick<ScanDir, "dir" | "pathOnly" | "nested">, v: string): boolean => {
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
    if (d.pathOnly === undefined || d.pathOnly.map(f).includes(f(first))) return false;
    const n = Object.entries(d.nested ?? {}).find(([k]) => f(k) === f(first))?.[1];
    return n === undefined || growsTop({ dir: env.path.join(d.dir, first), ...n }, v);
  };
  const growsListed = (v: string) => listed.some((d) => within(v, d.dir, env) && (d.top !== true || growsTop(d, v)));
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
    // A path whose walk passes through a CLI home on its way (Windows PC run at a5ca841a: a workspace
    // link into `~/.claude`, then `skills/<x>` linked into the user's dotfiles). Inside the home it
    // must stay on the way to an exception it lands in: a write through `skills/` (read-only) is
    // refused, and a walk that leaves the home again from an exception is `linkOut`.
    const passes = [s.cli, ...(s.walked === undefined ? [] : [s.walked])].map((t) => traversal(t, env));
    if (passes.some((p) => p === null)) return "unresolvable";
    const inside = passes.flatMap((p) => p!.filter(inHome));
    if (inside.length > 0 && !(excepted(s.real, use) && inside.every((p) => excepted(p, use) || within(s.real, p, env)))) {
      return inside.some((p) => excepted(p, "read")) && use !== "write" ? "linkOut" : "home";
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
    // An inventory source where a session can write refuses every in-scope decision by name, before
    // any `incomplete` (review 7D codexo-13): it must not poison the inventory silently.
    if ((rule.writableNow !== undefined || rule.writable !== undefined) && views.some(inScope)) {
      let writable: readonly string[];
      try {
        writable = rule.writableNow?.() ?? rule.writable ?? [];
      } catch {
        // The writable roots could not be enumerated in full (`workspaceUnlisted`, review 7D
        // codexo-15 S2): never a partial list taken as complete.
        return "incomplete";
      }
      if (overlapOf(ids(), writable, env, true) !== undefined) return "inventoryWritable";
    }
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
  // Identity first (owner, 2026-11-16; `cli-identity.ts`): a request whose path meets a protected
  // folder by identity — a bind mount, a firmlink, any other spelling — is judged at that folder's
  // own path too, so the read exceptions stay allowed and everything else is refused by any name;
  // an identity on the way that cannot be read refuses it.
  // As written first: what the path rules refuse needs no identity (nothing under a home is listed
  // for it, review 7D opus-r3 S4); what they allow is judged again at its protected folder's path.
  const judgeAll = (s: Spelled | null, use: Use): CliHomeVerdict => {
    const first = judge(s, use);
    if (first !== false || s === null) return first;
    const v = rebased(s, use);
    if (v !== false || use !== "search") return v;
    // A search crosses every mount in its tree (review 7D codexo-16 A1); one answer per root a check.
    let c = crossings.get(s.real);
    if (c === undefined) {
      const inv = ids();
      crossings.set(s.real, (c = searchCrossing(s.real, inv.folders, (key) => inv.ids.has(key), env)));
    }
    return c;
  };
  const crossings = new Map<string, CliHomeVerdict>();
  const rebased = (s: Spelled, use: Use): CliHomeVerdict => {
    const folders = ids().folders;
    const views = [s.cli, s.real, ...(s.walked === undefined ? [] : [s.walked])].map((v) => rebase(v, folders, env));
    if (views.some((v) => v === "error")) return "unscannable";
    const [cli, real, walked] = views as string[];
    if (cli === s.cli && real === s.real && walked === s.walked) return false;
    return judge({ ...s, cli: cli!, real: real!, ...(walked === undefined ? {} : { walked }) }, use);
  };
  // Each allowed spelling, with how to spell it again (`settled`, below).
  const allowed: { readonly s: Spelled; readonly again: (on: PathEnv, at: string) => Spelled | null }[] = [];
  const judged = (s: Spelled | null, use: Use, again: (on: PathEnv, at: string) => Spelled | null): CliHomeVerdict => {
    const v = judgeAll(s, use);
    if (v === false && s !== null) allowed.push({ s, again });
    return v;
  };
  let searchBase: string | undefined = SEARCHES_CWD.has(tool) ? cwd : undefined;
  const named: readonly (readonly [unknown, Use])[] = patch !== undefined ? patch.map((v) => [v, "write"] as const) : Object.entries(fields!).map(([key, use]) => [field(input, key), use] as const);
  for (const [v, use] of named) {
    if (v === undefined || v === null) continue;
    if (use === "url") {
      if (typeof v !== "string" || !/^https?:\/\//i.test(v.trim())) return "scheme";
      continue;
    }
    const s = spell(v, cwd, rule.home, env);
    const verdict = judged(s, use, (on, at) => spell(v, at, rule.home, on));
    if (verdict !== false) return verdict;
    if (use === "search") searchBase = s!.cli;
  }
  if (searchBase !== undefined) {
    const base = searchBase;
    const verdict = judged(spell(base, cwd, rule.home, env), "search", (on, at) => spell(base, at, rule.home, on));
    if (verdict !== false) return verdict;
  }
  if (tool === "Glob") {
    const pattern = field(input, "pattern");
    if (pattern !== undefined) {
      if (typeof pattern !== "string") return "unresolvable";
      const base = searchBase;
      const verdict = judged(globRoot(pattern, base ?? cwd, cwd, rule.home, env), "search", (on, at) => globRoot(pattern, base ?? at, at, rule.home, on));
      if (verdict !== false) return verdict;
    }
  }
  // Fresh metadata, read once per path within the pass (never the decision's shared answers).
  return settled(allowed, workspace, cwd, oneCheck(withoutShared(envOf(platform))), env) ? false : "drift";
}

/**
 * Before an allow (review 7D codexo-15 S1): each allowed request path spelled and walked again on
 * fresh metadata — `realpath`, `lstat` and `readlink` read anew, never the check's shared answers
 * (`oneCheck`, which serve the inventory) — and compared with what the decision judged; any
 * difference (a folder on the way swapped for a link while the check ran) refuses it (`drift`).
 * Only the request's own components are read again, not the inventory. A captured workspace is
 * not: a retargeted `<project>/workspace` link does not move the CLI's cwd (#374), so it is no
 * drift. A workspace resolved per request (no sandbox) is resolved afresh too, and a different
 * answer is drift. A swap after this point stays the race of spec §8.6.4 trade-off 8.
 */
function settled(allowed: readonly { readonly s: Spelled; readonly again: (on: PathEnv, at: string) => Spelled | null }[], workspace: WorkspaceOf, cwd: string, fresh: PathEnv, shared: PathEnv): boolean {
  if (allowed.length === 0) return true;
  const at = typeof workspace === "string" ? realCwd(workspace, fresh) : cwd;
  if (at !== cwd) return false;
  const same = (a: readonly string[] | null, b: readonly string[] | null) => a !== null && b !== null && a.length === b.length && a.every((x, i) => x === b[i]);
  for (const { s, again } of allowed) {
    const t = again(fresh, at);
    if (t === null || t.cli !== s.cli || t.real !== s.real || t.walked !== s.walked) return false;
    for (const p of [s.cli, ...(s.walked === undefined ? [] : [s.walked])]) if (!same(traversal(p, fresh), traversal(p, shared))) return false;
  }
  return true;
}

/** `cliHomeVerdict` as a yes or no. */
export function cliHomeDenied(rule: CliHomeRule, workspace: WorkspaceOf, tool: string, input: unknown, platform: NodeJS.Platform | PathEnv = process.platform): boolean {
  return cliHomeVerdict(rule, workspace, tool, input, platform) !== false;
}

/**
 * The plan/Q3a write check (`permissions.ts`): whether `raw`, as the CLI opens it, lies inside
 * `workspace` (its captured real path; with no sandbox, its spelling resolved now), and with
 * `resolved` by its kernel path too; false where it does not normalise (`spell`).
 */
export function insideAsOpened(workspace: WorkspaceOf, raw: unknown, home: string | undefined, resolved: boolean, platform: NodeJS.Platform | PathEnv = process.platform): boolean {
  const env = envOf(platform);
  const w = workspaceCwd(workspace, env);
  // A workspace that cannot be resolved: textually as written, never by its kernel path.
  if (!w.resolved && resolved) return false;
  const cwd = w.cwd;
  const s = spell(raw, cwd, home, env);
  return s !== null && within(s.cli, cwd, env) && (!resolved || (within(s.real, cwd, env) && (s.walked === undefined || within(s.walked, cwd, env))));
}
