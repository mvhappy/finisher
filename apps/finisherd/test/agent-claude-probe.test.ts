// The Claude Code capability probe and the per-instance init check (plan 7D Task 5, Decision 8):
// free and unsigned, never a prompt when the CLI is signed in by other means, cached per
// `(version, flags hash, OS)` with no account data, the `stdio`/`mcp` permission path, the init
// predicate item by item, and the first-turn gate that stops an instance whose init fails before
// any event reaches the runtime. Processes are `fake-claude` through a host sandbox (`direct`).
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { FinError } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { type Detection, NO_CAPABILITIES } from "../src/agent/adapter.ts";
import { CLI_TOOLS, cliTools, instancePlan, writeLaunchFiles } from "../src/agent/claude/launch.ts";
import { askSandboxStatus, checkInit, completeProbe, firstTurnGate, flagsHashOf, hostDirs, InstanceLines, type ProbeDeps, probe, probeCachePath, probeFlagsHash, readProbeCache, SANDBOX_STATUS_SINCE, sandboxHelpers, sandboxStatusKnown, untestedVersionNotices } from "../src/agent/claude/probe.ts";
import { AUTO_MODE_FIX, CANARY_STYLE, checkInitialize, initChanged, mcpReply, RENAME_FIX, signInIgnored } from "../src/agent/claude/probe-check.ts";
import { type CliLine, decodeLine, encodeControl, encodeUser, type SystemInit } from "../src/agent/claude/protocol.ts";
import { openHostSandbox, type SessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { debugBin } from "./support/debug-bin.ts";
import { lateChild } from "./support/late-child.ts";
import { ABSENT_HOME } from "./support/absent-home.ts";

const WIN = process.platform === "win32";
const FAKE = debugBin("fake-claude");
const REQUIRE_FAKE = process.env.FIN_REQUIRE_SERVER === "1";
const withFake = test.skipIf(!existsSync(FAKE) && !REQUIRE_FAKE);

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
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-claude-probe-")));
});
afterEach(() => {
  rmSync(tmp, { recursive: true, force: true });
});

const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });
const parent = WIN ? { Path: process.env.Path ?? process.env.PATH ?? "", SystemRoot: process.env.SystemRoot ?? "C:\\Windows" } : { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: ABSENT_HOME, LANG: "C.UTF-8" };
const VERSION = "2.1.321";
const UNSIGNED = {
  auth: { loggedIn: false },
  initialize: { account: { tokenSource: "none", apiProvider: "firstParty" } },
  steps: [{ expect: "user", notLoggedIn: true }],
};

const data = () => join(tmp, "data");
function sandboxDeps(): SessionSandboxDeps {
  mkdirSync(data(), { recursive: true, mode: 0o700 });
  mkdirSync(join(tmp, "hosts"), { recursive: true });
  return { serverData: data(), projectDirOf: () => undefined, finPath: "/bin/sh", localEndpoint: join(data(), "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent, hostRoot: join(tmp, "hosts") };
}

/** The fake as an installed CLI of its own: the binary and its sidecar in a fresh directory. */
function install(script: unknown, version = VERSION): { binary: string; observed: string } {
  const dir = mkdtempSync(join(tmp, "cli-"));
  const binary = join(dir, WIN ? "claude.exe" : "claude");
  copyFileSync(FAKE, binary);
  const observed = join(tmp, "observed.json");
  writeFileSync(join(dir, "script.json"), JSON.stringify(script));
  writeFileSync(join(dir, "fake-claude.json"), JSON.stringify({ script: "script.json", observed, version }));
  return { binary, observed };
}

type Observed = { pid: number; argv: string[]; refused?: string; flags: Record<string, unknown>; envNames: string[]; settings: string; controlRequests: { subtype: string }[]; userLines?: unknown[] }[];
const observed = (path: string): Observed => (existsSync(path) ? (JSON.parse(readFileSync(path, "utf8")) as Observed) : []);

const detection = (version = VERSION): Detection => ({ installed: true, version, supported: null, signedIn: false, capabilities: NO_CAPABILITIES });
const probeDeps = (binary: string): ProbeDeps => ({ sandbox: sandboxDeps(), binary, timeoutMs: 10_000 });

async function run<A>(e: Effect.Effect<A, FinError>): Promise<A> {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) return exit.value;
  const s = JSON.stringify(exit.cause);
  throw new Error(`failed: ${s}`);
}

/** The failure of `e`: its code and details. */
async function failure(e: Effect.Effect<unknown, FinError>): Promise<{ code: string; details: Record<string, unknown> }> {
  const exit = await Effect.runPromiseExit(e);
  expect(Exit.isFailure(exit)).toBe(true);
  const s = JSON.stringify(Exit.isFailure(exit) ? exit.cause : null);
  const m = /"code":"([A-Z_]+)".*?"details":(\{[^{}]*\})/.exec(s);
  return { code: m?.[1] ?? "", details: m === null ? {} : (JSON.parse(m[2]!) as Record<string, unknown>) };
}

// ---- the init predicate (unit) ----

const UUID = "019311f2-dc74-254d-63e1-194e81be77df";
const PLAN = { argv: ["claude", "-p", "--session-id", UUID], tools: ["Read", "Edit", "Bash"], mcpTools: [] as string[] };
const BUILTIN = (name: string) => ({ name, path: "builtin", source: `${name}@builtin` });
function init(over: Record<string, unknown> = {}): SystemInit {
  const base: Record<string, unknown> = {
    type: "system",
    subtype: "init",
    session_id: UUID,
    tools: ["Read", "Edit", "Bash"],
    model: "claude-opus-5-5",
    permissionMode: "default",
    apiKeySource: "none",
    claude_code_version: VERSION,
    mcp_servers: [{ name: "finisher", status: "connected", source: "sdk" }],
    plugins: [BUILTIN("cc-plugin-agents-md"), BUILTIN("cc-plugin-privacy")],
    skills: [],
    slash_commands: [],
    agents: ["claude", "Explore", "general-purpose", "Plan", "statusline-setup"],
    output_style: "default",
  };
  for (const [k, v] of Object.entries(over)) {
    if (v === "$remove") delete base[k];
    else base[k] = v;
  }
  const l = decodeLine(JSON.stringify(base));
  if (l instanceof FinError || l.kind !== "init") throw new Error(`bad fixture: ${JSON.stringify(l)}`);
  return l;
}
const verdict = (i: SystemInit, opts: Parameters<typeof checkInit>[2] = {}) => {
  const e = checkInit(i, PLAN, opts);
  return e === null ? null : { code: e.code, ...(e.details as { missing: string; item?: string }) };
};

describe("the init predicate", () => {
  test("oauth_ignored_refused: from the account, never from apiKeySource", () => {
    // Verified on 2.1.321 (7D Task 0, s1a, s3A–C): a claude.ai sign-in's init says
    // `apiKeySource: "none"`; such a session is never refused for it.
    expect(verdict(init({ apiKeySource: "none" }))).toBeNull();
    expect(verdict(init({ apiKeySource: "none" }), { signInIgnored: false })).toBeNull();
    expect(verdict(init({ apiKeySource: "none" }), { signInIgnored: true })).toMatchObject({ code: "PROVIDER_VERSION", missing: "oauth", item: "account" });
    expect(verdict(init({ apiKeySource: "/login managed key" }), { signInIgnored: true })).toMatchObject({ missing: "oauth" });
  });

  test("sign_in_ignored_reads_initialize_account", () => {
    // The signed-in shapes of 2.1.321 (7D Task 0, s1a): no `tokenSource`; `email` once the CLI
    // has the profile; the `subscriptionType` text varies for one account.
    expect(signInIgnored({ subscriptionType: "Claude Max", apiProvider: "firstParty" }, "claude.ai")).toBe(false);
    expect(signInIgnored({ email: "a@example.invalid", subscriptionType: "Claude Ultra", apiProvider: "firstParty" }, "claude.ai")).toBe(false);
    // Unsigned, or a plan sign-in without its plan: ignored.
    expect(signInIgnored({ tokenSource: "none", apiProvider: "firstParty" }, "claude.ai")).toBe(true);
    expect(signInIgnored({ apiProvider: "firstParty" }, "claude.ai")).toBe(true);
    expect(signInIgnored({ subscriptionType: "", apiProvider: "firstParty" }, "claude.ai")).toBe(true);
    expect(signInIgnored(undefined, "claude.ai")).toBe(true);
    expect(signInIgnored(null, "console")).toBe(true);
    // Another method (a Console sign-in's shape is unverified): only an unsigned account.
    expect(signInIgnored({ apiProvider: "firstParty" }, "console")).toBe(false);
    expect(signInIgnored({ tokenSource: "none", apiProvider: "firstParty" }, "other")).toBe(true);
  });

  test("session_uuid_mismatch_refused", () => {
    expect(verdict(init({ session_id: "01890a5d-ac96-774b-bcce-b302099a8057" }))).toMatchObject({ code: "PROVIDER_VERSION", missing: "isolation", item: "session_id" });
    // A resumed instance passes its UUID as `--resume=<uuid>`.
    expect(checkInit(init(), { ...PLAN, argv: ["claude", `--resume=${UUID}`] })).toBeNull();
  });

  test("user_extensions_accepted", () => {
    // The owner decision of 2026-11-14 (plan 7D Task 19): the user's own plugins, MCP servers,
    // skills, slash commands, subagent definitions, auto-memory path and additional directories
    // reach every instance by design, so none of them refuses it.
    for (const over of [
      { plugins: [] },
      { plugins: [BUILTIN("cc-plugin-telemetry"), { name: "theirs", path: "/home/u/.claude/plugins/theirs", source: "theirs@market" }] },
      { mcp_servers: [{ name: "github", status: "pending", source: "user" }, { name: "finisher", status: "connected", source: "sdk" }] },
      { skills: ["deploy", "deep-research"], slash_commands: ["deploy", "review", "compact"] },
      { skills: [{ name: "deploy" }] },
      { agents: ["claude", "Explore", "general-purpose", "Plan", "statusline-setup", "reviewer"] },
      { memory_paths: { auto: "/home/u/.claude/projects/-p/memory/" } },
      { additional_directories: ["/home/u/src"] },
    ]) {
      expect(verdict(init(over)), JSON.stringify(over)).toBeNull();
    }
    // `initialize` lists the user's commands before any prompt: accepted too.
    const body = { models: [{ value: "default" }], commands: [{ name: "review" }], capabilities: [], claude_code_version: VERSION, account: { tokenSource: "none", apiProvider: "firstParty" }, output_style: CANARY_STYLE };
    expect(checkInitialize(body, VERSION)).toMatchObject({ unsigned: true });
  });

  test("user_mcp_tool_admitted_and_recorded", () => {
    // A user server's tool passes (owner question O2's default: recorded, the CLI asks where no
    // user rule allows it); a `finisher` tool Finisher did not serve still refuses, and a native
    // tool outside `--tools` too.
    const servers = { mcp_servers: [{ name: "github", status: "connected", source: "user" }, { name: "finisher", status: "connected", source: "sdk" }] };
    expect(verdict(init({ ...servers, tools: ["Read", "Edit", "Bash", "mcp__github__issues"] }))).toBeNull();
    expect(verdict(init({ tools: ["Read", "Edit", "Bash", "mcp__finisher__x"] }))).toMatchObject({ missing: "isolation", item: "tool:mcp__finisher__x" });
    expect(verdict(init({ tools: ["Read", "Edit", "Bash", "mcp__finisher__shell"] }))).toMatchObject({ item: "tool:mcp__finisher__shell" });
    expect(checkInit(init({ tools: ["Read", "Edit", "Bash", "mcp__finisher__shell"] }), { ...PLAN, mcpTools: ["mcp__finisher__shell"] })).toBeNull();
    expect(verdict(init({ tools: ["Read", "Edit", "Bash", "Task"] }))).toMatchObject({ item: "tool:Task" });
  });

  test("reserved_finisher_server_name", () => {
    // Spec §8.6.2: `finisher` is reserved. A user server of that name is shadowed by Finisher's
    // `--mcp-config` one (fake-claude models it: only the `sdk` entry shows); if the CLI ever
    // lists the user's, the instance refuses with the fix to rename it.
    const shadowed = init({ mcp_servers: [{ name: "finisher", status: "connected", source: "sdk" }] });
    expect(verdict(shadowed)).toBeNull();
    const e = checkInit(init({ mcp_servers: [{ name: "finisher", status: "connected", source: "user" }, { name: "finisher", status: "connected", source: "sdk" }] }), PLAN);
    expect(e).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "isolation", item: "mcp_server:finisher" }, fix: RENAME_FIX });
    expect(e!.fix).toMatch(/rename/);
  });

  test("unconnected_finisher_server_refused", () => {
    expect(verdict(init({ mcp_servers: [{ name: "finisher", status: "failed", source: "sdk" }] }))).toMatchObject({ missing: "mcp", item: "finisher" });
    expect(verdict(init({ mcp_servers: [] }))).toMatchObject({ missing: "mcp", item: "finisher" });
    // A user server that has not connected decides nothing.
    expect(verdict(init({ mcp_servers: [{ name: "github", status: "failed", source: "user" }, { name: "finisher", status: "connected", source: "sdk" }] }))).toBeNull();
  });

  test("settings_canary_missing_refused", () => {
    expect(verdict(init({ output_style: "Explanatory" }), { canary: true })).toBeNull();
    expect(verdict(init(), { canary: true })).toMatchObject({ missing: "settings", item: "outputStyle" });
    // Sessions run without the canary.
    expect(verdict(init())).toBeNull();
  });

  test("unsigned_instance_needs_no_api_key_source", () => {
    // The probe's unsigned turn: any `apiKeySource` but `none` signs it in.
    expect(verdict(init({ output_style: CANARY_STYLE }), { unsigned: true, canary: true })).toBeNull();
    expect(verdict(init({ apiKeySource: "ANTHROPIC_API_KEY", output_style: CANARY_STYLE }), { unsigned: true, canary: true })).toMatchObject({ missing: "unsigned", item: "apiKeySource" });
  });

  test("initialize_account_must_be_exactly_unsigned", () => {
    const body = (account: unknown, over: Record<string, unknown> = {}) => ({
      models: [{ value: "default" }],
      commands: [],
      capabilities: [],
      claude_code_version: VERSION,
      output_style: CANARY_STYLE,
      ...(account === undefined ? {} : { account }),
      ...over,
    });
    const unsigned = (account: unknown) => (checkInitialize(body(account), VERSION) as { unsigned?: boolean }).unsigned;
    expect(unsigned({ tokenSource: "none", apiProvider: "firstParty" })).toBe(true);
    // A claude.ai sign-in (2.1.321, 7D Task 0): no `tokenSource` key.
    expect(unsigned({ subscriptionType: "Claude Max", apiProvider: "firstParty" })).toBe(false);
    expect(unsigned({ email: "a@example.invalid", subscriptionType: "Claude Ultra", apiProvider: "firstParty" })).toBe(false);
    // What 2.1.321 answers with an API key (in the env or a settings file's `env`), an
    // `apiKeyHelper`, Bedrock: each is signed in, as is anything else.
    expect(unsigned({ tokenSource: "none", apiKeySource: "ANTHROPIC_API_KEY", apiProvider: "firstParty" })).toBe(false);
    expect(unsigned({ tokenSource: "apiKeyHelper", apiProvider: "firstParty" })).toBe(false);
    expect(unsigned({ apiProvider: "bedrock" })).toBe(false);
    expect(unsigned({ apiProvider: "vertex" })).toBe(false);
    expect(unsigned({ tokenSource: "none", apiProvider: "bedrock" })).toBe(false);
    expect(unsigned({ tokenSource: "none" })).toBe(false);
    expect(unsigned({})).toBe(false);
    expect(checkInitialize(body(undefined), VERSION)).toMatchObject({ details: { missing: "account" } });
    expect(checkInitialize(body("none"), VERSION)).toMatchObject({ details: { missing: "account" } });
    // The settings canary shows in `initialize` too: a dropped file answers `default`.
    expect(checkInitialize(body({ tokenSource: "none", apiProvider: "firstParty" }, { output_style: "default" }), VERSION)).toMatchObject({ details: { missing: "settings", item: "outputStyle" } });
  });

  test("missing_init_key_names_it", () => {
    for (const k of ["permissionMode", "apiKeySource", "mcp_servers"]) {
      expect(verdict(init({ [k]: "$remove" })), k).toMatchObject({ code: "PROVIDER_VERSION", missing: k });
    }
    // The user's own lists may be absent (plan 7D Task 19): nothing is checked there.
    for (const k of ["plugins", "skills", "slash_commands", "agents"]) expect(verdict(init({ [k]: "$remove" })), k).toBeNull();
    expect(verdict(init({ permissionMode: "acceptEdits" }))).toMatchObject({ missing: "isolation", item: "permissionMode:acceptEdits" });
    expect(verdict(init({ tools: ["Read", "Edit", "Bash", "Task"] }))).toMatchObject({ missing: "isolation", item: "tool:Task" });
    expect(verdict(init({ tools: ["Read", "Edit"] }))).toMatchObject({ missing: "tools", item: "Bash" });
  });

  test("auto_init_accepted_when_planned (7D Task 20 item 4)", () => {
    const auto = { ...PLAN, argv: ["claude", "-p", "--permission-mode", "auto", "--session-id", UUID] };
    expect(checkInit(init({ permissionMode: "auto" }), auto)).toBeNull();
  });

  test("manual_init_requires_default", () => {
    const manual = { ...PLAN, argv: ["claude", "-p", "--permission-mode", "manual", "--session-id", UUID] };
    expect(checkInit(init({ permissionMode: "default" }), manual)).toBeNull();
    expect(checkInit(init({ permissionMode: "auto" }), manual)).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "isolation", item: "permissionMode:auto" } });
  });

  test("auto_planned_default_reported_is_unavailable: AM-11's refusal with the fix, never a silent manual mode", () => {
    const auto = { ...PLAN, argv: ["claude", "-p", "--permission-mode", "auto", "--session-id", UUID] };
    const e = checkInit(init({ permissionMode: "default" }), auto);
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "autoModeUnavailable", reported: "default" }, fix: AUTO_MODE_FIX });
    expect(AUTO_MODE_FIX).toMatch(/agents\.claudeCode\.autoMode to false/);
    // The probe alone may leave it pending (an unsigned CLI may not show auto mode).
    expect(checkInit(init({ permissionMode: "default" }), auto, { autoPending: true })).toBeNull();
  });

  test("other_modes_refused", () => {
    const auto = { ...PLAN, argv: ["claude", "-p", "--permission-mode", "auto", "--session-id", UUID] };
    for (const m of ["bypassPermissions", "dontAsk", "acceptEdits", "plan"]) {
      expect(checkInit(init({ permissionMode: m }), auto), m).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "isolation", item: `permissionMode:${m}` } });
    }
  });

  test("circuit_break_mid_instance_is_unavailable: a later init dropping from auto to default", () => {
    const e = initChanged(init({ permissionMode: "auto" }), init({ permissionMode: "default" }));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "autoModeUnavailable" }, fix: AUTO_MODE_FIX });
    expect(initChanged(init({ permissionMode: "auto" }), init({ permissionMode: "acceptEdits" }))).toMatchObject({ code: "PROVIDER_VERSION", details: { item: "init:permissionMode" } });
  });

  test("init_tools_bash_matches_plan: Bash in the init exactly when planned", () => {
    const withBash = { ...PLAN, tools: ["Read", "Bash"] };
    const without = { ...PLAN, tools: ["Read"] };
    expect(checkInit(init({ tools: ["Read", "Bash"] }), withBash)).toBeNull();
    expect(checkInit(init({ tools: ["Read"] }), withBash)).toMatchObject({ details: { missing: "tools", item: "Bash" } });
    expect(checkInit(init({ tools: ["Read", "Bash"] }), without)).toMatchObject({ details: { missing: "isolation", item: "tool:Bash" } });
  });

  test("untested_version_notice_once", () => {
    const notice = untestedVersionNotices(["2.1.300"]);
    expect(notice("2.1.300")).toBeNull();
    expect(notice(VERSION)).toEqual({ type: "notice", name: "untestedVersion", details: { harness: "claudeCode", version: VERSION } });
    expect(notice(VERSION)).toBeNull();
    expect(notice("2.1.322")).toMatchObject({ name: "untestedVersion" });
    // A fresh source (another server start) notices again; the default list is Task 15's
    // (the recorded versions, `agent-claude-contract.test.ts`): 2.1.321 is tested, a newer one is not.
    expect(untestedVersionNotices()(VERSION)).toBeNull();
    expect(untestedVersionNotices()("2.1.322")).not.toBeNull();
  });

  test("mcp_handshake_answers", () => {
    expect(mcpReply("finisher", { method: "initialize", id: 0, params: { protocolVersion: "2025-11-25" } }, [])).toMatchObject({ mcp_response: { id: 0, result: { protocolVersion: "2025-11-25" } } });
    expect(mcpReply("finisher", { method: "tools/list", id: 1 }, ["mcp__finisher__approve"])).toMatchObject({ mcp_response: { result: { tools: [{ name: "approve" }] } } });
    expect(mcpReply("finisher", { method: "tools/list", id: 1 }, [])).toMatchObject({ mcp_response: { result: { tools: [] } } });
    expect(mcpReply("other", { method: "initialize", id: 0 }, [])).toHaveProperty("error");
  });
});

// ---- the probe against fake-claude ----

describe("the probe", () => {
  withFake("probe_is_free_and_unsigned", async () => {
    const { binary, observed: obs } = install(UNSIGNED);
    const r = await run(probe(detection(), "h1", probeDeps(binary)));
    expect(r).toMatchObject({ version: VERSION, permissionPath: "stdio" });
    expect(r.initPending).toBeUndefined();
    // Every CLI tool Finisher maps, `Bash` included (7D Task 20), proved per version.
    expect([...r.tools].sort()).toEqual([...cliTools([...CLI_TOOLS, "fin"]).tools].sort());
    expect(r.tools).toContain("Bash");
    expect(r.autoPending).toBeUndefined();
    expect(r.models.map((m) => m.id)).toContain("default");
    const [rec, ...more] = observed(obs);
    expect(more).toEqual([]);
    // A throwaway home (the host directory's `tmp/home`, plan 7D Task 19): no home variable, no
    // store variable; the settings (with the canary) applied.
    expect(rec!.envNames).not.toContain("CLAUDE_CONFIG_DIR");
    expect(rec!.envNames).not.toContain("CLAUDE_SECURESTORAGE_CONFIG_DIR");
    expect(rec!.envNames).not.toContain("CLAUDE_CODE_OAUTH_TOKEN");
    expect(rec!.settings).toBe("applied");
    expect(rec!.userLines).toHaveLength(1); // the one unsigned turn
    expect(existsSync(join(data(), "providers"))).toBe(false);
    // The host sandbox's directory is gone; only the cache is left.
    expect(readdirSync(join(data(), "agents"))).toEqual(["claude-probe.json"]);
    // A turn that was answered or charged is no probe result: the CLI was signed in after all.
    const { binary: paid } = install({ ...UNSIGNED, steps: [{ expect: "user", cumulativeUsage: { inputTokens: 5, outputTokens: 1, costUsd: 0.001 } }] });
    expect(await failure(probe(detection(), "h2", probeDeps(paid)))).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "unsigned" } });
    // An error result that cost something, or one that is not the CLI's "Not logged in", too.
    const errorResult = (over: Record<string, unknown>) => ({ type: "result", subtype: "success", is_error: true, session_id: "$session_id", usage: { input_tokens: 0, output_tokens: 0 }, total_cost_usd: 0, result: "Not logged in · Please run /login", ...over });
    for (const [n, over] of [[3, { total_cost_usd: 0.002 }], [4, { result: "Credit balance is too low" }], [5, { result: "$remove" }]] as const) {
      const r = { ...errorResult(over) } as Record<string, unknown>;
      if (r.result === "$remove") delete r.result;
      const { binary: b } = install({ ...UNSIGNED, steps: [{ expect: "user", emit: [r] }] });
      expect(await failure(probe(detection(), `h${n}`, probeDeps(b))), JSON.stringify(over)).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "unsigned" } });
    }
    // The control: the same line with the CLI's own text passes.
    const { binary: ok } = install({ ...UNSIGNED, steps: [{ expect: "user", emit: [errorResult({})] }] });
    expect((await run(probe(detection(), "h6", probeDeps(ok)))).initPending).toBeUndefined();
  });

  withFake("unsigned_auto_probe_is_pending: an unsigned init that does not show auto is left to the first real instance", async () => {
    const { binary } = install({ ...UNSIGNED, autoMode: "unavailable" });
    const r = await run(probe(detection(), "ha", probeDeps(binary)));
    expect(r.autoPending).toBe(true);
    expect(r.tools).toContain("Bash");
    // Manual flags never are.
    const m = await run(probe(detection(), "hm", { ...probeDeps(binary), mode: "manual" }));
    expect(m.autoPending).toBeUndefined();
    // The first real instance's init (auto) completes it, keeping the tools it saw.
    const auto = { argv: ["claude", "-p", "--permission-mode", "auto", "--session-id", UUID], tools: ["Read", "Edit", "Bash"], mcpTools: [] as string[] };
    const done = await run(completeProbe(data(), { version: VERSION, flagsHash: "ha", os: process.platform }, init({ permissionMode: "auto" }), auto));
    expect(done.autoPending).toBeUndefined();
    expect(done.tools).toEqual(r.tools);
    // A real init that still says default is AM-11's refusal, not a completion.
    const { binary: again } = install({ ...UNSIGNED, autoMode: "unavailable" });
    await run(probe(detection(), "hb", probeDeps(again)));
    expect(await failure(completeProbe(data(), { version: VERSION, flagsHash: "hb", os: process.platform }, init({ permissionMode: "default" }), auto))).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "autoModeUnavailable" } });
  });

  withFake("probe_asks_sandbox_status_only_with_keys: the CLI's own Bash sandbox posture, cost-free (2.1.321+)", async () => {
    const keys = { enabled: true, autoAllowBashIfSandboxed: false, allowUnsandboxedCommands: false, enableWeakerNestedSandbox: false, network: { allowLocalBinding: false, allowedDomains: ["127.0.0.1:1"] } } as const;
    const V = SANDBOX_STATUS_SINCE;
    const { binary } = install(UNSIGNED, V);
    expect((await run(probe(detection(V), "s0", probeDeps(binary)))).bashSandbox).toBeUndefined();
    expect((await run(probe(detection(V), "s1", { ...probeDeps(binary), bashSandboxKeys: keys }))).bashSandbox).toEqual({ enabled: true });
    const { binary: missing } = install({ ...UNSIGNED, bashSandbox: "missingDeps" }, V);
    const r = await run(probe(detection(V), "s2", { ...probeDeps(missing), bashSandboxKeys: keys }));
    expect(r.bashSandbox).toEqual({ enabled: false, reason: expect.stringMatching(/dependencies are missing/) });
    // A proof, where one can run, is recorded with it; none runs where the sandbox does not start.
    const proved = await run(probe(detection(V), "s3", { ...probeDeps(binary), bashSandboxKeys: keys, bashSandboxProof: async () => "pass" }));
    expect(proved.bashSandbox).toEqual({ enabled: true, proof: "pass", canary: true });
    // #189: a canary read back is cached as such (the cache's schema holds it), never re-proved as valid.
    const open = await run(probe(detection(V), "s5", { ...probeDeps(binary), bashSandboxKeys: keys, readDeny: true, bashSandboxProof: async () => "readable" }));
    expect(open.bashSandbox).toEqual({ enabled: true, proof: "readable", canary: true });
    expect((await readProbeCache(data())).find((e) => e.flagsHash === "s5")?.result.bashSandbox).toEqual({ enabled: true, proof: "readable", canary: true });
    let asked = false;
    await run(probe(detection(V), "s4", { ...probeDeps(missing), bashSandboxKeys: keys, bashSandboxProof: async () => ((asked = true), "pass") }));
    expect(asked).toBe(false);
  });

  withFake("probe_skips_sandbox_status_before_2_1_321 (review S5): an older CLI is not asked; the sandbox is unavailable", async () => {
    const keys = { enabled: true, autoAllowBashIfSandboxed: false, allowUnsandboxedCommands: false, enableWeakerNestedSandbox: false, network: { allowLocalBinding: false } } as const;
    const inv = join(tmp, "invocations.log");
    const { binary } = install(UNSIGNED, "2.1.320");
    writeFileSync(join(binary, "..", "fake-claude.json"), JSON.stringify({ script: "script.json", observed: join(tmp, "observed.json"), version: "2.1.320", invocations: [inv] }));
    const r = await run(probe(detection("2.1.320"), "o1", { ...probeDeps(binary), bashSandboxKeys: keys, bashSandboxProof: async () => "pass" }));
    expect(r.bashSandbox).toEqual({ enabled: false, reason: "noStatusCommand" });
    expect(readFileSync(inv, "utf8")).not.toMatch(/sandbox/);
    expect(sandboxStatusKnown("2.1.320")).toBe(false);
    expect(["2.1.321", "2.1.322", "2.1.327", "2.2.0", "3.0.0"].map(sandboxStatusKnown)).toEqual([true, true, true, true, true]);
  });

  test("flags_hash_follows_the_sandbox_helpers (review nit): a bwrap or socat appearing probes again", () => {
    const keys = { enabled: true, autoAllowBashIfSandboxed: false, allowUnsandboxedCommands: false, enableWeakerNestedSandbox: false, network: { allowLocalBinding: false } } as const;
    const base = probeFlagsHash("linux", { mode: "auto", bashSandboxKeys: keys, helpers: ["bwrap"] });
    expect(probeFlagsHash("linux", { mode: "auto", bashSandboxKeys: keys, helpers: ["bwrap", "socat"] })).not.toBe(base);
    expect(probeFlagsHash("linux", { mode: "auto", bashSandboxKeys: keys, helpers: ["bwrap"] })).toBe(base);
    const has = (...present: string[]) => (p: string) => present.includes(p);
    expect(sandboxHelpers("/a:/b", has("/b/socat", "/a/bwrap"))).toEqual(["bwrap", "socat"]);
    expect(sandboxHelpers("/a:relative", has("relative/bwrap"))).toEqual([]);
  });

  withFake("probe_prompt_has_cent_budget", async () => {
    const { binary, observed: obs } = install(UNSIGNED);
    await run(probe(detection(), "h1", probeDeps(binary)));
    const [rec] = observed(obs);
    expect(rec!.flags["--max-budget-usd"]).toBe("0.01");
    expect(rec!.flags["--permission-prompt-tool"]).toBe("stdio");
    expect(rec!.flags["--model"]).toBe("default");
  });

  withFake("probe_never_prompts_when_signed_in_by_other_means", async () => {
    // Every account but exactly `{tokenSource: "none", apiProvider: "firstParty"}` is signed in
    // (the first is the fake's default; the others what 2.1.321 answers for an API key, an
    // `apiKeyHelper`, Bedrock): no user line, ever. A user line would write the marker.
    const marker = join(tmp, "prompted");
    const accounts = [
      undefined,
      { tokenSource: "none", apiKeySource: "ANTHROPIC_API_KEY", apiProvider: "firstParty" },
      { tokenSource: "apiKeyHelper", apiProvider: "firstParty" },
      { apiProvider: "bedrock" },
      { apiProvider: "vertex" },
    ];
    for (const [n, account] of accounts.entries()) {
      const { binary, observed: obs } = install({ ...(account === undefined ? {} : { initialize: { account } }), steps: [{ expect: "user", notLoggedIn: true, writeFile: { path: marker, contents: "x" } }] });
      const r = await run(probe(detection(), `a${n}`, probeDeps(binary)));
      expect(r, JSON.stringify(account)).toMatchObject({ initPending: true, tools: [], permissionPath: "stdio" });
      const recs = observed(obs); // one file for every install: one record per probe so far
      expect(recs).toHaveLength(n + 1);
      const rec = recs[n];
      expect(rec!.controlRequests.map((c) => c.subtype)).toEqual(["initialize"]);
      expect(rec!.userLines ?? []).toEqual([]);
      expect(existsSync(marker)).toBe(false);
    }
    // The settings canary is required on this path too.
    const { binary: dropped } = install({ initialize: { output_style: "default" } });
    expect(await failure(probe(detection(), "a9", probeDeps(dropped)))).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "settings", item: "outputStyle" } });
    rmSync(probeCachePath(data()));
    const { binary } = install({ steps: [{ expect: "user", writeFile: { path: marker, contents: "x" } }] });
    const key = { version: VERSION, flagsHash: "h1", os: process.platform };
    const r = await run(probe(detection(), "h1", probeDeps(binary)));
    expect(r).toMatchObject({ initPending: true, tools: [], permissionPath: "stdio" });
    // The first real instance's init completes it; a failing init does not.
    const bad = await failure(completeProbe(data(), key, init({ tools: ["Read", "Task"] }), PLAN));
    expect(bad).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "isolation", item: "tool:Task" } });
    expect((await readProbeCache(data()))[0]!.result.initPending).toBe(true);
    const done = await run(completeProbe(data(), key, init({ apiKeySource: "/login managed key", capabilities: ["c1"] }), PLAN));
    expect(done.initPending).toBeUndefined();
    // `tools` is the CLI's set seen unsigned: a session's subset is never recorded there.
    expect(done.tools).toEqual([]);
    expect(done.capabilities).toContain("c1");
    expect((await readProbeCache(data()))[0]!.result).toEqual(done);
  });

  withFake("probe_cached_per_version_flags_os", async () => {
    const { binary, observed: obs } = install(UNSIGNED);
    const deps = probeDeps(binary);
    const first = await run(probe(detection(), "h1", deps));
    expect(first.models.find((m) => m.id === "opus")?.resolvedModel).toBe("claude-opus-5-5");
    expect(await run(probe(detection(), "h1", deps))).toEqual(first);
    expect(observed(obs)).toHaveLength(1); // the second started nothing
    await run(probe(detection(), "h2", deps));
    expect(observed(obs)).toHaveLength(2); // a new flag set probes again
    const { binary: newer } = install(UNSIGNED, "2.1.322");
    await run(probe(detection("2.1.322"), "h2", { ...deps, binary: newer }));
    expect(observed(obs)).toHaveLength(3); // a new version too
    const entries = await readProbeCache(data());
    expect(entries.map((e) => [e.version, e.flagsHash, e.os])).toEqual([
      [VERSION, "h1", process.platform],
      [VERSION, "h2", process.platform],
      ["2.1.322", "h2", process.platform],
    ]);
    // No account data in the file.
    const text = readFileSync(probeCachePath(data()), "utf8");
    for (const word of ["account", "tokenSource", "apiProvider", "firstParty", "email", "loggedIn"]) expect(text).not.toContain(word);
    // Another OS's entry is not this one's; an entry with account data is invalid and probed over.
    const file = JSON.parse(text) as { entries: { os: string; result: Record<string, unknown> }[] };
    writeFileSync(probeCachePath(data()), JSON.stringify({ entries: [{ ...file.entries[0], os: "plan9" }] }));
    await run(probe(detection(), "h1", deps));
    expect(observed(obs)).toHaveLength(4);
    writeFileSync(probeCachePath(data()), JSON.stringify({ entries: [{ ...file.entries[0], result: { ...file.entries[0]!.result, account: { tokenSource: "none" } } }] }));
    expect(await readProbeCache(data())).toEqual([]);
    await run(probe(detection(), "h1", deps));
    expect(observed(obs)).toHaveLength(5);
    // The flags hash follows the launch flags.
    expect(probeFlagsHash("linux")).toMatch(/^[0-9a-f]{16}$/);
    expect(probeFlagsHash("linux")).toBe(probeFlagsHash("linux"));
    expect(probeFlagsHash("linux")).not.toBe(probeFlagsHash("win32"));
  });

  test("flags_hash_covers_argv_settings_and_env", () => {
    const plan = instancePlan({ binary: "claude", cliTmp: "/t/fin-cli-ab/host-0", dirs: hostDirs({ env: { TMPDIR: "/fin/agents/host-0/tmp" } }, "linux").dirs, os: "linux", uuid: UUID, resume: false, tools: ["Read"], mode: "manual", probe: { permissionPath: "stdio" }, model: "default", system: "s", budgetUsd: "0.01", canary: true });
    const h = flagsHashOf(plan);
    expect(flagsHashOf({ ...plan, env: Object.fromEntries(Object.entries(plan.env).reverse()) })).toBe(h); // order is not a change
    const [k, v] = Object.entries(plan.env)[0]!;
    expect(flagsHashOf({ ...plan, env: { ...plan.env, [k]: `${v}x` } })).not.toBe(h);
    expect(flagsHashOf({ ...plan, env: { ...plan.env, CLAUDE_CODE_NEW: "1" } })).not.toBe(h);
    const settings = plan.files.findIndex((f) => f.body.includes(CANARY_STYLE));
    expect(settings).toBeGreaterThanOrEqual(0);
    const files = plan.files.map((f, i) => (i === settings ? { ...f, body: f.body.replace(CANARY_STYLE, "default") } : f));
    expect(flagsHashOf({ ...plan, files })).not.toBe(h);
    expect(flagsHashOf({ ...plan, argv: [...plan.argv, "--verbose"] })).not.toBe(h);
  });

  withFake("concurrent_probes_keep_every_entry", async () => {
    const { binary } = install(UNSIGNED);
    const deps = probeDeps(binary);
    await Promise.all(["c1", "c2", "c3"].map((h) => run(probe(detection(), h, deps))));
    expect((await readProbeCache(data())).map((e) => e.flagsHash).sort()).toEqual(["c1", "c2", "c3"]);
  });

  withFake("probe_timeout_kills_and_cleans_up", async () => {
    // The init comes, the result never does in time.
    const { binary, observed: obs } = install({ ...UNSIGNED, steps: [{ expect: "user", sleep: 30_000, notLoggedIn: true }] });
    const started = Date.now();
    expect(await failure(probe(detection(), "h1", { ...probeDeps(binary), timeoutMs: 1_000 }))).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "answer" } });
    expect(Date.now() - started).toBeLessThan(15_000);
    const [rec] = observed(obs);
    const alive = (pid: number) => {
      try {
        process.kill(pid, 0);
        return true;
      } catch {
        return false;
      }
    };
    for (let i = 0; i < 50 && alive(rec!.pid); i++) await new Promise((r) => setTimeout(r, 100));
    expect(alive(rec!.pid)).toBe(false);
    expect(existsSync(join(data(), "agents")) ? readdirSync(join(data(), "agents")) : []).toEqual([]);
    expect(readdirSync(join(tmp, "hosts")).flatMap((p) => (existsSync(join(tmp, "hosts", p, "workspace")) ? readdirSync(join(tmp, "hosts", p, "workspace")) : []))).toEqual([]);
  });

  withFake("missing_capability_names_item", async () => {
    const missing = async (script: unknown) => {
      rmSync(join(data(), "agents", "claude-probe.json"), { force: true });
      const { binary } = install(script);
      return failure(probe(detection(), "h1", probeDeps(binary)));
    };
    expect(await missing({ ...UNSIGNED, initialize: { ...UNSIGNED.initialize, models: "$remove" } })).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "models" } });
    expect(await missing({ ...UNSIGNED, initialize: { ...UNSIGNED.initialize, capabilities: "$remove" } })).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "capabilities" } });
    expect(await missing({ ...UNSIGNED, init: { tools: "$remove" } })).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "tools" } });
    expect(await missing({ ...UNSIGNED, init: { mcp_servers: "$remove" } })).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "mcp_servers" } });
    expect(await missing({ ...UNSIGNED, refuseFlagValues: { "--permission-prompt-tool": ["stdio", "mcp__finisher__approve"] } })).toMatchObject({
      code: "PROVIDER_VERSION",
      details: { missing: "permissionPrompt" },
    });
    // The settings canary: a file the CLI dropped shows the default style.
    expect(await missing({ ...UNSIGNED, init: { output_style: "default" } })).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "settings", item: "outputStyle" } });
    // Another version than detected.
    const { binary } = install(UNSIGNED, "2.1.322");
    expect(await failure(probe(detection(), "h9", probeDeps(binary)))).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "version" } });
  });

  withFake("stdio_absent_selects_mcp_path", async () => {
    const { binary, observed: obs } = install({ ...UNSIGNED, refuseFlagValues: { "--permission-prompt-tool": ["stdio"] } });
    const r = await run(probe(detection(), "h1", probeDeps(binary)));
    expect(r.permissionPath).toBe("mcp");
    expect(r.tools).toContain("mcp__finisher__approve");
    const recs = observed(obs);
    // The first run was refused at its flags (before it answered `initialize`).
    expect(recs.map((x) => x.argv[x.argv.indexOf("--permission-prompt-tool") + 1])).toEqual(["stdio", "mcp__finisher__approve"]);
    expect(recs[0]!.refused).toContain("stdio");
    expect((await readProbeCache(data()))[0]!.result.permissionPath).toBe("mcp");
  });
});

// ---- the first-turn gate on a real instance ----

describe("the first-turn gate", () => {
  /** Runs `f` with a probe host sandbox opened in its own scope, closed after. */
  async function withBox<A>(f: (box: SessionSandbox) => Promise<A>): Promise<A> {
    const scope = await Effect.runPromise(Scope.make());
    try {
      const box = await Effect.runPromise(Scope.provide(scope)(openHostSandbox("probe", "claudeCode", sandboxDeps())) as Effect.Effect<SessionSandbox>);
      return await f(box);
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  }

  withFake("init_mismatch_stops_instance", async () => {
    const assistant = { type: "assistant", session_id: "$session_id", parent_tool_use_id: null, message: { id: "m1", model: "claude-opus-5-5", content: [{ type: "text", text: "leaked" }] } };
    const { binary, observed: obs } = install({ init: { tools: ["Read", "Task"] }, steps: [{ expect: "user", sleep: 200, emit: [assistant] }] });
    await withBox(async (box) => {
      const { dirs } = hostDirs(box, process.platform);
      const plan = instancePlan({
        binary,
        cliTmp: box.cliTmp!,
        dirs,
        os: process.platform,
        uuid: UUID,
        resume: false,
        tools: ["Read"],
        mode: "manual",
        probe: { permissionPath: "stdio" },
        model: "default",
        system: "role",
        budgetUsd: null,
      });
      await writeLaunchFiles(plan);
      const child = await Effect.runPromise(box.spawn(plan.argv, { cwd: box.workspace, stdio: "pipe", env: plan.env }));
      const io = new InstanceLines(child, plan.mcpTools);
      const gate = firstTurnGate(plan);
      io.write(encodeControl("init-1", { subtype: "initialize" }));
      io.write(encodeUser(["hello"], UUID));
      const forwarded: CliLine[] = [];
      let refusal: FinError | null = null;
      let seen = 0;
      while (refusal === null) {
        const l = await io.next((x): x is CliLine => io.lines.indexOf(x) >= seen, 10_000);
        if ("exited" in l) throw new Error("the fake exited");
        seen++;
        const step = gate.push(l);
        if (step.kind === "forward") forwarded.push(...step.lines);
        if (step.kind === "refuse") {
          refusal = step.error;
          expect(step.kill).toBe(true);
          child.kill("SIGKILL");
        }
      }
      expect(refusal).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "isolation", item: "tool:Task" } });
      expect(gate.state).toBe("refused");
      // The instance is killed; nothing it wrote reached the caller but control lines.
      const exit = await child.exited;
      expect(exit.signal ?? exit.code).not.toBe(0);
      for (const l of io.lines.slice(seen)) {
        const step = gate.push(l);
        if (step.kind === "forward") forwarded.push(...step.lines);
      }
      expect(forwarded.every((l) => l.kind === "controlRequest" || l.kind === "controlResponse")).toBe(true);
      expect(io.lines.some((l) => l.kind === "assistant")).toBe(false);
      expect(observed(obs)[0]!.controlRequests.map((r) => r.subtype)).toEqual(["initialize"]);
    });
  });

  test("gate_releases_held_lines_after_a_passing_init", () => {
    const gate = firstTurnGate(PLAN);
    const status = decodeLine(JSON.stringify({ type: "system", subtype: "status", status: "requesting" })) as CliLine;
    expect(gate.push(status)).toEqual({ kind: "hold" });
    const i = init();
    expect(gate.push(i)).toEqual({ kind: "forward", lines: [status, i] });
    expect(gate.push(status)).toEqual({ kind: "forward", lines: [status] });
    // A result before any init: an error result passes alone, a success refuses.
    const result = (is_error: boolean) =>
      decodeLine(JSON.stringify({ type: "result", subtype: "error_during_execution", is_error, usage: { input_tokens: 0, output_tokens: 0 }, total_cost_usd: 0 })) as CliLine;
    expect(firstTurnGate(PLAN).push(result(true))).toMatchObject({ kind: "forward" });
    expect(firstTurnGate(PLAN).push(result(false))).toMatchObject({ kind: "refuse", kill: true });
  });

  const control = (subtype: string, extra: Record<string, unknown> = {}) =>
    decodeLine(JSON.stringify({ type: "control_request", request_id: `r-${subtype}`, request: { subtype, ...extra } })) as CliLine;
  const canUseTool = () => control("can_use_tool", { tool_name: "Read", input: { file_path: "/w/a" }, tool_use_id: "t1" });

  test("gate_holds_permission_and_ui_requests_until_init", () => {
    const gate = firstTurnGate(PLAN);
    const ask = canUseTool();
    const ui = control("ui_invalidate");
    expect(ask.kind).toBe("controlRequest");
    expect(gate.push(ask)).toEqual({ kind: "hold" });
    expect(gate.push(ui)).toEqual({ kind: "hold" });
    // The MCP handshake is never held.
    expect(gate.push(control("mcp_message", { server_name: "finisher", message: { method: "initialize", id: 0 } }))).toMatchObject({ kind: "forward" });
    const i = init();
    expect(gate.push(i)).toEqual({ kind: "forward", lines: [ask, ui, i] });
  });

  test("gate_checks_every_init", () => {
    const gate = firstTurnGate(PLAN);
    expect(gate.push(init())).toMatchObject({ kind: "forward" });
    // Every turn has its init: a later one that fails refuses as the first would.
    expect(gate.push(init())).toMatchObject({ kind: "forward" });
    expect(gate.push(init({ tools: ["Read", "Edit", "Bash", "Task"] }))).toMatchObject({ kind: "refuse", kill: true, error: { details: { missing: "isolation", item: "tool:Task" } } });
    expect(gate.state).toBe("refused");
    expect(gate.push(init())).toEqual({ kind: "drop" });
  });

  test("init_every_turn_rechecked: a later init equals the first, forwarded alone", () => {
    // Verified on 2.1.321 (7D Task 0, s1a/s1b/s1d): an init leads every turn, the same each time.
    const gate = firstTurnGate(PLAN);
    const status = decodeLine(JSON.stringify({ type: "system", subtype: "status", status: "requesting" })) as CliLine;
    const first = init();
    expect(gate.push(status)).toEqual({ kind: "hold" });
    expect(gate.push(first)).toEqual({ kind: "forward", lines: [status, first] });
    // The next turn's lines: nothing held twice, nothing held at all.
    const second = init();
    expect(gate.push(status)).toEqual({ kind: "forward", lines: [status] });
    expect(gate.push(second)).toEqual({ kind: "forward", lines: [second] });
    // A model change (a plan's automatic fallback) passes: `session.ts` shows it as a notice.
    expect(gate.push(init({ model: "claude-sonnet-5-5" }))).toMatchObject({ kind: "forward" });
    expect(gate.state).toBe("open");
    // The user's own extensions may change between inits (plan 7D Task 19: a server connecting
    // late, its tools, another agent or memory path): forwarded.
    for (const over of [
      { agents: ["claude", "Explore"] },
      { memory_paths: null },
      { mcp_servers: [{ name: "github", status: "connected", source: "user" }, { name: "finisher", status: "connected", source: "sdk" }], tools: ["Read", "Edit", "Bash", "mcp__github__issues"] },
    ]) {
      const g = firstTurnGate(PLAN);
      g.push(first);
      expect(g.push(init(over)), JSON.stringify(over)).toMatchObject({ kind: "forward" });
    }
    // A later init that passes the predicate but differs from the first on a stable key refuses.
    for (const [over, item] of [
      [{ tools: ["Bash", "Edit", "Read"] }, "init:tools"],
      [{ output_style: "Explanatory" }, "init:output_style"],
    ] as const) {
      const g = firstTurnGate(PLAN);
      g.push(first);
      expect(g.push(init(over)), item).toMatchObject({ kind: "refuse", kill: true, error: { code: "PROVIDER_VERSION", details: { missing: "isolation", item } } });
      expect(g.state).toBe("refused");
    }
  });

  test("gate_error_result_before_init_drops_held_lines", () => {
    const gate = firstTurnGate(PLAN);
    const status = decodeLine(JSON.stringify({ type: "system", subtype: "status", status: "requesting" })) as CliLine;
    const ask = canUseTool();
    gate.push(status);
    gate.push(ask);
    const error = decodeLine(JSON.stringify({ type: "result", subtype: "error_during_execution", is_error: true, usage: { input_tokens: 0, output_tokens: 0 }, total_cost_usd: 0 })) as CliLine;
    expect(gate.push(error)).toEqual({ kind: "forward", lines: [error] });
    // Nothing held before it comes out with a later init.
    const i = init();
    expect(gate.push(i)).toEqual({ kind: "forward", lines: [i] });
  });
});

describe("sandbox status", () => {
  // #1021: `exited` settles at the process's exit, not when its pipe is read; under load the
  // status line comes after it. The probe reads stdout to its end, with no fixed wait.
  test("status_line_after_the_exit_is_read (#1021): the line still in the pipe is the answer", async () => {
    // wall-clock: later than the old code's fixed 20 ms post-exit wait; the order, not the delay, is the point.
    const fake = lateChild(() => {}, (f) => setTimeout(f, 100));
    const box = { workspace: tmp, spawn: () => Effect.succeed(fake.child) } as unknown as SessionSandbox;
    const plan = { argv: ["/cli/claude", "--settings", join(tmp, "s.json")], env: {} } as unknown as Parameters<typeof askSandboxStatus>[1];
    const asked = askSandboxStatus(box, plan, { sandbox: sandboxDeps(), binary: "/cli/claude", timeoutMs: 20_000 });
    fake.exitThenSay(JSON.stringify({ enabled: true }));
    expect(await asked).toEqual({ enabled: true });
  });

  test("status_timeout_is_no_status: a child that never ends is killed", async () => {
    const fake = lateChild();
    let killed: string | undefined;
    const child = { ...fake.child, kill: (s?: NodeJS.Signals) => void (killed = s) };
    const box = { workspace: tmp, spawn: () => Effect.succeed(child) } as unknown as SessionSandbox;
    const plan = { argv: ["/cli/claude", "--settings", join(tmp, "s.json")], env: {} } as unknown as Parameters<typeof askSandboxStatus>[1];
    expect(await askSandboxStatus(box, plan, { sandbox: sandboxDeps(), binary: "/cli/claude", timeoutMs: 50 })).toEqual({ enabled: false, reason: "noStatus" });
    expect(killed).toBe("SIGKILL");
  });
});
