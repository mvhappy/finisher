// The eval server (plan 7H Decision 13): one `finisherd` per run, its data in
// `archive/evals/<date>/<runId>/server/` (git-ignored), its settings written before it starts.
//
// - **The run folder** is under the checkout's `archive/` and nowhere else (`checkRunDir`): a
//   path that leaves it, by `..` or by a link, is refused (`EVAL_RUN_DIR`).
// - **Settings** (`writeSettings`): both agent CLIs off unless a harness turns one on (the e2e
//   guard `scripts/e2e/cli-guard.mjs` refuses a real one), `privacy` diagnostics and training
//   off (Decision 12; also `FIN_DIAGNOSTICS=off` and `FIN_TRAINING=off` in its environment), the
//   `fin` the agent runs, font fetching off (`fonts.autoFetch: false`, `FIN_FONTS_OFFLINE=1`: a
//   run never leaves the machine for a font, and a caption's layout never depends on what a
//   fetch brought; until a task pins its fonts in a cache, its captions are unmeasured), and no
//   provider key: no key is ever stored (OpenRouter is not a variant, Decision 17).
// - **The environment** is the runner's and the harness's without any API-key variable
//   (`API_KEY_VARS`, any `FIN_*_KEY`; Decision 17), so neither the server nor a child of it
//   (`fin`, a CLI) sees one.
// - **The process** is started as `scripts/e2e/lib.mjs` `startServer` starts one (its command,
//   its agent-switch guard, its readiness on `finisherd.json`, and its `consoleRpc` and
//   `socketCall` for every call), with one difference: its stderr goes to `server/server.log`,
//   not to a pipe, so the server outlives a runner that is killed (a pipe whose reader is gone
//   fails the server's next write), and `pnpm eval resume` can attach to it (`attachServer`)
//   and wait for the session it is running.
// - **The socket** is `<server-data>/run/fin.sock` (finisherd takes no other socket path), a Unix
//   socket path holds at most 104 bytes (macOS; Linux 108), and finisherd refuses server data that
//   is a link (`SERVER_DATA_UNSAFE`). So when the run folder is deeper than a socket allows, the
//   server's data is a real private folder at a short path (`shortServerData`: under the user's
//   cache folder, else the temp folder) and `<run>/server` is a link to it: everything the runner
//   reads goes through the link, finisherd sees only the real folder, and `run.json` names it so
//   `pnpm eval resume` can put the link back.
import { spawn } from "node:child_process";
import { chmodSync, closeSync, existsSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const REPO = fileURLToPath(new URL("../../../", import.meta.url));

export class ServerError extends Error {
  readonly code: "EVAL_RUN_DIR" | "EVAL_SERVER";
  constructor(code: "EVAL_RUN_DIR" | "EVAL_SERVER", message: string) {
    super(message);
    this.name = "ServerError";
    this.code = code;
  }
}

/** What this module uses of `scripts/e2e/lib.mjs` and `cli-guard.mjs` (plain modules, typed here). */
interface E2eLib {
  serverCommand(serverData: string): [string, string[]];
  waitFor<T>(what: string, predicate: () => T | undefined, timeoutMs: number, onTimeout?: () => string): Promise<T>;
  socketCall(server: ServerRef, tag: string, payload: unknown, credential?: string, options?: { confirm?: boolean }): Promise<unknown>;
  consoleRpc(server: ServerRef, tag: string, payload: unknown, options?: { confirm?: boolean }): Promise<unknown>;
  START_TIMEOUT_MS: number;
}
interface CliGuard {
  checkAgentSwitches(serverData: string): void;
}

let libs: Promise<{ lib: E2eLib; guard: CliGuard }> | undefined;
const e2e = () =>
  (libs ??= Promise.all([import(pathToFileURL(join(REPO, "scripts/e2e/lib.mjs")).href), import(pathToFileURL(join(REPO, "scripts/e2e/cli-guard.mjs")).href)]).then(([lib, guard]) => ({
    lib: lib as E2eLib,
    guard: guard as CliGuard,
  })));

/** What `lib.mjs`'s calls need of a server: its info file and the data its keys are in. */
export interface ServerRef {
  readonly serverData: string;
  readonly info: { readonly pid: number; readonly socket: string; readonly wsPort: number };
}

export interface EvalServer extends ServerRef {
  /** `<run>/server`: the server data, or a link to it (`serverData`, a short real folder, `shortServerData`). */
  readonly dataDir: string;
  readonly pid: number;
  /** Resolves with the exit code or signal when the process ends (a server this runner started), or never (an attached one). */
  readonly exited: Promise<number | string>;
  /** Whether the process is gone. */
  dead(): boolean;
  /** True when attached to a server an earlier runner started (`attachServer`). */
  readonly attached: boolean;
}

/** `<root>/archive/evals/<date>/<runId>`. */
export const runDirOf = (root: string, date: string, runId: string): string => join(root, "archive", "evals", date, runId);

/** Today in Europe/Berlin, `YYYY-MM-DD`: the run folder's date. */
export function berlinDate(now: Date = new Date()): string {
  return new Intl.DateTimeFormat("en-CA", { timeZone: "Europe/Berlin", year: "numeric", month: "2-digit", day: "2-digit" }).format(now);
}

/** The deepest existing ancestor of `p` (itself when it exists), resolved through links. */
function realOfNearest(p: string): string {
  let at = resolve(p);
  const rest: string[] = [];
  while (!existsSync(at)) {
    const up = dirname(at);
    if (up === at) break;
    rest.unshift(at.slice(up.length).replace(/^[\\/]/, ""));
    at = up;
  }
  return join(realpathSync(at), ...rest);
}

const inside = (child: string, parent: string): boolean => {
  const r = relative(parent, child);
  return r !== "" && !r.startsWith("..") && !isAbsolute(r) && !r.split(sep).includes("..");
};

/**
 * Throws `EVAL_RUN_DIR` unless `runDir` lies inside `<root>/archive/` (which may itself be a link
 * to a bigger disk), after resolving every link of the part that exists: results and server data
 * live only in the git-ignored `archive/`.
 */
export function checkRunDir(root: string, runDir: string): void {
  const archive = join(root, "archive");
  if (!existsSync(archive)) mkdirSync(archive, { recursive: true });
  const real = realOfNearest(runDir);
  if (!inside(real, realpathSync(archive))) throw new ServerError("EVAL_RUN_DIR", `the run folder must be under ${archive} (git-ignored), not ${runDir}`);
}

export interface SettingsOptions {
  /** The `fin` the agent's tool runs (`agents.finPath`). */
  readonly finPath: string;
  /** Harness additions under `agents` (a CLI turned on for this server only, Decision 13). */
  readonly agents?: Readonly<Record<string, unknown>>;
}

/** The eval server's `settings.json`: written before every start (the same each time). */
export function evalSettings(o: SettingsOptions): Record<string, unknown> {
  const agents = o.agents ?? {};
  return {
    agents: {
      finPath: o.finPath,
      ...agents,
      claudeCode: { enabled: false, ...(agents.claudeCode as object | undefined) },
      codex: { enabled: false, ...(agents.codex as object | undefined) },
    },
    privacy: { diagnostics: "off", training: "off" },
    fonts: { autoFetch: false },
  };
}

/** The environment the eval server starts with, over the runner's: diagnostics, training and font fetching off; secrets in files. */
export const EVAL_SERVER_ENV: Readonly<Record<string, string>> = { FIN_DIAGNOSTICS: "off", FIN_TRAINING: "off", FIN_FONTS_OFFLINE: "1", FIN_SECRETS: "file" };

/**
 * The API-key variables no eval process may see (plan 7H Decision 17), and any `FIN_*_KEY`: the
 * owner's shell may export them, and a CLI that sees one may bill the API instead of the plan.
 */
export const API_KEY_VARS = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "OPENAI_API_KEY", "CODEX_API_KEY", "OPENROUTER_API_KEY"] as const;

export const isApiKeyVar = (name: string): boolean => (API_KEY_VARS as readonly string[]).includes(name) || /^FIN_[A-Z0-9_]*_KEY$/.test(name);

/** Removes the API-key variables from `env` (in place); answers their names, sorted, never their values. */
export function scrubEnv(env: Record<string, string | undefined> = process.env): string[] {
  const removed = Object.keys(env).filter(isApiKeyVar).sort();
  for (const k of removed) delete env[k];
  return removed;
}

/** A copy of `env` without the API-key variables. */
export const withoutApiKeys = (env: Readonly<Record<string, string | undefined>>): Record<string, string | undefined> => Object.fromEntries(Object.entries(env).filter(([k]) => !isApiKeyVar(k)));

/** Bytes a socket path may take here (macOS's 104 less a margin). */
const SOCKET_MAX = 100;

export interface StartOptions {
  readonly dataDir: string;
  readonly settings: SettingsOptions;
  /** Added to the runner's environment (a harness's switches); `EVAL_SERVER_ENV` wins over it. */
  readonly env?: Readonly<Record<string, string>>;
}

const alive = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return (e as NodeJS.ErrnoException).code === "EPERM";
  }
};

const socketFits = (serverData: string): boolean => process.platform === "win32" || Buffer.byteLength(join(serverData, "run", "fin.sock")) <= SOCKET_MAX;

/**
 * The real folder the server's data lives in for `dataDir` (`<run>/server`): `dataDir` itself
 * when it is a real folder or its socket fits; the link's target when `dataDir` is a link this
 * module made; else a new private folder at a short path, linked from `dataDir`.
 */
export function shortServerData(dataDir: string): string {
  try {
    if (lstatSync(dataDir).isSymbolicLink()) return realpathSync(dataDir);
    return dataDir;
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== "ENOENT") throw e;
  }
  if (socketFits(dataDir)) return dataDir;
  // The cache folder first (it outlives a reboot, so a resume still finds the data), else temp.
  const cache = process.env.XDG_CACHE_HOME || join(homedir(), process.platform === "darwin" ? "Library/Caches" : ".cache");
  const bases = [join(cache, "fin-eval"), existsSync("/tmp") ? realpathSync("/tmp") : tmpdir()];
  const base = bases.find((b) => socketFits(join(b, "fin-eval-XXXXXX")));
  if (base === undefined) throw new ServerError("EVAL_SERVER", `no short folder for the server's socket (tried ${bases.join(", ")})`);
  mkdirSync(base, { recursive: true, mode: 0o700 });
  const real = realpathSync(mkdtempSync(join(base, "fin-eval-")));
  chmodSync(real, 0o700);
  mkdirSync(dirname(dataDir), { recursive: true });
  symlinkSync(real, dataDir, "dir");
  return real;
}

/** Starts the eval server on `dataDir` and waits until it is ready. */
export async function startServer(o: StartOptions): Promise<EvalServer> {
  const { lib, guard } = await e2e();
  const serverData = shortServerData(o.dataDir);
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  writeFileSync(join(o.dataDir, "settings.json"), `${JSON.stringify(evalSettings(o.settings), null, 2)}\n`);
  guard.checkAgentSwitches(serverData);
  rmSync(join(o.dataDir, "finisherd.json"), { force: true });
  const [cmd, args] = lib.serverCommand(serverData);
  const logFd = openSync(join(o.dataDir, "server.log"), "a");
  const child = spawn(cmd, args, { cwd: REPO, stdio: ["ignore", "ignore", logFd], env: withoutApiKeys({ ...process.env, ...o.env, ...EVAL_SERVER_ENV }) });
  closeSync(logFd);
  const exited = new Promise<number | string>((done) => child.once("exit", (code, signal) => done(code ?? signal ?? "exit")));
  const file = join(o.dataDir, "finisherd.json");
  const tail = () => {
    try {
      return `: ${readFileSync(join(o.dataDir, "server.log"), "utf8").slice(-2000)}`;
    } catch {
      return "";
    }
  };
  let info: ServerRef["info"];
  try {
    info = await lib.waitFor(
      "finisherd.json",
      () => {
        if (child.exitCode !== null || child.signalCode !== null) throw new ServerError("EVAL_SERVER", `finisherd exited ${child.exitCode ?? child.signalCode}${tail()}`);
        if (!existsSync(file)) return undefined;
        try {
          return JSON.parse(readFileSync(file, "utf8")) as ServerRef["info"];
        } catch {
          return undefined; // mid-write
        }
      },
      lib.START_TIMEOUT_MS,
      tail,
    );
  } catch (e) {
    if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
    throw e;
  }
  writeFileSync(join(o.dataDir, "server.json"), `${JSON.stringify({ pid: info.pid, serverData })}\n`);
  return { serverData, dataDir: o.dataDir, info, pid: info.pid, exited, dead: () => child.exitCode !== null || child.signalCode !== null, attached: false };
}

/**
 * The server an earlier runner of this run started, when it still runs: `server.json` names its
 * pid and the path it was started on, `finisherd.json` agrees, and it proves itself to the
 * console's key (so a reused pid is never taken for it). Undefined otherwise.
 */
export async function attachServer(dataDir: string): Promise<EvalServer | undefined> {
  const { lib } = await e2e();
  let mine: { pid: number; serverData: string };
  let info: ServerRef["info"];
  try {
    mine = JSON.parse(readFileSync(join(dataDir, "server.json"), "utf8")) as typeof mine;
    info = JSON.parse(readFileSync(join(dataDir, "finisherd.json"), "utf8")) as ServerRef["info"];
  } catch {
    return undefined;
  }
  if (info.pid !== mine.pid || !alive(mine.pid) || !existsSync(mine.serverData)) return undefined;
  const ref: ServerRef = { serverData: mine.serverData, info };
  try {
    await lib.consoleRpc(ref, "agent.session.list", { limit: 1 }, { confirm: false });
  } catch {
    return undefined;
  }
  return { ...ref, dataDir, pid: mine.pid, exited: new Promise(() => {}), dead: () => !alive(mine.pid), attached: true };
}

/** Stops the server (SIGTERM, then SIGKILL after 10 s) by its pid. */
export async function stopServer(s: EvalServer): Promise<void> {
  if (!s.dead()) {
    process.kill(s.pid, "SIGTERM");
    const deadline = Date.now() + 10_000;
    while (!s.dead() && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));
    if (!s.dead()) process.kill(s.pid, "SIGKILL");
    while (!s.dead()) await new Promise((r) => setTimeout(r, 20));
  }
}

/** A call as the server's console; `confirm` (the default) for a mutation. */
export async function consoleCall<T = unknown>(s: ServerRef, tag: string, payload: unknown, confirm = true): Promise<T> {
  return (await (await e2e()).lib.consoleRpc(s, tag, payload, { confirm })) as T;
}

/** A call as the server's `local` principal (what `fin` runs as). */
export async function localCall<T = unknown>(s: ServerRef, tag: string, payload: unknown): Promise<T> {
  return (await (await e2e()).lib.socketCall(s, tag, payload, "local")) as T;
}
