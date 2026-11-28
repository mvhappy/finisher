// Where Claude Code's CLI is (plan 7D Decision 22; #874, the way T3 Code finds it). `detect.ts`
// runs what this finds; the sign-in commands print it.
//
// - **The setting** `agents.claudeCode.path`, when set, is the CLI: absolute (a leading `~/` is
//   the home's), else refused `relativePath`; nothing is searched.
// - **The login `PATH` first**, then the server's own entries it lacks (`mergePath`): `finisherd`
//   started by launchd, systemd or a desktop launcher has a bare `PATH`, the user's shell does
//   not. On POSIX it is the login shell's (`sandbox/login-path.ts`, the server's resolver); on
//   Windows, which has no login shell, the registry's Machine and User `Path` (read through
//   PowerShell, kept until detection's caches are cleared: a person's `agent.providers
//   {fresh: true}` or a settings change). A login `PATH` that fails or takes longer than
//   `LOGIN_WAIT_MS` is none: the server's own `PATH` is searched alone.
// - Only absolute entries are searched (a relative one names whatever folder the server runs in).
// - **Then the usual install folders** (`claudeFallbacks`).
// - On Windows only the native build (`claude.exe`) runs: an npm shim (`claude.cmd`, `.bat`,
//   `.ps1`) or a Node script needs a shell, and Node in the container hits `WINDOWS_NODE_PIPES`.
//   A shim whose own package holds the native build (`node_modules\@anthropic-ai\claude-code\bin\claude.exe`
//   beside it) is that build; any other shim is passed over for a native build later on `PATH` or
//   in a fallback folder, and refused `npmShim` ("install the native build") when there is none.
import { execFile } from "node:child_process";
import { accessSync, constants, statSync } from "node:fs";
import { homedir } from "node:os";
import { posix, win32 } from "node:path";
import { finError } from "../../errors.ts";
import { INTERACTIVE_TIMEOUT_MS, mergePath } from "../../sandbox/login-path.ts";
import { expandHome } from "../settings.ts";

/** How long the search waits for the login `PATH` (the resolver's own limits are shorter). */
export const LOGIN_WAIT_MS = INTERACTIVE_TIMEOUT_MS + 5_000;
/** How long PowerShell may take to read the registry's `Path`. */
const REGISTRY_TIMEOUT_MS = 10_000;

export interface ResolveInput {
  /** `agents.claudeCode.path`. */
  readonly setting?: string | undefined;
  /** The `PATH` searched (the login `PATH` merged with the server's own). */
  readonly pathEnv?: string | undefined;
  readonly platform: NodeJS.Platform;
  /** Whether `p` is a file this account may run (tests: a fake file system). */
  readonly isFile?: (p: string) => boolean;
  /** The files tried after `PATH`, in order (`claudeFallbacks`; default none). */
  readonly fallbacks?: readonly string[];
  /** The home a leading `~/` of the setting names (default this account's). */
  readonly home?: string;
}

/** How the server looks beyond its own `PATH` (`claudeSearch`). */
export interface ClaudeSearch {
  /** The login `PATH`, searched first; absent, a failure or `undefined`: none. */
  readonly loginPath?: () => Promise<string | undefined>;
  /** How long it is waited for (default `LOGIN_WAIT_MS`). */
  readonly loginWaitMs?: number;
  /** The files tried after `PATH`. */
  readonly fallbacks?: readonly string[];
  /** The home of a `~/` setting. */
  readonly home?: string;
}

const HARNESS = "claudeCode";
const NATIVE_FIX = "install the native build";
const INSTALL_FIX = "install Claude Code's native build, or set agents.claudeCode.path in settings.json to its absolute path";

const pathOf = (platform: NodeJS.Platform) => (platform === "win32" ? win32 : posix);

/** Absolute for `platform`; on Windows with a drive or a UNC share (a rooted `\x` depends on the current drive). */
function absolute(p: string, platform: NodeJS.Platform): boolean {
  return platform === "win32" ? /^[A-Za-z]:[\\/]/.test(p) || /^\\\\[^\\]/.test(p) : posix.isAbsolute(p);
}

export function defaultIsFile(platform: NodeJS.Platform): (p: string) => boolean {
  return (p) => {
    try {
      if (!statSync(p).isFile()) return false;
      if (platform !== "win32") accessSync(p, constants.X_OK);
      return true;
    } catch {
      return false;
    }
  };
}

export const notInstalled = (reason: string) => finError("PROVIDER_UNAVAILABLE", "Claude Code is not installed on this server", { harness: HARNESS, reason }, INSTALL_FIX);

const isNative = (p: string, platform: NodeJS.Platform) => platform !== "win32" || win32.extname(p).toLowerCase() === ".exe";

const npmShim = () =>
  finError("PROVIDER_UNAVAILABLE", "this Claude Code is an npm shim or a Node script, which Finisher cannot run in its sandbox", { harness: HARNESS, reason: "npmShim" }, NATIVE_FIX);

/** On Windows, what a `PATH` folder may hold under the name `claude`, in `PATHEXT`'s order. */
const WINDOWS_NAMES = ["claude.com", "claude.exe", "claude.bat", "claude.cmd", "claude.ps1", "claude.js"];
/** npm's shims, each beside its package's folder. */
const SHIMS = new Set([".cmd", ".bat", ".ps1"]);

/** Windows: the native build `found` stands for (itself, or a shim's package's), else `undefined`. */
function nativeOf(found: string, platform: NodeJS.Platform, isFile: (p: string) => boolean): string | undefined {
  if (isNative(found, platform)) return found;
  if (!SHIMS.has(win32.extname(found).toLowerCase())) return undefined;
  const exe = win32.join(win32.dirname(found), "node_modules", "@anthropic-ai", "claude-code", "bin", "claude.exe");
  return isFile(exe) ? exe : undefined;
}

/**
 * The CLI to run (module docs): `setting`, else the first native `claude` in the absolute entries
 * of `pathEnv`, else the first of `fallbacks`. Throws `PROVIDER_UNAVAILABLE`.
 */
export function resolveClaudePath(i: ResolveInput): string {
  const isFile = i.isFile ?? defaultIsFile(i.platform);
  const p = pathOf(i.platform);
  if (i.setting !== undefined) {
    const setting = expandHome(i.setting, i.home ?? homedir(), i.platform);
    if (!absolute(setting, i.platform)) {
      throw finError("PROVIDER_UNAVAILABLE", "agents.claudeCode.path must be an absolute path", { harness: HARNESS, reason: "relativePath" }, "set agents.claudeCode.path in settings.json to the CLI's absolute path");
    }
    // Missing first: a missing file is not installed, whatever its name (never a detected shim).
    if (!isFile(setting)) throw notInstalled("pathMissing");
    if (!isNative(setting, i.platform)) throw npmShim();
    return setting;
  }
  let shim = false;
  for (const raw of (i.pathEnv ?? "").split(p.delimiter)) {
    const dir = i.platform === "win32" ? raw.replace(/^"(.*)"$/, "$1") : raw;
    // A relative entry (`.`, `bin`, empty) is never searched.
    if (dir === "" || !absolute(dir, i.platform)) continue;
    const names = i.platform === "win32" ? WINDOWS_NAMES : ["claude"];
    const found = names.map((n) => p.join(dir, n)).find((c) => isFile(c));
    if (found === undefined) continue;
    const native = nativeOf(found, i.platform, isFile);
    if (native !== undefined) return native;
    shim = true;
  }
  const fallback = (i.fallbacks ?? []).find((f) => absolute(f, i.platform) && isNative(f, i.platform) && isFile(f));
  if (fallback !== undefined) return fallback;
  throw shim ? npmShim() : notInstalled("notOnPath");
}

/** The usual install folders' CLI, tried after `PATH` (module docs), under `home`. */
export function claudeFallbacks(platform: NodeJS.Platform, home: string): string[] {
  if (platform === "win32") return absolute(home, platform) ? [win32.join(home, ".local", "bin", "claude.exe")] : [];
  const own = posix.isAbsolute(home) ? [posix.join(home, ".local", "bin", "claude"), posix.join(home, ".claude", "local", "claude")] : [];
  return [...own, "/opt/homebrew/bin/claude", "/usr/local/bin/claude"];
}

// The registry's `Path`, kept until `invalidateClaudeSearch` (module docs).
let registryGeneration = 0;
const registryKept = new Map<() => Promise<string | undefined>, { generation: number; read: Promise<string | undefined> }>();

/** Forgets the registry's `Path` (detection's caches cleared: `invalidateClaudeDetection`). */
export function invalidateClaudeSearch(): void {
  registryGeneration++;
  registryKept.clear();
}

function keptRegistry(read: () => Promise<string | undefined>): () => Promise<string | undefined> {
  return () => {
    const kept = registryKept.get(read);
    if (kept !== undefined && kept.generation === registryGeneration) return kept.read;
    const r = read().catch(() => undefined);
    const entry = { generation: registryGeneration, read: r };
    registryKept.set(read, entry);
    // A failed read is not kept: the next search asks again.
    void r.then((v) => {
      if (v === undefined && registryKept.get(read) === entry) registryKept.delete(read);
    });
    return r;
  };
}

/** PowerShell's two lines (Machine, then User `Path`) as one `;` list; blanks and repeats dropped. */
export function registryPathOf(out: string): string | undefined {
  const entries = out
    .split(/\r?\n/)
    .flatMap((l) => l.split(";"))
    .map((e) => e.trim())
    .filter((e) => e !== "");
  return entries.length === 0 ? undefined : [...new Set(entries)].join(";");
}

/** The registry's Machine and User `Path`, expanded, through this Windows's own PowerShell. */
export function readRegistryPath(env: NodeJS.ProcessEnv = process.env): Promise<string | undefined> {
  const ps = win32.join(env.SystemRoot ?? env.windir ?? "C:\\Windows", "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
  const script = "[Environment]::GetEnvironmentVariable('Path','Machine'); [Environment]::GetEnvironmentVariable('Path','User')";
  return new Promise((resolve) => {
    try {
      execFile(ps, ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", script], { timeout: REGISTRY_TIMEOUT_MS, windowsHide: true, maxBuffer: 1 << 20 }, (err, stdout) =>
        resolve(err === null ? registryPathOf(String(stdout)) : undefined),
      );
    } catch {
      resolve(undefined);
    }
  });
}

/**
 * The server's search (module docs): on POSIX `loginPath` (the server's login `PATH` resolver), on
 * Windows the registry's `Path` (`registry`, default `readRegistryPath`), and the fallback folders
 * under `home` (default this account's).
 */
export function claudeSearch(
  platform: NodeJS.Platform,
  o: { loginPath?: () => Promise<string | undefined>; registry?: () => Promise<string | undefined>; home?: string } = {},
): ClaudeSearch {
  const home = o.home ?? homedir();
  const loginPath = platform === "win32" ? keptRegistry(o.registry ?? defaultRegistry) : o.loginPath;
  return { home, fallbacks: claudeFallbacks(platform, home), ...(loginPath === undefined ? {} : { loginPath }) };
}

const defaultRegistry = () => readRegistryPath();

/** The login `PATH` within its wait, else `undefined` (a failure is none). */
async function loginPathOf(search: ClaudeSearch): Promise<string | undefined> {
  if (search.loginPath === undefined) return undefined;
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<undefined>((resolve) => {
    timer = setTimeout(() => resolve(undefined), search.loginWaitMs ?? LOGIN_WAIT_MS);
    timer.unref?.();
  });
  try {
    return await Promise.race([search.loginPath().catch(() => undefined), late]);
  } finally {
    clearTimeout(timer);
  }
}

/** The CLI (module docs): the setting, else the login `PATH`, `ownPath` and the fallbacks searched. Rejects `PROVIDER_UNAVAILABLE`. */
export async function locateClaude(i: { setting?: string | undefined; ownPath: string | undefined; platform: NodeJS.Platform; isFile?: (p: string) => boolean; search?: ClaudeSearch }): Promise<string> {
  const search = i.search ?? {};
  const base = { setting: i.setting, platform: i.platform, ...(i.isFile === undefined ? {} : { isFile: i.isFile }), ...(search.home === undefined ? {} : { home: search.home }) };
  if (i.setting !== undefined) return resolveClaudePath(base);
  const login = await loginPathOf(search);
  const pathEnv = mergePath(login, i.ownPath, pathOf(i.platform).delimiter);
  return resolveClaudePath({ ...base, pathEnv, ...(search.fallbacks === undefined ? {} : { fallbacks: search.fallbacks }) });
}
