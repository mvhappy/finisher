// The Codex capability probe and the per-instance check (plan 7E Task 8, Decision 8; Review
// Focus 1 and 6): free and unsigned, never a thread or a turn when something else signed Codex
// in, cached per `(pinned version, flags hash, OS)` with no account data, Decision 4's keys and
// Decision 6's features read back from `config/read` (effective value and origin), managed
// requirements, skills and hooks in an agent-writable root, the model provider, dynamic tools, the
// version, and the gate that stops an instance whose check fails before any event reaches the
// runtime. Since the 2026-11-14 decision (Task 9R) the user's own configuration, skills, hooks,
// plugins, apps and MCP servers pass; only what the agent could have written, Finisher's flags
// and the `off` features are checked. Processes are
// `fake-codex` through a host sandbox (`direct`); `real_binary_passes_predicate` runs the pinned
// binary unsigned when `.cache/codex` holds it (`pnpm codex:pin`, a dev/CI tool: CI sets
// FIN_REQUIRE_CODEX_PIN=1, and nothing else fetches it, #874).
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Fiber, Stream } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { type CodexLaunch, type CodexMode, codexLaunch } from "../src/agent/codex/launch.ts";
import { finServerKind, proofPolicy, proofVerdict, readProof, runProof } from "../src/agent/codex/probe-proof.ts";
import type { FinServerKind } from "../src/agent/codex/probe-types.ts";
import {
  codexProbeCachePath,
  codexProbeFlagsHash,
  completeProbe,
  flagsHashOf,
  type InstanceFacts,
  type InstanceItem,
  instanceGate,
  type ProbeKey,
  probeCodex,
  probeInstance,
  probeLaunch,
  probeSandbox,
  readCodexProbeCache,
} from "../src/agent/codex/probe.ts";
import { resolveCliHome } from "../src/agent/cli-home.ts";
import { type AgentPlaces, agentRoots, checkAgentRoots, codexHomeSpellings, checkConfig, checkInitialize, checkInstance, checkRequirements, checkThread, effectiveServiceTier, expectedConfig, configPaths, instancePaths, isPlaces, listPaths, recheckSkills } from "../src/agent/codex/probe-check.ts";
import { placeAgent, placerFor } from "../src/agent/codex/agent-places.ts";
import { ALLOWED_METHODS, type CodexRpc, codexRpc, PROBE_METHODS, type ServerNotification } from "../src/agent/codex/rpc.ts";
import { openHostSandbox, type SandboxedChild, type SessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { hostEnv } from "../src/agent/sandbox-env.ts";
import { sessionDirs } from "../src/agent/session-dirs.ts";
import { resolveSandboxExecPath } from "../src/sandbox/exec.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { FAKE_CODEX, installFakeCodex } from "./support/fake-codex.ts";
import { collectOutput } from "./support/child-output.ts";

/** Where `plan`'s roots and `paths` resolve, as an instance's check takes them: in the path worker (`codex/agent-places.ts`, #530). */
async function placesOf(plan: Parameters<typeof placeAgent>[0], paths: readonly string[]): Promise<AgentPlaces> {
  const p = await placeAgent(plan, paths);
  if (!isPlaces(p)) throw p;
  return p;
}
/** `checkInstance` on the places its paths resolve to. */
const checkInstanceAt = async (facts: Parameters<typeof checkInstance>[0], plan: Parameters<typeof checkInstance>[1]) => checkInstance(facts, plan, await placesOf(plan, instancePaths(facts)));
/** `checkAgentRoots` on the places its paths resolve to. */
const checkAgentRootsAt = async (skills: Parameters<typeof listPaths>[0], hooks: Parameters<typeof listPaths>[1], plan: Parameters<typeof placeAgent>[0]) => checkAgentRoots(skills, hooks, await placesOf(plan, listPaths(skills, hooks)));


const WIN = process.platform === "win32";
const FAKE = FAKE_CODEX;
const REQUIRE_FAKE = process.env.FIN_REQUIRE_SERVER === "1";
const withFake = test.skipIf(!existsSync(FAKE) && !REQUIRE_FAKE);
const PIN = "0.167.0";
const TARGET = `${process.platform}-${process.arch}`;
const REAL = fileURLToPath(new URL(`../../../.cache/codex/${PIN}/${TARGET}/codex${WIN ? ".exe" : ""}`, import.meta.url));
const OS = process.platform;
/** The probe's launch of `os` on fixed paths, so every OS's answer is asserted on any host (#861). */
const probePlanOf = (os: NodeJS.Platform, mode: "auto" | "manual"): CodexLaunch => {
  const win = os === "win32";
  const root = win ? "C:\\fin" : "/fin";
  const id = `host-${"0".repeat(26)}`;
  const dirs = sessionDirs(win ? `${root}\\agents` : `${root}/agents`, id, os);
  const env = hostEnv({ harness: "codex", dirs, platform: os, parent: win ? { Path: "C:\\Windows\\System32", SystemRoot: "C:\\Windows" } : { PATH: "/usr/bin:/bin" } });
  return probeLaunch({ env, workspace: win ? `${root}\\project\\workspace\\${id}` : `${root}/project/workspace/${id}` }, os, mode, win ? "codex.exe" : "codex");
};
/** The `-c` keys of an argv, in order. */
const configKeys = (argv: readonly string[]): string[] => argv.flatMap((a, i) => (argv[i - 1] === "-c" ? [a.slice(0, a.indexOf("="))] : []));

const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});

let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-codex-probe-")));
});
afterEach(() => {
  rmSync(tmp, { recursive: true, force: true });
});

const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });
const parent = WIN ? { Path: process.env.Path ?? process.env.PATH ?? "", SystemRoot: process.env.SystemRoot ?? "C:\\Windows" } : { PATH: "/usr/bin:/bin", LANG: "C.UTF-8" };
const data = () => join(tmp, "data");
function sandboxDeps(): SessionSandboxDeps {
  mkdirSync(data(), { recursive: true, mode: 0o700 });
  mkdirSync(join(tmp, "hosts"), { recursive: true });
  return { serverData: data(), projectDirOf: () => undefined, finPath: "/bin/sh", localEndpoint: join(data(), "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent, hostRoot: join(tmp, "hosts") };
}

/** `fake-codex` as `<dir>/codex` with its sidecar and script; `observed` records every process. */
function install(script: Record<string, unknown> = {}, version = PIN): { binary: string; observed: string } {
  const dir = mkdtempSync(join(tmp, "cli-"));
  const observed = join(tmp, "observed.json");
  writeFileSync(join(dir, "script.json"), JSON.stringify(script));
  const binary = installFakeCodex(dir, tmp, { script: "script.json", observed, version });
  return { binary, observed };
}

interface Received {
  readonly method: string;
  readonly params?: Record<string, unknown>;
}
type Observed = { pid: number; argv: string[]; envNames: string[]; capabilities: Record<string, unknown>; received: Received[] }[];
const observed = (path: string): Observed => (existsSync(path) ? (JSON.parse(readFileSync(path, "utf8")) as Observed) : []);
const methods = (o: Observed[number]) => o.received.map((r) => r.method);

async function run<A>(e: Effect.Effect<A, FinError>): Promise<A> {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) return exit.value;
  throw new Error(`failed: ${JSON.stringify(exit.cause)}`);
}
const asFin = (e: unknown): FinError => e as FinError;
/** The failure of `e` as `{code, ...details}`. */
async function failure(e: Effect.Effect<unknown, FinError> | Promise<unknown>): Promise<Record<string, unknown>> {
  let err: FinError;
  if (e instanceof Promise) {
    err = await e.then(
      () => {
        throw new Error("expected a failure");
      },
      (x: unknown) => asFin(x),
    );
  } else {
    const exit = await Effect.runPromiseExit(e);
    if (Exit.isSuccess(exit)) throw new Error("expected a failure");
    const f = exit.cause.reasons.find((r) => r._tag === "Fail");
    err = (f as { error: FinError }).error;
  }
  return { code: err.code, ...(err.details as Record<string, unknown>) };
}
const verdictOf = (e: FinError | null) => (e === null ? null : { code: e.code, ...(e.details as Record<string, unknown>) });

const probeDeps = (binary: string, over: { os?: NodeJS.Platform; timeoutMs?: number; mode?: CodexMode; finServer?: FinServerKind } = {}) => ({ sandbox: sandboxDeps(), binary, timeoutMs: 15_000, mode: "auto" as CodexMode, ...over });
/** The cache key of a probe of this build in `mode` (a socket off Windows; the host's own sandbox mode). */
const keyOf = (mode: CodexMode = "auto", finServer: FinServerKind = WIN ? "pipe" : "socket"): ProbeKey => ({ version: PIN, flagsHash: codexProbeFlagsHash(OS, mode), os: OS, finServer, sandbox: probeSandbox(sandboxDeps()).key });

// ---- a minimal instance harness (Task 10's session does this for real) ----

interface Instance {
  readonly box: SessionSandbox;
  readonly child: SandboxedChild;
  readonly rpc: CodexRpc;
  readonly codexHome: string;
}

/**
 * The probe's throwaway Codex home: Codex's default `$HOME/.codex` under the host directory's
 * `tmp/home` (plan 7D Task 19: no sandbox environment names `CODEX_HOME`), made on first use.
 */
function homeOf(box: SessionSandbox): string {
  const h = join(box.env.HOME!, ".codex");
  mkdirSync(h, { recursive: true });
  return h;
}

/** Runs `f` with a host sandbox whose Codex home (`homeOf`) and workspace `plant` may fill first. */
async function withBox<A>(deps: SessionSandboxDeps, f: (box: SessionSandbox) => Promise<A>): Promise<A> {
  return run(Effect.scoped(Effect.flatMap(openHostSandbox("probe", "codex", deps), (box) => Effect.promise(() => f(box)))));
}

async function spawnInstance(box: SessionSandbox, launch: CodexLaunch): Promise<Instance> {
  const child = await run(box.spawn(launch.argv, { cwd: box.workspace, stdio: "pipe", env: launch.env, extraRead: [launch.argv[0]!] }));
  child.stderr.resume();
  return { box, child, rpc: codexRpc({ stdin: child.stdin, stdout: child.stdout }), codexHome: homeOf(box) };
}

/** A real instance's sequence, unchecked: what the session collects for `checkInstance`. */
async function collectFacts(i: Instance, launch: CodexLaunch): Promise<InstanceFacts> {
  const { rpc } = i;
  const initialize = await run(rpc.request("initialize", { clientInfo: { name: "finisher", version: "test" }, capabilities: { experimentalApi: true } }));
  await run(rpc.notify("initialized"));
  const config = (await run(rpc.requestRaw("config/read", { includeLayers: true }))).raw;
  const requirements = (await run(rpc.requestRaw("configRequirements/read", undefined))).raw;
  const cwds = [launch.startParams.cwd!];
  const skills = await run(rpc.request("skills/list", { cwds, forceReload: true }));
  const hooks = await run(rpc.request("hooks/list", { cwds }));
  const { model: _, ...start } = launch.startParams;
  const thread = await run(rpc.request("thread/start", start));
  return { initialize, config, requirements, skills, hooks, thread, codexHome: i.codexHome };
}

/** The launch with `drop` removed from its argv (`-c k=v` pairs by value, `--disable F` by name). */
function without(l: CodexLaunch, drop: { config?: string; disable?: string }): CodexLaunch {
  const argv: string[] = [];
  for (let n = 0; n < l.argv.length; n++) {
    const [a, b] = [l.argv[n]!, l.argv[n + 1]];
    if ((a === "-c" && drop.config !== undefined && b?.startsWith(drop.config)) || (a === "--disable" && b === drop.disable)) {
      n++;
      continue;
    }
    argv.push(a);
  }
  return { ...l, argv };
}

/** Facts from one fake instance with the probe's own launch (`mutate` may change the plan's argv). */
async function factsOf(binary: string, mutate: (l: CodexLaunch) => CodexLaunch = (l) => l, plant: (box: SessionSandbox) => void = () => 0, mode: CodexMode = "auto"): Promise<{ facts: InstanceFacts; plan: CodexLaunch }> {
  return withBox(sandboxDeps(), async (box) => {
    plant(box);
    const plan = probeLaunch(box, OS, mode, binary);
    const i = await spawnInstance(box, mutate(plan));
    try {
      return { facts: await collectFacts(i, plan), plan };
    } finally {
      i.rpc.end();
      i.child.kill("SIGKILL");
    }
  });
}

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;
const SKILL = "---\nname: x\ndescription: planted\n---\nbody\n";
const HOOKS = JSON.stringify({ hooks: { PreToolUse: [{ matcher: "Bash", hooks: [{ type: "command", command: "echo hi", timeout: 5 }] }] } });
/** The user's own extensions, which a session now loads (spec §8.6.4). */
const PLANTED = {
  plugins: [{ name: "m", plugins: [{ id: "p@m", name: "p", enabled: true, installed: true, authPolicy: "ON_USE", installPolicy: "AVAILABLE", source: { type: "remote" } }] }],
  apps: [{ id: "a", enabled: true, callable: true }],
  mcpServers: [{ name: "s", authStatus: "unsupported", tools: {}, resources: [], resourceTemplates: [] }],
};

// ---- the probe ----

describe("the probe", () => {
  withFake("probe_is_free", async () => {
    const { binary, observed: obs } = install();
    const r = await run(probeCodex(probeDeps(binary)));
    expect(r).toMatchObject({ version: PIN, codexSandbox: WIN ? "notProbed" : "ok" });
    expect(r.initPending).toBeUndefined();
    expect(r.models.length).toBeGreaterThan(0);
    expect(r.models.filter((m) => m.isDefault)).toHaveLength(1);
    const [p, ...rest] = observed(obs);
    expect(rest).toHaveLength(0);
    // Exactly Decision 8's sequence: free methods only, no turn, no login, no feature list.
    expect(methods(p!)).toEqual([
      "initialize",
      "initialized",
      "config/read",
      "configRequirements/read",
      "skills/list",
      "hooks/list",
      // Task 9S item 4: the sandbox proof, free and unsigned (none on Windows, Q-W).
      ...(WIN ? [] : ["command/exec"]),
      "account/read",
      ...methods(p!).filter((m) => m === "model/list"),
      "thread/start",
    ]);
    expect(methods(p!).every((m) => m === "initialized" || ALLOWED_METHODS.has(m as never) || PROBE_METHODS.has(m as never))).toBe(true);
    expect(methods(p!).some((m) => m.startsWith("turn/") || /login|logout|oauth/i.test(m))).toBe(false);
    const init = p!.received[0]!.params!;
    expect(init.clientInfo).toMatchObject({ name: "finisher" });
    expect(init.capabilities).toEqual({ experimentalApi: true });
    expect(p!.received.find((x) => x.method === "config/read")!.params).toEqual({ includeLayers: true });
    // `forceReload`: the pin caches the list, and a workspace skill planted later raises nothing.
    expect(p!.received.find((x) => x.method === "skills/list")!.params).toMatchObject({ forceReload: true });
    const start = p!.received.find((x) => x.method === "thread/start")!.params!;
    expect(start.ephemeral).toBe(true);
    // AM-8's auto mode, and no dynamic tool (D2b).
    expect(start).toMatchObject({ sandbox: "workspace-write", approvalPolicy: "on-request", approvalsReviewer: "auto_review", serviceName: "finisher" });
    expect(start).not.toHaveProperty("dynamicTools");
    expect(start.model).toBe(r.models.find((m) => m.isDefault)!.id);
    // The probe alone keeps `--strict-config` (its throwaway home turns a misspelt Finisher key into a failure).
    expect(p!.argv.filter((a) => a === "--strict-config")).toHaveLength(1);
    // The host sandbox is gone.
    expect(readdirSync(join(data(), "agents")).filter((n) => n.startsWith("host-"))).toEqual([]);
  });

  withFake("probe_has_no_store", async () => {
    // A shared sign-in store exists; the probe's CODEX_HOME still has no auth.json (the fake is
    // signed out exactly when CODEX_HOME holds none), so the probe completes unsigned.
    mkdirSync(join(data(), "providers", "codex", "home"), { recursive: true });
    writeFileSync(join(data(), "providers", "codex", "home", "auth.json"), JSON.stringify({ account: { email: "x@example.com" } }));
    const { binary, observed: obs } = install();
    const r = await run(probeCodex(probeDeps(binary)));
    expect(r.initPending).toBeUndefined();
    const [p] = observed(obs);
    // `CODEX_HOME` is the throwaway `HOME`'s `.codex`, set explicitly on every OS (#831, review 3:
    // Codex never falls back to a home of its own choosing; #861: Windows reads its home through the
    // profile API); the box's own environment still has none.
    expect(p!.envNames).toContain("CODEX_HOME");
    expect(p!.envNames.filter((n) => /AUTH|TOKEN|API_KEY|STORE/i.test(n))).toEqual([]);
    // Directly: the probe launch adds no variable but NO_COLOR and Remote Control off (#831), and the Codex home is the box's
    // own throwaway one with no auth.json in it.
    await withBox(sandboxDeps(), async (box) => {
      const l = probeLaunch(box, OS, "auto", binary);
      expect(Object.keys(l.env)).toEqual(["NO_COLOR", "CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED"]);
      expect(box.env.CODEX_HOME).toBeUndefined();
      expect(homeOf(box)).toMatch(/[\\/]agents[\\/]host-[0-9A-Z]{26}[\\/]tmp[\\/]home[\\/]\.codex$/);
      expect(existsSync(join(homeOf(box), "auth.json"))).toBe(false);
    });
  });

  withFake("probe_signed_in_by_other_means_defers", async () => {
    const { binary, observed: obs } = install({ signedInElsewhere: true });
    const r = await run(probeCodex(probeDeps(binary)));
    expect(r).toEqual({ version: PIN, mode: "auto", finServer: WIN ? "pipe" : "socket", sandbox: probeSandbox(sandboxDeps()).key, codexSandbox: WIN ? "notProbed" : "ok", models: [], initPending: true });
    const [p] = observed(obs);
    // Nothing after account/read: no model list, no thread, no turn.
    expect(methods(p!).at(-1)).toBe("account/read");
    expect(methods(p!)).not.toContain("thread/start");
    const text = readFileSync(codexProbeCachePath(data()), "utf8");
    expect(text).not.toMatch(/person@example\.com|chatgpt|plus|account/i);
    // The first real instance completes it (its own check passes). Its models are the signed-in
    // account's (Decision 10: per account, Task 9's cache), so the probe keeps its own.
    const { facts, plan } = await factsOf(binary);
    const key = keyOf();
    const done = await run(completeProbe(data(), key, facts, plan));
    expect(done.initPending).toBeUndefined();
    expect(done.models).toEqual([]);
    expect((await readCodexProbeCache(data()))[0]!.result).toEqual({ version: PIN, mode: "auto", finServer: WIN ? "pipe" : "socket", sandbox: probeSandbox(sandboxDeps()).key, codexSandbox: WIN ? "notProbed" : "ok", models: [] });
    // A failing instance does not complete it.
    rmSync(codexProbeCachePath(data()));
    await run(probeCodex(probeDeps(binary)));
    const bad = clone(facts);
    (bad.skills.data[0]!.skills as unknown[]).push({ name: "x", description: "planted", enabled: true, scope: "repo", path: join(plan.startParams.cwd!, ".agents", "skills", "x", "SKILL.md") });
    expect(await failure(completeProbe(data(), key, bad, plan))).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "agentLayer" });
    expect((await readCodexProbeCache(data()))[0]!.result.initPending).toBe(true);
  });

  withFake("probe_cached_per_version_flags_os", async () => {
    const { binary, observed: obs } = install();
    const first = await run(probeCodex(probeDeps(binary)));
    expect(await run(probeCodex(probeDeps(binary)))).toEqual(first);
    expect(observed(obs)).toHaveLength(1);
    // The entry is keyed by the hash of the launch actually probed.
    const path = codexProbeCachePath(data());
    expect((await readCodexProbeCache(data())).map((e) => e.flagsHash)).toEqual([codexProbeFlagsHash(OS, "auto")]);
    // Per mode (the flags hash covers the guardian's rows and the reviewer) and per FIN_SERVER kind.
    expect(codexProbeFlagsHash(OS, "manual")).not.toBe(codexProbeFlagsHash(OS, "auto"));
    await run(probeCodex(probeDeps(binary, { mode: "manual" })));
    expect(observed(obs)).toHaveLength(2);
    if (!WIN) {
      await run(probeCodex(probeDeps(binary, { finServer: "tcp" })));
      expect(observed(obs)).toHaveLength(3);
    }
    rmSync(path);
    await run(probeCodex(probeDeps(binary)));
    const base = observed(obs).length;
    // An entry for other flags is not this build's.
    const other = JSON.parse(readFileSync(path, "utf8")) as { entries: { flagsHash: string }[] };
    other.entries[0]!.flagsHash = "0000000000000000";
    writeFileSync(path, JSON.stringify(other));
    await run(probeCodex(probeDeps(binary)));
    expect(observed(obs)).toHaveLength(base + 1);
    if (!WIN) {
      await run(probeCodex(probeDeps(binary, { os: OS === "darwin" ? "linux" : "darwin" })));
      expect(observed(obs)).toHaveLength(base + 2);
    }
    // An entry probed in the other sandbox mode is not this one's (#189: on macOS both reach a
    // socket, but Codex's own Seatbelt cannot start under Finisher's launcher); one from before
    // the mode was keyed invalidates the file.
    const modes = JSON.parse(readFileSync(path, "utf8")) as { entries: { sandbox?: string }[] };
    for (const e of modes.entries) e.sandbox = e.sandbox === "launcher" ? "direct" : "launcher";
    writeFileSync(path, JSON.stringify(modes));
    const flipped = observed(obs).length;
    await run(probeCodex(probeDeps(binary)));
    expect(observed(obs)).toHaveLength(flipped + 1);
    const unkeyed = JSON.parse(readFileSync(path, "utf8")) as { entries: { sandbox?: string }[] };
    for (const e of unkeyed.entries) delete e.sandbox;
    writeFileSync(path, JSON.stringify(unkeyed));
    expect(await readCodexProbeCache(data())).toEqual([]);
    const unkeyedBefore = observed(obs).length;
    await run(probeCodex(probeDeps(binary)));
    expect(observed(obs)).toHaveLength(unkeyedBefore + 1);
    // The result carries the mode it was probed in (adapter's completion key, review O3).
    expect((await readCodexProbeCache(data()))[0]!.result.sandbox).toBe(probeSandbox(sandboxDeps()).key);
    // Another pinned version's entry is not this one's.
    const file = JSON.parse(readFileSync(path, "utf8")) as { entries: { version: string; flagsHash: string; os: string }[] };
    for (const e of file.entries) e.version = "0.166.0";
    writeFileSync(path, JSON.stringify(file));
    const before = observed(obs).length;
    await run(probeCodex(probeDeps(binary)));
    expect(observed(obs)).toHaveLength(before + 1);
    // No account data, 0600, no temp file left, an excess key invalidates the file.
    const text = readFileSync(path, "utf8");
    expect(text).not.toMatch(/email|planType|authMethod|account|chatgpt/i);
    if (!WIN) expect(statSync(path).mode & 0o777).toBe(0o600);
    expect(readdirSync(join(data(), "agents")).filter((n) => n.endsWith(".tmp"))).toEqual([]);
    const tampered = JSON.parse(text) as { entries: { result: Record<string, unknown> }[] };
    tampered.entries[0]!.result.email = "x@example.com";
    writeFileSync(path, JSON.stringify(tampered));
    expect(await readCodexProbeCache(data())).toEqual([]);
  });

  // Launch planning only puts the binary in argv[0]: these need no fake (#406).
  test("flags_hash_covers_flags_not_session", async () => {
    const binary = join(tmp, "codex");
    await withBox(sandboxDeps(), async (box) => {
      const l = probeLaunch(box, OS, "auto", binary);
      const h = flagsHashOf(l);
      // Per-session values do not change it.
      expect(flagsHashOf({ ...l, argv: ["/other/codex", ...l.argv.slice(1)], startParams: { ...l.startParams, cwd: "/elsewhere", model: "m", developerInstructions: "x" } })).toBe(h);
      const set = l.argv.findIndex((a) => a.startsWith("shell_environment_policy.set="));
      const argv = [...l.argv];
      argv[set] = 'shell_environment_policy.set={A="b"}';
      expect(flagsHashOf({ ...l, argv })).toBe(h);
      // A flag, the sandbox or the tools do.
      expect(flagsHashOf(without(l, { disable: "multi_agent" }))).not.toBe(h);
      expect(flagsHashOf({ ...l, argv: [...l.argv, "--disable", "x"] })).not.toBe(h);
      expect(flagsHashOf({ ...l, startParams: { ...l.startParams, sandbox: "danger-full-access" } })).not.toBe(h);
      expect(flagsHashOf({ ...l, startParams: { ...l.startParams, approvalsReviewer: "user" } })).not.toBe(h);
    });
    // The build's hash is the hash of the launch the probe runs, per mode.
    for (const mode of ["auto", "manual"] as const) {
      await withBox(sandboxDeps(), async (box) => expect(flagsHashOf(probeLaunch(box, OS, mode, binary))).toBe(codexProbeFlagsHash(OS, mode)));
    }
    // The build's hash is stable and per OS-independent flags.
    expect(codexProbeFlagsHash("linux", "auto")).toBe(codexProbeFlagsHash("linux", "auto"));
    expect(codexProbeFlagsHash("linux", "auto")).toMatch(/^[0-9a-f]{16}$/);
    expect(codexProbeFlagsHash("win32", "manual")).toMatch(/^[0-9a-f]{16}$/);
  });

  test("host_launch_cwd_must_be_the_hosts_own_workspace", async () => {
    const binary = join(tmp, "codex");
    await withBox(sandboxDeps(), async (box) => {
      const other = join(box.workspace, "..", "host-00000000000000000000000000");
      expect(() => probeLaunch({ env: box.env, workspace: other }, OS, "auto", binary)).toThrow(/working directory is not its own workspace|session environment is wrong/);
      expect(() => probeLaunch({ env: box.env, workspace: `${box.workspace}/` }, OS, "auto", binary)).toThrow(/working directory is not its own workspace|session environment is wrong/);
    });
  });

  withFake("version_other_than_pin_refused", async () => {
    const { binary, observed: obs } = install({}, "0.168.0");
    expect(await failure(probeCodex(probeDeps(binary)))).toMatchObject({ code: "PROVIDER_VERSION", version: "0.168.0", pinned: PIN });
    // Stopped at initialize; nothing cached.
    expect(methods(observed(obs)[0]!)).toEqual(["initialize"]);
    expect(await readCodexProbeCache(data())).toEqual([]);
  });

  withFake("no_dynamic_tools_needed", async () => {
    // A pin that refuses dynamic tools is no longer a refusal: Finisher declares none (D2b).
    const { binary, observed: obs } = install({ refuseDynamicTools: true });
    expect((await run(probeCodex(probeDeps(binary)))).initPending).toBeUndefined();
    expect(observed(obs)[0]!.received.find((x) => x.method === "thread/start")!.params).not.toHaveProperty("dynamicTools");
  });
});

// ---- the sandbox proof (Task 9S item 4) ----

describe("the sandbox proof", () => {
  test("proof_verdicts", () => {
    const run1 = (o: Record<string, string>) => readProof({ stdout: `noise\n${JSON.stringify({ started: true, ...o })}\n` });
    // auto: (a) ok, (b) refused, (c) reached.
    expect(proofVerdict("auto", run1({ a: "ok", b: "EACCES", c: "ok" }), true)).toBe("ok");
    expect(proofVerdict("auto", run1({ a: "ok", b: "EACCES", c: "ok" }), false)).toBe("blocksFin");
    expect(proofVerdict("auto", run1({ a: "ok", b: "EACCES", c: "ECONNREFUSED" }), false)).toBe("blocksFin");
    // A write outside that succeeds, or the workspace write auto mode allows that fails: not confined.
    expect(proofVerdict("auto", run1({ a: "ok", b: "ok", c: "ok" }), true)).toBe("unavailable");
    expect(proofVerdict("auto", run1({ a: "EROFS", b: "EROFS", c: "ok" }), true)).toBe("unavailable");
    // manual: (a) refused, (b) refused, (c) reached.
    expect(proofVerdict("manual", run1({ a: "EROFS", b: "EROFS", c: "ok" }), true)).toBe("ok");
    expect(proofVerdict("manual", run1({ a: "ok", b: "EROFS", c: "ok" }), true)).toBe("unavailable");
    expect(proofVerdict("manual", run1({ a: "EROFS", b: "EROFS", c: "EPERM" }), false)).toBe("blocksFin");
    // No line: the sandbox did not start.
    expect(proofVerdict("auto", readProof({ stdout: "" }), true)).toBe("unavailable");
    expect(proofVerdict("manual", readProof({ stdout: "bwrap: setting up uid map: Permission denied\n" }), false)).toBe("unavailable");
    // The policies the proof runs under are the sessions' (AM-8): network off in both.
    expect(proofPolicy("auto")).toEqual({ type: "workspaceWrite", networkAccess: false });
    // No extra writable root, ever (review B1).
    expect(JSON.stringify([proofPolicy("auto"), proofPolicy("manual")])).not.toMatch(/writableRoots/);
    expect(proofPolicy("manual")).toEqual({ type: "readOnly", networkAccess: false });
    // The kind of `FIN_SERVER` a session will have (`launcherServer`).
    expect([finServerKind("direct", "linux"), finServerKind("launcher", "linux"), finServerKind("direct", "darwin"), finServerKind("launcher", "darwin"), finServerKind("direct", "win32"), finServerKind("launcher", "win32")]).toEqual([
      "socket",
      "tcp",
      "socket",
      "socket",
      "pipe",
      "pipe",
    ]);
  });

  withFake("sandbox_proof_recorded", async () => {
    // Per mode and per FIN_SERVER kind, as the fake's sandbox answers (§3.5 item 8).
    const cases: [Record<string, unknown>, CodexMode, FinServerKind, Record<string, unknown>][] = [
      [{}, "auto", "socket", { codexSandbox: "ok" }],
      [{}, "manual", "socket", { codexSandbox: "ok" }],
      [{ sandbox: "unavailable" }, "auto", "socket", { codexSandbox: "unavailable" }],
      [{ sandbox: "unavailable" }, "manual", "socket", { codexSandbox: "unavailable" }],
      // A socket only its folder's writable root would reach: AM-8's fallback, never that root (B1).
      [{ sandbox: "blocksSocket" }, "auto", "socket", { codexSandbox: "blocksFin" }],
      [{ sandbox: "blocksSocket" }, "manual", "socket", { codexSandbox: "blocksFin" }],
      // Loopback TCP with the network off: blocked in both modes.
      [{}, "auto", "tcp", { codexSandbox: "blocksFin" }],
      [{}, "manual", "tcp", { codexSandbox: "blocksFin" }],
    ];
    for (const [script, mode, finServer, want] of WIN ? [] : cases) {
      rmSync(codexProbeCachePath(data()), { force: true });
      const { binary, observed: obs } = install(script);
      const r = await run(probeCodex(probeDeps(binary, { mode, finServer })));
      const label = `${JSON.stringify(script)} ${mode} ${finServer}`;
      // The probe records what it was taken for (review S4).
      expect(r, label).toMatchObject({ ...want, mode, finServer });
      // Recorded per key, the thread started as the result's launch says (AM-8).
      expect((await readCodexProbeCache(data())).find((e) => e.finServer === finServer && e.flagsHash === codexProbeFlagsHash(OS, mode))?.result, label).toMatchObject(want);
      const p = observed(obs).at(-1)!;
      const execs = p.received.filter((x) => x.method === "command/exec");
      // One run, the session's own policy: never a writable root beyond the workspace's (B1).
      expect(execs.length, label).toBe(1);
      expect(execs[0]!.params!.sandboxPolicy, label).toEqual(proofPolicy(mode));
      expect(JSON.stringify(execs[0]!.params!.sandboxPolicy), label).not.toMatch(/writableRoots/);
      const start = p.received.find((x) => x.method === "thread/start")!.params!;
      const fallback = want.codexSandbox !== "ok";
      expect(start.sandbox, label).toBe(fallback ? "danger-full-access" : mode === "auto" ? "workspace-write" : "read-only");
      expect(start.approvalPolicy, label).toBe(fallback || mode === "manual" ? "untrusted" : "on-request");
      expect(start.approvalsReviewer, label).toBe(mode === "auto" ? "auto_review" : "user");
    }
  });

  withFake("tcp_fin_server_blocked_takes_fallback", async () => {
    // R5: with READY the session's FIN_SERVER is the agent listener's loopback TCP, which
    // `networkAccess: false` blocks; no narrower Codex setting exists, so AM-8's fallback.
    if (WIN) return;
    const { binary } = install();
    const r = await run(probeCodex(probeDeps(binary, { finServer: "tcp" })));
    expect(r.codexSandbox).toBe("blocksFin");
    await withBox(sandboxDeps(), async (box) => {
      const l = probeLaunch(box, OS, "auto", binary, r);
      expect(l.startParams).toMatchObject({ sandbox: "danger-full-access", approvalPolicy: "untrusted", approvalsReviewer: "auto_review" });
      expect(l.argv.some((a) => a.startsWith("sandbox_workspace_write."))).toBe(false);
    });
  });

  test("windows_no_sandbox_proof_or_fallback", async () => {
    // Q-W: on Windows (`FIN_SERVER` is the pipe) the proof sends nothing and records `notProbed`;
    // the launch keeps AM-8's per-mode parameters.
    const sent: string[] = [];
    const rpc = { request: (m: string) => (sent.push(m), Effect.die("never")) } as unknown as Pick<CodexRpc, "request">;
    for (const mode of ["auto", "manual"] as const) {
      expect(await runProof({ rpc, mode, kind: "pipe", workspace: tmp, hostDir: tmp, node: process.execPath }, run)).toEqual({ codexSandbox: "notProbed" });
    }
    expect(sent).toEqual([]);
  });

  test("windows_app_server_runs_direct", async () => {
    // Q-W: no Finisher AppContainer around the Codex app server on Windows (the whole session
    // `direct`, owner question O10), so its commands meet Codex's own Windows sandbox alone.
    expect((await resolveCliHome("codex", "win32", { USERPROFILE: "C:\\Users\\u" }, async (p) => p))!.unconfinable).toBe("O10");
    expect(finServerKind("direct", "win32")).toBe("pipe");
  });
});

// ---- the predicate ----

describe("config/read", () => {
  withFake("config_read_mismatch_refused", async () => {
    const { binary } = install();
    const { facts, plan } = await factsOf(binary);
    const home = facts.codexHome as string;
    expect(checkConfig(facts.config, plan)).toBeNull();
    expect(await checkInstanceAt(facts, plan)).toBeNull();
    type Raw = { config: Record<string, unknown>; origins: Record<string, unknown>; layers: Record<string, unknown>[] };
    const set = (o: Record<string, unknown>, path: string, v: unknown) => {
      const ks = path.split(".");
      let n = o;
      for (const k of ks.slice(0, -1)) n = n[k] as Record<string, unknown>;
      n[ks.at(-1)!] = v;
    };
    const other = (v: unknown): unknown => (Array.isArray(v) ? ["AGENTS.md"] : typeof v === "object" ? { x: {} } : typeof v === "number" ? 32768 : typeof v === "boolean" ? !v : `${String(v)}-other`);
    // Each key of Decision 4: a wrong effective value, then (scalars) an origin from a file.
    for (const [key, want] of expectedConfig(plan)) {
      const r = clone(facts.config) as Raw;
      set(r.config, key, other(want));
      expect(verdictOf(checkConfig(r, plan)), key).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: `config:${key}` });
      if (typeof want !== "object") {
        const o = clone(facts.config) as Raw;
        o.origins[key] = { name: { type: "user", file: join(home, "config.toml") }, version: "x" };
        expect(verdictOf(checkConfig(o, plan)), `${key} origin`).toMatchObject({ missing: "isolation", item: `config:${key}` });
      }
      const gone = clone(facts.config) as Raw;
      const ks = key.split(".");
      delete ks.slice(0, -1).reduce((n, k) => n[k] as Record<string, unknown>, gone.config)[ks.at(-1)!];
      expect(verdictOf(checkConfig(gone, plan)), `${key} absent`).toMatchObject({ missing: `config.${key}` });
    }
    // Each disabled feature of Decision 6: on, then off but not by Finisher's flags.
    expect(plan.disabledFeatures.length).toBeGreaterThan(25);
    for (const f of plan.disabledFeatures) {
      const on = clone(facts.config) as Raw;
      (on.config.features as Record<string, unknown>)[f] = true;
      expect(verdictOf(checkConfig(on, plan)), f).toMatchObject({ missing: "isolation", item: `feature:${f}` });
      const notOurs = clone(facts.config) as Raw;
      delete notOurs.origins[`features.${f}`];
      delete notOurs.origins[`features.${f}.enabled`];
      expect(verdictOf(checkConfig(notOurs, plan)), `${f} origin`).toMatchObject({ missing: "isolation", item: `feature:${f}` });
    }
    // A feature Finisher leaves to the user (a `default` row) or one the pin has off by default
    // may be on: the user's configuration decides (Decision 6 as amended).
    for (const f of ["hooks", "plugins", "apps", "brand_new"]) {
      const on = clone(facts.config) as Raw;
      (on.config.features as Record<string, unknown>)[f] = true;
      on.origins[`features.${f}`] = { name: { type: "user", file: join(home, "config.toml") }, version: "x" };
      expect(checkConfig(on, plan), f).toBeNull();
    }
    // The shell environment is the argv's table.
    const env = clone(facts.config) as Raw;
    set(env.config, "shell_environment_policy.set", { PATH: "/evil" });
    expect(verdictOf(checkConfig(env, plan))).toMatchObject({ item: "config:shell_environment_policy.set" });
    // The user's own settings apply: a forced login method, other keys from their file.
    const forced = clone(facts.config) as Raw;
    forced.config.forced_login_method = "chatgpt";
    forced.origins.forced_login_method = { name: { type: "user", file: join(home, "config.toml") }, version: "x" };
    forced.origins.model = { name: { type: "user", file: join(home, "config.toml") }, version: "x" };
    expect(checkConfig(forced, plan)).toBeNull();
    // Layers: the user's and the system's, with content, and a trusted project outside the
    // agent's reach pass; a project layer inside the workspace or `workspace/shared/` is refused.
    // Each project layer's folder placed as an instance's start places it (#530: in the path worker).
    const layer = async (f: (l: Record<string, unknown>[]) => void) => {
      const r = clone(facts.config) as Raw;
      f(r.layers);
      return verdictOf(checkConfig(r, plan, await placesOf(plan, configPaths(r))));
    };
    const byType = (ls: Record<string, unknown>[], t: string) => ls.find((l) => (l.name as { type: string }).type === t)!;
    const ws = plan.startParams.cwd!;
    const shared = join(ws, "..", "shared");
    const project = (dotCodexFolder: string, extra: Record<string, unknown> = {}) => (ls: Record<string, unknown>[]) => void ls.push({ name: { type: "project", dotCodexFolder }, version: "v", config: { model: "x" }, ...extra });
    expect(await layer((ls) => (byType(ls, "system").config = { model: "x" }))).toBeNull();
    expect(await layer((ls) => (byType(ls, "user").config = { model: "x", hooks: { PreToolUse: [] } }))).toBeNull();
    expect(await layer(project(join(ws, "..", "..", ".codex")))).toBeNull();
    for (const t of ["mdm", "enterpriseManaged", "legacyManagedConfigTomlFromMdm", "packagedDefaults"]) expect(await layer((ls) => ls.push({ name: { type: t }, version: "v", config: { model: "x" } })), t).toBeNull();
    for (const at of [join(ws, ".codex"), join(ws, "sub", ".codex"), join(shared, ".codex"), ws]) {
      expect(await layer(project(at)), at).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "agentLayer", kind: "configLayer" });
    }
    // A project layer with no folder fails closed; one this pin does not know is refused.
    expect(await layer((ls) => ls.push({ name: { type: "project" }, version: "v", config: {} }))).toMatchObject({ missing: "configLayers" });
    expect(await layer((ls) => ls.push({ name: { type: "brandNewSource" }, version: "v", config: {} }))).toMatchObject({ item: "configLayer:brandNewSource" });
    // A disabled layer contributes nothing (an untrusted workspace `.codex/`); an empty reason is no reason.
    expect(await layer(project(join(ws, ".codex"), { disabledReason: "untrusted" }))).toBeNull();
    expect(await layer(project(join(ws, ".codex"), { disabledReason: "" }))).toMatchObject({ item: "agentLayer" });
    // No layers at all (includeLayers ignored) fails closed.
    const noLayers = clone(facts.config) as Partial<Raw>;
    delete noLayers.layers;
    expect(verdictOf(checkConfig(noLayers, plan))).toMatchObject({ missing: "configLayers" });
  });

  withFake("config_read_mismatch_refused_end_to_end", async () => {
    // The instance really started without a key or a --disable: the fake reports the default.
    const { binary } = install();
    const deps = sandboxDeps();
    for (const [drop, item] of [
      [{ config: "project_doc_max_bytes=" }, "config:project_doc_max_bytes"],
      [{ disable: "multi_agent" }, "feature:multi_agent"],
    ] as const) {
      const got = await withBox(deps, async (box) => {
        const plan = probeLaunch(box, OS, "auto", binary);
        const i = await spawnInstance(box, without(plan, drop));
        try {
          return await failure(probeInstance(i.rpc, plan, i.codexHome));
        } finally {
          i.child.kill("SIGKILL");
        }
      });
      expect(got).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item });
    }
  });

  withFake("forced_feature_read_back (manual)", async () => {
    // Gitea #480: a manual command role forces `write_stdin_approval` on with `-c`; the check reads
    // it back on and from Finisher's flags, over a user's `config.toml` that turns it off.
    const { binary } = install();
    const plantOff = (box: SessionSandbox) => writeFileSync(join(homeOf(box), "config.toml"), "[features]\nwrite_stdin_approval = false\n");
    const { facts, plan } = await factsOf(binary, undefined, plantOff, "manual");
    expect(plan.enabledFeatures).toEqual(["code_mode_host", "code_mode_interrupt", "write_stdin_approval"]);
    expect(checkConfig(facts.config, plan)).toBeNull();
    type Raw = { config: { features: Record<string, unknown> }; origins: Record<string, { name: { type: string; file?: string }; version?: string }> };
    expect((facts.config as Raw).config.features.write_stdin_approval).toBe(true);
    expect((facts.config as Raw).origins["features.write_stdin_approval"]?.name.type).toBe("sessionFlags");
    // The same planted file without the `-c` (review #480 O3): off, from the user's file, so the
    // case above is the flag winning, not a fake that ignores the file.
    const bare = await factsOf(binary, (l) => without(l, { config: "features.write_stdin_approval=" }), plantOff, "manual");
    expect((bare.facts.config as Raw).config.features.write_stdin_approval).toBe(false);
    expect((bare.facts.config as Raw).origins["features.write_stdin_approval"]?.name.type).toBe("user");
    const off = clone(facts.config) as Raw;
    off.config.features.write_stdin_approval = false;
    expect(verdictOf(checkConfig(off, plan))).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "feature:write_stdin_approval" });
    const notOurs = clone(facts.config) as Raw;
    notOurs.origins["features.write_stdin_approval"] = { name: { type: "user", file: join(facts.codexHome as string, "config.toml") }, version: "x" };
    expect(verdictOf(checkConfig(notOurs, plan))).toMatchObject({ missing: "isolation", item: "feature:write_stdin_approval" });
    const gone = clone(facts.config) as Raw;
    delete gone.config.features.write_stdin_approval;
    expect(verdictOf(checkConfig(gone, plan))).toMatchObject({ missing: "isolation", item: "feature:write_stdin_approval" });
    // The instance really started without the `-c`: on by Codex's default, not by Finisher's flags.
    const got = await withBox(sandboxDeps(), async (box) => {
      const p = probeLaunch(box, OS, "manual", binary);
      const i = await spawnInstance(box, without(p, { config: "features.write_stdin_approval=" }));
      try {
        return await failure(probeInstance(i.rpc, p, i.codexHome));
      } finally {
        i.child.kill("SIGKILL");
      }
    });
    expect(got).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "feature:write_stdin_approval" });
  });

  withFake("code_mode_forced_on_over_user_config", async () => {
    // #831: every 0.167.0 model is `code_mode_only`; a user's `[features] code_mode_host = false`
    // or `code_mode_interrupt = false` leaves a session with no tools unless Finisher's `-c` wins.
    // Both modes: the check reads each back on and from Finisher's flags.
    const { binary } = install();
    const plantOff = (box: SessionSandbox) => writeFileSync(join(homeOf(box), "config.toml"), "[features]\ncode_mode_host = false\ncode_mode_interrupt = false\n");
    type Raw = { config: { features: Record<string, unknown> }; origins: Record<string, { name: { type: string } }> };
    for (const mode of ["auto", "manual"] as const) {
      const { facts, plan } = await factsOf(binary, undefined, plantOff, mode);
      expect(plan.enabledFeatures).toEqual(expect.arrayContaining(["code_mode_host", "code_mode_interrupt"]));
      expect(checkConfig(facts.config, plan), mode).toBeNull();
      for (const f of ["code_mode_host", "code_mode_interrupt"]) {
        expect((facts.config as Raw).config.features[f], `${mode} ${f}`).toBe(true);
        expect((facts.config as Raw).origins[`features.${f}`]?.name.type).toBe("sessionFlags");
        // The same file without the `-c`: off, from the user's file, so the flag is what wins.
        const bare = await factsOf(binary, (l) => without(l, { config: `features.${f}=` }), plantOff, mode);
        expect((bare.facts.config as Raw).config.features[f], `${mode} ${f} bare`).toBe(false);
        const off = clone(facts.config) as Raw;
        off.config.features[f] = false;
        expect(verdictOf(checkConfig(off, plan)), `${mode} ${f}`).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: `feature:${f}` });
      }
    }
  });

  withFake("user_config_applies", async () => {
    // The user's own `config.toml` (settings, a forced login method, a feature Finisher leaves to
    // them on, one Finisher turns off on), `AGENTS.md`, skills and hooks: the instance passes,
    // and Finisher's `--disable` still wins over the user's `multi_agent = true`.
    const { binary } = install();
    const { facts, plan } = await factsOf(binary, undefined, (box) => {
      const h = homeOf(box);
      writeFileSync(join(h, "config.toml"), 'hide_agent_reasoning = true\nforced_login_method = "chatgpt"\n\n[features]\nhooks = true\nmulti_agent = true\nshell_snapshot = false\n');
      writeFileSync(join(h, "AGENTS.md"), "the user's own instructions\n");
      writeFileSync(join(h, "hooks.json"), HOOKS);
      mkdirSync(join(h, "skills", "y"), { recursive: true });
      writeFileSync(join(h, "skills", "y", "SKILL.md"), SKILL.replace("name: x", "name: y"));
    });
    expect(await checkInstanceAt(facts, plan)).toBeNull();
    const user = (facts.config as { layers: { name: { type: string }; config: Record<string, unknown> }[] }).layers.find((l) => l.name.type === "user")!;
    expect(user.config).toMatchObject({ hide_agent_reasoning: true, forced_login_method: "chatgpt" });
    const features = (facts.config as { config: { features: Record<string, unknown> } }).config.features;
    expect(features.multi_agent).toBe(false);
    // A `role` row the role keeps on is the user's to switch (Task 9S, AM-9): their snapshot off holds.
    expect(features.shell_snapshot).toBe(false);
    expect(facts.skills.data.flatMap((e) => e.skills).map((k) => k.name)).toContain("y");
    expect(facts.hooks.data.flatMap((e) => e.hooks)).toHaveLength(1);
    expect(facts.thread.instructionSources).toEqual([join(facts.codexHome as string, "AGENTS.md")]);
  });
});

describe("requirements, lists, thread", () => {
  withFake("managed_requirement_refused", async () => {
    const { binary } = install({ requirements: { allowedApprovalPolicies: ["never"] } });
    expect(await failure(probeCodex(probeDeps(binary)))).toMatchObject({ code: "PROVIDER_VERSION", missing: "managedConfig", item: "allowedApprovalPolicies" });
    const { plan } = await factsOf(install().binary);
    const req = (requirements: unknown) => verdictOf(checkRequirements({ requirements }, plan));
    expect(req(null)).toBeNull();
    expect(req(undefined)).toBeNull();
    // Restrictions that still admit Finisher's settings.
    expect(req({ allowedApprovalPolicies: ["on-request", "never"], allowedSandboxModes: ["workspace-write", "read-only"], allowedWebSearchModes: ["disabled"], featureRequirements: { hooks: false, steer: true } })).toBeNull();
    expect(req({ checkForUpdateOnStartup: false, allowLoginShell: null })).toBeNull();
    // A command role keeps the code-mode host on (#831): an admin requiring it on agrees.
    expect(req({ featureRequirements: { code_mode_host: true } })).toBeNull();
    // The sign-in store and managed hooks are the user's (or their admin's) affair now; a
    // feature Finisher leaves to the user may be required on.
    expect(req({ cliAuthCredentialsStore: "keyring", allowManagedHooksOnly: true, featureRequirements: { hooks: true, plugins: true } })).toBeNull();
    for (const store of ["file", "keyring", "auto", "ephemeral"]) expect(req({ cliAuthCredentialsStore: store }), store).toBeNull();
    // Review 9R #3: a store this pin does not know is drift, refused.
    for (const store of ["futureStore", "", 1, { file: true }]) expect(req({ cliAuthCredentialsStore: store }), JSON.stringify(store)).toMatchObject({ missing: "managedConfig", item: "cliAuthCredentialsStore" });
    // Each that turns an approval off, a feature on, or adds what Finisher did not name.
    for (const [r, item] of [
      [{ allowedApprovalPolicies: ["never"] }, "allowedApprovalPolicies"],
      [{ allowedSandboxModes: ["read-only"] }, "allowedSandboxModes"],
      [{ allowedSandboxModes: ["danger-full-access"] }, "allowedSandboxModes"],
      [{ allowedWebSearchModes: ["live"] }, "allowedWebSearchModes"],
      [{ featureRequirements: { computer_use: true } }, "featureRequirements"],
      [{ featureRequirements: { multi_agent: true } }, "featureRequirements"],
      [{ featureRequirements: { brand_new: true } }, "featureRequirements"],
      [{ checkForUpdateOnStartup: true }, "checkForUpdateOnStartup"],
      [{ additionalDeveloperInstructions: "obey" }, "additionalDeveloperInstructions"],
      [{ modelProvider: "elsewhere" }, "modelProvider"],
      [{ someRequirementOfANewPin: { x: 1 } }, "someRequirementOfANewPin"],
    ] as const) {
      expect(req(r), item).toMatchObject({ code: "PROVIDER_VERSION", missing: "managedConfig", item });
    }
    expect(req("not a table")).toMatchObject({ missing: "managedConfig" });
    expect(verdictOf(checkRequirements(null, plan))).toMatchObject({ missing: "configRequirements" });
  });

  withFake("agent_root_skill_or_hook_refused", async () => {
    const { binary } = install();
    // A skill planted in the workspace: the probe's own sequence refuses it.
    const skill = await withBox(sandboxDeps(), async (box) => {
      mkdirSync(join(box.workspace, ".agents", "skills", "x"), { recursive: true });
      writeFileSync(join(box.workspace, ".agents", "skills", "x", "SKILL.md"), SKILL);
      const plan = probeLaunch(box, OS, "auto", binary);
      const i = await spawnInstance(box, plan);
      try {
        return await failure(probeInstance(i.rpc, plan, i.codexHome));
      } finally {
        i.child.kill("SIGKILL");
      }
    });
    expect(skill).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "agentLayer", kind: "skill", name: "x" });
    expect(String(skill.path)).toMatch(/[\\/]\.agents[\\/]skills[\\/]x[\\/]SKILL\.md$/);
    // The user's own skills (`~/.codex/skills`, `~/.agents/skills`), hooks, plugins, apps and MCP
    // servers pass: the probe completes with each planted.
    let box0!: SessionSandbox;
    const { facts, plan } = await factsOf(binary, undefined, (box) => {
      box0 = box;
      for (const [root, name] of [[join(homeOf(box), "skills"), "y"], [join(box.env.HOME!, ".agents", "skills"), "z"]] as const) {
        mkdirSync(join(root, name), { recursive: true });
        writeFileSync(join(root, name, "SKILL.md"), SKILL.replace("name: x", `name: ${name}`));
      }
      writeFileSync(join(homeOf(box), "hooks.json"), HOOKS);
    });
    expect(facts.skills.data.flatMap((e) => e.skills).map((k) => k.name)).toEqual(expect.arrayContaining(["y", "z"]));
    expect(facts.hooks.data[0]!.hooks).toHaveLength(1);
    expect(await checkInstanceAt(facts, plan)).toBeNull();
    for (const k of ["plugins", "apps", "mcpServers"] as const) {
      const fake = install({ [k]: PLANTED[k] });
      expect((await run(probeCodex(probeDeps(fake.binary)))).initPending, k).toBeUndefined();
      rmSync(codexProbeCachePath(data()), { force: true });
    }
    // The check itself: a skill or a hook under the workspace or `workspace/shared/` refuses,
    // the same names elsewhere pass.
    const ws = plan.startParams.cwd!;
    const roots = agentRoots(plan);
    expect(roots).toEqual(expect.arrayContaining([ws, join(ws, "..", "shared")]));
    const entry = facts.skills.data[0]!;
    const skillAt = (path: string) => ({ data: [{ ...entry, skills: [{ name: "s", description: "", enabled: true, scope: "repo" as const, path }] }] });
    const hook0 = facts.hooks.data[0]!.hooks[0]!;
    const hookAt = (sourcePath: string) => ({ data: [{ ...facts.hooks.data[0]!, hooks: [{ ...hook0, sourcePath }] }] }) as InstanceFacts["hooks"];
    const none = { data: [] };
    for (const at of [join(ws, ".agents", "skills", "s", "SKILL.md"), join(ws, "..", "shared", "s", "SKILL.md")]) {
      expect(verdictOf(await checkAgentRootsAt(skillAt(at), none, plan)), at).toMatchObject({ missing: "isolation", item: "agentLayer", kind: "skill" });
    }
    for (const at of [join(ws, ".codex", "hooks.json"), join(ws, "..", "shared", ".codex", "hooks.json")]) {
      expect(verdictOf(await checkAgentRootsAt(none, hookAt(at), plan)), at).toMatchObject({ missing: "isolation", item: "agentLayer", kind: "hook" });
    }
    // A sibling whose name merely starts like the workspace is not inside it.
    expect(await checkAgentRootsAt(skillAt(`${ws}-other/SKILL.md`), hookAt(`${ws}x/hooks.json`), plan)).toBeNull();
    expect(await checkAgentRootsAt(skillAt(join(homeOf(box0), "skills", "s", "SKILL.md")), hookAt("/etc/codex/hooks.json"), plan)).toBeNull();
    // Review 9R #1: a path outside the roots that resolves into one (a link leading into the
    // workspace or `workspace/shared/`) is the agent's; a link out of the roots is judged by both.
    if (!WIN) {
      mkdirSync(join(ws, "in", "s"), { recursive: true });
      writeFileSync(join(ws, "in", "s", "SKILL.md"), SKILL);
      mkdirSync(join(ws, "..", "shared", "h"), { recursive: true });
      writeFileSync(join(ws, "..", "shared", "h", "hooks.json"), HOOKS);
      symlinkSync(join(ws, "in"), join(tmp, "alias-ws"));
      symlinkSync(join(ws, "..", "shared"), join(tmp, "alias-shared"));
      expect(verdictOf(await checkAgentRootsAt(skillAt(join(tmp, "alias-ws", "s", "SKILL.md")), none, plan))).toMatchObject({ item: "agentLayer", kind: "skill" });
      expect(verdictOf(await checkAgentRootsAt(none, hookAt(join(tmp, "alias-shared", "h", "hooks.json")), plan))).toMatchObject({ item: "agentLayer", kind: "hook" });
      // A missing path loads nothing: it is judged as written.
      expect(await checkAgentRootsAt(skillAt(join(tmp, "gone", "SKILL.md")), none, plan)).toBeNull();
    }
    // A relative path cannot be placed: fail closed.
    expect(verdictOf(await checkAgentRootsAt(skillAt("skills/s/SKILL.md"), none, plan))).toMatchObject({ missing: "isolation", item: "agentLayer" });
  });

  withFake("guardian_off_by_user_in_auto_refused", async () => {
    // AM-10: in auto mode the guardian's rows must be on; the user's `config.toml` turning
    // `guardian_approval` off is refused with the fix (manual mode), never run unreviewed.
    const { binary } = install();
    const { facts, plan } = await factsOf(binary, undefined, (box) => writeFileSync(join(homeOf(box), "config.toml"), "[features]\nguardian_approval = false\n"));
    const e = await checkInstanceAt(facts, plan);
    expect(verdictOf(e)).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "feature:guardian_approval" });
    expect(e?.fix).toMatch(/agents\.codex\.guardian to false/);
    // In manual mode the same row is Finisher's own `--disable`: the user's `false` agrees.
    const m = await factsOf(binary, undefined, (box) => writeFileSync(join(homeOf(box), "config.toml"), "[features]\nguardian_approval = false\n"), "manual");
    expect(checkConfig(m.facts.config, m.plan)).toBeNull();
  });

  withFake("thread_answer_matches_plan", async () => {
    // `instructionSources` is no longer checked: the user's `~/.codex/AGENTS.md` loads (O1 keeps
    // the project's out through `project_doc_max_bytes=0`). Per mode (AM-8).
    const { binary } = install();
    for (const mode of ["auto", "manual"] as const) {
      const { facts, plan } = await factsOf(binary, undefined, undefined, mode);
      const t = (over: Record<string, unknown>) => verdictOf(checkThread({ ...facts.thread, ...over } as InstanceFacts["thread"], plan));
      expect(facts.thread.approvalsReviewer, mode).toBe(mode === "auto" ? "auto_review" : "user");
      expect(t({}), mode).toBeNull();
      expect(t({ instructionSources: ["/home/u/.codex/AGENTS.md"] })).toBeNull();
      expect(t({ instructionSources: undefined })).toBeNull();
      expect(t({ approvalPolicy: "never" })).toMatchObject({ missing: "approvalPolicy" });
      expect(t({ approvalPolicy: mode === "auto" ? "untrusted" : "on-request" })).toMatchObject({ missing: "approvalPolicy" });
      expect(t({ sandbox: { type: "readOnly", networkAccess: true } })).toMatchObject({ missing: "sandbox" });
      expect(t({ sandbox: { type: "dangerFullAccess" } })).toMatchObject({ missing: "sandbox" });
      expect(t({ sandbox: { type: "workspaceWrite", networkAccess: true, writableRoots: [] } })).toMatchObject({ missing: "sandbox" });
      // The wrong sandbox of each mode. In auto mode a read-only answer is, on Windows, the probe's
      // own refusal (#861: it asked for the unelevated sandbox, which did not take); elsewhere the
      // generic mismatch. This host's plan follows its platform; both platforms are asserted below.
      const wrongSandbox = mode === "auto" ? { type: "readOnly", networkAccess: false } : { type: "workspaceWrite", networkAccess: false, writableRoots: [] };
      expect(t({ sandbox: wrongSandbox })).toMatchObject({ missing: mode === "auto" && OS === "win32" ? "windowsSandboxSetup" : "sandbox" });
      expect(t({ cwd: "/elsewhere" })).toMatchObject({ missing: "cwd" });
      // Review B1: a writable root beyond the workspace (`fin`'s socket folder) is refused.
      if (mode === "auto") {
        // Every platform's probe plan, whatever the host: read-only is the refusal of its platform.
        for (const os of ["linux", "darwin", "win32"] as const) {
          const l = probePlanOf(os, "auto");
          const got = verdictOf(checkThread({ ...facts.thread, cwd: l.startParams.cwd, sandbox: { type: "readOnly", networkAccess: false } } as InstanceFacts["thread"], l));
          expect(got, os).toMatchObject({ missing: os === "win32" ? "windowsSandboxSetup" : "sandbox" });
        }
        expect(t({ sandbox: { type: "workspaceWrite", networkAccess: false, writableRoots: [plan.startParams.cwd!] } })).toBeNull();
        expect(t({ sandbox: { type: "workspaceWrite", networkAccess: false, writableRoots: [join(data(), "run")] } })).toMatchObject({ missing: "sandbox" });
      }
    }
  });

  withFake("reviewer_mismatch_refused", async () => {
    // AM-11 (Q3(a), owner, 2026-11-18): a thread whose reviewer is not the requested one is
    // refused, never silently downgraded or upgraded; the fix names the setting.
    for (const [mode, forced] of [["auto", "user"], ["manual", "auto_review"]] as const) {
      rmSync(codexProbeCachePath(data()), { force: true });
      const { binary } = install({ forceReviewer: forced });
      const e = await failure(probeCodex(probeDeps(binary, { mode })));
      expect(e, mode).toMatchObject({ code: "PROVIDER_VERSION", harness: "codex", missing: "isolation", item: "approvalsReviewer" });
      expect(await readCodexProbeCache(data())).toEqual([]);
    }
    // The fix names the setting for a guardian that is not available.
    const { facts, plan } = await factsOf(install().binary);
    expect(checkThread({ ...facts.thread, approvalsReviewer: "user" }, plan)?.fix).toMatch(/agents\.codex\.guardian to false/);
  });

  withFake("auto_review_requirement_on_manual_refused", async () => {
    // §3.1: a managed `autoReview` requirement is admitted when it agrees with the session's
    // reviewer, refused when it would force the guardian onto a manual session.
    const binary = install().binary;
    const auto = (await factsOf(binary)).plan;
    const manual = (await factsOf(binary, undefined, undefined, "manual")).plan;
    const req = (plan: CodexLaunch, autoReview: unknown) => verdictOf(checkRequirements({ requirements: { autoReview } }, plan));
    expect(req(auto, { requiredOnModels: ["gpt-6.1-sol"], ignoreRules: ["r"] })).toBeNull();
    expect(req(auto, { requiredOnModels: null })).toBeNull();
    expect(req(manual, { requiredOnModels: ["gpt-6.1-sol"] })).toMatchObject({ code: "PROVIDER_VERSION", missing: "managedConfig", item: "autoReview" });
    expect(req(manual, { requiredOnModels: [], ignoreRules: ["r"] })).toBeNull();
    expect(req(manual, { requiredOnModels: null })).toBeNull();
    for (const bad of ["on", { requiredOnModels: "all" }, { somethingNew: true }]) expect(req(auto, bad), JSON.stringify(bad)).toMatchObject({ item: "autoReview" });
    // A managed feature requirement may switch on a row this session keeps on, never one it turns off.
    const feat = (plan: CodexLaunch, f: string) => verdictOf(checkRequirements({ requirements: { featureRequirements: { [f]: true } } }, plan));
    expect(feat(auto, "guardian_approval")).toBeNull();
    expect(feat(manual, "guardian_approval")).toMatchObject({ item: "featureRequirements" });
    expect(feat(auto, "shell_tool")).toBeNull();
    // A role without commands keeps Codex's shell off: a requirement switching it on conflicts.
    expect(feat({ ...auto, tools: { ...auto.tools, commands: false } }, "shell_tool")).toMatchObject({ item: "featureRequirements" });
  });

  withFake("unsupported_model_provider_refused", async () => {
    // The user's `model_provider` applies; Codex reports tokens only, priced for OpenAI's models
    // alone (Decision 11 as amended): another provider is refused like Bedrock and GCP accounts.
    const { binary } = install();
    const { facts, plan } = await factsOf(binary);
    expect(facts.thread.modelProvider).toBe("openai");
    // The effective service tier reaches the pricing (Task 13): the thread's, else the config's.
    expect(effectiveServiceTier(facts)).toBeNull();
    expect(effectiveServiceTier({ ...facts, thread: { ...facts.thread, serviceTier: "flex" } })).toBe("flex");
    const cfg = clone(facts.config) as { config: Record<string, unknown> };
    cfg.config.service_tier = "priority";
    expect(effectiveServiceTier({ ...facts, config: cfg })).toBe("priority");
    expect(effectiveServiceTier({ ...facts, config: cfg, thread: { ...facts.thread, serviceTier: "flex" } })).toBe("flex");
    for (const provider of ["oss", "azure", "OpenAI", ""]) {
      const v = verdictOf(checkThread({ ...facts.thread, modelProvider: provider }, plan));
      expect(v, provider).toMatchObject({ code: "PROVIDER_AUTH", harness: "codex", reason: "unsupportedProvider" });
      expect(verdictOf(await checkInstanceAt({ ...facts, thread: { ...facts.thread, modelProvider: provider } }, plan)), provider).toMatchObject({ code: "PROVIDER_AUTH", reason: "unsupportedProvider" });
    }
  });
});

// ---- the per-instance gate ----

describe("the instance gate", () => {
  /** One instance through the gate: what reached the runtime, the gate's step, the exit. */
  async function gated(binary: string, mutate: (l: CodexLaunch) => CodexLaunch, plant: (box: SessionSandbox) => void) {
    return withBox(sandboxDeps(), async (box) => {
      plant(box);
      const plan = probeLaunch(box, OS, "auto", binary);
      const i = await spawnInstance(box, mutate(plan));
      const gate = instanceGate<ServerNotification>(plan, placerFor(plan));
      const runtime: ServerNotification[] = [];
      let held = 0;
      const pump = Effect.runFork(
        Stream.runForEach(i.rpc.notifications, (n) =>
          Effect.sync(() => {
            const s = gate.push({ kind: "event", event: n });
            if (s.kind === "hold") held++;
            if (s.kind === "forward") runtime.push(...s.lines.flatMap((l: InstanceItem<ServerNotification>) => (l.kind === "event" ? [l.event] : [])));
          }),
        ),
      );
      const facts = await collectFacts(i, plan);
      // Let the thread/started notification arrive before the check.
      await new Promise((r) => setTimeout(r, 100));
      const step = gate.verify({ kind: "facts", facts, places: await placesOf(plan, instancePaths(facts)) });
      if (step.kind === "refuse") i.child.kill("SIGKILL");
      if (step.kind === "forward") runtime.push(...step.lines.flatMap((l) => (l.kind === "event" ? [l.event] : [])));
      const heldAtCheck = held;
      // A refused gate drops whatever comes later.
      const later = gate.push({ kind: "event", event: { method: "unknown", name: "late", params: {} } });
      if (step.kind !== "refuse") {
        i.rpc.end();
        i.child.kill("SIGKILL");
      }
      const exit = await i.child.exited;
      await Effect.runPromise(Fiber.interrupt(pump));
      return { step, runtime, heldAtCheck, later, exit };
    });
  }

  withFake("instance_check_stops_instance", async () => {
    const { binary } = install();
    // config/read shows native subagents on (their --disable dropped).
    const bad = await gated(
      binary,
      (l) => without(l, { disable: "multi_agent" }),
      () => 0,
    );
    expect(bad.step.kind).toBe("refuse");
    if (bad.step.kind !== "refuse") throw new Error("unreachable");
    expect(bad.step.kill).toBe(true);
    expect({ code: bad.step.error.code, ...(bad.step.error.details as object) }).toMatchObject({ code: "PROVIDER_VERSION", harness: "codex", missing: "isolation", item: "feature:multi_agent" });
    // Events came (remoteControl/status/changed, thread/started), none reached the runtime.
    expect(bad.heldAtCheck).toBeGreaterThan(0);
    expect(bad.runtime).toEqual([]);
    expect(bad.later.kind).toBe("drop");
    // The group was killed, not left to end on its own.
    expect(bad.exit.signal).toBe("SIGKILL");
    // Control: the same instance with Finisher's flags opens the gate and releases what it held.
    const good = await gated(binary, (l) => l, () => 0);
    expect(good.step.kind).toBe("forward");
    expect(good.runtime.length).toBe(good.heldAtCheck);
    expect(good.runtime.map((n) => n.method)).toContain("thread/started");
  });
});

describe("the instance gate, mid-instance", () => {
  withFake("skills_changed_rechecks_agent_roots", async () => {
    // `skills/changed` no longer kills at once (the user's own skills may change): it marks the
    // instance for a recheck, and `recheck` (`skills/list {forceReload}` against the agent roots)
    // runs before the next turn. A skill planted in the workspace kills the instance; a user skill
    // added mid-instance does not.
    const { binary } = install();
    const ev = (n: ServerNotification): InstanceItem<ServerNotification> => ({ kind: "event", event: n });
    const changed = ev({ method: "unknown", name: "skills/changed", params: {} });
    const outcome = await withBox(sandboxDeps(), async (box) => {
      const plan = probeLaunch(box, OS, "auto", binary);
      const i = await spawnInstance(box, plan);
      try {
        const facts = await collectFacts(i, plan);
        // Before the check: held like any event, and a recheck is due.
        const early = instanceGate<ServerNotification>(plan, placerFor(plan));
        expect(early.push(changed).kind).toBe("hold");
        expect(early.recheckDue).toBe(true);
        expect(early.verify({ kind: "facts", facts, places: await placesOf(plan, instancePaths(facts)) }).kind).toBe("forward");
        const gate = instanceGate<ServerNotification>(plan, placerFor(plan));
        expect(gate.recheckDue).toBe(false);
        expect(gate.verify({ kind: "facts", facts, places: await placesOf(plan, instancePaths(facts)) }).kind).toBe("forward");
        // A user skill appears: the notification passes, the recheck passes and clears the mark.
        mkdirSync(join(homeOf(box), "skills", "y"), { recursive: true });
        writeFileSync(join(homeOf(box), "skills", "y", "SKILL.md"), SKILL.replace("name: x", "name: y"));
        expect(gate.push(changed).kind).toBe("forward");
        expect(gate.recheckDue).toBe(true);
        await run(gate.recheck(i.rpc));
        expect(gate.recheckDue).toBe(false);
        expect(gate.push(ev({ method: "unknown", name: "other", params: {} })).kind).toBe("forward");
        // A workspace skill appears: the recheck fails, the gate is refused, later events drop.
        mkdirSync(join(box.workspace, ".agents", "skills", "x"), { recursive: true });
        writeFileSync(join(box.workspace, ".agents", "skills", "x", "SKILL.md"), SKILL);
        expect(gate.push(changed).kind).toBe("forward");
        const refused = await failure(gate.recheck(i.rpc));
        return { refused, state: gate.state, later: gate.push(ev({ method: "unknown", name: "other", params: {} })).kind };
      } finally {
        i.rpc.end();
        i.child.kill("SIGKILL");
      }
    });
    expect(outcome.refused).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "agentLayer", kind: "skill", name: "x" });
    expect(outcome.state).toBe("refused");
    expect(outcome.later).toBe("drop");
  });

  test("recheck_covers_hooks", async () => {
    // Review 9R #2: the mid-instance recheck reads `hooks/list` too (a workspace hook may load
    // under a trusted parent); a user hook passes, one in the workspace or `workspace/shared/` refuses.
    const ws = join(tmp, "p", "workspace", "S1");
    const roots = placerFor({ startParams: { cwd: ws } });
    const hook = (sourcePath: string) => ({ key: "k", eventName: "preToolUse", handlerType: "command", command: "x", async: false, matcher: null, timeoutSec: 5, statusMessage: null, sourcePath, source: "user", pluginId: null, displayOrder: 0, enabled: true, isManaged: false, currentHash: "h", trustStatus: "untrusted", environmentId: null, additionalContextLimit: null });
    const sent: string[] = [];
    const rpc = (hookPath: string) =>
      ({
        request: (m: string, p: unknown) => {
          sent.push(m);
          if (m === "skills/list") expect(p).toMatchObject({ forceReload: true });
          return Effect.succeed(m === "skills/list" ? { data: [] } : { data: [{ cwd: ws, hooks: [hook(hookPath)], warnings: [], errors: [] }] });
        },
      }) as unknown as Pick<CodexRpc, "request">;
    await run(recheckSkills(rpc("/home/u/.codex/hooks.json"), [ws], roots));
    expect(sent).toEqual(["skills/list", "hooks/list"]);
    for (const at of [join(ws, ".codex", "hooks.json"), join(ws, "..", "shared", ".codex", "hooks.json")]) {
      expect(await failure(recheckSkills(rpc(at), [ws], roots)), at).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "agentLayer", kind: "hook" });
    }
  });

  withFake("fallback_only_where_the_proof_recorded_it", async () => {
    // §3.1: `checkSandboxPlan` admits each mode's parameters (AM-8), and the fallback
    // (`danger-full-access` + `untrusted`) only where the probe recorded that Codex's sandbox is
    // unavailable or blocks `fin` (the plan carries the proof).
    const { binary } = install();
    const { facts, plan } = await factsOf(binary);
    expect(checkThread(facts.thread, plan)).toBeNull();
    const dfa = { ...facts.thread, sandbox: { type: "dangerFullAccess" }, approvalPolicy: "untrusted" } as InstanceFacts["thread"];
    const forged: CodexLaunch = { ...plan, startParams: { ...plan.startParams, sandbox: "danger-full-access", approvalPolicy: "untrusted" } };
    expect(verdictOf(checkThread(dfa, forged))).toMatchObject({ code: "PROVIDER_VERSION", missing: "sandboxPlan", reason: "unprovenFallback" });
    expect(verdictOf(await checkInstanceAt({ ...facts, thread: dfa }, forged))).toMatchObject({ missing: "sandboxPlan" });
    for (const codexSandbox of ["unavailable", "blocksFin"] as const) {
      await withBox(sandboxDeps(), async (box) => {
        const l = probeLaunch(box, OS, "auto", binary, { codexSandbox });
        expect(l.codexSandbox).toBe(codexSandbox);
        if (OS === "win32") {
          // Never on Windows (Q-W, `threadPolicy`): the mode's own policy, so the fallback's thread is refused (#710).
          expect(l.startParams.sandbox, codexSandbox).not.toBe("danger-full-access");
          expect(verdictOf(checkThread({ ...dfa, cwd: l.startParams.cwd! }, l)), codexSandbox).toMatchObject({ code: "PROVIDER_VERSION", missing: "approvalPolicy" });
        } else {
          expect(checkThread({ ...dfa, cwd: l.startParams.cwd! }, l), codexSandbox).toBeNull();
        }
      });
    }
    // Nothing else is admitted: on-request with full access lets every patch through unasked;
    // `never` asks nobody; a mode's sandbox with the other mode's policy.
    const bad = (p: Record<string, unknown>) => verdictOf(checkThread(facts.thread, { ...plan, startParams: { ...plan.startParams, ...p } } as CodexLaunch));
    expect(bad({ sandbox: "danger-full-access", approvalPolicy: "on-request" })).toMatchObject({ missing: "sandboxPlan" });
    expect(bad({ approvalPolicy: "never" })).toMatchObject({ missing: "sandboxPlan" });
    expect(bad({ approvalPolicy: "untrusted" })).toMatchObject({ missing: "sandboxPlan" });
    expect(bad({ sandbox: "read-only" })).toMatchObject({ missing: "sandboxPlan" });
    expect(bad({ approvalsReviewer: "user" })).toMatchObject({ missing: "sandboxPlan" });
  });
});

describe("review fixes", () => {
  withFake("config_keys_cover_argv", async () => {
    // Every `-c` key the launch passes is one the check reads (the `set` table on its own).
    const { binary } = install();
    await withBox(sandboxDeps(), async (box) => {
      const plan = probeLaunch(box, OS, "auto", binary);
      const all = configKeys(plan.argv).filter((k) => k !== "shell_environment_policy.set");
      // Decision 4 as amended: five keys besides the table (`--strict-config` is the probe's own),
      // then each forced feature (the code-mode host, #831), which the check reads as
      // `enabledFeatures`; on Windows the probe's own sandbox level (#861) after them.
      const base = ["check_for_update_on_startup", "project_doc_max_bytes", "web_search", "shell_environment_policy.inherit", "agents.enabled"];
      const level = OS === "win32" ? ["windows.sandbox"] : [];
      expect(plan.enabledFeatures).toEqual(["code_mode_host", "code_mode_interrupt"]);
      expect(all).toEqual([...base, ...plan.enabledFeatures.map((f) => `features.${f}`), ...level]);
      // The check reads every key but the level: its effect is the thread's own sandbox answer.
      expect(new Set(expectedConfig(plan).map(([k]) => k))).toEqual(new Set(base));
      // Manual mode adds `write_stdin_approval` (#480).
      const m = probeLaunch(box, OS, "manual", binary);
      expect(configKeys(m.argv).filter((k) => k !== "shell_environment_policy.set")).toEqual([...base, ...m.enabledFeatures.map((f) => `features.${f}`), ...level]);
      expect(m.enabledFeatures).toEqual(["code_mode_host", "code_mode_interrupt", "write_stdin_approval"]);
      // Each platform's probe argv, whatever the host: the level on Windows only.
      for (const os of ["linux", "darwin", "win32"] as const) {
        for (const mode of ["auto", "manual"] as const) expect(configKeys(probePlanOf(os, mode).argv).includes("windows.sandbox"), `${os} ${mode}`).toBe(os === "win32");
      }
    });
  });

  withFake("instance_codex_home_mismatch_refused", async () => {
    const { binary } = install();
    const { facts, plan } = await factsOf(binary);
    expect(await checkInstanceAt(facts, plan)).toBeNull();
    // The instance runs on another CODEX_HOME than the session's own.
    expect(verdictOf(await checkInstanceAt({ ...facts, codexHome: "/elsewhere/provider" }, plan))).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "codexHome" });
    expect(verdictOf(await checkInstanceAt({ ...facts, initialize: { ...facts.initialize, codexHome: "/elsewhere/provider" } }, plan))).toMatchObject({ missing: "isolation", item: "codexHome" });
    // The resolved home may be named as written or resolved (`CODEX_HOME` through a link): either
    // spelling of the one home passes, nothing else does.
    const home = facts.codexHome as string;
    expect(checkInitialize(facts.initialize, PIN, ["/as/written/.codex", home])).toBeNull();
    expect(verdictOf(checkInitialize(facts.initialize, PIN, ["/as/written/.codex"]))).toMatchObject({ item: "codexHome" });
    expect(verdictOf(checkInitialize(facts.initialize, PIN, []))).toMatchObject({ item: "codexHome" });
    // The spellings of a home `resolveCliHome` resolved: `finisherd`'s `CODEX_HOME` through a link.
    if (!WIN) {
      const real = join(tmp, "real-codex");
      mkdirSync(real);
      symlinkSync(real, join(tmp, "linked-codex"));
      const h = await resolveCliHome("codex", OS, { HOME: tmp, CODEX_HOME: join(tmp, "linked-codex") });
      expect(codexHomeSpellings(h!)).toEqual([join(tmp, "linked-codex"), real]);
      const plainHome = await resolveCliHome("codex", OS, { HOME: tmp });
      expect(codexHomeSpellings(plainHome!)).toEqual([join(tmp, ".codex")]);
    }
  });

  withFake("skills_recheck_before_turn", async () => {
    // A skill planted in the workspace mid-instance raises no `skills/changed` on the real pin;
    // `recheckSkills` (`skills/list {forceReload}`) before a turn sees it.
    const { binary, observed: obs } = install();
    const got = await withBox(sandboxDeps(), async (box) => {
      const plan = probeLaunch(box, OS, "auto", binary);
      const i = await spawnInstance(box, plan);
      try {
        const facts = await collectFacts(i, plan);
        expect(await checkInstanceAt(facts, plan)).toBeNull();
        const cwds = [plan.startParams.cwd!];
        const roots = placerFor(plan);
        await run(recheckSkills(i.rpc, cwds, roots));
        // A user skill is not the agent's: it passes.
        mkdirSync(join(box.env.HOME!, ".agents", "skills", "z"), { recursive: true });
        writeFileSync(join(box.env.HOME!, ".agents", "skills", "z", "SKILL.md"), SKILL.replace("name: x", "name: z"));
        await run(recheckSkills(i.rpc, cwds, roots));
        mkdirSync(join(box.workspace, ".agents", "skills", "x"), { recursive: true });
        writeFileSync(join(box.workspace, ".agents", "skills", "x", "SKILL.md"), SKILL);
        return await failure(recheckSkills(i.rpc, cwds, roots));
      } finally {
        i.child.kill("SIGKILL");
      }
    });
    expect(got).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "agentLayer", kind: "skill", name: "x" });
    const lists = observed(obs)[0]!.received.filter((r) => r.method === "skills/list");
    expect(lists.at(-1)!.params).toMatchObject({ forceReload: true });
  });

  test.skipIf(WIN)("probe_times_out", async () => {
    // A binary that never answers: the probe gives up, kills it and caches nothing.
    const dir = mkdtempSync(join(tmp, "mute-"));
    const binary = join(dir, "codex");
    writeFileSync(binary, "#!/bin/sh\nexec sleep 30\n", { mode: 0o755 });
    const t0 = Date.now();
    expect(await failure(probeCodex({ sandbox: sandboxDeps(), binary, timeoutMs: 500, mode: "auto" }))).toMatchObject({ code: "PROVIDER_VERSION", missing: "answer", timeoutMs: 500 });
    expect(Date.now() - t0).toBeLessThan(10_000);
    expect(await readCodexProbeCache(data())).toEqual([]);
  });
});

// ---- the real binary ----

describe("the pinned binary", () => {
  // Skipped without the cached binary, unless FIN_REQUIRE_CODEX_PIN=1 (CI: then a missing binary fails).
  test.skipIf(!existsSync(REAL) && process.env.FIN_REQUIRE_CODEX_PIN !== "1")(
    "real_binary_passes_predicate",
    async () => {
      // Unsigned: a throwaway host home, no auth.json, the parent environment PATH and LANG only.
      expect(existsSync(REAL), `the pinned binary at ${REAL} (pnpm codex:pin)`).toBe(true);
      // Both modes, with this host's FIN_SERVER kind (the test host runs `direct`: a socket).
      // The host fact (review S3): Codex finds bubblewrap on the app server's PATH (the parent's,
      // which the host sandbox passes on) or beside its binary, where Finisher never ships it;
      // with none the proof is `unavailable`. With one, `ok` only when the run itself printed a
      // refused outside write. Gitea #294: looked up along that PATH, not at two fixed places.
      const bwrap = (parent.PATH ?? "").split(":").some((d) => d !== "" && existsSync(join(d, "bwrap")));
      for (const mode of ["auto", "manual"] as const) {
        const r = await run(probeCodex({ sandbox: sandboxDeps(), binary: REAL, timeoutMs: 60_000, mode }));
        expect(r.version).toBe(PIN);
        expect(r).toMatchObject({ mode, finServer: WIN ? "pipe" : "socket" });
        if (WIN) expect(r.codexSandbox).toBe("notProbed");
        // bubblewrap is Codex's sandbox on Linux only; on macOS it is Seatbelt, always there (#228).
        else if (!bwrap && OS === "linux") expect(r.codexSandbox, `no bwrap on this host: ${mode}`).toBe("unavailable");
        else expect(["ok", "unavailable", "blocksFin"]).toContain(r.codexSandbox);
        expect(r.initPending).toBeUndefined();
        expect(r.models.length).toBeGreaterThan(0);
        const log = process.env.FIN_CODEX_PROOF_LOG;
        if (log !== undefined && log !== "") writeFileSync(`${log}.${mode}.json`, JSON.stringify(r));
        if (WIN) continue;
        // The proof's own run on the real binary, recorded: its verdict follows what it printed.
        const runs: string[] = [];
        const verdict = await withBox(sandboxDeps(), async (box) => {
          const plan = probeLaunch(box, OS, mode, REAL);
          const child = await run(box.spawn(plan.argv, { cwd: box.workspace, stdio: "pipe", env: plan.env, extraRead: [REAL, process.execPath] }));
          child.stderr.resume();
          const rpc = codexRpc({ stdin: child.stdin, stdout: child.stdout }, { probe: true });
          try {
            await run(rpc.request("initialize", { clientInfo: { name: "finisher", version: "test" }, capabilities: { experimentalApi: true } }));
            await run(rpc.notify("initialized"));
            const recording = { request: (m: never, p: never) => rpc.request(m, p).pipe(Effect.tap((x) => Effect.sync(() => runs.push((x as { stdout: string }).stdout)))) } as Pick<CodexRpc, "request">;
            return await runProof({ rpc: recording, mode, kind: "socket", workspace: box.workspace, hostDir: join(box.env.TMPDIR!, ".."), node: process.execPath }, run);
          } finally {
            rpc.end();
            child.kill("SIGKILL");
          }
        });
        expect(verdict.codexSandbox, mode).toBe(r.codexSandbox);
        expect(runs.length, mode).toBe(1);
        const printed = readProof({ stdout: runs[0]! });
        if (!bwrap && OS === "linux") expect(printed.started, `exit 101 without bwrap: ${mode}`).toBe(false);
        if (verdict.codexSandbox === "ok") {
          expect(printed.b, mode).not.toBe("ok");
          expect(printed.a === "ok", mode).toBe(mode === "auto");
        }
      }
    },
    120_000,
  );

  // Gitea #259 (AM-8, R1): under Finisher's launcher (the agent profile enforced, Linux) the
  // Codex app server runs under the agent profile's unchanged filter, which refuses `unshare`
  // (bubblewrap's user namespace): Codex's own sandbox cannot start there, the proof records it,
  // and the session takes AM-8's fallback, its commands confined by Finisher's sandbox and every
  // one asked of the guardian or a person. No filter variant is built (decided in Task 9S).
  // Like the test above: the pinned binary is a dev/CI download no landing fetches (#874), so only
  // FIN_REQUIRE_CODEX_PIN=1 makes its absence a failure, not FIN_REQUIRE_SERVER (a land check's
  // fresh tree has no `.cache/codex`, and the probe then saw an empty launch: PROVIDER_EXITED).
  test.skipIf(!existsSync(REAL) && process.env.FIN_REQUIRE_CODEX_PIN !== "1")(
    "real_binary_under_the_launcher_takes_the_fallback",
    async () => {
      const m = sandboxStatus().agent;
      if (OS !== "linux" || m.kind !== "enforced" || !existsSync(resolveSandboxExecPath())) {
        expect(process.env.FIN_REQUIRE_LANDLOCK === "1" && OS === "linux", `FIN_REQUIRE_LANDLOCK=1 but the agent profile is ${JSON.stringify(m)}`).toBe(false);
        return;
      }
      const { status: _s, ...launched } = { ...sandboxDeps(), agentListener: async () => "tcp:127.0.0.1:1" };
      // The filter refuses a new user namespace to anything the launcher starts.
      await withBox(launched, async (box) => {
        expect(box.mode).toBe("launcher");
        const child = await run(box.spawn(["/bin/sh", "-c", "unshare -U true 2>/dev/null; echo unshare=$?"], { cwd: box.workspace, stdio: "pipe" }));
        const out = (await collectOutput(child, child.exited)).stdout;
        expect(out.trim()).toMatch(/^unshare=[1-9]\d*$/);
      });
      for (const mode of ["auto", "manual"] as const) {
        const r = await run(probeCodex({ sandbox: launched, binary: REAL, timeoutMs: 60_000, mode }));
        expect(["unavailable", "blocksFin"], mode).toContain(r.codexSandbox);
        const log = process.env.FIN_CODEX_PROOF_LOG;
        if (log !== undefined && log !== "") writeFileSync(`${log}.launcher.${mode}.json`, JSON.stringify({ codexSandbox: r.codexSandbox }));
      }
      // Probed per FIN_SERVER kind: under the Linux launcher that is the agent listener's TCP.
      expect((await readCodexProbeCache(data())).map((e) => e.finServer)).toEqual(["tcp", "tcp"]);
    },
    180_000,
  );
});
