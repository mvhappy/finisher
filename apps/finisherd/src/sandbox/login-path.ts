// The user's login `PATH` (owner answer O11, 2026-11-18, spec 7 §8.6.5): a CLI session's
// processes get the `PATH` the user's own terminal has, so the tools they installed under their
// home (mise, nvm, rustup, `~/.local/bin`) are found, and the session sandbox grants those
// entries' install roots read-only (`agent/sandbox-toolchain.ts`). `finisherd` may have been
// started by a service manager or a desktop launcher with a bare `PATH`, so it asks the user's
// login shell two ways at once: an interactive login shell (`$SHELL -i -l -c`: it reads what a
// terminal reads, `.zshrc` and `.bashrc` included, where `mise activate` and nvm usually live)
// and a plain login shell (`-l -c`: `.profile`, `.zprofile`; fast, and the answer when the
// interactive one is slow or broken). A csh-family shell is asked `-c` alone (tcsh takes `-l`
// only as its sole argument; `-c` reads `.tcshrc`/`.cshrc`). Each prints `PATH` between two random
// markers, so whatever its startup files print is ignored. The interactive answer wins when it
// comes within its limit, else the plain one. Each shell runs detached (a session of its own: an
// interactive shell takes no terminal from `finisherd`), with stdin closed, without `DISPLAY`,
// `WAYLAND_DISPLAY` and `SSH_ASKPASS` (a startup file cannot open a window or a password prompt)
// and with `FIN_RESOLVING_LOGIN_PATH=1` set (a startup file may skip slow work on it); once it has
// answered or its limit passed, its whole group is killed. With neither answer (no shell, both
// limits passed, no markers, no absolute entry) the session keeps `finisherd`'s own `PATH`.
// Not on Windows (no login shell).
//
// Once per server (`loginPathResolver`): an answer is kept for the server's life; a failed read
// is not: the server logs and warns `LOGIN_PATH_UNREAD {shell, attempts, retryInMs}` (in
// `server.status`, `agent.providers` and a session's start, `agent/warnings.ts`) and asks again
// on the first CLI sandbox opened after a backoff of 30 s, doubled per failure up to 10 min.
// A project's own tool versions (mise's `.mise.toml`, `.nvmrc`, `.tool-versions` in the project
// folder) do not reach this `PATH`: the shell runs in `finisherd`'s folder, not the project's.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync } from "node:fs";
import { userInfo } from "node:os";
import { basename, isAbsolute } from "node:path";
import type { AgentWarning } from "@finisher/contracts";

/** How long the interactive login shell may take (startup files that fetch secrets take seconds). */
export const INTERACTIVE_TIMEOUT_MS = 20_000;
/** How long the plain login shell may take. */
export const LOGIN_TIMEOUT_MS = 10_000;
/** What is read of a shell's output at most. */
const MAX_OUTPUT = 1 << 20;
/** The shells that take `-i` with `-l -c`. */
const INTERACTIVE = new Set(["bash", "zsh", "fish", "ksh", "mksh"]);
/** The csh family: `-l` only as the sole argument, so they are asked with `-c` alone. */
const CSH = new Set(["csh", "tcsh"]);
/** What the shells never get from `finisherd`'s environment (module docs). */
const STRIPPED = ["DISPLAY", "WAYLAND_DISPLAY", "SSH_ASKPASS"];
/** The first wait before a failed read is tried again (module docs). */
export const LOGIN_RETRY_MIN_MS = 30_000;
/** The longest wait between two reads that failed. */
export const LOGIN_RETRY_MAX_MS = 10 * 60_000;

export interface LoginPathOptions {
  readonly parent?: NodeJS.ProcessEnv;
  readonly platform?: NodeJS.Platform;
  /** The interactive shell's limit (default `INTERACTIVE_TIMEOUT_MS`). */
  readonly interactiveMs?: number;
  /** The plain login shell's limit (default `LOGIN_TIMEOUT_MS`). */
  readonly loginMs?: number;
}

/** The user's login shell: `SHELL` when it names an existing absolute file, else the account's, else `/bin/sh`. */
export function loginShell(parent: NodeJS.ProcessEnv = process.env, exists: (p: string) => boolean = existsSync): string {
  const named = parent.SHELL;
  if (named !== undefined && isAbsolute(named) && exists(named)) return named;
  let own: string | null | undefined;
  try {
    own = userInfo().shell;
  } catch {
    own = undefined;
  }
  return own !== undefined && own !== null && isAbsolute(own) && exists(own) ? own : "/bin/sh";
}

/** Reads the login `PATH` (module docs); `undefined` when it cannot be read. */
export async function resolveLoginPath(opts: LoginPathOptions = {}): Promise<string | undefined> {
  const platform = opts.platform ?? process.platform;
  if (platform === "win32") return undefined;
  const parent = opts.parent ?? process.env;
  const shell = loginShell(parent);
  const plain = askShell(shell, CSH.has(basename(shell)) ? [] : ["-l"], parent, opts.loginMs ?? LOGIN_TIMEOUT_MS);
  if (!INTERACTIVE.has(basename(shell))) return plain;
  const interactive = await askShell(shell, ["-i", "-l"], parent, opts.interactiveMs ?? INTERACTIVE_TIMEOUT_MS);
  return interactive ?? (await plain);
}

/** `shell` with `flags` and `-c`, asked for its `PATH` within `ms` (module docs). */
function askShell(shell: string, flags: readonly string[], parent: NodeJS.ProcessEnv, ms: number): Promise<string | undefined> {
  const mark = `__FIN_LOGIN_PATH_${randomBytes(8).toString("hex")}__`;
  const script = `printf '%s' '${mark}'; printenv PATH; printf '%s' '${mark}'`;
  return new Promise<string | undefined>((resolve) => {
    let child: ReturnType<typeof spawn>;
    try {
      const env: NodeJS.ProcessEnv = { ...parent, FIN_RESOLVING_LOGIN_PATH: "1" };
      for (const k of STRIPPED) delete env[k];
      child = spawn(shell, [...flags, "-c", script], { stdio: ["ignore", "pipe", "ignore"], detached: true, env });
    } catch {
      resolve(undefined);
      return;
    }
    let text = "";
    let done = false;
    const finish = (v: string | undefined) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      // The shell's whole group: whatever a startup file left running goes too.
      try {
        if (child.pid !== undefined) process.kill(-child.pid, "SIGKILL");
      } catch {
        // Already gone.
      }
      resolve(v === undefined ? undefined : parseLoginPath(v, mark));
    };
    const timer = setTimeout(() => finish(undefined), ms);
    child.stdout!.setEncoding("utf8");
    child.stdout!.on("data", (s: string) => {
      text += s;
      if (text.length > MAX_OUTPUT) finish(undefined);
      // Both markers seen: the answer is in, whatever the shell still does.
      else if (text.split(mark).length >= 3) finish(text);
    });
    child.on("error", () => finish(undefined));
    child.on("close", () => finish(text));
  });
}

/** The `PATH` between the first two `mark`s of `out`, its absolute entries only, or `undefined`. */
export function parseLoginPath(out: string, mark: string): string | undefined {
  const parts = out.split(mark);
  if (parts.length < 3) return undefined;
  const entries = parts[1]!
    .replace(/\r?\n$/, "")
    .split(":")
    .filter((e) => isAbsolute(e) && !e.includes("\n") && !e.includes("\0"));
  return entries.length === 0 ? undefined : [...new Set(entries)].join(":");
}

/**
 * The login `PATH` first, then `own`'s entries it lacks (what `finisherd` itself was given still
 * resolves), or `own` alone when there is no login `PATH`.
 */
export function mergePath(login: string | undefined, own: string | undefined): string | undefined {
  if (login === undefined) return own;
  const first = login.split(":");
  const rest = (own ?? "").split(":").filter((e) => e !== "" && !first.includes(e));
  return [...first, ...rest].join(":");
}

export interface LoginPathResolverOptions extends LoginPathOptions {
  /** The clock (tests). */
  readonly now?: () => number;
  /** Where a failed read is logged (the server's log). */
  readonly log?: (message: string) => void;
  /** The read itself (default `resolveLoginPath`; tests). */
  readonly read?: (opts: LoginPathOptions) => Promise<string | undefined>;
}

/** The server's login `PATH`: read on demand, an answer kept, a failure tried again later (module docs). */
export interface LoginPathResolver {
  (): Promise<string | undefined>;
  /** `LOGIN_PATH_UNREAD` while the last read failed; none once one answered. */
  warning(): AgentWarning | undefined;
}

/** `resolveLoginPath` once per server, a failed read tried again after a backoff (module docs). */
export function loginPathResolver(opts: LoginPathResolverOptions = {}): LoginPathResolver {
  const now = opts.now ?? Date.now;
  const read = opts.read ?? resolveLoginPath;
  let found: string | undefined;
  let pending: Promise<string | undefined> | undefined;
  let attempts = 0;
  let retryAt = 0;
  let warning: AgentWarning | undefined;
  const get = (): Promise<string | undefined> => {
    if (found !== undefined) return Promise.resolve(found);
    if (pending !== undefined) return pending;
    if (attempts > 0 && now() < retryAt) return Promise.resolve(undefined);
    pending = read(opts)
      .catch(() => undefined)
      .then((v) => {
        pending = undefined;
        if (v !== undefined) {
          found = v;
          attempts = 0;
          warning = undefined;
          return v;
        }
        attempts++;
        const wait = Math.min(LOGIN_RETRY_MIN_MS * 2 ** (attempts - 1), LOGIN_RETRY_MAX_MS);
        retryAt = now() + wait;
        const shell = loginShell(opts.parent ?? process.env);
        warning = {
          code: "LOGIN_PATH_UNREAD",
          message: "Your login shell did not tell Finisher its PATH, so agent sessions use the server's own PATH: tools you installed under your home (mise, nvm, rustup, ~/.local/bin) may not be found.",
          details: { shell, attempts, retryInMs: wait },
          fix: `Make sure \`${shell} -l -c 'printenv PATH'\` prints your PATH within ${LOGIN_TIMEOUT_MS / 1000} seconds; Finisher asks again on its own.`,
        };
        opts.log?.(`finisherd: LOGIN_PATH_UNREAD: ${shell} did not answer its PATH (attempt ${attempts}); asking again in ${Math.round(wait / 1000)} s`);
        return undefined;
      });
    return pending;
  };
  return Object.assign(get, { warning: () => warning });
}

/** The server's resolver's warning, for the agent runtime's warnings (`agent/warnings.ts`); none by default. */
let warningSource: () => AgentWarning | undefined = () => undefined;

/** `LOGIN_PATH_UNREAD` while the server's last read of the login `PATH` failed. */
export function loginPathWarning(): AgentWarning | undefined {
  return warningSource();
}

/** Makes `next` the source of `loginPathWarning` (the server's resolver; tests); returns the previous one. */
export function setLoginPathWarningSource(next: () => AgentWarning | undefined): () => AgentWarning | undefined {
  const prev = warningSource;
  warningSource = next;
  return prev;
}
