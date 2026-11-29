// Where a CLI harness's binary is (#874, the way T3 Code finds it): Claude Code's `claude`
// (`claude/locate.ts`) and the user's own Codex (`codex/locate.ts`) through one search.
//
// - **The setting** (`agents.<harness>.path`), when set, is the CLI: absolute (a leading `~/` is
//   the home's), else refused `relativePath`; nothing is searched.
// - **The login `PATH` first**, then the server's own entries it lacks (`mergePath`): `finisherd`
//   started by launchd, systemd or a desktop launcher has a bare `PATH`, the user's shell does
//   not. On POSIX it is the login shell's (`sandbox/login-path.ts`, the server's resolver); on
//   Windows, which has no login shell, the registry's Machine and User `Path` (read through
//   PowerShell). Both are kept until a person's `agent.providers {fresh: true}` or a settings
//   change (`invalidateCliSearch`). A login `PATH` that fails or takes longer than
//   `LOGIN_WAIT_MS` is none: the server's own `PATH` is searched alone.
// - Only absolute entries are searched (a relative one names whatever folder the server runs in).
// - **Then the usual install folders** (each harness's `fallbacks`), searched as `PATH` folders.
// - **Only a native build runs.** On Windows `<name>.exe` is taken first in each folder; an npm
//   shim (`.cmd`, `.bat`, `.ps1`) stands for the native build its own package holds
//   (`CliSpec.shimNative`), else it, a `.com` or a Node script is passed over and the search goes
//   on, ending `npmShim` ("install the native build") only when nothing native is found anywhere.
//   On POSIX a harness may map a Node launcher to its package's native build (`posixNative`).
// - **Trust (review of 014e68664, POSIX).** A candidate is run only when its resolved file, every
//   folder up to `/` from it, and every folder from the one holding it as found, are owned by the
//   server's user or root and writable by neither group nor other (`trustProblem`). One exception:
//   a folder with the sticky bit (`/tmp`), where no one but an entry's owner can rename or remove
//   it, so a file of ours in it cannot be swapped; and group write when the group is the user's
//   own private group (its gid is the user's primary one and `/etc/group` names no other member,
//   as OpenSSH's `StrictModes` reads it: a umask of 002 with user private groups makes every
//   folder the user creates group-writable, and no one else is in that group). A rejected candidate is skipped with its reason
//   and the search goes on; a setting is checked too (its file can be swapped all the same), and
//   refused. Not on Windows (ACLs, not modes).
// - **Identity.** What is found is resolved (`realpath`) and its identity (device, inode, size,
//   mtime) taken (`cliIdentity`): detection probes that file, and a launch runs exactly it, refused
//   when its identity changed since (`sameIdentity`).
import { accessSync, constants, readFileSync, realpathSync, statSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { posix, win32 } from "node:path";
import { finError } from "../../errors.ts";
import { INTERACTIVE_TIMEOUT_MS, mergePath } from "../../sandbox/login-path.ts";
import { readRegistryPath } from "../../sandbox/registry-path.ts";
import { expandHome } from "../settings.ts";

/** How long the search waits for the login `PATH` (the resolver's own limits are shorter). */
export const LOGIN_WAIT_MS = INTERACTIVE_TIMEOUT_MS + 5_000;

/** What differs between the harnesses' searches. */
export interface CliSpec {
  readonly harness: "claudeCode" | "codex";
  /** The binary's name on `PATH` (`claude`, `codex`). */
  readonly name: string;
  /** How messages name it (`Claude Code`, `Codex`). */
  readonly product: string;
  /** What a person does when it is not found. */
  readonly installFix: string;
  /** Windows: the native build an npm shim `shim` stands for (its own package's), else `undefined`. */
  readonly shimNative?: (shim: string, isFile: (p: string) => boolean) => string | undefined;
  /** POSIX: the native build `real` (a found file, resolved) stands for; `undefined` is not native. Default: itself. */
  readonly posixNative?: (real: string, isFile: (p: string) => boolean) => string | undefined;
}

export interface CliResolveInput {
  /** `agents.<harness>.path`. */
  readonly setting?: string | undefined;
  /** The `PATH` searched (the login `PATH` merged with the server's own). */
  readonly pathEnv?: string | undefined;
  readonly platform: NodeJS.Platform;
  /** Whether `p` is a file this account may run (tests: a fake file system). */
  readonly isFile?: (p: string) => boolean;
  /** Why `p` must not run (`trustProblem`), else `undefined`. Default: the real check, or none on a fake `isFile`. */
  readonly trust?: (p: string) => string | undefined;
  /** Resolves links (default `realpathSync`, or none on a fake `isFile`). */
  readonly realpath?: (p: string) => string;
  /** The files tried after `PATH`, in order (each harness's fallbacks; default none). */
  readonly fallbacks?: readonly string[];
  /** The home a leading `~/` of the setting names (default this account's). */
  readonly home?: string;
}

/** A candidate passed over, and why. */
export interface Skipped {
  readonly path: string;
  readonly reason: string;
}

/** How the server looks beyond its own `PATH`. */
export interface CliSearch {
  /** The login `PATH`, searched first; absent, a failure or `undefined`: none. */
  readonly loginPath?: () => Promise<string | undefined>;
  /** How long it is waited for (default `LOGIN_WAIT_MS`). */
  readonly loginWaitMs?: number;
  /** The files tried after `PATH`. */
  readonly fallbacks?: readonly string[];
  /** The home of a `~/` setting. */
  readonly home?: string;
}

const pathOf = (platform: NodeJS.Platform) => (platform === "win32" ? win32 : posix);

/** Absolute for `platform`; on Windows with a drive or a UNC share (a rooted `\x` depends on the current drive). */
export function absolute(p: string, platform: NodeJS.Platform): boolean {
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

/** What `trustProblem` reads of a path (tests: a fake file system with owners). */
export interface TrustFs {
  readonly realpath: (p: string) => string;
  readonly stat: (p: string) => { readonly uid: number; readonly gid?: number; readonly mode: number; isDirectory(): boolean };
  /** The server's user (`process.getuid()`). */
  readonly uid: number;
  /** Whether `gid` is the user's own private group (module docs); absent: none is. */
  readonly privateGroup?: (gid: number) => boolean;
}

const STICKY = 0o1000;

/** Why the file at `p` (or a folder on its way) is not to be trusted (module docs), else `undefined`. */
export function trustProblem(p: string, fs: TrustFs): string | undefined {
  const check = (x: string): string | undefined => {
    let st: ReturnType<TrustFs["stat"]>;
    try {
      st = fs.stat(x);
    } catch {
      return `${x} cannot be read`;
    }
    if (st.uid !== fs.uid && st.uid !== 0) return `${x} is owned by another user (uid ${st.uid})`;
    const sticky = st.isDirectory() && (st.mode & STICKY) !== 0;
    if ((st.mode & 0o002) !== 0 && !sticky) return `${x} is writable by other users`;
    const ownGroup = st.gid !== undefined && fs.privateGroup?.(st.gid) === true;
    if ((st.mode & 0o020) !== 0 && !sticky && !ownGroup) return `${x} is writable by its group`;
    return undefined;
  };
  const chain = (from: string): string[] => {
    const out: string[] = [];
    for (let d = from; ; d = posix.dirname(d)) {
      out.push(d);
      if (posix.dirname(d) === d) return out;
    }
  };
  let real: string;
  let folder: string;
  try {
    real = fs.realpath(p);
    folder = fs.realpath(posix.dirname(p));
  } catch {
    return `${p} cannot be resolved`;
  }
  for (const x of [real, ...new Set([...chain(posix.dirname(real)), ...chain(folder)])]) {
    const why = check(x);
    if (why !== undefined) return why;
  }
  return undefined;
}

/** The real check on this machine (POSIX; none on Windows). */
export function defaultTrust(platform: NodeJS.Platform): (p: string) => string | undefined {
  if (platform === "win32" || typeof process.getuid !== "function") return () => undefined;
  const uid = process.getuid();
  const gid = process.getgid?.();
  let user: string | undefined;
  try {
    user = userInfo().username;
  } catch {
    user = undefined;
  }
  let members: Map<number, string[]> | undefined;
  const privateGroup = (g: number): boolean => {
    if (g !== gid || user === undefined) return false;
    members ??= readGroups();
    const m = members.get(g);
    // A primary group missing from `/etc/group` (a directory service): not known to be private.
    return m !== undefined && m.every((u) => u === user);
  };
  const fs: TrustFs = { realpath: realpathSync, stat: statSync, uid, privateGroup };
  return (p) => trustProblem(p, fs);
}

/** `/etc/group`'s members by gid (empty when it cannot be read). */
export function readGroups(text?: string): Map<number, string[]> {
  const out = new Map<number, string[]>();
  let t = text;
  if (t === undefined) {
    try {
      t = readFileSync("/etc/group", "utf8");
    } catch {
      return out;
    }
  }
  for (const line of t.split("\n")) {
    const [, , id, list] = line.split(":");
    const n = Number(id);
    if (id === undefined || id === "" || !Number.isInteger(n)) continue;
    out.set(n, (list ?? "").split(",").map((u) => u.trim()).filter((u) => u !== ""));
  }
  return out;
}

/** A file's identity: what a launch compares with what detection probed. */
export interface CliIdentity {
  readonly dev: number;
  readonly ino: number;
  readonly size: number;
  readonly mtimeMs: number;
}

/** `real`'s identity, or `undefined` when it cannot be read (a fake path in a test). */
export function cliIdentity(real: string, stat: (p: string) => CliIdentity = statSync): CliIdentity | undefined {
  try {
    const st = stat(real);
    return { dev: st.dev, ino: st.ino, size: st.size, mtimeMs: st.mtimeMs };
  } catch {
    return undefined;
  }
}

export const sameIdentity = (a: CliIdentity, b: CliIdentity | undefined): boolean => b !== undefined && a.dev === b.dev && a.ino === b.ino && a.size === b.size && a.mtimeMs === b.mtimeMs;

/**
 * Before a launch (review of 014e68664): the file detection probed, refused `PROVIDER_UNAVAILABLE
 * {reason: binaryChanged}` when it is gone or is no longer the same file (a swap, an update).
 */
export function checkProbed(spec: Pick<CliSpec, "harness" | "product">, real: string, identity: CliIdentity | undefined, stat?: (p: string) => CliIdentity): string {
  if (identity === undefined) return real;
  if (!sameIdentity(identity, cliIdentity(real, stat))) {
    throw finError("PROVIDER_UNAVAILABLE", `${spec.product} changed since Finisher checked it (${real})`, { harness: spec.harness, reason: "binaryChanged" }, "try again: Finisher checks the new binary first");
  }
  return real;
}

export const cliNotInstalled = (spec: CliSpec, reason: string, message?: string) =>
  finError("PROVIDER_UNAVAILABLE", message ?? `${spec.product} is not installed on this server`, { harness: spec.harness, reason }, spec.installFix);

export const cliShim = (spec: CliSpec) =>
  finError("PROVIDER_UNAVAILABLE", `this ${spec.product} is an npm shim or a Node script, which Finisher cannot run in its sandbox`, { harness: spec.harness, reason: "npmShim" }, "install the native build");

/** npm's shims, each beside its package's folder. */
const SHIMS = new Set([".cmd", ".bat", ".ps1"]);
/** On Windows, the other names a folder may hold under the CLI's (never run). */
const NOT_NATIVE = [".com", ".bat", ".cmd", ".ps1", ".js", ""];

interface Ctx {
  readonly spec: CliSpec;
  readonly platform: NodeJS.Platform;
  readonly isFile: (p: string) => boolean;
  readonly trust: (p: string) => string | undefined;
  readonly realpath: (p: string) => string;
  readonly skipped: Skipped[];
}

type Hit = { readonly path: string } | "notNative" | undefined;

/** POSIX: the native build `found` is, trusted, else what passed it over. */
function posixHit(c: Ctx, found: string): Hit {
  let native = found;
  if (c.spec.posixNative !== undefined) {
    let real: string;
    try {
      real = c.realpath(found);
    } catch {
      return undefined;
    }
    const n = c.spec.posixNative(real, c.isFile);
    if (n === undefined) return "notNative";
    native = n === real ? found : n;
  }
  const why = c.trust(native);
  if (why !== undefined) {
    c.skipped.push({ path: native, reason: why });
    return undefined;
  }
  return { path: native };
}

/** The CLI in folder `dir` (module docs). */
function inFolder(c: Ctx, dir: string): Hit {
  const p = pathOf(c.platform);
  if (c.platform !== "win32") {
    const f = p.join(dir, c.spec.name);
    return c.isFile(f) ? posixHit(c, f) : undefined;
  }
  // `.exe` first, whatever `PATHEXT` puts before it: a `.com` or a shim never ends the folder.
  const exe = p.join(dir, `${c.spec.name}.exe`);
  if (c.isFile(exe)) return { path: exe };
  let notNative = false;
  for (const ext of NOT_NATIVE) {
    const f = p.join(dir, `${c.spec.name}${ext}`);
    if (!c.isFile(f)) continue;
    const mapped = SHIMS.has(ext) ? c.spec.shimNative?.(f, c.isFile) : undefined;
    if (mapped !== undefined) return { path: mapped };
    notNative = true;
  }
  return notNative ? "notNative" : undefined;
}

/**
 * The CLI to run (module docs): `setting`, else the first native one in the absolute entries of
 * `pathEnv`, else in the fallbacks' folders. Throws `PROVIDER_UNAVAILABLE`.
 */
export function resolveCli(spec: CliSpec, i: CliResolveInput): { path: string; skipped: Skipped[] } {
  const fake = i.isFile !== undefined;
  const c: Ctx = {
    spec,
    platform: i.platform,
    isFile: i.isFile ?? defaultIsFile(i.platform),
    trust: i.trust ?? (fake ? () => undefined : defaultTrust(i.platform)),
    realpath: i.realpath ?? (fake ? (p: string) => p : realpathSync),
    skipped: [],
  };
  const p = pathOf(i.platform);
  const key = `agents.${spec.harness}.path`;
  if (i.setting !== undefined) {
    const setting = expandHome(i.setting, i.home ?? homedir(), i.platform);
    if (!absolute(setting, i.platform)) {
      throw finError("PROVIDER_UNAVAILABLE", `${key} must be an absolute path`, { harness: spec.harness, reason: "relativePath" }, `set ${key} in settings.json to the CLI's absolute path`);
    }
    // Missing first: a missing file is not installed, whatever its name (never a detected shim).
    if (!c.isFile(setting)) throw cliNotInstalled(spec, "pathMissing");
    if (i.platform === "win32") {
      if (p.extname(setting).toLowerCase() !== ".exe") throw cliShim(spec);
      return { path: setting, skipped: [] };
    }
    const hit = posixHit(c, setting);
    if (hit === "notNative") throw cliShim(spec);
    if (hit === undefined) {
      const why = c.skipped[0]?.reason ?? "it cannot be resolved";
      throw finError("PROVIDER_UNAVAILABLE", `Finisher does not run the ${spec.product} that ${key} names: ${why}`, { harness: spec.harness, reason: "untrusted" }, "make the CLI and its folders writable only by you (or root), or set another path");
    }
    return { path: hit.path, skipped: [] };
  }
  let shim = false;
  const dirs = [
    ...(i.pathEnv ?? "").split(p.delimiter).map((raw) => (i.platform === "win32" ? raw.replace(/^"(.*)"$/, "$1") : raw)),
    ...(i.fallbacks ?? []).filter((f) => absolute(f, i.platform)).map((f) => p.dirname(f)),
  ];
  for (const dir of [...new Set(dirs)]) {
    // A relative entry (`.`, `bin`, empty) is never searched.
    if (dir === "" || !absolute(dir, i.platform)) continue;
    const hit = inFolder(c, dir);
    if (hit === "notNative") shim = true;
    else if (hit !== undefined) return { path: hit.path, skipped: c.skipped };
  }
  if (c.skipped.length > 0) {
    const first = c.skipped[0]!;
    throw finError(
      "PROVIDER_UNAVAILABLE",
      `${spec.product} was found only where Finisher does not run it: ${first.reason}`,
      { harness: spec.harness, reason: "untrusted", cause: first.reason, count: c.skipped.length },
      "make the CLI and its folders writable only by you (or root), or set its path in settings.json",
    );
  }
  throw shim ? cliShim(spec) : cliNotInstalled(spec, "notOnPath");
}

// The registry's `Path` and the login `PATH`, kept until `invalidateCliSearch` (module docs).
let registryGeneration = 0;
const registryKept = new Map<() => Promise<string | undefined>, { generation: number; read: Promise<string | undefined> }>();
/** The login `PATH` resolvers the searches use, each told to read anew on `invalidateCliSearch`. */
const refreshers = new Set<() => void>();

/** Forgets the registry's `Path` and the login `PATH` (a person's `fresh: true`, a settings change). */
export function invalidateCliSearch(): void {
  registryGeneration++;
  registryKept.clear();
  for (const r of refreshers) r();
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

const defaultRegistry = () => readRegistryPath();

/**
 * The server's search (module docs): on POSIX `loginPath` (the server's login `PATH` resolver;
 * its `refresh`, when it has one, is called by `invalidateCliSearch`), on Windows the registry's
 * `Path` (`registry`, default `readRegistryPath`), and `fallbacks`, under `home`.
 */
export function cliSearch(
  platform: NodeJS.Platform,
  fallbacks: readonly string[],
  o: { loginPath?: (() => Promise<string | undefined>) & { refresh?: () => void }; registry?: () => Promise<string | undefined>; home?: string },
): CliSearch {
  const loginPath = platform === "win32" ? keptRegistry(o.registry ?? defaultRegistry) : o.loginPath;
  const refresh = platform === "win32" ? undefined : o.loginPath?.refresh;
  if (refresh !== undefined) refreshers.add(refresh);
  return { ...(o.home === undefined ? {} : { home: o.home }), fallbacks, ...(loginPath === undefined ? {} : { loginPath }) };
}

/** The login `PATH` within its wait, else `undefined` (a failure is none). */
async function loginPathOf(search: CliSearch): Promise<string | undefined> {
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

export interface LocateInput {
  readonly setting?: string | undefined;
  readonly ownPath: string | undefined;
  readonly platform: NodeJS.Platform;
  readonly isFile?: (p: string) => boolean;
  readonly trust?: (p: string) => string | undefined;
  readonly realpath?: (p: string) => string;
  readonly search?: CliSearch;
}

/** The CLI (module docs): the setting, else the login `PATH`, `ownPath` and the fallbacks searched. Rejects `PROVIDER_UNAVAILABLE`. */
export async function locateCli(spec: CliSpec, i: LocateInput): Promise<string> {
  const search = i.search ?? {};
  const base = {
    setting: i.setting,
    platform: i.platform,
    ...(i.isFile === undefined ? {} : { isFile: i.isFile }),
    ...(i.trust === undefined ? {} : { trust: i.trust }),
    ...(i.realpath === undefined ? {} : { realpath: i.realpath }),
    ...(search.home === undefined ? {} : { home: search.home }),
  };
  if (i.setting !== undefined) return resolveCli(spec, base).path;
  const login = await loginPathOf(search);
  const pathEnv = mergePath(login, i.ownPath, pathOf(i.platform).delimiter);
  return resolveCli(spec, { ...base, pathEnv, ...(search.fallbacks === undefined ? {} : { fallbacks: search.fallbacks }) }).path;
}
