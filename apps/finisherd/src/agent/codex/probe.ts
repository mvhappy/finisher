// The Codex capability probe (plan 7E Task 8, Decision 8 as amended by Tasks 9R and 9S), per
// `(pinned version, flags hash, OS, FIN_SERVER kind)` and cached in `<server-data>/agents/codex-probe.json` (temp then
// rename, 0600, no account data). It runs the pinned binary with the session's flags
// (`codexLaunch` of a probe role) plus `--strict-config` through a **host sandbox**
// (`openHostSandbox("probe", "codex")`: no `CODEX_HOME` (but on Windows, #861), so Codex's default `$HOME/.codex` under
// the host directory's empty `tmp/home`, a throwaway home with no sign-in). It proves Finisher's
// flags on this pin and OS, not the user's configuration: each real instance re-runs the check on
// the user's own home (spec §8.6.3). Every method it sends is free:
//
// `initialize` (`userAgent` names the pin) · `initialized` · `config/read {includeLayers}` ·
// `configRequirements/read` · `skills/list {forceReload}` · `hooks/list` · `command/exec` (Task
// 9S's sandbox proof, `probe-proof.ts`; none on Windows, Q-W) · `account/read` · `model/list`
// (paged; seeds the models) · `thread/start` (the session's parameters for the proof's result,
// `ephemeral: true`). **No `turn/start`, no login method**, ever (`rpc.ts` would refuse a login
// anyway). Each answer is checked as it comes (`probe-check.ts`), so the first failure stops the
// probe. **Per mode** (AM-1): the flags hash covers the guardian's rows and the reviewer, so each
// mode is its own probe, with its own proof; and per `FIN_SERVER` kind (the proof's endpoint).
//
// **Signed in by other means** (`account/read` not `null`: a managed `CODEX_API_KEY`, a keyring):
// the probe stops there, sends nothing more, and caches `initPending`; the first real instance's
// `checkInstance` completes it (`completeProbe`), never a paid turn (7D Decision 8's rule).
//
import { createHash, randomBytes } from "node:crypto";
import { realpathSync } from "node:fs";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { dirname, join, posix, win32 } from "node:path";
import type { FinError, Session } from "@finisher/contracts";
import { Effect, type Exit, Schema } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { SessionSpec } from "../adapter.ts";
import { discoverCodexModels } from "../catalogue/cli-models.ts";
import { openHostSandbox, type SandboxedChild, type SessionSandbox, type SessionSandboxDeps } from "../sandbox.ts";
import { hostEnv } from "../sandbox-env.ts";
import { sandboxMode } from "../sandbox-input.ts";
import { currentSandboxStatus } from "../../sandbox/status.ts";
import { sessionDirs } from "../session-dirs.ts";
import { type CodexLaunch, codexLaunch, codexPinFacts } from "./launch.ts";
import { binaryDeniedRefusal, codexInstallRead } from "./install.ts";
import { finServerKind, type ProofResult, runProof } from "./probe-proof.ts";
import { type AgentPlaces, checkAgentRoots, checkConfig, checkInitialize, checkInstance, checkRequirements, checkThread, configPaths, type InstanceFacts, instancePaths, isPlaces, listPaths, type Placer, threadStartRefused, versionError } from "./probe-check.ts";
import { placerFor } from "./agent-places.ts";
import type { CodexMode, CodexProbe, FinServerKind } from "./probe-types.ts";
import { type CodexRpc, codexRpc } from "./rpc.ts";

export type { CodexProbe } from "./probe-types.ts";
export { type CodexInstanceGate, checkInstance, type InstanceFacts, type InstanceItem, instanceGate } from "./probe-check.ts";

/** A probe's result: `initPending` when it stopped at a sign-in it did not make. */
export interface CodexProbeResult extends CodexProbe {
  readonly initPending?: true;
}

export interface CodexProbeDeps {
  readonly sandbox: SessionSandboxDeps;
  /** The mode probed (AM-1: the sessions' `agents.codex.guardian`). */
  readonly mode: CodexMode;
  /** The `FIN_SERVER` kind the proof reaches (default the host sandbox's own, `finServerKind`): tests only. */
  readonly finServer?: FinServerKind;
  /** The Node the proof's command runs (default `process.execPath`). */
  readonly node?: string;
  /** The user's Codex as detection resolved it (`codexLaunch` refuses none). */
  readonly binary?: string;
  /** Its version as detection read it (default the pin's): the probe's key, and what `initialize` must name (#874). */
  readonly version?: string;
  readonly os?: NodeJS.Platform;
  /** How long the whole exchange may take (default 30 s). */
  readonly timeoutMs?: number;
}

export interface ProbeKey {
  readonly version: string;
  readonly flagsHash: string;
  readonly os: NodeJS.Platform;
  /** The kind of `FIN_SERVER` the proof reached (Task 9S item 4). */
  readonly finServer: FinServerKind;
  /**
   * Whether the probe ran under Finisher's launcher (`probeSandbox`): on macOS both modes reach a
   * Unix socket, but Codex's own Seatbelt cannot start inside Finisher's (a nested
   * `sandbox_apply` is refused), so a direct probe's `ok` never stands for a launcher session.
   */
  readonly sandbox: "launcher" | "direct";
}

/** The mode the host sandbox opens in now (`sandbox.ts`: the probe has no CLI home, so the status alone decides). */
export function probeSandbox(sandbox: Pick<SessionSandboxDeps, "status">): { readonly mode: ReturnType<typeof sandboxMode>; readonly key: ProbeKey["sandbox"] } {
  const status = (sandbox.status ?? currentSandboxStatus)();
  const mode = sandboxMode(status.agent, status.os);
  return { mode, key: mode === "launcher" ? "launcher" : "direct" };
}

/** The probe's role: commands (so Codex's shell and its snapshot stay on, AM-9) and patches. */
const PROBE_TOOLS = ["Bash", "Edit"] as const;
const PROBE_PROMPT = "Finisher capability probe.";
const CLIENT = { name: "finisher", version: "probe" } as const;

// ---- the cache ----

const Str = Schema.String;
const CachedResult = Schema.Struct({
  version: Str,
  mode: Schema.Literals(["auto", "manual"]),
  finServer: Schema.Literals(["socket", "pipe", "tcp"]),
  sandbox: Schema.Literals(["launcher", "direct"]),
  codexSandbox: Schema.Literals(["ok", "unavailable", "blocksFin", "notProbed"]),
  models: Schema.Array(Schema.Struct({ id: Str, displayName: Str, isDefault: Schema.Boolean, alias: Schema.optionalKey(Str) })),
  initPending: Schema.optionalKey(Schema.Literal(true)),
});
// `sandbox` is required: an entry from before it was keyed is not trusted (it is probed again).
const CacheEntry = Schema.Struct({ version: Str, flagsHash: Str, os: Str, finServer: Schema.Literals(["socket", "pipe", "tcp"]), sandbox: Schema.Literals(["launcher", "direct"]), result: CachedResult });
const CacheFile = Schema.Struct({ entries: Schema.Array(CacheEntry) });
type CacheEntry = typeof CacheEntry.Type;
const decodeCache = Schema.decodeUnknownResult(CacheFile);

export const codexProbeCachePath = (serverData: string): string => join(serverData, "agents", "codex-probe.json");

/** The cache's entries; an absent, unreadable or invalid file (an excess key included) is empty. */
export async function readCodexProbeCache(serverData: string): Promise<readonly CacheEntry[]> {
  let value: unknown;
  try {
    value = JSON.parse(await readFile(codexProbeCachePath(serverData), "utf8"));
  } catch {
    return [];
  }
  const r = decodeCache(value, { onExcessProperty: "error" });
  return r._tag === "Success" ? r.success.entries : [];
}

const sameKey = (e: Pick<CacheEntry, "version" | "flagsHash" | "os" | "finServer" | "sandbox">, k: ProbeKey) =>
  e.version === k.version && e.flagsHash === k.flagsHash && e.os === k.os && e.finServer === k.finServer && e.sandbox === k.sandbox;

/** One read-modify-write at a time in this process, so concurrent probes keep every entry. */
let cacheWrites: Promise<unknown> = Promise.resolve();

/** Replaces `key`'s entry with `result`, temp then rename (0600). Only `CachedResult`'s fields are written. */
function writeCodexProbeCache(serverData: string, key: ProbeKey, result: CodexProbeResult): Promise<void> {
  const write = async () => {
    const r = Schema.decodeUnknownSync(CachedResult)({ ...result, models: result.models.map(({ id, displayName, isDefault, alias }) => ({ id, displayName, isDefault, ...(alias === undefined ? {} : { alias }) })) }, { onExcessProperty: "ignore" });
    const entries = [...(await readCodexProbeCache(serverData)).filter((e) => !sameKey(e, key)), { ...key, result: r }];
    const path = codexProbeCachePath(serverData);
    await mkdir(dirname(path), { recursive: true, mode: 0o700 });
    const tmp = `${path}.${randomBytes(6).toString("hex")}.tmp`;
    try {
      await writeFile(tmp, `${JSON.stringify({ entries }, null, 2)}\n`, { mode: 0o600, flag: "wx" });
      await rename(tmp, path);
    } catch (e) {
      await rm(tmp, { force: true }).catch(() => 0);
      throw e;
    }
  };
  const next = cacheWrites.then(write);
  cacheWrites = next.catch(() => 0);
  return next;
}

// ---- the launch and its hash ----

/**
 * The hash of the flags a probe vouches for: the argv without the binary (the per-session
 * `shell_environment_policy.set` table masked: it is the session environment, not a flag), what
 * the process adds to the environment, and the thread parameters that are not per session.
 * Changing a `-c` key, a `--disable`, the sandbox or the reviewer (the mode) probes again.
 */
export function flagsHashOf(l: Pick<CodexLaunch, "argv" | "env" | "startParams">): string {
  const argv = l.argv.slice(1).map((a) => (a.startsWith("shell_environment_policy.set=") ? "shell_environment_policy.set=<session>" : a));
  const { cwd: _c, model: _m, developerInstructions: _d, ...thread } = l.startParams;
  const env = Object.entries(l.env).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  return createHash("sha256").update(JSON.stringify({ argv, env, thread })).digest("hex").slice(0, 16);
}

const SEED: Omit<CodexProbe, "mode"> = { version: "", finServer: "socket", sandbox: "direct", codexSandbox: "ok", models: [] };

/**
 * The probe instance's launch in `box` (a host sandbox) for `mode`: the probe role's
 * `codexLaunch`, held to the host environment contract; `proof` (the sandbox proof's result)
 * decides the thread's sandbox (AM-8's fallback where it is `unavailable` or `blocksFin`). The
 * argv does not depend on it, so the probe starts before the proof runs.
 */
export function probeLaunch(box: Pick<SessionSandbox, "env" | "workspace">, os: NodeJS.Platform, mode: CodexMode, binary?: string, proof: Pick<CodexProbe, "codexSandbox"> = SEED, version: string = codexPinFacts().version): CodexLaunch {
  const id = box.workspace.split(/[\\/]/).at(-1)!;
  const session = { id, harness: "codex" } as Session;
  const spec: SessionSpec = { sessionId: id, projectId: "probe", model: "", role: "probe", mode: "plan", system: PROBE_PROMPT, cwd: box.workspace, env: box.env, providerRef: null, tools: [...PROBE_TOOLS] };
  return codexLaunch(session, spec, { ...SEED, mode, codexSandbox: proof.codexSandbox, version }, os, { host: true, mode, version, ...(binary === undefined ? {} : { binary }) });
}

/** The flags hash of this build's probe launch for `os` and `mode` (paths and the host id fixed). */
export function codexProbeFlagsHash(os: NodeJS.Platform, mode: CodexMode): string {
  const root = os === "win32" ? "C:\\fin" : "/fin";
  const id = `host-${"0".repeat(26)}`;
  const dirs = sessionDirs(os === "win32" ? `${root}\\agents` : `${root}/agents`, id, os);
  const parent = os === "win32" ? { Path: "C:\\Windows\\System32", SystemRoot: "C:\\Windows" } : { PATH: "/usr/bin:/bin" };
  const env = hostEnv({ harness: "codex", dirs, platform: os, parent });
  const workspace = os === "win32" ? `${root}\\project\\workspace\\${id}` : `${root}/project/workspace/${id}`;
  return flagsHashOf(probeLaunch({ env, workspace }, os, mode, os === "win32" ? "codex.exe" : "codex"));
}

// ---- the exchange ----

/** What one probe instance found: the proof, and the facts and models or a sign-in it stopped at. */
export type ProbeOutcome =
  | { readonly kind: "deferred"; readonly proof: ProofResult }
  | { readonly kind: "done"; readonly proof: ProofResult; readonly facts: InstanceFacts; readonly models: CodexProbe["models"] };

/** What the probe needs besides the client: the proof, and the launch its result gives. */
export interface ProbeSteps {
  proof(rpc: CodexRpc): Promise<ProofResult>;
  /** The launch whose `thread/start` the probe sends and checks, for `proof`. */
  planFor(proof: ProofResult): CodexLaunch;
  /** Places the agent's roots and the listed paths off the event loop (tests); default `placerFor(launch)`. */
  readonly place?: Placer;
}

/** `place`'s places for `paths`, or its refusal thrown. */
const placed = async (place: Placer, paths: readonly string[]): Promise<AgentPlaces> => {
  const p = await place(paths);
  if (!isPlaces(p)) throw p;
  return p;
};

const run = <A>(e: Effect.Effect<A, FinError>): Promise<A> =>
  Effect.runPromise(Effect.result(e)).then((r) => {
    if (r._tag === "Failure") throw r.failure;
    return r.success;
  });
const ok = (e: FinError | null): void => {
  if (e !== null) throw e;
};

/** No proof: the thread is the launch's own (tests and callers that do not prove). */
const NO_PROOF = (launch: CodexLaunch): ProbeSteps => ({ proof: async () => ({ codexSandbox: launch.codexSandbox }), planFor: () => launch });

/**
 * The probe's methods over `rpc`, each answer checked before the next is sent (throws the first
 * failure). `codexHome` is the instance's `CODEX_HOME`; `steps` runs the sandbox proof (Task 9S)
 * after the lists and gives the launch the thread is checked against. Sends no `turn/start` and
 * no login.
 */
export async function probeInstance(rpc: CodexRpc, launch: CodexLaunch, codexHome: string | readonly string[], steps: ProbeSteps = NO_PROOF(launch), version: string = codexPinFacts().version): Promise<ProbeOutcome> {
  const initialize = await run(rpc.request("initialize", { clientInfo: CLIENT, capabilities: { experimentalApi: true } }));
  ok(checkInitialize(initialize, version, codexHome));
  await run(rpc.notify("initialized"));
  const config = (await run(rpc.requestRaw("config/read", { includeLayers: true }))).raw;
  const place = steps.place ?? placerFor(launch);
  ok(checkConfig(config, launch, await placed(place, configPaths(config))));
  const requirements = (await run(rpc.requestRaw("configRequirements/read", undefined))).raw;
  ok(checkRequirements(requirements, launch));
  const cwds = [launch.startParams.cwd!];
  const lists = {
    skills: await run(rpc.request("skills/list", { cwds, forceReload: true })),
    hooks: await run(rpc.request("hooks/list", { cwds })),
  };
  ok(checkAgentRoots(lists.skills, lists.hooks, await placed(place, listPaths(lists.skills, lists.hooks))));
  // Free and unsigned: before the account is read, so a deferred probe still records it.
  const proof = await steps.proof(rpc);
  const account = await run(rpc.request("account/read", {}));
  // Signed in by something Finisher did not link: nothing more is sent (no thread, no turn).
  if (account.account !== null && account.account !== undefined) return { kind: "deferred", proof };
  const models = await discoverCodexModels((_m, p) => run(rpc.request("model/list", p)));
  const model = models.find((m) => m.isDefault)?.id;
  const plan = steps.planFor(proof);
  const { model: _, ...start } = plan.startParams;
  const thread = await run(rpc.request("thread/start", { ...start, ...(model === undefined ? {} : { model }), ephemeral: true }).pipe(Effect.mapError(threadStartRefused)));
  ok(checkThread(thread, plan));
  return { kind: "done", proof, facts: { initialize, config, requirements, ...lists, thread, codexHome }, models };
}

/** `work` against a clock; on the timeout the child is killed. */
async function within<A>(child: SandboxedChild, ms: number, work: Promise<A>): Promise<A> {
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<"timeout">((resolve) => (timer = setTimeout(() => resolve("timeout"), ms)));
  try {
    const r = await Promise.race([work, late]);
    if (r === "timeout") {
      child.kill("SIGKILL");
      throw versionError("answer", "Codex did not answer the capability probe in time", { timeoutMs: ms });
    }
    return r;
  } finally {
    clearTimeout(timer);
  }
}

/**
 * What the probe's Codex process adds to its sandbox's environment: the launch's, and on Windows
 * only (`os`) `CODEX_HOME` = its throwaway home (#861, judge ruling on #832, spec 7 §8.6.3).
 * Codex there reads its home through the profile API, not `HOME`/`USERPROFILE`, so the throwaway
 * `tmp/home` would not be its home: it would run on the user's real `%USERPROFILE%\.codex`, and
 * `checkInitialize` (the isolation check, unchanged) would refuse it on every run. The launch,
 * its flags hash and every real session's environment are untouched: a session runs on the user's
 * own CLI home with no `CODEX_HOME` of its own (plan 7D Task 19).
 */
export function probeSpawnEnv(launchEnv: Readonly<Record<string, string>>, codexHome: string, os: NodeJS.Platform): Record<string, string> {
  return os === "win32" ? { ...launchEnv, CODEX_HOME: codexHome } : { ...launchEnv };
}

/**
 * The throwaway Codex home on Windows, made (a `CODEX_HOME` Codex is given must exist, unlike its
 * default home, which it creates) and with the spellings `initialize.codexHome` may take (#861):
 * Codex answers the home resolved, so also the resolved path (long names, links) and that path
 * without a `\\?\` prefix, as `codexHomeSpellings` does for a session's home.
 */
export async function windowsHomeSpellings(codexHome: string): Promise<readonly string[]> {
  await mkdir(codexHome, { recursive: true });
  const real = realpathSync.native(codexHome);
  return [...new Set([codexHome, real, real.replace(/^\\\\\?\\/, "")])];
}

/** One probe instance in `box`: spawn, the exchange, then the group killed. */
async function runInstance(box: SessionSandbox, deps: CodexProbeDeps, key: ProbeKey): Promise<CodexProbeResult> {
  const os = deps.os ?? process.platform;
  // The probe's throwaway home (plan 7D Task 19: no `CODEX_HOME` in any sandbox environment
  // but the Windows probe's): Codex's default `$HOME/.codex` under the host directory's
  // `tmp/home`; on Windows named outright (`probeSpawnEnv`, #861).
  const home = box.env.HOME;
  if (home === undefined) throw finError("SANDBOX_ENV", "the probe sandbox has no HOME", { name: "HOME" });
  const codexHome = (os === "win32" ? win32 : posix).join(home, ".codex");
  const homes = os === "win32" ? await windowsHomeSpellings(codexHome) : codexHome;
  const launch = probeLaunch(box, os, deps.mode, deps.binary, SEED, key.version);
  if (flagsHashOf(launch) !== key.flagsHash) throw finError("INTERNAL", "the probed Codex launch is not the one its cache key names", { flagsHash: key.flagsHash });
  const binary = launch.argv[0]!;
  const node = deps.node ?? process.execPath;
  // The user's Codex install is read, as for a session (`adapter.ts`, `install.ts`).
  const child = await run(box.spawn(launch.argv, { cwd: box.workspace, stdio: "pipe", env: probeSpawnEnv(launch.env, codexHome, os), extraRead: [...codexInstallRead(binary, os), node] }).pipe(Effect.mapError((e) => binaryDeniedRefusal(e, binary))));
  child.stderr.resume();
  const rpc = codexRpc({ stdin: child.stdin, stdout: child.stdout }, { probe: true });
  // The host directory (`agents/host-<id>`): `TMPDIR` is its `tmp/` (`session-dirs.ts`).
  const hostDir = (os === "win32" ? win32 : posix).dirname(box.env.TMPDIR ?? box.env.TEMP ?? home);
  const steps: ProbeSteps = {
    // Q-W: no proof on Windows; `runProof` records `notProbed` for the pipe.
    proof: (r) => runProof({ rpc: r, mode: deps.mode, kind: os === "win32" ? "pipe" : key.finServer, workspace: box.workspace, hostDir, node }, run),
    planFor: (proof) => probeLaunch(box, os, deps.mode, deps.binary, proof, key.version),
  };
  try {
    const out = await within(child, deps.timeoutMs ?? 30_000, probeInstance(rpc, launch, homes, steps, key.version));
    const base = { version: key.version, mode: deps.mode, finServer: key.finServer, sandbox: key.sandbox, ...out.proof };
    return out.kind === "deferred" ? { ...base, models: [], initPending: true } : { ...base, models: out.models };
  } finally {
    rpc.end();
    child.kill("SIGKILL");
  }
}

/**
 * The capability probe (Decision 8): the cached result for `(pinned version,
 * codexProbeFlagsHash(os, mode), OS, FIN_SERVER kind)`, else a probe run and cached. The kind is
 * the host sandbox's (`finServerKind` of its mode), which is the sessions' (the same status
 * decides both). `PROVIDER_VERSION {missing}` when the binary lacks what Finisher needs or loads
 * what it did not name; `{version, pinned}` for another version than the pin.
 */
export function probeCodex(deps: CodexProbeDeps): Effect.Effect<CodexProbeResult, FinError> {
  const os = deps.os ?? process.platform;
  const serverData = deps.sandbox.serverData;
  const attempt = <A>(f: () => Promise<A>) => Effect.tryPromise({ try: f, catch: toFinError });
  return Effect.gen(function* () {
    // The mode a host sandbox opens in now; a refused one fails the open below, as before.
    const { mode, key: sandbox } = probeSandbox(deps.sandbox);
    const kind = deps.finServer ?? finServerKind(typeof mode === "string" ? mode : "direct", os);
    // The key is this build's probe launch's hash; `runInstance` checks the launch it runs has it.
    const key: ProbeKey = { version: deps.version ?? codexPinFacts().version, flagsHash: codexProbeFlagsHash(os, deps.mode), os, finServer: kind, sandbox };
    const cached = (yield* attempt(() => readCodexProbeCache(serverData))).find((e) => sameKey(e, key));
    if (cached !== undefined) return cached.result as CodexProbeResult;
    const result = yield* Effect.scoped(
      Effect.gen(function* () {
        const box = yield* openHostSandbox("probe", "codex", deps.sandbox);
        return yield* attempt(() => runInstance(box, deps, key));
      }),
    );
    yield* attempt(() => writeCodexProbeCache(serverData, key, result));
    return result;
  });
}
/** A probe of `binary` in `mode` (`probeCodex` with the server's sandbox). */
export type CodexProbeRun = (binary: string, mode: CodexMode, version?: string) => Effect.Effect<CodexProbeResult, FinError>;

/**
 * `probe` with one run at a time per `(binary, mode)`: callers at once (planning's seed, #834, and
 * a session's open) share it, then each later call reads the cache as before. The run is detached
 * from its callers: an interrupted open no longer stops it (it ends at its own timeout and still
 * fills the cache), as `detectCodex`'s runs do. Its key leaves out the `FIN_SERVER` kind, which
 * `probeCodex` reads at the run's start: a status that flips meanwhile hands an open the other
 * kind's result, which `codexLaunch` refuses (S4), so the next open probes again.
 */
export function sharedCodexProbe(probe: CodexProbeRun): CodexProbeRun {
  const flights = new Map<string, Promise<Exit.Exit<CodexProbeResult, FinError>>>();
  return (binary, mode, version) =>
    Effect.gen(function* () {
      const key = `${binary}\0${mode}\0${version ?? ""}`;
      let flight = flights.get(key);
      if (flight === undefined) {
        const started = Effect.runPromiseExit(probe(binary, mode, version));
        flight = started;
        flights.set(key, started);
        void started.finally(() => {
          if (flights.get(key) === started) flights.delete(key);
        });
      }
      const r = yield* Effect.promise(() => flight);
      return yield* r;
    });
}

/**
 * Completes a probe left `initPending` from the first real instance: `checkInstance` on its facts
 * against its plan, then the entry loses the mark. The entry keeps the probe's own (signed-out)
 * models: the instance's `model/list` is the signed-in account's, which Decision 10 keys per
 * `(version, account hash)` in the model cache (Task 9's `codex/models.ts`), never here; the
 * caller hands the instance's models there. A complete probe is returned as cached; a missing one
 * is `INTERNAL`.
 */
export function completeProbe(serverData: string, key: ProbeKey, facts: InstanceFacts, plan: CodexLaunch, place: Placer = placerFor(plan)): Effect.Effect<CodexProbeResult, FinError> {
  return Effect.tryPromise({
    try: async () => {
      const entry = (await readCodexProbeCache(serverData)).find((e) => sameKey(e, key));
      if (entry === undefined) throw finError("INTERNAL", "no Codex probe to complete", { version: key.version });
      ok(checkInstance(facts, plan, await placed(place, instancePaths(facts))));
      if (entry.result.initPending !== true) return entry.result as CodexProbeResult;
      const { initPending: _, ...rest } = entry.result;
      const result: CodexProbeResult = rest;
      await writeCodexProbeCache(serverData, key, result);
      return result;
    },
    catch: toFinError,
  });
}
