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
// `server.status`, `agent.providers` and a session's start, `agent/warnings.ts`; `retryInMs`
// counts down to the next read) and, on the first CLI sandbox opened after a backoff of 30 s,
// doubled per failure up to 10 min, asks again in the background: only the first read is waited
// for, so a session start never waits on a retry. Each agent runtime makes its own resolver the
// newest warning source and removes it when it stops (`agent/wiring.ts`), closing the resolver it
// made: a read in flight ends and its shells are killed. Nothing of a read keeps the process
// alive (its timer and pipes are unref'd) and an exiting process kills the shells.
// The same read prints the secret variables (`SECRET_VARS`: `SOPS_AGE_KEY_FILE`,
// `SOPS_AGE_SSH_PRIVATE_KEY_FILE`, `MISE_SOPS_AGE_KEY_FILE`, and `XDG_CONFIG_HOME` for sops's
// `$XDG_CONFIG_HOME/sops/age/keys.txt`), the files the session's profile then denies like the
// sensitive home paths (`LoginEnv.secretFiles`, `AgentInput.secretFiles`; #189); an answer without
// all of them is a failed read.
// After them it prints the CLI home variables (`HOME_VARS`: `CLAUDE_CONFIG_DIR`, `CODEX_HOME`;
// #874, owner decision B): the homes a user's terminal gives Claude Code and Codex, which
// `agent/cli-home-choice.ts` takes when `finisherd`'s own environment sets neither; kept as the
// shell printed them (a relative one is refused there, naming the login shell).
// A person's `agent.providers {fresh: true}` makes the resolver read again (`refresh`).
// A project's own tool versions (mise's `.mise.toml`, `.nvmrc`, `.tool-versions` in the project
// folder) do not reach this `PATH`: the shell runs in `finisherd`'s folder, not the project's.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync } from "node:fs";
import { userInfo } from "node:os";
import { basename, isAbsolute, posix } from "node:path";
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
  /** Ends the read at once, the shells killed (a stopping server). */
  readonly signal?: AbortSignal;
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

/** What the login shell answered: its `PATH`, and the secret files its `SECRET_VARS` name. */
export interface LoginEnv {
  readonly path: string;
  readonly secretFiles: readonly string[];
  /** The CLI home variables the shell sets (`HOME_VARS`), each only when set and one line. */
  readonly homes?: Readonly<Partial<Record<HomeVar, string>>>;
}

/** The CLI home variables the login read prints after `SECRET_VARS` (module docs). */
export const HOME_VARS = ["CLAUDE_CONFIG_DIR", "CODEX_HOME"] as const;
export type HomeVar = (typeof HOME_VARS)[number];


/** Reads the login `PATH` (module docs); `undefined` when it cannot be read. */
export async function resolveLoginPath(opts: LoginPathOptions = {}): Promise<string | undefined> {
  return (await resolveLoginEnv(opts))?.path;
}

/** [`resolveLoginPath`] with the secret files the same shell names. */
export async function resolveLoginEnv(opts: LoginPathOptions = {}): Promise<LoginEnv | undefined> {
  const platform = opts.platform ?? process.platform;
  if (platform === "win32") return undefined;
  const parent = opts.parent ?? process.env;
  const shell = loginShell(parent);
  const plain = askShell(shell, CSH.has(basename(shell)) ? [] : ["-l"], parent, opts.loginMs ?? LOGIN_TIMEOUT_MS, opts.signal);
  if (!INTERACTIVE.has(basename(shell))) return plain;
  const interactive = await askShell(shell, ["-i", "-l"], parent, opts.interactiveMs ?? INTERACTIVE_TIMEOUT_MS, opts.signal);
  return interactive ?? (await plain);
}

/**
 * `shell` with `flags` and `-c`, asked for its `PATH` and the secret variables (`SECRET_VARS`:
 * `SOPS_AGE_KEY_FILE`, `SOPS_AGE_SSH_PRIVATE_KEY_FILE`, `MISE_SOPS_AGE_KEY_FILE`,
 * `XDG_CONFIG_HOME`) within `ms` (module docs); an answer without every marker is none.
 */
function askShell(shell: string, flags: readonly string[], parent: NodeJS.ProcessEnv, ms: number, signal?: AbortSignal): Promise<LoginEnv | undefined> {
  const mark = `__FIN_LOGIN_PATH_${randomBytes(8).toString("hex")}__`;
  // Every value through the shell's own expansion, never the external `printenv`, which a login
  // `PATH` without `/usr/bin` cannot find on macOS (#868; a secret read empty there failed open);
  // `printf` is a builtin of the sh family. A csh-family shell has no `${V-}` and no builtin
  // `printf` (its markers already take `/usr/bin/printf`), so it prints the variables with its
  // builtin `printenv` (tcsh).
  const csh = CSH.has(basename(shell));
  const value = (v: string) => (csh ? `printenv ${v}` : `printf '%s\\n' "\${${v}-}"`);
  const script = [`printf '%s' '${mark}'`, `printf '%s\\n' "$PATH"`, `printf '%s' '${mark}'`, ...[...SECRET_VARS, ...HOME_VARS].flatMap((v) => [value(v), `printf '%s' '${mark}'`])].join("; ");
  return new Promise<LoginEnv | undefined>((resolve) => {
    if (signal?.aborted === true) {
      resolve(undefined);
      return;
    }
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
    // The shell's whole group: whatever a startup file left running goes too.
    const kill = () => {
      try {
        if (child.pid !== undefined) process.kill(-child.pid, "SIGKILL");
      } catch {
        // Already gone.
      }
    };
    const finish = (v: string | undefined) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      signal?.removeEventListener("abort", aborted);
      process.removeListener("exit", kill);
      kill();
      resolve(v === undefined ? undefined : parseLoginEnv(v, mark));
    };
    const aborted = () => finish(undefined);
    // Nothing of the read keeps `finisherd` alive (a stopping server does not wait on a hanging
    // startup file), and an exiting `finisherd` takes the shells with it.
    const timer = setTimeout(() => finish(undefined), ms);
    timer.unref();
    child.unref();
    (child.stdout as { unref?: () => void } | null)?.unref?.();
    process.once("exit", kill);
    signal?.addEventListener("abort", aborted, { once: true });
    child.stdout!.setEncoding("utf8");
    child.stdout!.on("data", (s: string) => {
      text += s;
      if (text.length > MAX_OUTPUT) finish(undefined);
      // Every marker seen: the answer is in, whatever the shell still does.
      else if (text.split(mark).length >= 3 + SECRET_VARS.length + HOME_VARS.length) finish(text);
    });
    child.on("error", () => finish(undefined));
    child.on("close", () => finish(text));
  });
}

/**
 * The variables the login read prints after `PATH`, each naming a secret file the session's
 * profile denies (#189): sops's age key and SSH key files, mise's own sops key setting, and
 * `XDG_CONFIG_HOME` (sops's default `$XDG_CONFIG_HOME/sops/age/keys.txt`).
 */
export const SECRET_VARS = ["SOPS_AGE_KEY_FILE", "SOPS_AGE_SSH_PRIVATE_KEY_FILE", "MISE_SOPS_AGE_KEY_FILE", "XDG_CONFIG_HOME"] as const;

/** The secret files `env` names (`SECRET_VARS`), normalised; `XDG_CONFIG_HOME` gives sops's default under it. */
export function secretFilesOf(env: Readonly<Record<string, string | undefined>>): string[] {
  const out = SECRET_VARS.map((v) => {
    const value = env[v];
    if (value === undefined) return undefined;
    return secretFile(v === "XDG_CONFIG_HOME" ? `${value}/sops/age/keys.txt` : value);
  });
  return [...new Set(out.filter((f): f is string => f !== undefined))];
}

/**
 * The login `PATH` and secret files `out` holds, or `undefined` when a marker is missing: a read
 * that stopped before the secret variables is a failed read (`LOGIN_PATH_UNREAD`), never an
 * empty list (fail closed).
 */
export function parseLoginEnv(out: string, mark: string): LoginEnv | undefined {
  if (out.split(mark).length < 3 + SECRET_VARS.length + HOME_VARS.length) return undefined;
  const path = parseLoginPath(out, mark);
  return path === undefined ? undefined : { path, secretFiles: parseLoginFiles(out, mark), homes: parseLoginHomes(out, mark) };
}

/**
 * The CLI home variables the marks of `out` hold after the secret ones (`HOME_VARS`): set and not
 * blank. A value with a CR or LF in it is kept as printed (only `printf`'s own newline dropped),
 * for `cli-home-core.ts` to refuse it `homeHasNewline` naming the login shell (review of
 * e1c555581), never a silent fall back to the default home.
 */
export function parseLoginHomes(out: string, mark: string): Partial<Record<HomeVar, string>> {
  const parts = out.split(mark);
  const homes: Partial<Record<HomeVar, string>> = {};
  HOME_VARS.forEach((v, k) => {
    const n = 2 + SECRET_VARS.length + k;
    const value = parts[n]?.replace(/\r?\n$/, "");
    if (value !== undefined && value.trim() !== "" && n < parts.length - 1 && !value.includes("\0")) homes[v] = value;
  });
  return homes;
}

/** The secret files the marks of `out` hold after `PATH`, one per `SECRET_VARS` entry, normalised. */
export function parseLoginFiles(out: string, mark: string): string[] {
  const parts = out.split(mark);
  if (parts.length < 4) return [];
  const env: Record<string, string> = {};
  SECRET_VARS.forEach((v, k) => {
    const value = parts[2 + k]?.replace(/\r?\n$/, "");
    if (value !== undefined && value !== "" && 2 + k < parts.length - 1) env[v] = value;
  });
  return secretFilesOf(env);
}

/**
 * A secret file's path as fin-sandbox takes it (re-check 3 of #189: an unnormalised path refuses
 * the whole policy): absolute, `//`, `.` and `..` folded, no trailing `/`, never `/` itself; else
 * `undefined` (dropped).
 */
export function secretFile(v: string): string | undefined {
  if (v === "" || !isAbsolute(v) || /[\n\r\0]/.test(v)) return undefined;
  const n = posix.normalize(v).replace(/\/+$/, "");
  return n === "" || n === "/" ? undefined : n;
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
 * resolves), or `own` alone when there is no login `PATH`; `delimiter` is `;` for a Windows `PATH`.
 */
export function mergePath(login: string | undefined, own: string | undefined, delimiter = ":"): string | undefined {
  if (login === undefined) return own;
  const first = login.split(delimiter);
  const rest = (own ?? "").split(delimiter).filter((e) => e !== "" && !first.includes(e));
  return [...first, ...rest].join(delimiter);
}

export interface LoginPathResolverOptions extends LoginPathOptions {
  /** The clock (tests). */
  readonly now?: () => number;
  /** Where a failed read is logged (the server's log). */
  readonly log?: (message: string) => void;
  /** The read itself (default `resolveLoginEnv`; tests: the `PATH` alone, no secret files). */
  readonly read?: (opts: LoginPathOptions) => Promise<string | undefined>;
  /** The read with its secret files (tests; `read` wins when both are given). */
  readonly readEnv?: (opts: LoginPathOptions) => Promise<LoginEnv | undefined>;
}

/** The server's login `PATH`: read on demand, an answer kept, a failure tried again later (module docs). */
export interface LoginPathResolver {
  (): Promise<string | undefined>;
  /** The secret files the answered read named (`SOPS_AGE_KEY_FILE`), none before an answer. */
  secretFiles(): readonly string[];
  /** The CLI home variables the login shell sets (`HOME_VARS`): awaits the read as a call does; none without an answer. */
  homes(): Promise<Readonly<Partial<Record<HomeVar, string>>>>;
  /** Reads again on the next call (a person's `agent.providers {fresh: true}`, #874); the last answer stands meanwhile only for `secretFiles`. */
  refresh(): void;
  /** `LOGIN_PATH_UNREAD` while the last read failed, `retryInMs` counted down to the next read; none once one answered. */
  warning(): AgentWarning | undefined;
  /** Ends a read in flight (its shells killed) and starts no other: the server stops. */
  close(): void;
}

/** What a person runs to see what Finisher asks `shell` (the flags it uses, each with its limit). */
function shellFix(shell: string, opts: LoginPathOptions): string {
  const name = basename(shell);
  const cmd = (flags: string) => `\`${shell} ${flags}-c 'printenv PATH'\``;
  const login = `${(opts.loginMs ?? LOGIN_TIMEOUT_MS) / 1000} seconds`;
  const ask = CSH.has(name)
    ? `${cmd("")} prints your PATH within ${login}`
    : INTERACTIVE.has(name)
      ? `${cmd("-i -l ")} prints your PATH within ${(opts.interactiveMs ?? INTERACTIVE_TIMEOUT_MS) / 1000} seconds, or ${cmd("-l ")} within ${login}`
      : `${cmd("-l ")} prints your PATH within ${login}`;
  return `Make sure ${ask}; Finisher asks again on its own.`;
}

/**
 * `resolveLoginPath` once per server (module docs): the first read is awaited by its callers; after
 * a failure, a read starts in the background once the backoff has passed, and callers meanwhile
 * get `undefined` at once (the session keeps `finisherd`'s `PATH`), so no session start waits on a
 * retry, however long a startup file hangs.
 */
export function loginPathResolver(opts: LoginPathResolverOptions = {}): LoginPathResolver {
  const now = opts.now ?? Date.now;
  const read = async (o: LoginPathOptions): Promise<LoginEnv | undefined> => {
    if (opts.read !== undefined) {
      const path = await opts.read(o);
      return path === undefined ? undefined : { path, secretFiles: [] };
    }
    return (opts.readEnv ?? resolveLoginEnv)(o);
  };
  let secrets: readonly string[] = [];
  let homes: Readonly<Partial<Record<HomeVar, string>>> = {};
  const shell = () => loginShell(opts.parent ?? process.env);
  const stop = new AbortController();
  let found: string | undefined;
  let first: Promise<string | undefined> | undefined;
  let retrying = false;
  let attempts = 0;
  let retryAt = 0;
  // Bumped by `refresh`: a read begun before it never publishes after it (review of e1c555581).
  let generation = 0;
  const attempt = (): Promise<string | undefined> => {
    const gen = generation;
    return read({ ...opts, signal: stop.signal })
      .catch(() => undefined)
      .then((e) => {
        // Stale: its own callers get its answer, the resolver keeps the newer read's.
        if (gen !== generation) return e?.path;
        if (e !== undefined) {
          found = e.path;
          secrets = e.secretFiles;
          homes = e.homes ?? {};
          attempts = 0;
          return e.path;
        }
        attempts++;
        const wait = Math.min(LOGIN_RETRY_MIN_MS * 2 ** (attempts - 1), LOGIN_RETRY_MAX_MS);
        retryAt = now() + wait;
        if (stop.signal.aborted) return undefined;
        try {
          opts.log?.(`finisherd: LOGIN_PATH_UNREAD: ${shell()} did not answer its PATH (attempt ${attempts}); asking again in ${Math.round(wait / 1000)} s`);
        } catch {
          // A log that fails loses the line, never the read.
        }
        return undefined;
      });
  };
  const get = (): Promise<string | undefined> => {
    if (found !== undefined) return Promise.resolve(found);
    if (stop.signal.aborted) return first ?? Promise.resolve(undefined);
    if (attempts === 0) return (first ??= attempt());
    if (!retrying && now() >= retryAt) {
      retrying = true;
      void attempt()
        .catch(() => undefined)
        .finally(() => {
          retrying = false;
        });
    }
    return Promise.resolve(undefined);
  };
  const warning = (): AgentWarning | undefined => {
    if (found !== undefined || attempts === 0) return undefined;
    const sh = shell();
    return {
      code: "LOGIN_PATH_UNREAD",
      message: "Your login shell did not tell Finisher its PATH, so agent sessions use the server's own PATH: tools you installed under your home (mise, nvm, rustup, ~/.local/bin) may not be found.",
      details: { shell: sh, attempts, retryInMs: Math.max(0, retryAt - now()) },
      fix: shellFix(sh, opts),
    };
  };
  const refresh = () => {
    if (stop.signal.aborted) return;
    generation++;
    retrying = false;
    found = undefined;
    first = undefined;
    attempts = 0;
    retryAt = 0;
  };
  return Object.assign(get, { warning, secretFiles: () => secrets, homes: async () => ((await get()) === undefined ? {} : homes), refresh, close: () => stop.abort() });
}

/** The agent runtimes' warning sources, newest last (`agent/wiring.ts`); none by default. */
const warningSources: Array<() => AgentWarning | undefined> = [];

/** `LOGIN_PATH_UNREAD` while the newest runtime's last read of the login `PATH` failed. */
export function loginPathWarning(): AgentWarning | undefined {
  return warningSources.at(-1)?.();
}

/**
 * Makes `source` the newest source of `loginPathWarning` (an agent runtime's resolver; tests);
 * the function it returns removes that one alone, so a runtime stopping first hands the warning
 * back to the one built before it.
 */
export function pushLoginPathWarningSource(source: () => AgentWarning | undefined): () => void {
  const own = { source };
  const fn = () => own.source();
  warningSources.push(fn);
  return () => {
    const n = warningSources.lastIndexOf(fn);
    if (n >= 0) warningSources.splice(n, 1);
  };
}
