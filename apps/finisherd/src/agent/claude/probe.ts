// The Claude Code capability probe (plan 7D Task 5, Decision 8), per `(version, flags hash, OS)`
// and cached in `<server-data>/agents/claude-probe.json`. It runs the detected CLI with the
// session's flags through a **host sandbox** (`openHostSandbox("probe")`: a throwaway config
// dir, never the sign-in store variable) and costs nothing:
//
// 1. **`initialize` only:** it must list `models`, `commands: []`, `capabilities`, the detected
//    `claude_code_version` and the settings canary's `output_style`. Only an account of exactly
//    `{tokenSource: "none", apiProvider: "firstParty"}` is unsigned; any other (an API key in the
//    env or a settings file's `env`, an `apiKeyHelper`, Bedrock, Vertex, a keychain item) gets
//    **no user line**: the result is marked `initPending`, and the first real instance's init
//    completes it (`completeProbe`), never a paid prompt.
// 2. **Unsigned only:** one user line under `--max-budget-usd 0.01` (a second guard); the CLI
//    answers with `system/init` and the "Not logged in" `result {is_error: true}` at
//    `total_cost_usd: 0` (2.1.321 writes `subtype: "success"` there, so the probe keys on
//    `is_error` and the `result` text). The init must pass `checkInit` with the settings canary
//    and `apiKeySource: "none"`; then the CLI is killed.
//
// Since 7D Task 20 the probe runs per permission mode and Bash-sandbox variant (both are in the
// flags hash): an `auto` launch whose unsigned init says `default` is `autoPending` (completed by
// the first real instance), and where the flags write Claude Code's own Bash sandbox keys the
// probe asks the CLI's `sandbox status` whether it starts here (`bash-sandbox.ts`): only a
// version known to have the command (`SANDBOX_STATUS_SINCE`, review S5; an older one is not
// asked and its sandbox is unavailable), and the answer is cached per presence of the Linux
// sandbox's helpers (`bwrap`, `socat` on `PATH`: in the flags hash, so one appearing probes again).
// Where it starts, the probe proves it (Gitea #296, owner Q5: `bash-proof.ts`, an unsigned
// `claude mcp serve` running the real `Bash` tool, no model turn, no sign-in): cached with the
// rest, per version, flags (the `FIN_SERVER` kind is in them) and OS. Since #189 the flags carry
// the instance's `Read` denies (`readDeny`) and the proof reads a canary under the probe's own:
// a result says `canary: true`, and only such a `pass` lets the providers line drop the residual.
//
// The permission path (Decision 10): `stdio` first; a version that refuses the value (it exits
// before answering `initialize`, naming `--permission-prompt-tool`) is probed again with the
// documented MCP form (`mcp__finisher__approve`); a version that refuses both is
// `PROVIDER_VERSION {missing: "permissionPrompt"}`. The `finisher` SDK server's handshake is
// answered at once (Task 0: it starts before the `initialize` answer).
//
// The cache holds no account data (no token source, label or provider): an Effect Schema with
// excess keys refused validates it on read, and an invalid file is probed over.
import { createHash, randomUUID } from "node:crypto";
import { mkdir, readFile, realpath } from "node:fs/promises";
import { basename, dirname, join, posix, win32 } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect, Schema } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { Detection } from "../adapter.ts";
import { openHostSandbox, type SandboxedChild, type SessionSandbox, type SessionSandboxDeps } from "../sandbox.ts";
import { sessionDirs } from "../session-dirs.ts";
import { runBashProof } from "./bash-proof.ts";
import { parseSandboxStatus, type SandboxProbe, type SandboxProof, type SandboxSettings } from "./bash-sandbox.ts";
import { claudeFrameRules } from "../cli/frames.ts";
import { claudeReadDeny, type ReadDenyPaths } from "./read-deny.ts";
import { APPROVE_TOOL, CLI_TOOLS, type ClaudeMode, cliTools, instancePlan, type LaunchPlan, writeLaunchFiles } from "./launch.ts";
import { checkInit, checkInitialize, type CheckOptions, mcpReply, versionError } from "./probe-check.ts";
import type { ProbeResult } from "./probe-types.ts";
import { type CliLine, decodeLine, encodeAnswer, encodeControl, encodeUser, lineFramer, type ResultMsg, type SystemInit } from "./protocol.ts";

export type { ProbeResult } from "./probe-types.ts";
export { checkInit, firstTurnGate, untestedVersionNotices } from "./probe-check.ts";

export interface ProbeDeps {
  readonly sandbox: SessionSandboxDeps;
  /** The detected CLI, absolute (`agents.claudeCode.path` or `PATH`, resolved). */
  readonly binary: string;
  readonly os?: NodeJS.Platform;
  /** The CLI's install tree (Decision 7: `extraRead`). */
  readonly extraRead?: readonly string[];
  /** How long each answer may take (default 30 s). */
  readonly timeoutMs?: number;
  /** The flags' permission mode (default `auto`, AM-1). */
  readonly mode?: ClaudeMode;
  /** The flags' Bash-sandbox keys (`bash-sandbox.ts`), when they write any. */
  readonly bashSandboxKeys?: SandboxSettings;
  /** The flags carry the frames' deny rules (#365), for the host sandbox's own workspace. */
  readonly framesWithheld?: true;
  /** The flags carry the read denies (#189), for the host sandbox's own server data: the proof's canary lies there. */
  readonly readDeny?: true;
  /** The session's `FIN_SERVER` kind the proof reaches (default: `tcp` where the keys allow a host:port, else `socket`). */
  readonly finServerKind?: "tcp" | "socket";
  /** The Bash sandbox's confinement proof on this host (default `runBashProof`, `bash-proof.ts`; tests replace it). */
  readonly bashSandboxProof?: (box: SessionSandbox, plan: Omit<LaunchPlan, "dropped">, kind: "tcp" | "socket") => Promise<SandboxProof | undefined>;
}

/** Where a probe result is cached. */
export interface ProbeKey {
  readonly version: string;
  readonly flagsHash: string;
  readonly os: NodeJS.Platform;
}

/** The probe's prompt: never answered (the CLI is not signed in), never paid (`--max-budget-usd`). */
const PROBE_PROMPT = "Reply with OK.";
const PROBE_BUDGET_USD = "0.01";
const INITIALIZE_ID = "probe-initialize";
/** The unsigned turn's `result` text (Task 0, 2.1.321: "Not logged in · Please run /login"). */
const NOT_LOGGED_IN = /^Not logged in\b/;

// ---- the cache ----

const Str = Schema.String;
const CachedResult = Schema.Struct({
  version: Str,
  permissionPath: Schema.Literals(["stdio", "mcp"]),
  tools: Schema.Array(Str),
  models: Schema.Array(Schema.Struct({ id: Str, displayName: Str, isDefault: Schema.Boolean, resolvedModel: Schema.optionalKey(Str) })),
  capabilities: Schema.Array(Str),
  restricted: Schema.optionalKey(Schema.Boolean),
  bashSandbox: Schema.optionalKey(Schema.Struct({ enabled: Schema.Boolean, reason: Schema.optionalKey(Str), proof: Schema.optionalKey(Schema.Literals(["pass", "fail", "refused", "unreached", "readable"])), canary: Schema.optionalKey(Schema.Literal(true)) })),
  initPending: Schema.optionalKey(Schema.Literal(true)),
  autoPending: Schema.optionalKey(Schema.Literal(true)),
});
const CacheEntry = Schema.Struct({ version: Str, flagsHash: Str, os: Str, result: CachedResult });
const CacheFile = Schema.Struct({ entries: Schema.Array(CacheEntry) });
type CacheEntry = typeof CacheEntry.Type;
const decodeCache = Schema.decodeUnknownResult(CacheFile);

export const probeCachePath = (serverData: string): string => join(serverData, "agents", "claude-probe.json");

/** The cache's entries; an absent, unreadable or invalid file is empty (the probe runs again). */
export async function readProbeCache(serverData: string): Promise<readonly CacheEntry[]> {
  let raw: string;
  try {
    raw = await readFile(probeCachePath(serverData), "utf8");
  } catch {
    return [];
  }
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return [];
  }
  const r = decodeCache(value, { onExcessProperty: "error" });
  return r._tag === "Success" ? r.success.entries : [];
}

const sameKey = (e: Pick<CacheEntry, "version" | "flagsHash" | "os">, k: ProbeKey) => e.version === k.version && e.flagsHash === k.flagsHash && e.os === k.os;

/** The cache's read-modify-write runs one at a time in this process, so concurrent probes keep every entry. */
let cacheWrites: Promise<unknown> = Promise.resolve();

/** Replaces `key`'s entry with `result` (temp-then-rename, 0600). Only the fields of `CachedResult` are written. */
function writeProbeCache(serverData: string, key: ProbeKey, result: ProbeResult): Promise<void> {
  const write = async () => {
    const r = Schema.decodeUnknownSync(CachedResult)(result, { onExcessProperty: "ignore" });
    const entries = [...(await readProbeCache(serverData)).filter((e) => !sameKey(e, key)), { ...key, result: r }];
    await mkdir(dirname(probeCachePath(serverData)), { recursive: true, mode: 0o700 });
    await writeLaunchFiles({ files: [{ path: probeCachePath(serverData), body: `${JSON.stringify({ entries }, null, 2)}\n` }] });
  };
  const next = cacheWrites.then(write);
  cacheWrites = next.catch(() => 0);
  return next;
}

/** The hash of one plan's argv (without the binary), file bodies and environment (entries sorted). */
export function flagsHashOf(plan: Pick<LaunchPlan, "argv" | "files" | "env">, helpers?: readonly string[]): string {
  const env = Object.entries(plan.env).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  return createHash("sha256").update(JSON.stringify({ argv: plan.argv.slice(1), files: plan.files.map((f) => f.body), env, ...(helpers === undefined ? {} : { helpers }) })).digest("hex").slice(0, 16);
}

/** The flags a probe runs with beyond the OS: the mode and the Bash-sandbox keys (7D Task 20). */
export interface ProbeFlags {
  readonly mode?: ClaudeMode;
  readonly bashSandboxKeys?: SandboxSettings;
  /** The Linux sandbox's helpers on this host's `PATH` (`sandboxHelpers`): `sandbox status`'s answer depends on them. */
  readonly helpers?: readonly string[];
  /** The settings carry the frames' deny rules (#365): the probe vouches that such a file is applied. */
  readonly framesWithheld?: true;
  /** The settings carry the read denies (#189): the proof's canary read is refused only under them. */
  readonly readDeny?: true;
}

/** The first version verified to have `sandbox status` (2.1.321, the same one-line JSON as 2.1.322 to 2.1.327, run unsigned on Linux, #296). */
export const SANDBOX_STATUS_SINCE = "2.1.321";

const triple = (v: string): number[] => v.split(".").map((p) => Number.parseInt(p, 10));
/** Whether `version` is at least `SANDBOX_STATUS_SINCE` (numerically, part by part). */
export function sandboxStatusKnown(version: string): boolean {
  const [a, b] = [triple(version), triple(SANDBOX_STATUS_SINCE)];
  for (let i = 0; i < 3; i++) {
    const x = a[i] ?? 0;
    const y = b[i] ?? 0;
    if (!Number.isFinite(x)) return false;
    if (x !== y) return x > y;
  }
  return true;
}

/** Claude Code's Linux sandbox helpers found in `pathEnv`'s absolute entries, sorted. */
export function sandboxHelpers(pathEnv: string, isFile: (p: string) => boolean): string[] {
  const dirs = pathEnv.split(":").filter((d) => d.startsWith("/"));
  // POSIX entries, joined as POSIX paths whatever the host (`join` on Windows would spell `\b\socat`).
  return ["bwrap", "socat"].filter((h) => dirs.some((d) => isFile(posix.join(d, h))));
}

/**
 * The hash of the launch flags a probe vouches for: the argv, settings and environment
 * `instancePlan` builds for `os`, the mode and the sandbox keys (with a placeholder endpoint,
 * `bash-sandbox.ts` `probeServer`), with paths and the session id fixed. A Finisher release that
 * changes a flag, the tool lists, the settings or a variable probes again. Only the
 * `--setting-sources user` launch: `restricted` stays off (`ProbeResult.restricted`).
 */
export function probeFlagsHash(os: NodeJS.Platform = process.platform, flags: ProbeFlags = {}): string {
  const root = os === "win32" ? "C:\\fin" : "/fin";
  const workspace = (os === "win32" ? win32 : posix).join(root, "workspace", "probe");
  const dirs = sessionDirs(root, "probe", os);
  // The CLI temporary directory at a fixed place too (#189): the shape is hashed, not the host's path.
  const cliTmp = (os === "win32" ? win32 : posix).join(root, "fin-cli", "probe");
  return flagsHashOf(probePlan("claude", dirs, os, "stdio", "00000000-0000-0000-0000-000000000000", flags, workspace, probeReadDeny(dirs, os, [root], [], cliTmp), cliTmp), flags.helpers);
}

/** Server data of a host sandbox's directories: the agents root's parent. */
const dataOf = (dirs: ReturnType<typeof sessionDirs>, os: NodeJS.Platform): string => {
  const path = os === "win32" ? win32 : posix;
  return path.dirname(path.dirname(dirs.dir));
};

/**
 * The probe's own read denies (#189): its server data `data` (default the agents root's parent,
 * where the proof's canary lies; given and resolved at a run), the shell's holes its own
 * folders, given and (`resolvedHoles`, re-check 4) resolved, as a session's are (`read-deny.ts`).
 */
export function probeReadDeny(dirs: ReturnType<typeof sessionDirs>, os: NodeJS.Platform, data: readonly string[] = [dataOf(dirs, os)], resolvedHoles: readonly string[] = [], cliTmp?: string): ReadDenyPaths {
  const holes = [...new Set([dirs.credential, dirs.settings, dirs.tmp, dirs.provider, dirs.git, ...resolvedHoles, ...(cliTmp === undefined ? [] : [cliTmp])])];
  // Its CLI temporary directory's parent refused to the shell, its own written (#189), as a session's.
  const tmp = cliTmp === undefined ? {} : { shellDeny: [(os === "win32" ? win32 : posix).dirname(cliTmp)], shellWrite: [cliTmp] };
  return { roots: [...new Set(data)], holes, ...tmp };
}

// ---- the process ----

/** The probe instance's plan: every CLI tool Finisher maps (`Bash` too), the canary, a cent of budget. */
function probePlan(binary: string, dirs: ReturnType<typeof sessionDirs>, os: NodeJS.Platform, path: "stdio" | "mcp", uuid: string, flags: ProbeFlags, workspace: string, readDeny: ReadDenyPaths, cliTmp: string): Omit<LaunchPlan, "dropped"> {
  const { tools } = cliTools([...CLI_TOOLS, "fin"]);
  return instancePlan({
    binary,
    cliTmp,
    dirs,
    os,
    uuid,
    resume: false,
    tools,
    mode: flags.mode ?? "auto",
    ...(flags.bashSandboxKeys === undefined ? {} : { sandbox: flags.bashSandboxKeys }),
    ...(flags.framesWithheld === true ? { framesDeny: claudeFrameRules({ workspaces: [workspace] }, os) } : {}),
    ...(flags.readDeny === true ? { readDeny: claudeReadDeny(readDeny, os) } : {}),
    probe: { permissionPath: path },
    model: "default",
    system: "Finisher capability probe.",
    budgetUsd: PROBE_BUDGET_USD,
    canary: true,
  });
}

/** The host sandbox's own directories, from its `TMPDIR` (`<agents>/host-<ulid>/tmp`). */
export function hostDirs(box: Pick<SessionSandbox, "env">, os: NodeJS.Platform): { id: string; dirs: ReturnType<typeof sessionDirs> } {
  const tmp = box.env.TMPDIR;
  if (tmp === undefined) throw finError("SANDBOX_ENV", "the host sandbox has no TMPDIR", { name: "TMPDIR" });
  const id = basename(dirname(tmp));
  const dirs = sessionDirs(dirname(dirname(tmp)), id, os);
  if (dirs.tmp !== tmp) throw finError("INTERNAL", "the host sandbox's directories do not match its TMPDIR", {});
  return { id, dirs };
}

/**
 * The lines of one instance, decoded, with the `finisher` server's handshake answered at once
 * (`mcpReply`) and every other CLI request answered `error` (the probe serves no tool). `next`
 * waits for a line matching `pred`; it rejects when the process exits first (with its stderr),
 * on a line that does not decode, or after `timeoutMs`.
 */
export class InstanceLines {
  readonly lines: CliLine[] = [];
  stderr = "";
  #exit: { code: number | null; signal: string | null } | null = null;
  #error: FinError | null = null;
  #wake: (() => void)[] = [];
  readonly #child: SandboxedChild;

  constructor(child: SandboxedChild, mcpTools: readonly string[], answerOthers = true) {
    this.#child = child;
    const framer = lineFramer();
    const take = (raws: (string | FinError)[]) => {
      for (const raw of raws) {
        const l = typeof raw === "string" ? decodeLine(raw) : raw;
        if (!("kind" in l)) {
          this.#error ??= typeInitError(raw) ?? l;
          continue;
        }
        if (l.kind === "controlRequest") {
          const r = l.request;
          if (r.subtype === "mcp_message") child.stdin.write(encodeAnswer(l.request_id, mcpReply(r.server_name, r.message, mcpTools)));
          else if (answerOthers) child.stdin.write(encodeAnswer(l.request_id, { error: "not served by this host" }));
        }
        this.lines.push(l);
      }
      this.#notify();
    };
    child.stdout.on("data", (b: Buffer) => take(framer.push(b)));
    child.stdout.on("end", () => take(framer.end()));
    child.stderr.on("data", (b: Buffer) => {
      if (this.stderr.length < 8192) this.stderr += String(b);
    });
    child.stdin.on("error", () => 0);
    void child.exited.then((e) => {
      this.#exit = { code: e.code, signal: e.signal ?? null };
      this.#notify();
    });
  }

  #notify() {
    for (const w of this.#wake.splice(0)) w();
  }

  write(line: string): void {
    this.#child.stdin.write(line);
  }

  /** The first line (from the start) matching `pred`. */
  async next<L extends CliLine>(pred: (l: CliLine) => l is L, timeoutMs: number): Promise<L | { exited: { code: number | null; signal: string | null } }> {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const hit = this.lines.find(pred);
      if (hit !== undefined) return hit;
      if (this.#error !== null) throw this.#error;
      if (this.#exit !== null) return { exited: this.#exit };
      const left = deadline - Date.now();
      if (left <= 0) throw finError("PROVIDER_VERSION", "the Claude Code CLI did not answer the probe in time", { harness: "claudeCode", missing: "answer", timeoutMs });
      await new Promise<void>((resolve) => {
        const t = setTimeout(resolve, left);
        this.#wake.push(() => {
          clearTimeout(t);
          resolve();
        });
      });
    }
  }
}

/** A `system/init` line that fails to decode for want of a key: `PROVIDER_VERSION {missing: <key>}`. */
function typeInitError(raw: string | FinError): FinError | null {
  if (typeof raw !== "string") return null;
  let o: Record<string, unknown>;
  try {
    o = JSON.parse(raw) as Record<string, unknown>;
  } catch {
    return null;
  }
  if (o?.type !== "system" || o.subtype !== "init") return null;
  for (const k of ["tools", "model", "session_id"]) if (o[k] === undefined) return versionError(k, `the Claude Code init has no ${k}`, { item: k });
  return null;
}

const isInitAnswer = (l: CliLine): l is Extract<CliLine, { kind: "controlResponse" }> => l.kind === "controlResponse" && l.response.request_id === INITIALIZE_ID;
const isInit = (l: CliLine): l is SystemInit => l.kind === "init";
const isResult = (l: CliLine): l is ResultMsg => l.kind === "result";

type RunOutcome = { readonly kind: "refusedPath" } | { readonly kind: "done"; readonly result: ProbeResult };

/** How long `sandbox status` may take. */
const STATUS_TIMEOUT_MS = 30_000;

/**
 * `claude --settings <file> sandbox status` in the probe's box (`bash-sandbox.ts`): its one
 * JSON line, or `noStatus` when it exits non-zero, prints nothing usable or takes too long.
 */
export async function askSandboxStatus(box: Pick<SessionSandbox, "spawn" | "workspace">, plan: Omit<LaunchPlan, "dropped">, deps: ProbeDeps): Promise<SandboxProbe> {
  const settings = plan.argv[plan.argv.indexOf("--settings") + 1]!;
  const r = await Effect.runPromise(
    Effect.result(box.spawn([plan.argv[0]!, "--settings", settings, "sandbox", "status"], { cwd: box.workspace, stdio: "pipe", env: plan.env, ...(deps.extraRead === undefined ? {} : { extraRead: deps.extraRead }) })),
  );
  if (r._tag === "Failure") return { enabled: false, reason: "noStatus" };
  const child = r.success;
  let out = "";
  child.stdout.on("data", (b: Buffer) => {
    if (out.length < 65_536) out += String(b);
  });
  child.stderr.on("data", () => 0);
  child.stdin.on("error", () => 0);
  child.stdin.end();
  // Read to stdout's end, not to the exit (#1021): `exited` settles at the process's exit, and
  // under load its last line is still in the pipe then.
  const drained = new Promise<void>((resolve) => {
    child.stdout.once("close", resolve);
    child.stdout.once("end", resolve);
  });
  let timer: NodeJS.Timeout | undefined;
  const timedOut = new Promise<null>((res) => (timer = setTimeout(() => res(null), deps.timeoutMs ?? STATUS_TIMEOUT_MS)).unref());
  const ended = await Promise.race([Promise.all([child.exited, drained]).then(([e]) => e), timedOut]);
  clearTimeout(timer);
  if (ended === null) {
    child.kill("SIGKILL");
    return { enabled: false, reason: "noStatus" };
  }
  return ended.code === 0 ? parseSandboxStatus(out) : { enabled: false, reason: "noStatus" };
}

/** The Bash sandbox's proof (module docs) against a listener of the session's `FIN_SERVER` kind. */
function proveSandbox(box: SessionSandbox, plan: Omit<LaunchPlan, "dropped">, deps: ProbeDeps): Promise<SandboxProof | undefined> {
  const kind = deps.finServerKind ?? (deps.bashSandboxKeys?.network?.allowedDomains === undefined ? "socket" : "tcp");
  if (deps.bashSandboxProof !== undefined) return deps.bashSandboxProof(box, plan, kind);
  const os = deps.os ?? process.platform;
  return runBashProof({ box, plan, os, kind, ...(deps.extraRead === undefined ? {} : { extraRead: deps.extraRead }), ...(deps.timeoutMs === undefined ? {} : { timeoutMs: deps.timeoutMs }) });
}

/** One probe instance in `box` with permission path `path`. */
async function runInstance(box: SessionSandbox, detected: string, path: "stdio" | "mcp", deps: ProbeDeps): Promise<RunOutcome> {
  const os = deps.os ?? process.platform;
  const timeoutMs = deps.timeoutMs ?? 30_000;
  const { dirs } = hostDirs(box, os);
  const uuid = randomUUID();
  // Its server data resolved too (a linked data folder): the canary's read is refused by either name.
  const data = dataOf(dirs, os);
  const real = await realpath(data).catch(() => data);
  const given = [dirs.credential, dirs.settings, dirs.tmp, dirs.provider, dirs.git];
  const resolved = await Promise.all(given.map((h) => realpath(h).catch(() => h)));
  const cliTmp = box.cliTmp;
  if (cliTmp === undefined) throw finError("PROVIDER_UNAVAILABLE", "the probe's sandbox has no CLI temporary directory", { harness: "claudeCode", reason: "cliTmpUnusable" });
  const plan = probePlan(deps.binary, dirs, os, path, uuid, deps, box.workspace, probeReadDeny(dirs, os, [data, real], resolved, cliTmp), cliTmp);
  await writeLaunchFiles(plan, os);
  const child = await Effect.runPromise(
    Effect.result(box.spawn(plan.argv, { cwd: box.workspace, stdio: "pipe", env: plan.env, ...(deps.extraRead === undefined ? {} : { extraRead: deps.extraRead }) })),
  ).then((r) => {
    if (r._tag === "Failure") throw r.failure;
    return r.success;
  });
  const io = new InstanceLines(child, plan.mcpTools);
  try {
    io.write(encodeControl(INITIALIZE_ID, { subtype: "initialize" }));
    const answer = await io.next(isInitAnswer, timeoutMs);
    if ("exited" in answer) {
      // A version without this path names the flag and its value as it exits (Decision 10).
      if (/permission-prompt-tool/i.test(io.stderr) && io.stderr.includes(path === "stdio" ? "stdio" : APPROVE_TOOL)) return { kind: "refusedPath" };
      throw versionError("initialize", "the Claude Code CLI exited before answering initialize", { version: detected, code: answer.exited.code, signal: answer.exited.signal });
    }
    if (answer.response.subtype !== "success") throw versionError("initialize", "the Claude Code CLI refused initialize", { version: detected });
    const facts = checkInitialize(answer.response.response, detected);
    if (!("models" in facts)) throw facts;
    // The sandbox's posture here, cost-free (`bash-sandbox.ts`); and its proof, where one can run.
    const found = deps.bashSandboxKeys === undefined ? undefined : sandboxStatusKnown(detected) ? await askSandboxStatus(box, plan, deps) : { enabled: false, reason: "noStatusCommand" };
    const proof = found?.enabled === true ? await proveSandbox(box, plan, deps) : undefined;
    // `canary`: proved with #189's refused canary read (an older cache's `pass` was not).
    const bashSandbox = found === undefined ? {} : { bashSandbox: { ...found, ...(proof === undefined ? {} : { proof, canary: true as const }) } };
    const base = { version: detected, permissionPath: path, models: facts.models, ...bashSandbox };
    // Anything but exactly the unsigned account: no user line, ever; the first real instance completes the probe.
    if (!facts.unsigned) return { kind: "done", result: { ...base, tools: [], capabilities: [...facts.capabilities], initPending: true } };
    io.write(encodeUser([PROBE_PROMPT], uuid));
    const init = await io.next(isInit, timeoutMs);
    if ("exited" in init) throw versionError("init", "the Claude Code CLI exited before its init", { version: detected, code: init.exited.code });
    // An unsigned CLI may not show auto mode: `default` for an `auto` launch is left to the first real instance.
    const bad = checkInit(init, plan, { unsigned: true, canary: true, autoPending: true });
    if (bad !== null) throw bad;
    const autoPending = plan.mode === "auto" && init.permissionMode !== "auto" ? { autoPending: true as const } : {};
    const result = await io.next(isResult, timeoutMs);
    if ("exited" in result) throw versionError("result", "the Claude Code CLI exited before its result", { version: detected, code: result.exited.code });
    if (!result.is_error || result.total_cost_usd !== 0 || !NOT_LOGGED_IN.test(result.result ?? "")) {
      throw versionError("unsigned", "the Claude Code probe turn was answered or charged: the CLI is signed in by other means", { version: detected, cost: result.total_cost_usd });
    }
    const capabilities = [...new Set([...facts.capabilities, ...(init.capabilities ?? [])])];
    return { kind: "done", result: { ...base, tools: [...init.tools], capabilities, ...autoPending } };
  } finally {
    child.stdin.end();
    child.kill("SIGKILL");
  }
}

/**
 * The capability probe for the detected CLI (Decision 8): the cached result for `(version,
 * flagsHash, OS)`, else a probe run and its result cached. `PROVIDER_VERSION {missing}` when the
 * CLI lacks what Finisher needs; `PROVIDER_UNAVAILABLE` when nothing is detected.
 */
export function probe(detected: Detection, flagsHash: string, deps: ProbeDeps): Effect.Effect<ProbeResult, FinError> {
  const os = deps.os ?? process.platform;
  const version = detected.version;
  if (!detected.installed || version === null) {
    return Effect.fail(finError("PROVIDER_UNAVAILABLE", "Claude Code is not installed", { harness: "claudeCode" }));
  }
  const key: ProbeKey = { version, flagsHash, os };
  const serverData = deps.sandbox.serverData;
  const attempt = <A>(f: () => Promise<A>) => Effect.tryPromise({ try: f, catch: toFinError });
  return Effect.gen(function* () {
    const cached = (yield* attempt(() => readProbeCache(serverData))).find((e) => sameKey(e, key));
    if (cached !== undefined) return cached.result as ProbeResult;
    const result = yield* Effect.scoped(
      Effect.gen(function* () {
        const box = yield* openHostSandbox("probe", "claudeCode", deps.sandbox);
        const first = yield* attempt(() => runInstance(box, version, "stdio", deps));
        if (first.kind === "done") return first.result;
        // Decision 10: this version refuses `stdio`; the documented MCP form is the path.
        const second = yield* attempt(() => runInstance(box, version, "mcp", deps));
        if (second.kind === "done") return second.result;
        return yield* Effect.fail(versionError("permissionPrompt", "the Claude Code CLI accepts no permission prompt path", { version }));
      }),
    );
    yield* attempt(() => writeProbeCache(serverData, key, result));
    return result;
  });
}

/**
 * Completes a probe left `initPending` (a CLI signed in by other means) or `autoPending` (its
 * unsigned init did not show auto mode) from the first real instance's init: `checkInit` against that instance's plan, then the cached entry loses the
 * mark and gains the init's capabilities. `tools` stays empty: it is the CLI's set seen unsigned,
 * never a session's subset. A probe already complete is returned as cached; a missing entry is
 * `INTERNAL`.
 */
export function completeProbe(serverData: string, key: ProbeKey, init: SystemInit, plan: Pick<LaunchPlan, "argv" | "tools" | "mcpTools">, opts: CheckOptions = {}): Effect.Effect<ProbeResult, FinError> {
  return Effect.tryPromise({
    try: async () => {
      const entry = (await readProbeCache(serverData)).find((e) => sameKey(e, key));
      if (entry === undefined) throw finError("INTERNAL", "no Claude Code probe to complete", { version: key.version });
      const bad = checkInit(init, plan, opts);
      if (bad !== null) throw bad;
      if (entry.result.initPending !== true && entry.result.autoPending !== true) return entry.result as ProbeResult;
      const { initPending, autoPending: _, ...rest } = entry.result;
      const capabilities = [...new Set([...rest.capabilities, ...(init.capabilities ?? [])])];
      // An `autoPending` probe keeps the tools it saw; an `initPending` one never saw any.
      const result: ProbeResult = { ...rest, tools: initPending === true ? [] : rest.tools, capabilities };
      await writeProbeCache(serverData, key, result);
      return result;
    },
    catch: toFinError,
  });
}
