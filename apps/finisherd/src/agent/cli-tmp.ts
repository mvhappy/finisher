// A Claude Code session's CLI temporary directory, `CLAUDE_CODE_TMPDIR` (Gitea #189, judge decision
// 2026-11-29, option (a); spec 7 §8.5). The session's `tmp/` (`TMPDIR`) stays in server data, but
// the instance's `Read` denies cover all of server data (`claude/read-deny.ts`), so the CLI's file
// tools could not read the files the CLI itself puts in its temporary directory (`claude-pdf-*`,
// `claude-preview-*`, `claude-paste-*`, 2.1.330). Its temporary directory lives outside instead:
//
// - **Where:** `<base>/fin-cli-<sha256 of the resolved server data, 16 hex>/<session id>` (the
//   precedent is `session-dirs.ts`' `fin-host-<hash>`), `base` being `$XDG_RUNTIME_DIR` on Linux
//   when it is this user's own private directory (not a link, mode 0700), else the OS temporary
//   directory, resolved. A pure function of server data, the id and the host, so the environment
//   check (`sandbox-env.ts`) derives it from the session's `TMPDIR` alone.
// - **Made private:** both levels 0700, opened `O_DIRECTORY | O_NOFOLLOW` and `fchmod`ed, owned by
//   this user (`fstat`); a link or a foreign owner at the parent's name refuses the start, a link at
//   the session's own name is removed, never followed (`privateDir`). One that resolves inside a
//   deny-read root of the session refuses too (`PROVIDER_UNAVAILABLE {reason: cliTmpUnusable}`).
// - **Squatted** (review 2: another local user made `fin-cli-<hash>` first in a shared `/tmp`): the
//   name is skipped for `fin-cli-<hash>-<12 random hex>`, recorded once in server data
//   (`agents/cli-tmp.name`) and used from then on; a squatted replacement refuses. The deny-read
//   check runs before anything is made, and again once resolved; the parent's identity is checked
//   again after the session's folder is made.
// - **Released** with the last box that holds it (`acquireCliTmp`), the parent too when that
//   leaves it empty; made again on a resume.
// - **Removed** with the session (`blobs.ts` `removeSessionDir`) or with a host sandbox; the start
//   sweeps this server's parent (`sweepCliTmp`, beside `sweepHostSandboxes`), never another's.
import { constants, lstatSync, readFileSync } from "node:fs";
import { createHash, randomBytes } from "node:crypto";
import { lstat, mkdir, open, realpath, rm, rmdir, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { posix, win32 } from "node:path";
import { finError } from "../errors.ts";
import { sameFile } from "../file-identity.ts";
import { within } from "./cli-paths.ts";
import { privateDir } from "./session-dirs.ts";
import { realPathNative } from "../real-path.ts";

/** The parent's name prefix: `fin-cli-<hash>`. */
export const CLI_TMP_PREFIX = "fin-cli-";

/** Where the parent is made (tests name `base`; the host decides otherwise). */
export interface CliTmpOptions {
  readonly base?: string;
  readonly platform?: NodeJS.Platform;
  readonly env?: Readonly<Record<string, string | undefined>>;
  /** The owner every level must have (default this process's uid; tests). */
  readonly uid?: number;
}

const resolved = (p: string): string => {
  try {
    return realPathNative(p);
  } catch {
    return p;
  }
};

/** The base the parent lies in (module docs). */
export function cliTmpBase(platform: NodeJS.Platform = process.platform, env: Readonly<Record<string, string | undefined>> = process.env, uid = process.getuid?.()): string {
  const xdg = env.XDG_RUNTIME_DIR;
  if (platform === "linux" && xdg !== undefined && posix.isAbsolute(xdg)) {
    try {
      const st = lstatSync(xdg);
      if (st.isDirectory() && !st.isSymbolicLink() && st.uid === uid && (st.mode & 0o777) === 0o700) return resolved(xdg);
    } catch {
      // gone or unreadable: the OS temporary directory
    }
  }
  return resolved(tmpdir());
}

const pathOf = (o: CliTmpOptions) => ((o.platform ?? process.platform) === "win32" ? win32 : posix);

const hashOf = (serverData: string): string => createHash("sha256").update(resolved(serverData)).digest("hex").slice(0, 16);

/**
 * Where a squatted name's replacement is recorded (review 2: a local user may make
 * `fin-cli-<hash>` first in a shared `/tmp`): `<server-data>/agents/cli-tmp.name`, written once.
 */
const recordOf = (serverData: string, o: CliTmpOptions): string => pathOf(o).join(serverData, "agents", "cli-tmp.name");

/** The recorded name (`fin-cli-<hash>-<12 hex>`), when one is and it is this server's. */
function recorded(serverData: string, o: CliTmpOptions): string | undefined {
  try {
    const name = readFileSync(recordOf(serverData, o), "utf8").trim();
    return new RegExp(`^${CLI_TMP_PREFIX}${hashOf(serverData)}-[0-9a-f]{12}$`).test(name) ? name : undefined;
  } catch {
    return undefined;
  }
}

/** This server's parent, `<base>/fin-cli-<hash>` (or the recorded replacement of a squatted one). */
export function cliTmpParent(serverData: string, o: CliTmpOptions = {}): string {
  const name = recorded(serverData, o) ?? `${CLI_TMP_PREFIX}${hashOf(serverData)}`;
  return pathOf(o).join(o.base ?? cliTmpBase(o.platform, o.env), name);
}

/** The session's (or host sandbox's) CLI temporary directory. */
export const cliTmpDir = (serverData: string, id: string, o: CliTmpOptions = {}): string => pathOf(o).join(cliTmpParent(serverData, o), id);

/** The CLI temporary directory of the session whose `TMPDIR` is `tmp` (`<server-data>/agents/<id>/tmp`), or undefined. */
export function cliTmpOfTmpdir(tmp: string | undefined, o: CliTmpOptions = {}): string | undefined {
  const path = pathOf(o);
  if (tmp === undefined || tmp === "" || path.basename(tmp) !== "tmp") return undefined;
  const dir = path.dirname(tmp);
  const agents = path.dirname(dir);
  if (path.basename(agents) !== "agents") return undefined;
  return cliTmpDir(path.dirname(agents), path.basename(dir), o);
}

const unusable = (need: string) =>
  finError(
    "PROVIDER_UNAVAILABLE",
    `Claude Code's temporary directory is not usable: ${need}`,
    { harness: "claudeCode", reason: "cliTmpUnusable" },
    "remove what is at that name, or set TMPDIR for finisherd to a private folder of your own outside server data and your home's credential folders",
  );

/** Opens `p` as a real directory of `uid` (never a link), makes it 0700. Throws `unusable`. */
async function ownPrivate(p: string, uid: number | undefined, what: string): Promise<void> {
  const fh = await open(p, constants.O_RDONLY | constants.O_DIRECTORY | constants.O_NOFOLLOW).catch(() => {
    throw unusable(`${what} is a link or not a directory`);
  });
  try {
    const st = await fh.stat();
    if (uid !== undefined && st.uid !== uid) throw unusable(`${what} is not owned by this user`);
    await fh.chmod(0o700);
  } finally {
    await fh.close();
  }
}

/**
 * Makes (or checks) the session's CLI temporary directory and answers it (module docs). Refuses
 * one inside any of `denyRoots` (the session's deny-read list, each spelling).
 */
export async function ensureCliTmp(serverData: string, id: string, denyRoots: readonly string[], o: CliTmpOptions = {}): Promise<string> {
  const platform = o.platform ?? process.platform;
  const uid = platform === "win32" ? undefined : (o.uid ?? process.getuid?.());
  const denied = (p: string) => denyRoots.some((r) => within(p, r, platform));
  // Before anything is made (review 6): the place as named, under the resolved base.
  if (denied(cliTmpDir(serverData, id, o))) throw unusable(`${cliTmpDir(serverData, id, o)} lies in a folder agents are denied reading`);
  let parent = cliTmpParent(serverData, o);
  let st = await usableParent(parent, uid, platform);
  if (st === undefined && recorded(serverData, o) === undefined) {
    // Squatted (review 2): a random name of this server's, recorded once, used from then on.
    const name = `${CLI_TMP_PREFIX}${hashOf(serverData)}-${randomBytes(6).toString("hex")}`;
    await mkdir(pathOf(o).dirname(recordOf(serverData, o)), { recursive: true, mode: 0o700 });
    await writeFile(recordOf(serverData, o), `${name}\n`, { mode: 0o600, flag: "wx" }).catch((e: NodeJS.ErrnoException) => {
      if (e.code !== "EEXIST") throw e;
    });
    parent = cliTmpParent(serverData, o);
    st = await usableParent(parent, uid, platform);
  }
  if (st === undefined) throw unusable("its parent folder is a link, not a directory or not owned by this user");
  const dir = pathOf(o).join(parent, id);
  await privateDir(dir, platform);
  if (platform !== "win32") await ownPrivate(dir, uid, "the session's folder");
  // The parent is still the one checked (review 7): never swapped while the child was made.
  if (!sameFile(await lstat(parent, { bigint: true }), st)) throw unusable("its parent folder was replaced while it was made");
  const real = await realpath(dir);
  if (denied(real) || denied(dir)) throw unusable(`${real} lies in a folder agents are denied reading`);
  return dir;
}

/** `parent` made (or found) as this user's private real directory: its identity, or undefined when it is not one. */
async function usableParent(parent: string, uid: number | undefined, platform: NodeJS.Platform) {
  await mkdir(parent, { mode: 0o700 }).catch((e: NodeJS.ErrnoException) => {
    if (e.code !== "EEXIST") throw e;
  });
  const st = await lstat(parent, { bigint: true });
  if (st.isSymbolicLink() || !st.isDirectory()) return undefined;
  if (platform === "win32") return st;
  if (uid !== undefined && st.uid !== BigInt(uid)) return undefined;
  const ok = await ownPrivate(parent, uid, "its parent folder").then(() => true, () => false);
  return ok ? st : undefined;
}

/** How many open boxes hold each session's folder (review 3): the last close removes it. */
const holders = new Map<string, number>();

/**
 * `ensureCliTmp`, held until `release`: the last holder of the session's folder removes it, and the
 * parent when that leaves it empty (a resume makes them again).
 */
export async function acquireCliTmp(serverData: string, id: string, denyRoots: readonly string[], o: CliTmpOptions = {}): Promise<{ readonly dir: string; readonly release: () => Promise<void> }> {
  const dir = await ensureCliTmp(serverData, id, denyRoots, o);
  holders.set(dir, (holders.get(dir) ?? 0) + 1);
  let released = false;
  return {
    dir,
    release: async () => {
      if (released) return;
      released = true;
      const n = (holders.get(dir) ?? 1) - 1;
      if (n > 0) return void holders.set(dir, n);
      holders.delete(dir);
      await removeCliTmp(serverData, id, o).catch(() => 0);
      // Only an empty parent: another server's session or a concurrent start keeps it.
      await rmdir(pathOf(o).dirname(dir)).catch(() => 0);
    },
  };
}

/** Removes the session's CLI temporary directory (no error when it is gone). */
export async function removeCliTmp(serverData: string, id: string, o: CliTmpOptions = {}): Promise<void> {
  if (id === "" || id !== pathOf(o).basename(id) || id === "." || id === ".." || /[\\/]/.test(id)) return;
  await rm(cliTmpDir(serverData, id, o), { recursive: true, force: true, maxRetries: 3 });
}

/**
 * The start's sweep: this server's parent removed (no session's CLI runs then). A link or a file at
 * its name is removed, never followed; a folder of another user is left. Never fails the start.
 */
export async function sweepCliTmp(serverData: string, o: CliTmpOptions = {}): Promise<void> {
  const platform = o.platform ?? process.platform;
  const path = pathOf(o);
  const base = o.base ?? cliTmpBase(o.platform, o.env);
  const names = [`${CLI_TMP_PREFIX}${hashOf(serverData)}`, ...[recorded(serverData, o)].filter((n): n is string => n !== undefined)];
  for (const parent of names.map((n) => path.join(base, n))) {
    const st = await lstat(parent).catch(() => undefined);
    if (st === undefined) continue;
    // Only this user's: a squatter's link or folder is left to its owner (never followed).
    if (platform !== "win32" && st.uid !== (o.uid ?? process.getuid?.())) continue;
    if (st.isSymbolicLink() || !st.isDirectory()) await rm(parent, { force: true }).catch(() => 0);
    else await rm(parent, { recursive: true, force: true, maxRetries: 3 }).catch(() => 0);
  }
}
