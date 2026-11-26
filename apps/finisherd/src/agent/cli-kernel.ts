// The kernel's side of the CLI-home guard (`cli-paths.ts`, whose module docs give the design): the
// file system as the guard sees it (`PathEnv`, `hostEnv`) and how the kernel resolves and walks a
// path (`kernelPath`, `kernelWalk`, `traversal`, the per-process paths). Split from `cli-paths.ts`
// to keep it within the file-size limit; fin-node-free.
import { lstat, realpath } from "node:fs/promises";
import { lstatSync, opendirSync, readFileSync, readlinkSync, realpathSync, statSync } from "node:fs";
import { type PlatformPath, posix } from "node:path";
import type { FileId } from "./cli-inventory.ts";
import { pathForPlatform as pathOf } from "./platform-path.ts";

/** The OS the CLI runs on (its spelling and folding rules) and the functions that resolve paths there. */
export interface PathEnv {
  readonly platform: NodeJS.Platform;
  readonly path: PlatformPath;
  /** `fs.realpathSync.native`: throws with `code` where it cannot resolve. */
  realpath(p: string): string;
  /**
   * `fs.lstatSync(…, {bigint})`: throws with `code` where nothing is there. `dev`/`ino` are the
   * entry's own identity (the guard's identity layer, `cli-identity.ts`); absent where the env
   * models none (a virtual file system), which leaves that layer to the path rules.
   */
  lstat(p: string): { isSymbolicLink(): boolean; readonly dev?: bigint | number; readonly ino?: bigint | number };
  /**
   * `fs.promises.realpath` and `fs.promises.lstat`: the same answers off the event loop (user path
   * rules' folders, `path-rules.ts`, which never wait on an offline mount). Absent where the env
   * models none (a virtual file system): the synchronous ones answer.
   */
  readonly realpathAsync?: ((p: string) => Promise<string>) | undefined;
  readonly lstatAsync?: ((p: string) => Promise<unknown>) | undefined;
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
  /**
   * The mount points (Linux: `/proc/self/mountinfo`'s, review 7D codexo-16 A1); throws where the
   * table cannot be read. Absent where the platform keeps no table the guard can read (darwin,
   * Windows) or the env models none (a virtual file system).
   */
  readonly mounts?: (() => readonly string[]) | undefined;
  /**
   * Runs `f`, a file system call of the caller's own on `p` (an open, a read, a write), as this
   * env's own calls run: in the path worker traced and avoiding stuck places
   * (`path-worker-serve.ts`, #530 re-check). Absent: `f` runs as it is.
   */
  readonly around?: (<T>(p: string, f: () => T) => T) | undefined;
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

/** The mount points of a `/proc/<pid>/mountinfo` text (field 5, octal escapes decoded). */
export function mountPointsOf(text: string): string[] {
  const out: string[] = [];
  for (const line of text.split("\n")) {
    const at = line.split(" ")[4];
    if (at !== undefined && at !== "") out.push(at.replace(/\\([0-7]{3})/g, (_, o: string) => String.fromCharCode(Number.parseInt(o, 8))));
  }
  return out;
}

// darwin's mount table, from fin-node (`cli-home.ts` sets it), so the guard's modules and their
// tests load without fin-node; unset, a darwin search uses the bounded folder scan.
let darwinMounts: (() => readonly string[]) | undefined;
/** Sets where a darwin host reads its mount table (`cli-home.ts`: fin-node's `mountPoints`). */
export function setHostMountTable(table: (() => readonly string[]) | undefined): void {
  darwinMounts = table;
}

function makeHostEnv(platform: NodeJS.Platform): PathEnv {
  return {
    // darwin's table where production set one (read at each check: the env is shared).
    ...(platform === "darwin" && process.platform === "darwin"
      ? {
          get mounts() {
            return darwinMounts;
          },
        }
      : {}),
    // Linux keeps a mount table a process can read; this host's, read afresh each call.
    ...(platform === "linux" && process.platform === "linux" ? { mounts: () => mountPointsOf(readFileSync("/proc/self/mountinfo", "utf8")) } : {}),
    platform,
    path: pathOf(hostOf(platform)),
    realpath: (p) => realpathSync.native(p),
    lstat: (p) => lstatSync(p, { bigint: true }),
    realpathAsync: (p) => realpath(p),
    lstatAsync: (p) => lstat(p),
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

/**
 * How `platform` compares names and paths: Windows by case, darwin by case and Unicode form, and
 * on darwin a leading `/System/Volumes/Data` folded away (owner, 2026-11-16; Mac run at f5d0799d):
 * the data volume's firmlinks (`/Users`, `/private`, `/Volumes`, `/opt`, …) name the same folders
 * there, so both sides of every comparison fold alike. Folding only merges spellings.
 */
export const foldFor = (platform: NodeJS.Platform): ((x: string) => string) =>
  platform === "darwin"
    ? (x) => {
        const f = x.normalize("NFC").toLowerCase();
        return /^\/system\/volumes\/data(\/|$)/.test(f) ? f.slice("/system/volumes/data".length) || "/" : f;
      }
    : platform === "win32"
      ? (x) => x.toLowerCase()
      : (x) => x;

/**
 * How the deny and ask path rules compare a rule's pattern with a request's path (`path-rules.ts`
 * "Case"): as `foldFor`, and on Linux NFC and lower case too (owner, 2026-11-24, #589; NFC as
 * ext4 `casefold` treats both forms alike, review O1), whatever the volume, so a rule only ever
 * matches more. Lower-casing is not full Unicode case folding.
 * Never used for workspace naming or the CLI-home guard, which stay `foldFor`'s.
 */
export const ruleFoldFor = (platform: NodeJS.Platform): ((x: string) => string) => (platform === "darwin" || platform === "win32" ? foldFor(platform) : (x) => x.normalize("NFC").toLowerCase());

export const envOf = (e: NodeJS.Platform | PathEnv | undefined): PathEnv => (e === undefined || typeof e === "string" ? hostEnv(e) : e);

const ONE_CHECK = Symbol("oneCheck");
/**
 * `env` for one check (Windows PC run at d1d1919e: link-heavy reads 3.5x slower once every source's
 * walk took an `lstat` per component there): each path's `lstat` and `readlink` answer, or failure,
 * read once and shared by every walk of the check — the inventory's sources, the request's own
 * spellings, the overlap rule — so a thousand links under one folder no longer re-read the folder's
 * ancestors a thousand times. Nothing outlives the check (`cliHomeVerdict`, `inventory`), so no
 * decision uses another's; within one check it is one reading of the file system, as before.
 * Identities (`fileId`) are not shared: a later listing in the same check re-reads a file's link
 * count, so a hard link made while the inventory is taken is still seen (review 7D codexo-2 R1).
 */
export function oneCheck(env: PathEnv): PathEnv {
  if ((env as { [ONE_CHECK]?: PathEnv })[ONE_CHECK] !== undefined) return env;
  const memo = <T>(f: (p: string) => T) => {
    const m = new Map<string, { v: T } | { e: unknown }>();
    return (p: string): T => {
      let r = m.get(p);
      if (r === undefined) {
        try {
          r = { v: f(p) };
        } catch (e) {
          r = { e };
        }
        m.set(p, r);
      }
      if ("e" in r) throw r.e;
      return r.v;
    };
  };
  const table = env.mounts;
  let mounts: { v: readonly string[] } | { e: unknown } | undefined;
  const once =
    table === undefined
      ? {}
      : {
          mounts: () => {
            if (mounts === undefined) {
              try {
                mounts = { v: table() };
              } catch (e) {
                mounts = { e };
              }
            }
            if ("e" in mounts) throw mounts.e;
            return mounts.v;
          },
        };
  const shared: PathEnv = { ...env, ...once, lstat: memo((p) => env.lstat(p)), readlink: memo((p) => env.readlink(p)) };
  return Object.assign(shared, { [ONE_CHECK]: env });
}

/** `env` without a check's shared answers: the env `oneCheck` was given (review 7D codexo-15 S1's fresh pass). */
export function withoutShared(env: PathEnv): PathEnv {
  return (env as { [ONE_CHECK]?: PathEnv })[ONE_CHECK] ?? env;
}

/** A path that resolves per process or names an inode (module docs, point 2): under `/proc`, `/dev/fd`, `/dev/std*`, and on darwin `/.vol`, `/.resolve`, `/.nofollow`. */
export function perProcess(p: string, env: PathEnv): boolean {
  if (env.platform === "win32") return false;
  const n = posix.normalize(p);
  // darwin's kernel names any path or inode by these (owner, 2026-11-16; Mac run at f5d0799d):
  // `/.vol/<dev>/<ino>` (any file, a path-only folder's included), `/.resolve/<n>/…`, `/.nofollow/…`.
  if (env.platform === "darwin" && /^\/\.(vol|resolve|nofollow)(\/|$)/i.test(n)) return true;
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
 * Every place the kernel's walk of `text` (absolute) passes through (Windows PC run at a5ca841a;
 * review 7D codexo-9 S1): each component as reached, and at a link the link itself and then its
 * target's components ahead of the rest — on POSIX **unnormalised**, so a `..` in a target is
 * applied only after the links before it, as the kernel does; on Windows resolved textually first,
 * as Windows does (PC run at b5da40eb). Null where it cannot be walked (a loop, a read error).
 */
export function traversal(text: string, env: PathEnv, leafIsLink = false): string[] | null {
  const { path } = env;
  const split = (t: string) => t.slice(path.parse(t).root.length).split(env.platform === "win32" ? /[\\/]+/ : /\/+/).filter((c) => c !== "" && c !== ".");
  const out: string[] = [];
  let cur = path.parse(text).root;
  const queue = split(text);
  let hops = 0;
  let missing = false;
  // `text`'s own last component: popped last of its components (a link's target goes in front).
  let leafAhead = true;
  while (queue.length > 0) {
    const c = queue.shift()!;
    const leaf = leafAhead && queue.length === 0;
    if (leaf) leafAhead = false;
    if (c === "..") {
      cur = path.dirname(cur);
      out.push(cur);
      continue;
    }
    const next = path.join(cur, c);
    out.push(next);
    if (missing) {
      cur = next;
      continue;
    }
    // `text`'s last component when a listing showed it as a link (`leafIsLink`, Windows PC run at
    // af4889d3): its text is read first, and a readable link text is what `lstat` would call a link
    // (a symbolic link, a junction); anything else is asked of `lstat` as every component is.
    let t: string | undefined;
    if (leaf && leafIsLink) {
      try {
        t = env.readlink(next);
      } catch {
        t = undefined;
      }
    }
    if (t === undefined) {
      let link: boolean;
      try {
        link = env.lstat(next).isSymbolicLink();
      } catch (e) {
        if ((e as { code?: unknown }).code !== "ENOENT") return null;
        // Missing: the rest lies under it, taken as written.
        missing = true;
        cur = next;
        continue;
      }
      if (!link) {
        cur = next;
        continue;
      }
      try {
        t = env.readlink(next);
      } catch {
        return null;
      }
    }
    if (++hops > 40) return null;
    if (env.platform === "win32") {
      // Windows resolves a link's target textually, `..` included, before following any of its
      // components (Windows PC run at b5da40eb): the walk goes on from the target so resolved.
      const at = path.isAbsolute(t) ? path.normalize(t) : path.join(cur, t);
      cur = path.parse(at).root;
      queue.unshift(...split(at));
      continue;
    }
    // POSIX: the target's components go first, unnormalised; an absolute one restarts at its root.
    if (path.isAbsolute(t)) cur = path.parse(t).root;
    queue.unshift(...split(t));
  }
  return out;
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

