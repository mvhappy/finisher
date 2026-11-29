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
// - **Removed** with the session (`blobs.ts` `removeSessionDir`) or with a host sandbox; the start
//   sweeps this server's parent (`sweepCliTmp`, beside `sweepHostSandboxes`), never another's.
import { constants, lstatSync, realpathSync } from "node:fs";
import { createHash } from "node:crypto";
import { lstat, mkdir, open, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { posix, win32 } from "node:path";
import { finError } from "../errors.ts";
import { within } from "./cli-paths.ts";
import { privateDir } from "./session-dirs.ts";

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
    return realpathSync(p);
  } catch {
    return p;
  }
};

/** The base the parent lies in (module docs). */
export function cliTmpBase(platform: NodeJS.Platform = process.platform, env: Readonly<Record<string, string | undefined>> = process.env): string {
  const xdg = env.XDG_RUNTIME_DIR;
  if (platform === "linux" && xdg !== undefined && posix.isAbsolute(xdg)) {
    try {
      const st = lstatSync(xdg);
      if (st.isDirectory() && !st.isSymbolicLink() && st.uid === process.getuid?.() && (st.mode & 0o777) === 0o700) return resolved(xdg);
    } catch {
      // gone or unreadable: the OS temporary directory
    }
  }
  return resolved(tmpdir());
}

const pathOf = (o: CliTmpOptions) => ((o.platform ?? process.platform) === "win32" ? win32 : posix);

/** This server's parent, `<base>/fin-cli-<hash>`. */
export function cliTmpParent(serverData: string, o: CliTmpOptions = {}): string {
  const hash = createHash("sha256").update(resolved(serverData)).digest("hex").slice(0, 16);
  return pathOf(o).join(o.base ?? cliTmpBase(o.platform, o.env), `${CLI_TMP_PREFIX}${hash}`);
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
  const parent = cliTmpParent(serverData, o);
  const dir = cliTmpDir(serverData, id, o);
  await mkdir(parent, { mode: 0o700 }).catch((e: NodeJS.ErrnoException) => {
    if (e.code !== "EEXIST") throw e;
  });
  const st = await lstat(parent);
  if (st.isSymbolicLink() || !st.isDirectory()) throw unusable("its parent folder is a link or not a directory");
  if (platform !== "win32") await ownPrivate(parent, uid, "its parent folder");
  await privateDir(dir, platform);
  if (platform !== "win32") await ownPrivate(dir, uid, "the session's folder");
  const real = await realpath(dir);
  if (denyRoots.some((r) => within(real, r, platform) || within(dir, r, platform))) throw unusable(`${real} lies in a folder agents are denied reading`);
  return dir;
}

/** Removes the session's CLI temporary directory (no error when it is gone). */
export async function removeCliTmp(serverData: string, id: string, o: CliTmpOptions = {}): Promise<void> {
  if (id === "" || id !== pathOf(o).basename(id) || id === "." || id === "..") return;
  await rm(cliTmpDir(serverData, id, o), { recursive: true, force: true, maxRetries: 3 });
}

/**
 * The start's sweep: this server's parent removed (no session's CLI runs then). A link or a file at
 * its name is removed, never followed; a folder of another user is left. Never fails the start.
 */
export async function sweepCliTmp(serverData: string, o: CliTmpOptions = {}): Promise<void> {
  const platform = o.platform ?? process.platform;
  const parent = cliTmpParent(serverData, o);
  const st = await lstat(parent).catch(() => undefined);
  if (st === undefined) return;
  if (st.isSymbolicLink() || !st.isDirectory()) await rm(parent, { force: true }).catch(() => 0);
  else if (platform === "win32" || st.uid === (o.uid ?? process.getuid?.())) await rm(parent, { recursive: true, force: true, maxRetries: 3 }).catch(() => 0);
}
