// The eval server (plan 7H Decision 13): one `finisherd` per run, its data in
// `archive/evals/<date>/<runId>/server/` (git-ignored), its settings written before it starts.
//
// - **The run folder** is under the checkout's `archive/` and nowhere else (`checkRunDir`): a
//   path that leaves it, by `..` or by a link, is refused (`EVAL_RUN_DIR`).
// - **Settings** (`writeSettings`): both agent CLIs off unless a harness turns one on
//   (`checkCliSwitches`: a real CLI only with the run's permit), `privacy` diagnostics and training
//   off (Decision 12; also `FIN_DIAGNOSTICS=off` and `FIN_TRAINING=off` in its environment), the
//   `fin` the agent runs, font fetching off (`fonts.autoFetch: false`, `FIN_FONTS_OFFLINE=1`: a
//   run never leaves the machine for a font, and a caption's layout never depends on what a
//   fetch brought; a task's `fonts` are copied into its font cache before it starts, `fonts.ts`,
//   and captions in other fonts are unmeasured), and no
//   provider key: no key is ever stored (OpenRouter is not a variant, Decision 17).
// - **No child sessions** (Decision 17, #464): `managed-settings.json` holds one rule,
//   `deny rpc:agent.session.start` (`EVAL_NO_CHILDREN`). Rules bind only `agent` principals, so it
//   refuses every spawn (`fin agent spawn`, `RULE_DENIED`) whatever the session's role, while the
//   runner (the console) and setup (`local`) start as before. No RPC lifts a managed deny
//   (`apps/finisherd/src/agent/rules.ts`), but the file is in server data, read at every decision:
//   a process that can write there (an unconfined session) could take it away, so the driver writes
//   it again before every start and on attach (`armNoChildren`). A deny taken away mid-session is
//   caught only after it: the driver stops the run on any child the server reports
//   (`EVAL_CHILD_SESSION`, `drive.ts`), once the child has run.
// - **The environment** is the runner's and the harness's without any API-key variable
//   (`API_KEY_VARS`, any `FIN_*_KEY`; Decision 17), so neither the server nor a child of it
//   (`fin`, a CLI) sees one.
// - **The agent switches** (`checkCliSwitches`, before every start; plan 7H Task 9, #403): the
//   e2e guard (`scripts/e2e/cli-guard.mjs`) refuses every real CLI, which an eval run of a CLI
//   must start, so the eval server has its own rule. Each CLI's `enabled` is explicit. An enabled
//   Claude Code whose `path` is a `fake-claude` install (its `fake-claude.json` beside it) runs
//   anywhere (tests, CI), as does a Codex whose server environment's `FIN_CODEX_BIN` is a
//   `fake-codex` install on fin-node's test-hooks build (Task 10; an exported one never reaches the server). Any other enabled CLI (no `path`, so `claude` on `PATH`; another binary;
//   Codex, which has no path) runs only when the start names it in `realClis`, the permit
//   `run.ts` gives the CLIs `--cli` named once the guard's checks passed; a start without it is
//   refused `EVAL_CLI_SWITCH` before any process starts. So a test, the fake runs or a helper
//   that boots a server can never reach the owner's real CLI, and a real run reaches only the
//   CLI it asked for.
// - **The process** is started as `scripts/e2e/lib.mjs` `startServer` starts one (its command,
//   its readiness on `finisherd.json`, and its `consoleRpc` and `socketCall` for every call),
//   with two differences: the agent switches above, and its stderr goes to `server/server.log`,
//   not to a pipe, so the server outlives a runner that is killed (a pipe whose reader is gone
//   fails the server's next write), and `pnpm eval resume` can attach to it (`attachServer`)
//   and wait for the session it is running.
// - **The socket** is `<server-data>/run/fin.sock` (finisherd takes no other socket path), a Unix
//   socket path holds at most 104 bytes (macOS; Linux 108), and finisherd refuses server data that
//   is a link (`SERVER_DATA_UNSAFE`). So when the run folder is deeper than a socket allows, the
//   server's data is a real private folder at a short path (`shortServerData`: under the user's
//   cache folder, else the temp folder) and `<run>/server` is a link to it: everything the runner
//   reads goes through the link, finisherd sees only the real folder, and `run.json` names it so
//   `pnpm eval resume` can put the link back. That folder holds the session's content (prompts,
//   model output in `control.db`) outside `archive/`, so it is removed once every key of the run
//   is scored (`removeServerData`, also `pnpm eval clean <runId>`).
// - **No host paths in the run folder**: `run.json` and `server.json` name a path under the
//   checkout relative to it, one under the home folder as `~/…` (`portablePath`), and resolve it
//   on read (`resolvePortable`).
import { type ChildProcess, spawn } from "node:child_process";
import { chmodSync, closeSync, existsSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, readlinkSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { seedAccountKey } from "./account-key.ts";
import { putFinOnPath } from "./fin-path.ts";
import { seedFonts, type TaskFont } from "./fonts.ts";

const REPO = fileURLToPath(new URL("../../../", import.meta.url));

export type ServerCode = "EVAL_RUN_DIR" | "EVAL_SERVER" | "EVAL_CLI_SWITCH";

export class ServerError extends Error {
  readonly code: ServerCode;
  constructor(code: ServerCode, message: string) {
    super(message);
    this.name = "ServerError";
    this.code = code;
  }
}

/** What this module uses of `scripts/e2e/lib.mjs` (a plain module, typed here). */
interface E2eLib {
  serverCommand(serverData: string): [string, string[]];
  waitFor<T>(what: string, predicate: () => T | undefined, timeoutMs: number, onTimeout?: () => string): Promise<T>;
  socketCall(server: ServerRef, tag: string, payload: unknown, credential?: string, options?: { confirm?: boolean }): Promise<unknown>;
  socketSession<T>(server: ServerRef, credential: string, f: (s: Session) => Promise<T>): Promise<T>;
  consoleRpc(server: ServerRef, tag: string, payload: unknown, options?: { confirm?: boolean }): Promise<unknown>;
}

let libs: Promise<{ lib: E2eLib }> | undefined;
const e2e = () => (libs ??= import(pathToFileURL(join(REPO, "scripts/e2e/lib.mjs")).href).then((lib) => ({ lib: lib as E2eLib })));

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

/** The managed rule of every eval server: no agent starts a session (a spawn); people still do. */
export const EVAL_NO_CHILDREN = { id: "eval.no-children", effect: "deny", command: "rpc:agent.session.start" } as const;

/** The eval server's `managed-settings.json` (the managed rule layer): written before every start. */
export const evalManagedSettings = (): Record<string, unknown> => ({ agents: { rules: [EVAL_NO_CHILDREN] } });

/**
 * Writes the eval server's managed layer (`EVAL_NO_CHILDREN`). The file is in server data and the
 * server reads it at every decision, so a process that can write there could take the deny away:
 * the driver writes it again before every session start and when it attaches to a running server.
 */
export function armNoChildren(dataDir: string): void {
  // Written beside it and renamed over it: a decision never reads a half-written file, and a link a
  // session put in its place is replaced, not followed.
  const file = join(dataDir, "managed-settings.json");
  const tmp = `${file}.${process.pid}.tmp`;
  writeFileSync(tmp, `${JSON.stringify(evalManagedSettings(), null, 2)}\n`);
  // Windows cannot rename over a file another process holds open (the server reading it at a
  // decision, an indexer, antivirus: `EPERM`/`EACCES`/`EBUSY`, #861); a hold of up to 2 s is waited out.
  for (let i = 0; ; i++) {
    try {
      renameSync(tmp, file);
      return;
    } catch (e) {
      const code = (e as NodeJS.ErrnoException).code;
      if (process.platform !== "win32" || i >= 80 || !(code === "EPERM" || code === "EACCES" || code === "EBUSY")) {
        rmSync(tmp, { force: true });
        throw e;
      }
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 25);
    }
  }
}

/** The agent CLIs an eval server can run: the harness names of `agents.<name>`. */
export type AgentCli = "claudeCode" | "codex";

/** Whether `path` is a `fake-claude` install: its sidecar `fake-claude.json` beside it (`crates/fin-agent-fakes`). */
const isFakeClaude = (path: unknown): boolean => typeof path === "string" && isAbsolute(path) && existsSync(join(dirname(path), "fake-claude.json"));

/** Whether `path` is a `fake-codex` install: its sidecar `fake-codex.json` beside it (`crates/fin-agent-fakes`). */
export const isFakeCodex = (path: unknown): boolean => typeof path === "string" && isAbsolute(path) && existsSync(path) && existsSync(join(dirname(path), "fake-codex.json"));

/** fin-node's test-hooks build, the only one that reads `FIN_CODEX_BIN` (`apps/finisherd/src/agent/codex/pin.ts`). */
export const TEST_HOOKS_BUILD = join(REPO, "packages", "fin-node", "test", "native");

/**
 * Whether a server with `env` runs a `fake-codex` for Codex: `FIN_CODEX_BIN` is a fake install
 * and fin-node is the test-hooks build (any other build ignores the variable and runs the bundled
 * Codex, which is a real CLI).
 */
export const runsFakeCodex = (env: Readonly<Record<string, string | undefined>>): boolean =>
  isFakeCodex(env.FIN_CODEX_BIN) && env.FIN_NODE_BINARY_DIR !== undefined && resolve(env.FIN_NODE_BINARY_DIR) === TEST_HOOKS_BUILD;

/**
 * Throws `EVAL_CLI_SWITCH` unless every agent CLI `settings` turns on may run (the header's rule):
 * `enabled` explicit for both, an enabled one in `realClis` or a fake: a `fake-claude` at Claude
 * Code's `path`, a `fake-codex` as the server environment's `FIN_CODEX_BIN` on fin-node's
 * test-hooks build (`env`, `runsFakeCodex`; Task 10).
 */
export function checkCliSwitches(settings: Record<string, unknown>, realClis: readonly AgentCli[] = [], env: Readonly<Record<string, string | undefined>> = {}): void {
  const agents = (settings.agents ?? {}) as Record<string, { enabled?: unknown; path?: unknown } | undefined>;
  for (const cli of ["claudeCode", "codex"] as const) {
    const on = agents[cli]?.enabled;
    if (on !== true && on !== false) throw new ServerError("EVAL_CLI_SWITCH", `agents.${cli}.enabled must be true or false on an eval server`);
    const fake = cli === "claudeCode" ? isFakeClaude(agents[cli]?.path) : runsFakeCodex(env);
    if (!on || realClis.includes(cli) || fake) continue;
    const which = cli === "codex" ? "the bundled Codex" : typeof agents[cli]?.path === "string" ? `the Claude Code at ${shownPath(agents[cli].path as string)}` : "the claude on PATH";
    throw new ServerError("EVAL_CLI_SWITCH", `this eval server would run ${which}, a real CLI, which only a run that names it (--cli ${cli === "codex" ? "codex" : "claude"}) may start, after its preflight`);
  }
}

/** The environment the eval server starts with, over the runner's: diagnostics, training and font fetching off; secrets in files. */
export const EVAL_SERVER_ENV: Readonly<Record<string, string>> = { FIN_DIAGNOSTICS: "off", FIN_TRAINING: "off", FIN_FONTS_OFFLINE: "1", FIN_SECRETS: "file" };

/**
 * The variables no eval process may see (plan 7H Decision 17): the owner's shell may export them,
 * and a CLI that sees one may bill an API instead of the plan, or send its calls elsewhere. Named
 * ones here; by pattern (`isApiKeyVar`) also every `*_API_KEY`, any `FIN_*_KEY`, and what
 * finisherd never passes to an agent (`apps/finisherd/src/env.ts` `secretName`): `CLAUDECODE`,
 * every `CLAUDE_CODE_*` (Bedrock and Vertex switches, the OAuth token), `CODEX_ACCESS_TOKEN` and
 * every `OPENAI_*` (the key, the base URL, the organisation and project).
 */
export const API_KEY_VARS = [
  "ANTHROPIC_API_KEY",
  "ANTHROPIC_AUTH_TOKEN",
  "ANTHROPIC_BASE_URL",
  "OPENAI_API_KEY",
  "OPENAI_BASE_URL",
  "CODEX_API_KEY",
  "OPENROUTER_API_KEY",
  "AZURE_OPENAI_API_KEY",
  "AWS_BEARER_TOKEN_BEDROCK",
  "CLAUDE_CODE_USE_BEDROCK",
  "CLAUDE_CODE_USE_VERTEX",
] as const;

export const isApiKeyVar = (name: string): boolean =>
  (API_KEY_VARS as readonly string[]).includes(name) ||
  /_API_KEY$/i.test(name) ||
  /^FIN_[A-Z0-9_]*_KEY$/.test(name) ||
  name === "CLAUDECODE" ||
  name.startsWith("CLAUDE_CODE_") ||
  /^CODEX_ACCESS_TOKEN$/i.test(name) ||
  /^OPENAI_/i.test(name);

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
  /** The real CLIs this server may run (`checkCliSwitches`): `run.ts`'s permit, after the run's preflight. */
  readonly realClis?: readonly AgentCli[];
  /** The run's task fonts (`fonts.ts`), copied into the server's font cache before it starts. */
  readonly fonts?: readonly TaskFont[];
  /** The eval ledger's account key (`account-key.ts`), seeded into a server data folder that has none. */
  readonly accountKey?: string;
}

/**
 * The eval server's environment: `base` (the runner's), `extra` (a harness's switches), then
 * `EVAL_SERVER_ENV`, no API key, and the configured `fin`'s directory leading `PATH` (#831).
 */
export function serverEnv(finPath: string, extra: Readonly<Record<string, string>> | undefined, base: Readonly<Record<string, string | undefined>> = process.env): NodeJS.ProcessEnv {
  // Not named `env`: the secrets gate resolves a returned name to its last binding in the file.
  const out = withoutApiKeys({ ...base, ...extra, ...EVAL_SERVER_ENV });
  // Only a fake Codex harness names the Codex binary: one the runner's shell exports never reaches the server.
  if (extra?.FIN_CODEX_BIN === undefined) delete out.FIN_CODEX_BIN;
  putFinOnPath(out, finPath);
  return out;
}

const alive = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return (e as NodeJS.ErrnoException).code === "EPERM";
  }
};

/**
 * `p` as the run folder stores it: relative to `base` (the checkout, or the server's own data
 * folder) when inside it (`.` for `base` itself), `~/…` when under the home folder, else as is
 * (a temp folder). No user name or checkout path lands in a run folder's files.
 */
export function portablePath(p: string, base: string): string {
  const abs = resolve(p);
  if (abs === resolve(base)) return ".";
  if (inside(abs, resolve(base))) return relative(resolve(base), abs);
  return shownPath(abs);
}

/** The path `portablePath` stored, back as an absolute one (an absolute one, from an older run folder, as is). */
export function resolvePortable(p: string, base: string): string {
  if (p === "~" || p.startsWith("~/")) return join(homedir(), p.slice(2));
  return isAbsolute(p) ? p : resolve(base, p);
}

/** `p` for a message: `~/…` under the home folder. */
export const shownPath = (p: string): string => (inside(resolve(p), homedir()) ? `~/${relative(homedir(), resolve(p)).split(sep).join("/")}` : p);

/** Whether `<serverData>/run/fin.sock` can be a socket path: always on Windows (a named pipe, no path limit). */
export const socketFits = (serverData: string, platform: NodeJS.Platform = process.platform): boolean => platform === "win32" || Buffer.byteLength(join(serverData, "run", "fin.sock")) <= SOCKET_MAX;

/**
 * The real folder the server's data lives in for `dataDir` (`<run>/server`): `dataDir` itself
 * when it is a real folder or its socket fits; the link's target when `dataDir` is a link this
 * module made; else a new private folder at a short path, linked from `dataDir`.
 */
export function shortServerData(dataDir: string): string {
  let st;
  try {
    st = lstatSync(dataDir);
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== "ENOENT") throw e;
  }
  if (st?.isSymbolicLink() === true) {
    const target = linkTarget(dataDir);
    if (!existsSync(target)) throw gone(target);
    return realpathSync(dataDir);
  }
  if (st !== undefined || socketFits(dataDir)) return dataDir;
  const base = shortBase();
  mkdirSync(base, { recursive: true, mode: 0o700 });
  const real = realpathSync(mkdtempSync(join(base, "fin-eval-")));
  chmodSync(real, 0o700);
  mkdirSync(dirname(dataDir), { recursive: true });
  symlinkSync(real, dataDir, "dir");
  return real;
}

/** The folder a short server data folder is made in: the cache folder first (it outlives a reboot, so a resume still finds the data), else temp. */
function shortBase(): string {
  const cache = process.env.XDG_CACHE_HOME || join(homedir(), process.platform === "darwin" ? "Library/Caches" : ".cache");
  const bases = [join(cache, "fin-eval"), existsSync("/tmp") ? realpathSync("/tmp") : tmpdir()];
  const base = bases.find((b) => socketFits(join(b, "fin-eval-XXXXXX")));
  if (base === undefined) throw new ServerError("EVAL_SERVER", `no short folder for the server's socket (tried ${bases.join(", ")})`);
  return base;
}

/** Where a run in `runDir` keeps its server data: `<run>/server`, or a new `fin-eval-*` folder in the short base when the run folder is too deep for a socket. For the preflight. */
export function serverDataPlace(runDir: string): string {
  const dataDir = join(runDir, "server");
  return existsSync(dataDir) || socketFits(dataDir) ? dataDir : join(shortBase(), "fin-eval-XXXXXX");
}

/** Where the link `link` points, absolute (its target need not exist). */
const linkTarget = (link: string): string => resolve(dirname(link), readlinkSync(link));

const gone = (target: string): ServerError => new ServerError("EVAL_SERVER", `the run's server data ${shownPath(target)} is gone: start a new run`);

/**
 * Throws when `<run>/server` is a link whose target is gone (cleaned, or removed with the cache):
 * the run cannot go on without its server data.
 */
export function checkServerLink(runDir: string): void {
  const link = join(runDir, "server");
  try {
    if (!lstatSync(link).isSymbolicLink()) return;
  } catch {
    return;
  }
  const target = linkTarget(link);
  if (!existsSync(target)) throw gone(target);
}

/**
 * Stops the server a run's runner left running on `<run>/server` (killed, or stopped before its
 * cleanup), whether that is a link to a short folder or the real folder (always so on Windows,
 * where every socket fits): the server `server.json` names, proved by `attachServer`. Answers its
 * pid, or undefined when none runs. A live pid that does not prove itself is refused
 * (`EVAL_SERVER`), never signalled: it may be another process by now.
 */
export async function stopRunServer(runDir: string): Promise<number | undefined> {
  const dataDir = join(runDir, "server");
  const live = await attachServer(dataDir);
  if (live !== undefined) {
    await stopServer(live);
    return live.pid;
  }
  const pid = liveServerPid(dataDir);
  if (pid !== undefined) throw new ServerError("EVAL_SERVER", `a server (pid ${pid}) still runs on ${shownPath(dataDir)} and does not answer as the run's: not stopped`);
  return undefined;
}

/**
 * Removes the server data a run keeps outside `archive/` (`shortServerData`'s `fin-eval-*`
 * folder: the sessions' prompts and model output) and the run folder's link to it, after
 * stopping a server still running on it. `serverData` is `run.json`'s, for a link already gone.
 * Answers the folder removed, or undefined when there was none (server data under the run folder
 * stays in `archive/`, git-ignored).
 */
export async function removeServerData(runDir: string, serverData?: string): Promise<string | undefined> {
  const link = join(runDir, "server");
  let target: string | undefined;
  let isLink = false;
  try {
    isLink = lstatSync(link).isSymbolicLink();
  } catch {
    // no link
  }
  if (isLink) target = linkTarget(link);
  else if (serverData !== undefined) target = resolvePortable(serverData, runDir);
  if (target === undefined || inside(target, runDir) || target === resolve(link)) return undefined;
  if (!/^fin-eval-[A-Za-z0-9]{6}$/.test(basename(target))) throw new ServerError("EVAL_SERVER", `${shownPath(target)} is not a folder this runner made (fin-eval-XXXXXX): not removed`);
  if (isLink && existsSync(target)) await stopRunServer(runDir);
  const had = existsSync(target);
  rmSync(target, { recursive: true, force: true });
  if (isLink) rmSync(link, { force: true });
  return had || isLink ? target : undefined;
}

/**
 * The pid of the server `server.json` in `dataDir` names when it still runs and `finisherd.json`
 * (the server's own) agrees; undefined otherwise. No proof by key (`attachServer` does that):
 * enough to refuse a lock takeover while it may be the dead run's.
 */
export function liveServerPid(dataDir: string): number | undefined {
  try {
    const mine = JSON.parse(readFileSync(join(dataDir, "server.json"), "utf8")) as { pid?: unknown };
    const info = JSON.parse(readFileSync(join(dataDir, "finisherd.json"), "utf8")) as { pid?: unknown };
    if (typeof mine.pid === "number" && mine.pid === info.pid && alive(mine.pid)) return mine.pid;
  } catch {
    // no server
  }
  return undefined;
}

/** SIGKILLs a child that still runs and answers once it has exited (and been reaped). */
async function killAndWait(child: ChildProcess, exited: Promise<unknown>): Promise<void> {
  if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
  await exited;
}

/**
 * Starts the eval server on `dataDir` and waits until it is ready. On every failure the child
 * has exited before this throws, so a caller may remove the server data at once.
 */
export async function startServer(o: StartOptions): Promise<EvalServer> {
  const { lib } = await e2e();
  const settings = evalSettings(o.settings);
  const env = serverEnv(o.settings.finPath, o.env);
  checkCliSwitches(settings, o.realClis, env);
  const serverData = shortServerData(o.dataDir);
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  if (o.accountKey !== undefined) seedAccountKey(serverData, o.accountKey);
  seedFonts(serverData, o.fonts ?? []);
  writeFileSync(join(o.dataDir, "settings.json"), `${JSON.stringify(settings, null, 2)}\n`);
  armNoChildren(o.dataDir);
  rmSync(join(o.dataDir, "finisherd.json"), { force: true });
  const [cmd, args] = lib.serverCommand(serverData);
  const logFd = openSync(join(o.dataDir, "server.log"), "a");
  // Windows (#488): libuv puts a child that is not detached in a job killed when the runner exits,
  // so a killed runner would take its server with it and a resume would find none to attach to.
  // Detached there (no console window); POSIX keeps the child in the runner's process group.
  const win = process.platform === "win32";
  const child = spawn(cmd, args, { cwd: REPO, stdio: ["ignore", "ignore", logFd], env, detached: win, windowsHide: true });
  closeSync(logFd);
  // A spawn that fails (no such command) emits `error` and never `exit`.
  const exited = new Promise<number | string>((done) => {
    child.once("exit", (code, signal) => done(code ?? signal ?? "exit"));
    child.once("error", (e) => done(e.message));
  });
  const file = join(o.dataDir, "finisherd.json");
  const tail = () => {
    try {
      return `: ${readFileSync(join(o.dataDir, "server.log"), "utf8").slice(-2000)}`;
    } catch {
      return "";
    }
  };
  let info: ServerRef["info"];
  // Ready is an event, not a deadline (#1051: tens of seconds on a loaded host): the file, or the child's exit. Only `E2E_START_TIMEOUT_MS` (a test of a server never ready) bounds it.
  const bound = Number(process.env.E2E_START_TIMEOUT_MS) || Number.POSITIVE_INFINITY;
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
      bound,
      tail,
    );
  } catch (e) {
    await killAndWait(child, exited);
    throw e;
  }
  try {
    writeFileSync(join(o.dataDir, "server.json"), `${JSON.stringify({ pid: info.pid, serverData: portablePath(serverData, o.dataDir) })}\n`);
  } catch (e) {
    // No marker names it, so nobody could find and stop it later.
    await killAndWait(child, exited);
    throw e;
  }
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
  const serverData = typeof mine.serverData === "string" ? resolvePortable(mine.serverData, dataDir) : undefined;
  if (serverData === undefined || info.pid !== mine.pid || !alive(mine.pid) || !existsSync(serverData)) return undefined;
  const ref: ServerRef = { serverData, info };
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

/** One proved connection: what its `server.hello` announced, and its calls. */
export interface Session {
  readonly capabilities: readonly string[];
  call<T = unknown>(tag: string, payload: unknown): Promise<T>;
}

/** `f` on one connection proved as the server's `local` principal, closed after. */
export async function localSession<T>(s: ServerRef, f: (session: Session) => Promise<T>): Promise<T> {
  return (await e2e()).lib.socketSession(s, "local", f);
}

/** A call as the server's `local` principal (what `fin` runs as). */
export async function localCall<T = unknown>(s: ServerRef, tag: string, payload: unknown): Promise<T> {
  return (await (await e2e()).lib.socketCall(s, tag, payload, "local")) as T;
}
