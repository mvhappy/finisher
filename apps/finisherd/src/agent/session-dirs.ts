// An agent session's directories in server data (spec §8.5, §8.6; plan 7C Task 11):
// `<server-data>/agents/<sessionId>/` holds `credential.json` (written by `credentials.ts`,
// 0600), `settings/` (what Finisher writes for the provider; read-only to the sandbox),
// `tmp/` (`TMPDIR`), `provider/` (a per-session directory for a harness that wants one; since
// plan 7D Task 19 no CLI uses it as its configuration directory: Claude Code and Codex run on
// the user's own home, `cli-home.ts`), `git/` (the session's git configuration) and `blobs/`
// (product state, denied to the sandbox). Every directory is private (0700); an existing one is
// made private again. `<server-data>/providers/` is no longer used (spec §8.6.1).
//
// Windows: there are no modes. Server data is private (a protected owner-only DACL, `config.ts`
// `ensurePrivateDir`), so each directory made here inherits owner-only access, and the ACL
// broker (plan 7C Task 10) grants these directories to the session's capability SID with the
// masks the policy gives each (`sandbox.ts`, from fin-sandbox's grant table: `settings/`,
// `git/` and `credential.json` read, `tmp/`, `provider/` and `localappdata/` modify, `blobs/`
// nothing). An existing directory's DACL is left as it is: it holds the broker's live grants
// of the session's other open scopes, which the broker does not re-apply (it trusts its log).
// So a write root the container deleted (its mask includes delete) and an open made again is
// made without its grant for the rest of the session: only the session itself loses it.
// What a sandboxed process planted at a directory's name (a junction, a file link, a file) is
// removed, never followed, as on Unix.
import { constants } from "node:fs";
import { createHash } from "node:crypto";
import { chmod, lstat, mkdir, open, readdir, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { posix, win32 } from "node:path";
import type { Harness } from "@finisher/contracts";
import { sameFile } from "../file-identity.ts";
import { sandboxSessionGitConfig } from "@finisher/fin-node";
import { ulid } from "../control/ulid.ts";
import { finError } from "../errors.ts";

export interface SessionDirs {
  /** `<server-data>/agents/<sessionId>`. */
  readonly dir: string;
  readonly credential: string;
  readonly settings: string;
  readonly tmp: string;
  readonly provider: string;
  readonly git: string;
  /** `git/config`: the file `GIT_CONFIG_GLOBAL` names. */
  readonly gitConfig: string;
  readonly blobs: string;
  /** `tmp/gnupg`: a private `GNUPGHOME` (spec §8.3), so no user's keyring is reached. */
  readonly gnupg: string;
  /**
   * `tmp/home`: a host sandbox's `HOME`, and a Claude Code session's (plan 7D Decision 5), so no
   * rc file or CLI state of the user's home is read (`sandbox-env.ts`).
   */
  readonly home: string;
  /** Windows: `localappdata/`, the session's `LOCALAPPDATA` (S9 point 7). */
  readonly localAppData: string;
}

/** The directory names under `<server-data>/agents/<sessionId>/`, spelled for `platform`. */
export function sessionDirs(agentsRoot: string, sessionId: string, platform: NodeJS.Platform = process.platform): SessionDirs {
  const { join } = platform === "win32" ? win32 : posix;
  const dir = join(agentsRoot, sessionId);
  const git = join(dir, "git");
  const tmp = join(dir, "tmp");
  return {
    dir,
    credential: join(dir, "credential.json"),
    settings: join(dir, "settings"),
    tmp,
    provider: join(dir, "provider"),
    git,
    gitConfig: join(git, "config"),
    blobs: join(dir, "blobs"),
    gnupg: join(tmp, "gnupg"),
    home: join(tmp, "home"),
    localAppData: join(dir, "localappdata"),
  };
}

export interface EnsureOptions {
  readonly platform?: NodeJS.Platform;
}

/**
 * Makes `p` a private directory (0700) without following anything planted there: `tmp/` and
 * `provider/` are the session's write roots, so a name inside them (`tmp/gnupg`) may be a link
 * a sandboxed process made. An existing directory is opened `O_DIRECTORY | O_NOFOLLOW` and
 * `fchmod`ed; anything else of that name (a link, a file) is removed first, never followed.
 * Windows: `lstat` of the name itself (a junction or a link reads as a link); anything but a
 * real directory is removed and the directory made, inheriting server data's owner-only DACL.
 */
async function privateDir(p: string, platform: NodeJS.Platform): Promise<void> {
  if (platform === "win32") {
    const st = await lstat(p).catch((e: NodeJS.ErrnoException) => {
      if (e.code === "ENOENT") return undefined;
      throw e;
    });
    if (st?.isDirectory() === true) return;
    // `rm` of a link or junction removes the link alone, never its target.
    if (st !== undefined) await rm(p, { force: true });
    await mkdir(p).catch(async (e: NodeJS.ErrnoException) => {
      // Another open of the session made it meanwhile: a real directory is as good.
      if (e.code !== "EEXIST" || (await lstat(p)).isDirectory() !== true) throw e;
    });
    return;
  }
  await mkdir(p, { mode: 0o700 }).catch((e: NodeJS.ErrnoException) => {
    if (e.code !== "EEXIST") throw e;
  });
  const flags = constants.O_RDONLY | constants.O_DIRECTORY | constants.O_NOFOLLOW;
  let fh = await open(p, flags).catch(() => undefined);
  if (fh === undefined) {
    await rm(p, { force: true });
    await mkdir(p, { mode: 0o700 });
    fh = await open(p, flags);
  }
  try {
    // `mkdir` leaves an existing directory's mode as it was.
    await fh.chmod(0o700);
  } finally {
    await fh.close();
  }
}

/** Makes the session's directories (0700) and its git configuration; answers their names. */
export async function ensureSessionDirs(agentsRoot: string, sessionId: string, opts: EnsureOptions = {}): Promise<SessionDirs> {
  const platform = opts.platform ?? process.platform;
  // Real directories: spelled as this host spells paths (`platform` only picks the behaviour).
  const d = sessionDirs(agentsRoot, sessionId);
  // `agents/` is the server's (never a write root); below it, one level at a time.
  await mkdir(agentsRoot, { recursive: true, mode: 0o700 });
  const dirs = [d.dir, d.settings, d.tmp, d.provider, d.git, d.blobs, d.gnupg, d.home, ...(platform === "win32" ? [d.localAppData] : [])];
  for (const p of dirs) await privateDir(p, platform);
  // `git/` is not writable inside the sandbox, so its file cannot have been replaced.
  await writeFile(d.gitConfig, sandboxSessionGitConfig(), { mode: 0o600 });
  if (platform !== "win32") await chmod(d.gitConfig, 0o600);
  return d;
}

/** The prefix of a host sandbox's directory name: `agents/host-<ulid>/` (no session has it). */
export const HOST_PREFIX = "host-";

/** A host sandbox's id: `host-` and an upper-case ULID (`removeHostDirs` takes nothing else). */
export const HOST_ID = /^host-[0-9A-Z]{26}$/;

/** A new host sandbox id. */
export const newHostId = () => `${HOST_PREFIX}${ulid().toUpperCase()}`;

/**
 * A host sandbox's throwaway directory `agents/host-<ulid>/` (plan 7D Task 3b: detection and the
 * probe start a CLI without a session): the session layout (`settings/`, `tmp/`, `provider/`,
 * `git/`, `blobs/`, all 0700), never a credential. The id is chosen first (`id`: tests), so a
 * creation that fails part-way is removed before the error is passed on. `removeHostDirs`
 * deletes it.
 */
export async function ensureHostDirs(agentsRoot: string, opts: EnsureOptions & { readonly id?: string } = {}): Promise<{ readonly id: string; readonly dirs: SessionDirs }> {
  const id = opts.id ?? newHostId();
  try {
    return { id, dirs: await ensureSessionDirs(agentsRoot, id, opts) };
  } catch (e) {
    await removeHostDirs(agentsRoot, id).catch(() => 0);
    throw e;
  }
}

/** Removes the host sandbox `id`'s directory, only one named `host-<ulid>` directly under `agentsRoot`. */
export async function removeHostDirs(agentsRoot: string, id: string): Promise<void> {
  if (!HOST_ID.test(id)) throw new Error(`not a host sandbox's directory: ${JSON.stringify(id)}`);
  await rm(sessionDirs(agentsRoot, id).dir, { recursive: true, force: true, maxRetries: 3 });
}

/**
 * The server's host project folder (plan 7D Task 3b): `fin-sandbox`'s `agent` input needs a
 * project folder, and a host sandbox has none, so each server keeps one empty folder outside
 * server data, `<root>/fin-host-<hash of server data>` (`root`: the OS temporary directory unless
 * the server names another), and each host sandbox uses only `workspace/host-<ulid>/` in it. One
 * stable folder, not one per run: on Windows the container profile and the folder's grant
 * follow the project folder. `root` and `serverData` canonical.
 */
export function hostProjectDir(root: string, serverData: string): string {
  const { join } = process.platform === "win32" ? win32 : posix;
  return join(root, `fin-host-${createHash("sha256").update(serverData).digest("hex").slice(0, 16)}`);
}

/**
 * Makes (once) or checks the host project folder of `hostProjectDir(root, serverData)` and
 * answers it: a real directory (never a link, a junction or a file planted at its name, which is
 * refused, not followed or removed), owned by this user and private (0700, made so again), whose
 * canonical path is itself. Windows: no modes or owner check (the temporary directory is the
 * user's own); the link check holds.
 */
export async function ensureHostProject(root: string, serverData: string, opts: EnsureOptions = {}): Promise<string> {
  const platform = opts.platform ?? process.platform;
  const base = await realpath(root).catch(() => root);
  const dir = hostProjectDir(base, await realpath(serverData).catch(() => serverData));
  const refuse = (need: string): never => {
    throw finError("SANDBOX_UNAVAILABLE", `the host project folder is not usable: ${need}`, { profile: "agent", os: platform, need: `a private host project folder (${need})` });
  };
  await mkdir(base, { recursive: true, mode: 0o700 });
  await mkdir(dir, { mode: 0o700 }).catch((e: NodeJS.ErrnoException) => {
    if (e.code !== "EEXIST") throw e;
  });
  const st = await lstat(dir, { bigint: true });
  if (st.isSymbolicLink() || !st.isDirectory()) refuse("not a directory");
  if (platform !== "win32") {
    if (st.uid !== BigInt(process.getuid?.() ?? -1)) refuse("not owned by this user");
    const fh = await open(dir, constants.O_RDONLY | constants.O_DIRECTORY | constants.O_NOFOLLOW).catch(() => refuse("not a directory"));
    try {
      // Bigint identities: Number ones collide past 2^53 (`file-identity.ts`).
      const at = await fh.stat({ bigint: true });
      if (!sameFile(at, st)) refuse("replaced while checked");
      await fh.chmod(0o700);
    } finally {
      await fh.close();
    }
  }
  if ((await realpath(dir)) !== dir) refuse("not its own canonical path");
  return dir;
}

/**
 * The start's sweep (plan 7D Task 3b; no host sandbox is alive then): removes every
 * `agents/host-<ulid>/` a crash left and this server's host project folder (a link or a file at
 * its name is removed, never followed; a folder of another user is left). Never fails the start.
 */
export async function sweepHostSandboxes(serverData: string, opts: { readonly hostRoot?: string; readonly platform?: NodeJS.Platform } = {}): Promise<void> {
  const platform = opts.platform ?? process.platform;
  const data = await realpath(serverData).catch(() => serverData);
  const agents = (process.platform === "win32" ? win32 : posix).join(data, "agents");
  const names = await readdir(agents).catch(() => [] as string[]);
  for (const n of names) if (HOST_ID.test(n)) await removeHostDirs(agents, n).catch(() => 0);
  const root = await realpath(opts.hostRoot ?? tmpdir()).catch(() => opts.hostRoot ?? tmpdir());
  const dir = hostProjectDir(root, data);
  const st = await lstat(dir).catch(() => undefined);
  if (st === undefined) return;
  if (st.isSymbolicLink() || !st.isDirectory()) await rm(dir, { force: true }).catch(() => 0);
  else if (platform === "win32" || st.uid === process.getuid?.()) await rm(dir, { recursive: true, force: true, maxRetries: 3 }).catch(() => 0);
}

/**
 * The variable naming the session's `provider/` (§8.5): only the `fake` harness's
 * (`FIN_FAKE_PROVIDER_DIR`). Claude Code's `CLAUDE_CONFIG_DIR` and Codex's `CODEX_HOME` are never
 * a session's (plan 7D Task 19): the CLI process alone has them, and only as `finisherd` does.
 */
export const PROVIDER_DIR_ENV: Readonly<Partial<Record<Harness, string>>> = {
  fake: "FIN_FAKE_PROVIDER_DIR",
};

/**
 * What Codex would load from its `CODEX_HOME` as configuration, instructions or extensions
 * (plan 7E Decision 6, with Task 0's `.env`, `environments.toml`, `agents/` and
 * `managed_config.toml`): exact names, compared in any case (macOS and Windows find
 * `CONFIG.TOML` as `config.toml`). With `*.config.toml` and `AGENTS*.md` (`plantedName`).
 */
export const PROVIDER_PLANTED: ReadonlyArray<string> = [
  "config.toml",
  "hooks.json",
  "rules",
  "skills",
  "prompts",
  "plugins",
  "requirements.toml",
  ".env",
  "environments.toml",
  "agents",
  "managed_config.toml",
];

/**
 * `name` (one entry of `provider/`) is one Codex would load: `PROVIDER_PLANTED`, `*.config.toml`,
 * `AGENTS*.md`, in any case, or **any name that is not printable ASCII**: a case-insensitive
 * file system folds Unicode (APFS and NTFS find `ſkills`, with U+017F, or `skılls`, with
 * U+0131, as `skills`, which `toLowerCase` does not), so such a name fails closed. Codex itself
 * writes only ASCII names there (plan 7E Task 0's list).
 */
export function plantedName(name: string): boolean {
  if (!/^[\x20-\x7e]+$/.test(name)) return true;
  // Windows drops trailing dots and spaces (`config.toml.` opens `config.toml`).
  const n = name.toLowerCase().replace(/[. ]+$/, "");
  return PROVIDER_PLANTED.includes(n) || n.endsWith(".config.toml") || (n.startsWith("agents") && n.endsWith(".md"));
}

/**
 * Provider directory hygiene (plan 7E Decision 6), before each instance: lists `provider/` by
 * name only (`readdir`, no `stat`, so nothing is followed or opened: a link named
 * `config.toml` is refused as a file of that name is) and refuses `PROVIDER_VERSION {missing:
 * "isolation", item}` if a session planted something Codex would load there for its own resume.
 * A `provider/` not made yet holds nothing.
 */
export async function providerDirClean(dirs: Pick<SessionDirs, "provider">): Promise<void> {
  const names = await readdir(dirs.provider).catch((e: NodeJS.ErrnoException) => {
    if (e.code === "ENOENT") return [] as string[];
    throw e;
  });
  const item = names.find(plantedName);
  if (item !== undefined) {
    throw finError("PROVIDER_VERSION", `the session's provider directory holds ${JSON.stringify(item)}, which the CLI would load`, { missing: "isolation", item }, "end the session and start a new one");
  }
}
