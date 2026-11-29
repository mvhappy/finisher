// Claude Code sessions (plan 7D Task 7; Decisions 12, 13, 16; Review Focus 1, 3, 5): the real
// runtime, store and `control.db` over `fake-claude` started through the session sandbox, in
// `direct` mode (the `agent` profile not ready) and, where Landlock enforces it, in `launcher`
// mode. Adapter-level cases (the interrupt's order, a replaced instance, the spawn's options)
// wrap the sandbox's `spawn` to see every signal and option.
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError, Node, ProviderEvent, Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope, Stream } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import type { CallGate, ProviderSession, SessionSpec } from "../src/agent/adapter.ts";
import { type ClaudeDeps, ClaudeCodeAdapter, sessionUuid } from "../src/agent/claude/adapter.ts";
import { accountCheck, accountKey, CliAccounts } from "../src/agent/cli/account.ts";
import { CLAUDE_FLOOR } from "../src/agent/claude/detect.ts";
import type { ClaudeCodeResidual } from "../src/agent/claude/residuals.ts";
import { ClaudeModelCache } from "../src/agent/claude/models.ts";
import { readProbeCache, SANDBOX_STATUS_SINCE } from "../src/agent/claude/probe.ts";
import { FRAMES_CLI_NOTE } from "../src/agent/cli/frames.ts";
import { spawn } from "node:child_process";
import * as fs from "node:fs";
import type { KeyFs } from "../src/auth/keys.ts";
import { PROVIDER_PID } from "../src/agent/provider-pid.ts";
import { processStart } from "../src/sandbox/process-start.ts";
import { openSessionSandbox, type SandboxedChild, type SessionSandbox, type SessionSandboxDeps, type SpawnOptions } from "../src/agent/sandbox.ts";
import { resolveFinPath } from "../src/agent/settings.ts";
import { type SandboxStatus, setSandboxStatusSource } from "../src/sandbox/status.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { claudeHomeOf, signInClaude } from "./support/claude-sign-in.ts";
import { debugBin } from "./support/debug-bin.ts";

const WIN = process.platform === "win32";
const FAKE = debugBin("fake-claude");
const FIN = resolveFinPath({ models: [] } as unknown as Parameters<typeof resolveFinPath>[0]);
const REQUIRE = process.env.FIN_REQUIRE_SERVER === "1";
const withFake = test.skipIf(WIN || (!existsSync(FAKE) && !REQUIRE));
const VERSION = "2.1.321";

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
let server: AgentServer | undefined;
let restore: (() => SandboxStatus) | undefined;
const cleanups: (() => Promise<void>)[] = [];
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-claude-session-")));
});
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
  await server?.stop();
  server = undefined;
  if (restore !== undefined) setSandboxStatusSource(restore);
  restore = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

const withAgent = (agent: SandboxStatus["agent"]): (() => SandboxStatus) => () => ({ ...sandboxStatus(), agent });
const NOT_READY = withAgent({ kind: "disabled", reason: "profileNotReady" });
/** Whether the real `agent` profile is enforced here; else skip (or fail under `FIN_REQUIRE_LANDLOCK=1`). */
function enforced(): boolean {
  const m = sandboxStatus().agent;
  if (m.kind === "enforced" && existsSync(FIN)) return true;
  expect(process.env.FIN_REQUIRE_LANDLOCK === "1", `FIN_REQUIRE_LANDLOCK=1 but the agent profile is ${JSON.stringify(m)}`).toBe(false);
  return false;
}

// The fake's defaults are a claude.ai sign-in as 2.1.321 reports it (7D Task 0): `system/init`
// with `apiKeySource: "none"`, `initialize.account {subscriptionType, apiProvider}` plus the
// `account` knob's `email`, and an `auth status` naming no account.
/** The account the fake's `initialize.account.email` names. */
const ACCOUNT = "tester@example.invalid";
const UUID_VAR = "$session_id";

/** The fake installed as a CLI of its own, in the native layout (`…/claude/versions/<v>`, the
 * only one whose directory a session reads: `install.ts`): the binary, its sidecar and script;
 * the observations in the session's config dir. */
function install(script: Record<string, unknown>, observedAt = "@config/observed.json", account = ACCOUNT, version = VERSION): string {
  const dir = join(mkdtempSync(join(tmp, "cli-")), "claude", "versions");
  mkdirSync(dir, { recursive: true });
  const binary = join(dir, version);
  copyFileSync(FAKE, binary);
  writeFileSync(join(dir, "script.json"), JSON.stringify(script));
  writeFileSync(join(dir, "fake-claude.json"), JSON.stringify({ script: "script.json", observed: observedAt, version, account }));
  return binary;
}

type Observed = { argv: string[]; controlRequests?: { subtype: string }[]; userLines?: unknown[] }[];
const observed = (serverData: string, sessionId: string): Observed => {
  // `@config/` is the CLI's own home (plan 7D Task 19): the test's, `claudeHomeOf`.
  void sessionId;
  const p = join(claudeHomeOf(serverData), "observed.json");
  // The home is shared with detection's `auth status`: only the session processes (`-p`).
  return existsSync(p) ? (JSON.parse(readFileSync(p, "utf8")) as Observed).filter((o) => o.argv.includes("-p")) : [];
};

const assistant = (content: unknown[], parent: string | null = null) => ({ type: "assistant", session_id: UUID_VAR, parent_tool_use_id: parent, message: { id: "msg_1", model: "claude-opus-5-5", role: "assistant", content } });
const toolResult = (id: string, content: unknown, isError = false) => ({ type: "user", session_id: UUID_VAR, parent_tool_use_id: null, message: { role: "user", content: [{ type: "tool_result", tool_use_id: id, content, is_error: isError }] } });
const delta = (text: string) => ({ type: "stream_event", session_id: UUID_VAR, parent_tool_use_id: null, event: { type: "content_block_delta", index: 0, delta: { type: "text_delta", text } } });

// ---- the runtime over the fake ----

interface Running {
  readonly binary: string;
  readonly local: NdjsonClient;
  readonly projectId: string;
  readonly serverData: string;
  readonly projectDir: string;
}

async function claudeServer(script: Record<string, unknown>, opts: { status?: () => SandboxStatus; enabled?: boolean; path?: string; residuals?: readonly ClaudeCodeResidual[]; autoMode?: boolean } = {}): Promise<Running> {
  const previous = setSandboxStatusSource(opts.status ?? NOT_READY);
  restore ??= previous;
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  const binary = opts.path ?? install(script);
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: opts.enabled ?? true, path: binary, ...(opts.autoMode === undefined ? {} : { autoMode: opts.autoMode }) } } }));
  signInClaude(serverData);
  server = new AgentServer(serverData, { timers: false, ...(opts.residuals === undefined ? {} : { claudeResiduals: opts.residuals }) });
  await server.start();
  const local = await server.local();
  const projectDir = join(tmp, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: projectDir, name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
  return { binary, local, projectId, serverData, projectDir };
}

async function start(r: Running, prompt = "go"): Promise<Session> {
  return ok<{ sessionInfo: Session }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", prompt })).sessionInfo;
}

async function until<T>(f: () => T | undefined | Promise<T | undefined>, ms = 20_000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v !== undefined) return v;
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 20));
  }
}

async function settle(r: Running, sessionId: string): Promise<Session> {
  return until(async () => {
    const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await r.local.call("agent.session.get", { sessionId }));
    return session.status === "idle" || session.status === "interrupted" || session.status === "ended" ? session : undefined;
  });
}

const nodes = (sessionId: string): Node[] => server!.core.store.nodes(sessionId, 1, 1000) as Node[];
const kinds = (ns: Node[]) => ns.map((n) => n.kind);
const notices = (ns: Node[], k: string) => ns.filter((n) => n.kind === "notice" && (n.payload as Record<string, unknown>)[k] !== undefined).map((n) => (n.payload as Record<string, unknown>)[k]);
const errors = (ns: Node[]) => ns.filter((n) => n.kind === "error").map((n) => n.payload as { code: string; fix?: string; details: Record<string, unknown> });
const runOf = (sessionId: string, runId: string) => server!.core.store.run(runId);

describe("a turn through the runtime", () => {
  const TURN = {
    steps: [
      {
        expect: "user",
        emit: [
          delta("Hel"),
          delta("lo"),
          assistant([
            { type: "thinking", thinking: "Look first.", signature: "c2ln" },
            { type: "text", text: "Hello" },
            // A user's own MCP tool (recorded only, owner question O2): an asked native tool without
            // an approved `can_use_tool` would stop the instance (Task 19's backstop).
            { type: "tool_use", id: "toolu_1", name: "mcp__usersrv__search", input: { query: "cuts" } },
          ]),
          toolResult("toolu_1", "00:01 00:04"),
          { type: "system", subtype: "api_retry", attempt: 1, retry_delay_ms: 800, error_status: 529, error: "overloaded_error", session_id: UUID_VAR },
          assistant([{ type: "text", text: "Done." }]),
        ],
        cumulativeUsage: { inputTokens: 30, outputTokens: 7, cacheReadInputTokens: 100, costUsd: 0.0042 },
        text: "Done.",
      },
    ],
  };

  async function promptToNodes(status?: () => SandboxStatus) {
    const r = await claudeServer(TURN, status === undefined ? {} : { status });
    const s = await start(r);
    const done = await settle(r, s.id);
    expect(done.status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
    const ns = nodes(s.id);
    // In auto mode (the default, 7D Task 20) the user's MCP tool ran with no prompt: the CLI's
    // own allow is an approval node `by: "harness"` before its result (AM-3).
    expect(ns.filter((n) => n.kind === "approval").map((n) => n.payload)).toEqual([expect.objectContaining({ kind: "harness", providerId: "toolu_1", decision: "allow", by: "harness" })]);
    const content = ns.filter((n) => n.kind !== "notice" && n.kind !== "approval");
    expect(kinds(content)).toEqual(["userMessage", "reasoning", "assistantMessage", "toolCall", "toolResult", "assistantMessage", "usage"]);
    expect(content[1]!.payload).toEqual({ text: "Look first.", encrypted: { signature: "c2ln" } });
    expect(content[2]!.payload).toEqual({ role: "assistant", blocks: [{ type: "text", text: "Hello" }] });
    expect(content[3]!.payload).toEqual({ v: 2, kind: "mcp", commands: [], raw: { tool: "mcp__usersrv__search", input: { query: "cuts" } } });
    expect(content[4]).toMatchObject({ callId: content[3]!.callId, payload: { ok: true, output: "00:01 00:04" } });
    // The fake's sign-in is a plan (`claude.ai`): its money shown, not charged (Task 9).
    expect(content[6]!.payload).toMatchObject({ input: 30, output: 7, cacheRead: 100, moneyMicros: 4200, costBasis: "subscription" });
    expect(runOf(s.id, content[0]!.runId!)).toMatchObject({ status: "completed" });
    // api_retry_is_notice; the version is tested (Task 15's contract suite), so no untested notice.
    expect(notices(ns, "retry")).toEqual([{ attempt: 1, code: "PROVIDER_OVERLOADED", delayMs: 800 }]);
    expect(notices(ns, "untestedVersion")).toEqual([]);
    // deltas_streamed_not_stored: the partial text is in no node.
    expect(JSON.stringify(ns)).not.toMatch(/"Hel"|"lo"/);
    // The process ran with the session's UUID and the launch plan's flags.
    const obs = observed(r.serverData, s.id);
    expect(obs).toHaveLength(1);
    expect(obs[0]!.argv).toContain("--session-id");
    // The session's own Bash sandbox check (#296 Q6) follows `initialize` where keys are written (not under the launcher's profile).
    expect(obs[0]!.controlRequests?.map((c) => c.subtype)).toEqual(status === undefined ? ["initialize", "get_sandbox_dialog"] : ["initialize"]);
    return { r, s };
  }

  withFake("prompt_to_nodes (direct)", async () => {
    await promptToNodes();
  });

  withFake("prompt_to_nodes (launcher)", async () => {
    if (!enforced()) return;
    await promptToNodes(withAgent(sandboxStatus().agent));
  });

  withFake("o5_session_warns: on the default home the CLI's own process runs unconfined, and the session says so (review 7D-2 S-a)", async () => {
    if (!enforced()) return;
    const prev = { HOME: process.env.HOME, CLAUDE_CONFIG_DIR: process.env.CLAUDE_CONFIG_DIR };
    try {
      const r = await claudeServer({ steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] }, { status: withAgent(sandboxStatus().agent) });
      // `~/.claude` with `~/.claude.json` under a temporary `HOME`, never the user's own.
      const home = join(tmp, "home");
      const signed = signInClaude(r.serverData, undefined, join(home, ".claude"));
      renameSync(join(signed, ".claude.json"), join(home, ".claude.json"));
      delete process.env.CLAUDE_CONFIG_DIR;
      process.env.HOME = home;
      const answer = ok<{ sessionInfo: Session; warnings: { code: string; details: Record<string, unknown> }[] }>(
        await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", prompt: "go" }),
      );
      expect((await settle(r, answer.sessionInfo.id)).status).toBe("idle");
      const o5 = expect.objectContaining({ reason: "cliHomeNotGranted", question: "O5" });
      expect(answer.warnings).toContainEqual(expect.objectContaining({ code: "SANDBOX_DISABLED", details: o5 }));
      expect(notices(nodes(answer.sessionInfo.id), "sandbox")).toContainEqual(o5);
    } finally {
      for (const [k, v] of Object.entries(prev)) {
        if (v === undefined) delete process.env[k];
        else process.env[k] = v;
      }
    }
  });

  // Verified on 2.1.321 (7D Task 0, s1b/s1d): a steer never joins the running turn, whose
  // `result` has `queued_turn_count: 0` (as the fake's now). The session holds the steer and
  // writes it at that `result` as the next CLI turn of the same run.
  withFake("residuals_warn_at_session_start: listed residuals are on the start's answer and the providers line, never an off switch (owner 2026-11-16)", async () => {
    const residual: ClaudeCodeResidual = { id: "codexo-17-A1", class: "A", summary: "a probe still let through", spec: "§8.6.4" };
    const r = await claudeServer({ steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] }, { residuals: [residual] });
    // No `enabled` in settings.json: on by default, whatever the list says.
    writeFileSync(join(r.serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { path: r.binary } } }));
    const answer = ok<{ sessionInfo: Session; warnings?: { code: string; message: string; details: Record<string, unknown> }[] }>(
      await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", prompt: "go" }),
    );
    expect((await settle(r, answer.sessionInfo.id)).status).toBe("idle");
    const warned = (answer.warnings ?? []).filter((w) => w.code === "claudeCodeResiduals");
    expect(warned).toHaveLength(1);
    expect(warned[0]!.message).toContain("codexo-17-A1 (class A): a probe still let through");
    const providers = ok<{ providers: { harness: string; enabled?: boolean; warnings?: { code: string }[] }[] }>(await r.local.call("agent.providers", {}));
    const line = providers.providers.find((p) => p.harness === "claudeCode")!;
    expect(line.enabled).toBe(true);
    expect(line.warnings?.map((w) => w.code)).toContain("claudeCodeResiduals");
  });

  withFake("residuals_empty_no_start_warning: an empty list leaves the start's answer as it was", async () => {
    const r = await claudeServer({ steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] }, { residuals: [] });
    const answer = ok<{ sessionInfo: Session; warnings?: { code: string }[] }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", prompt: "go" }));
    expect((await settle(r, answer.sessionInfo.id)).status).toBe("idle");
    expect((answer.warnings ?? []).map((w) => w.code)).not.toContain("claudeCodeResiduals");
  });

  withFake("steer_stays_in_run: two results, one Finisher run", async () => {
    const r = await claudeServer({
      steps: [
        // A step sleeps before it emits: the steer arrives during the second one.
        { expect: "user", emit: [assistant([{ type: "text", text: "first" }])] },
        { sleep: 1500, cumulativeUsage: { inputTokens: 5, outputTokens: 1, costUsd: 0.001 } },
        { expect: "user", emit: [assistant([{ type: "text", text: "second" }])], cumulativeUsage: { inputTokens: 4, outputTokens: 2, costUsd: 0.001 } },
      ],
    });
    const s = await start(r);
    await until(() => (nodes(s.id).some((n) => n.kind === "assistantMessage") ? true : undefined));
    expect(ok<{ queued: boolean }>(await r.local.call("agent.session.steer", { sessionId: s.id, text: "also this" }))).toEqual({ queued: false });
    await settle(r, s.id);
    const ns = nodes(s.id);
    expect(new Set(ns.map((n) => n.runId)).size).toBe(1);
    expect(kinds(ns.filter((n) => n.kind !== "notice"))).toEqual(["userMessage", "assistantMessage", "userMessage", "usage", "assistantMessage", "usage"]);
    expect(runOf(s.id, ns[0]!.runId!)).toMatchObject({ status: "completed" });
    expect(observed(r.serverData, s.id)[0]!.userLines).toHaveLength(2);
  });

  // Owner decision 2026-11-13 (Decision 13): an interrupt hands the held steers back (their
  // texts in order, each with its `userMessage` node), never sent; one `agent.session.resume`
  // with the texts as its prompt sends them again.
  withFake("steer_returned_then_resent: interrupted with two held steers, handed back, resent in one resume", async () => {
    const r = await claudeServer({
      steps: [
        { expect: "user", emit: [assistant([{ type: "tool_use", id: "toolu_1", name: "Bash", input: { command: "sleep 600" } }])] },
        { sleep: 60_000 },
        { expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } },
      ],
    });
    const s = await start(r);
    await until(() => (nodes(s.id).some((n) => n.kind === "toolCall") ? true : undefined));
    ok(await r.local.call("agent.session.steer", { sessionId: s.id, text: "also this" }));
    ok(await r.local.call("agent.session.steer", { sessionId: s.id, text: "and this" }));
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    expect((await settle(r, s.id)).status).toBe("interrupted");
    const steers = nodes(s.id).filter((n) => n.kind === "userMessage" && (n.payload as { trigger?: string }).trigger === "steer");
    expect(steers).toHaveLength(2);
    expect(notices(nodes(s.id), "steerReturned")).toEqual([{ harness: "claudeCode", steers: steers.map((n) => ({ text: (n.payload as { text: string }).text, nodeId: n.id, at: n.createdAt })) }]);
    // Nothing of them reached the CLI.
    expect((observed(r.serverData, s.id).at(-1)!.userLines as { content: { text?: string }[] }[]).flatMap((l) => l.content.map((b) => b.text))).not.toContain("also this");
    // The resend: one call (the resumed CLI is a new process, which plays this script).
    writeFileSync(join(dirname(r.binary), "script.json"), JSON.stringify({ steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] }));
    const resumed = ok<{ sessionInfo: Session; runInfo?: { id: string } }>(await r.local.call("agent.session.resume", { sessionId: s.id, prompt: "also this\n\nand this" }));
    expect(resumed.runInfo?.id).toBeDefined();
    expect((await settle(r, s.id)).status).toBe("idle");
    const last = (observed(r.serverData, s.id).at(-1)!.userLines as { content: { text?: string }[] }[]).at(-1)!;
    expect(last.content.map((b) => b.text)).toContain("also this\n\nand this");
  });

  withFake("steer_returned_after_group_kill: an interrupt the CLI ignores (SIGINT too) still hands the held steer back", async () => {
    // The interrupt ends in the group kill and the runtime closes the instance before the exit
    // is seen: the close hands the steers back (review of the hand-back, S1).
    const r = await claudeServer({ onInterrupt: "ignore", onSigint: "ignore", steps: [{ expect: "user", emit: [assistant([{ type: "tool_use", id: "toolu_1", name: "Bash", input: { command: "sleep 600" } }])] }, { sleep: 60_000 }] });
    const s = await start(r);
    await until(() => (nodes(s.id).some((n) => n.kind === "toolCall") ? true : undefined));
    ok(await r.local.call("agent.session.steer", { sessionId: s.id, text: "also this" }));
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    expect((await settle(r, s.id)).status).toBe("interrupted");
    const back = await until(() => notices(nodes(s.id), "steerReturned")[0]);
    expect(back).toMatchObject({ harness: "claudeCode", steers: [{ text: "also this" }] });
    expect(notices(nodes(s.id), "steerReturned")).toHaveLength(1);
  }, 40_000);

  withFake("steer_stays_in_run: two steers in one turn run as one next turn (two results in all)", async () => {
    const r = await claudeServer({
      steps: [
        { expect: "user", emit: [assistant([{ type: "text", text: "first" }])] },
        { sleep: 1500, cumulativeUsage: { inputTokens: 5, outputTokens: 1, costUsd: 0.001 } },
        { expect: "user", emit: [assistant([{ type: "text", text: "second" }])], cumulativeUsage: { inputTokens: 4, outputTokens: 2, costUsd: 0.001 } },
      ],
    });
    const s = await start(r);
    await until(() => (nodes(s.id).some((n) => n.kind === "assistantMessage") ? true : undefined));
    ok(await r.local.call("agent.session.steer", { sessionId: s.id, text: "also this" }));
    ok(await r.local.call("agent.session.steer", { sessionId: s.id, text: "and this" }));
    await settle(r, s.id);
    // A third turn (the steers played apart) would show by now.
    await new Promise((res) => setTimeout(res, 600));
    const ns = nodes(s.id);
    expect(new Set(ns.map((n) => n.runId)).size).toBe(1);
    expect(kinds(ns.filter((n) => n.kind !== "notice"))).toEqual(["userMessage", "assistantMessage", "userMessage", "userMessage", "usage", "assistantMessage", "usage"]);
    expect(runOf(s.id, ns[0]!.runId!)).toMatchObject({ status: "completed" });
    // Both steers went as one user line, after the first turn's `result`.
    const lines = observed(r.serverData, s.id)[0]!.userLines as { content: { text: string }[] }[];
    expect(lines).toHaveLength(2);
    expect(lines[1]!.content.map((b) => b.text)).toEqual(["also this", "and this"]);
  });

  withFake("interrupt: the tool in flight gets the synthetic result; the next prompt resumes", async () => {
    const r = await claudeServer({ steps: [{ expect: "user", emit: [assistant([{ type: "tool_use", id: "toolu_9", name: "Bash", input: { command: "sleep 600" } }])] }, { sleep: 60_000 }] });
    const s = await start(r);
    await until(() => (nodes(s.id).some((n) => n.kind === "toolCall") ? true : undefined));
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    const after = await settle(r, s.id);
    expect(after.status).toBe("interrupted");
    const result = nodes(s.id).find((n) => n.kind === "toolResult");
    expect(result?.payload).toMatchObject({ ok: false, synthetic: true, code: "SESSION_INTERRUPTED" });
    // Interrupted through the request (the fake answers with its `result`), never a signal first.
    expect(observed(r.serverData, s.id)[0]!.controlRequests?.map((c) => c.subtype)).toEqual(["initialize", "get_sandbox_dialog", "interrupt"]);
    // The resumed process plays a plain turn.
    writeFileSync(join(dirname(r.binary), "script.json"), JSON.stringify({ steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] }));
    ok(await r.local.call("agent.session.resume", { sessionId: s.id }));
    ok(await r.local.call("agent.session.prompt", { sessionId: s.id, text: "again" }));
    await until(() => (nodes(s.id).filter((n) => n.kind === "usage").length === 1 ? true : undefined));
    expect((await settle(r, s.id)).status).toBe("idle");
    const runs = observed(r.serverData, s.id);
    expect(runs).toHaveLength(2);
    expect(runs[1]!.argv.find((a) => a.startsWith("--resume="))).toBeDefined();
  });

  withFake("exit_mid_turn_is_provider_exited", async () => {
    const r = await claudeServer({ steps: [{ expect: "user", emit: [delta("Partial")], crash: { signal: "KILL" } }] });
    const s = await start(r);
    const done = await settle(r, s.id);
    expect(done.status).toBe("interrupted");
    expect(errors(nodes(s.id))).toEqual([expect.objectContaining({ code: "PROVIDER_EXITED", details: { code: null, signal: "SIGKILL" } })]);
  });

  withFake("unknown_line_is_notice and unexpected_subagent_line_is_notice", async () => {
    const r = await claudeServer({ steps: [{ expect: "user", unknownLine: true, emit: [assistant([{ type: "text", text: "from a subagent" }], "toolu_parent")], cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] });
    const s = await start(r);
    expect((await settle(r, s.id)).status).toBe("idle");
    const ns = nodes(s.id);
    expect(notices(ns, "unknownEvent")).toEqual(["fake_future_type"]);
    expect(notices(ns, "unexpectedSubagent")).toEqual([{ parentToolUseId: "toolu_parent" }]);
    expect(ns.some((n) => n.kind === "assistantMessage")).toBe(false);
  });

  withFake("not_logged_in_is_provider_auth_with_fix", async () => {
    const r = await claudeServer({ auth: { loggedIn: false }, init: { apiKeySource: "none" }, initialize: { account: { tokenSource: "none", apiProvider: "firstParty" } }, steps: [{ expect: "user", notLoggedIn: true }] });
    const s = await start(r);
    expect((await settle(r, s.id)).status).toBe("interrupted");
    const ns = nodes(s.id);
    expect(errors(ns)).toEqual([expect.objectContaining({ code: "PROVIDER_AUTH", fix: "claude auth login" })]);
    // The CLI's synthetic error message is not the agent's.
    expect(ns.some((n) => n.kind === "assistantMessage")).toBe(false);
  });

  withFake("init_mismatch_stops_instance: nothing of it reaches the runtime", async () => {
    const r = await claudeServer({ init: { tools: ["Read", "Task"] }, steps: [{ expect: "user", emit: [assistant([{ type: "text", text: "never" }])] }, { sleep: 30_000 }] });
    const s = await start(r);
    expect((await settle(r, s.id)).status).toBe("interrupted");
    const ns = nodes(s.id);
    expect(kinds(ns.filter((n) => n.kind !== "notice" || notices([n], "sandbox").length === 0))).toEqual(["userMessage", "error"]);
    expect(errors(ns)[0]).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "isolation", item: "tool:Task" } });
  });

  withFake("file_tool_without_answered_approval_kills_instance: a user hook's own allow stops the session (spec §7.4, O3)", async () => {
    // A `tool_result` for `Edit` that no `can_use_tool` Finisher answered (a user's `PreToolUse`
    // hook allowed it): `notice {unapprovedTool}`, the turn failed, the process group killed.
    const r = await claudeServer({
      steps: [
        {
          expect: "user",
          emit: [assistant([{ type: "tool_use", id: "toolu_e", name: "Edit", input: { file_path: "cuts.txt", old_string: "a", new_string: "b" } }]), toolResult("toolu_e", "edited"), assistant([{ type: "text", text: "never" }])],
        },
        { sleep: 30_000 },
      ],
    }, { autoMode: false });
    const s = await start(r);
    expect((await settle(r, s.id)).status).toBe("interrupted");
    const ns = nodes(s.id);
    // Manual mode (7D Task 20, AM-4 (iii)): every routed tool's completion needs Finisher's allow.
    expect(notices(ns, "unapprovedTool")).toEqual([{ harness: "claudeCode", tool: "Edit", toolUseId: "toolu_e", why: "unapproved" }]);
    expect(errors(ns)[0]).toMatchObject({ code: "PROVIDER_PROTOCOL", details: { reason: "unapprovedTool", tool: "Edit" } });
    // Nothing after it reached the runtime, the completion included (the call gets the runtime's
    // own synthetic result for a turn that failed, never the CLI's).
    expect(JSON.stringify(ns.filter((n) => n.kind === "toolResult"))).not.toContain("edited");
    expect(JSON.stringify(ns)).not.toContain("never");
  });

  withFake("file_tool_without_answered_approval_kills_instance: a refusal (`is_error`) is no completion", async () => {
    // The CLI refused it itself (`permission_denials`): the session goes on.
    const refused = await claudeServer({ steps: [{ expect: "user", emit: [assistant([{ type: "tool_use", id: "toolu_w", name: "Write", input: { file_path: "/outside" } }]), toolResult("toolu_w", "blocked", true)], cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] });
    const s2 = await start(refused);
    expect((await settle(refused, s2.id)).status).toBe("idle");
    expect(notices(nodes(s2.id), "unapprovedTool")).toEqual([]);
  });

  withFake("fin_inside_reaches_server: the fake's shell reaches the agent listener and writes the session's root branch", async () => {
    if (!enforced()) return;
    const script = `'${FIN}' whoami > whoami.json; '${FIN}' bin add --name agentbin > bin.json`;
    const r = await claudeServer({ steps: [{ expect: "user", spawn: { argv: ["/bin/sh", "-c", script] }, cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] }, { status: withAgent(sandboxStatus().agent) });
    const s = await start(r);
    expect((await settle(r, s.id)).status).toBe("idle");
    const ws = join(r.projectDir, "workspace", s.id);
    expect(readFileSync(join(ws, "whoami.json"), "utf8")).toMatch(/"kind":"agent"/);
    expect(JSON.parse(readFileSync(join(ws, "bin.json"), "utf8"))).toHaveProperty("txId");
    expect(server!.core.store.txsOfSession(s.id).length).toBeGreaterThan(0);
  });
});

describe("registration", () => {
  withFake("registration_is_live: nothing runs at boot; the setting and detection are read per plan", async () => {
    // Off at boot: the CLI is never run (its observations would land beside it), the start is refused.
    const runs = join(tmp, "boot-observed.json");
    const binary = install({}, runs);
    let r = await claudeServer({}, { enabled: false, path: binary });
    expect(existsSync(runs)).toBe(false);
    const off = await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", prompt: "go" });
    expect(off.ok ? undefined : off.error.code).toBe("HARNESS_UNKNOWN");
    // Turned on while the server runs: the next start plans and opens, no HARNESS_UNKNOWN.
    writeFileSync(join(r.serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { enabled: true, path: binary } } }));
    const s = await start(r);
    expect((await settle(r, s.id)).status).toBe("idle");
    await server!.stop();
    rmSync(join(tmp, "server-data"), { recursive: true, force: true });
    rmSync(join(tmp, "P"), { recursive: true, force: true });
    // On but not installed: refused at planning.
    r = await claudeServer({}, { path: join(tmp, "nowhere", "claude") });
    const missing = await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", prompt: "go" });
    expect(missing.ok ? undefined : missing.error.code).toBe("HARNESS_UNKNOWN");
  });

  withFake("an open after the setting was turned off is refused", async () => {
    const failed = await openWatched({}, { enabled: false, mayFail: true });
    expect(failed.failure).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "disabled" } });
    expect(failed.spawns).toEqual([]);
  });
});

// ---- the adapter over a watched sandbox ----

const SESSION_ID = "01S0000000000000000000000A";

interface Watched {
  readonly provider: ProviderSession;
  readonly events: ProviderEvent[];
  readonly kills: { signal: string; at: number }[];
  readonly spawns: { argv: readonly string[]; opts: SpawnOptions; pid: number; at: number; exitedAt?: number }[];
  readonly serverData: string;
  readonly binary: string;
  readonly models: ClaudeModelCache;
  close(): Promise<void>;
}

/** The adapter opened over a direct-mode sandbox whose children's signals and options are recorded (and, with `keepAlive`, never delivered). */
interface WatchOptions {
  readonly keepAlive?: boolean;
  readonly interruptWaitMs?: number;
  readonly sigintGraceMs?: number;
  readonly enabled?: boolean;
  /** The role's tool allow-set (default `Read`, `Bash`). */
  readonly tools?: readonly string[];
  /** Detection's answer: signed in (default) or not. */
  readonly signedIn?: boolean;
  /** A resumed session (its provider reference set). */
  readonly resume?: boolean;
  /** Before the open (the account state, say). */
  readonly before?: (serverData: string) => void;
  /** The account the fake reports (default `ACCOUNT`). */
  readonly account?: string;
  /** Detection's account hash (its `auth status` named one). */
  readonly accountHash?: string;
  /** A kill reaches the child this much later (the launchers' SIGHUP and reap). */
  readonly killDelayMs?: number;
  readonly idleCloseMs?: number;
  readonly closeGraceMs?: number;
  readonly exitWaitMs?: number;
  readonly pidIo?: KeyFs;
  readonly processStart?: (pid: number) => string | null;
  /** The session's nodes (a resumed session's synthetic results). */
  readonly nodes?: readonly Node[];
  /** A user line's write reports an asynchronous failure (EPIPE) after its bytes were passed on. */
  readonly failUserLines?: boolean;
  /** Detection's sign-in method (default none: not a plan sign-in). */
  readonly authMethod?: string;
  /** The runtime's budget gate for the session (Decision 15). */
  readonly gate?: CallGate;
  /** How long the `initialize` answer may take. */
  readonly initializeTimeoutMs?: number;
  /**
   * The child is handed on only once its exit was seen (and 100 ms more): the CLI is gone before
   * the adapter reads a line, as on a loaded server where the adapter's steps yield to the loop.
   */
  readonly readAfterExit?: boolean;
  /** `agents.claudeCode.autoMode` (default off here: these cases test the session's mechanics in manual mode). */
  readonly autoMode?: boolean;
  /** `agents.claudeCode.bashSandbox` (default off here: no `sandbox status` spawn). */
  readonly bashSandbox?: boolean;
  /** The probe's Bash sandbox proof and the Claude settings files the session's check reads (#296). */
  readonly bashSandboxProof?: ClaudeDeps["bashSandboxProof"];
  readonly claudeSettingsFiles?: readonly string[];
  /** The applicable `tool:*` deny/ask rules (`rulesAdvisory`). */
  readonly toolRules?: number;
  /** The adapter's OS (default this host's). */
  readonly os?: NodeJS.Platform;
  /** The CLI's version (default `VERSION`). */
  readonly version?: string;
  /** Detection's Git Bash (Windows: null is none). */
  readonly gitBash?: { path: string; source: "env" | "git" } | null;
  /** Detection's resolved binary and the identity it probed (review of 014e68664). */
  readonly probed?: (binary: string) => { readonly real: string; readonly identity: { dev: number; ino: number; size: number; mtimeMs: number } };
}

/** `openWatched` whose open may fail: then its error and what was spawned. */
async function openWatched(script: Record<string, unknown>, opts: WatchOptions & { mayFail: true }): Promise<{ failure?: { code: string; details: Record<string, unknown> }; spawns: Watched["spawns"]; w?: Watched }>;
async function openWatched(script: Record<string, unknown>, opts?: WatchOptions): Promise<Watched>;
async function openWatched(script: Record<string, unknown>, opts: WatchOptions & { mayFail?: true } = {}): Promise<Watched | { failure?: { code: string; details: Record<string, unknown> }; spawns: Watched["spawns"]; w?: Watched }> {
  const binary = install(script, undefined, opts.account, opts.version);
  const serverData = join(tmp, "data");
  const projectDir = join(tmp, "P");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  mkdirSync(projectDir, { recursive: true });
  // The CLI runs on its own home (plan 7D Task 19): the test's, signed in.
  signInClaude(serverData);
  const sandboxDeps: SessionSandboxDeps = { serverData, projectDirOf: () => projectDir, finPath: "/bin/sh", localEndpoint: join(serverData, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, hostRoot: join(tmp, "hosts") };
  mkdirSync(join(tmp, "hosts"), { recursive: true });
  opts.before?.(serverData);
  const s = { id: SESSION_ID, projectId: "01P0000000000000000000000A", harness: "claudeCode", mode: "draft", role: "editor", model: "default" } as unknown as Session;
  const kills: Watched["kills"] = [];
  const spawns: Watched["spawns"] = [];
  const boxScope = await Effect.runPromise(Scope.make());
  const scope = await Effect.runPromise(Scope.make());
  cleanups.push(() => Effect.runPromise(Scope.close(boxScope, Exit.void)));
  const box = await Effect.runPromise(Scope.provide(boxScope)(openSessionSandbox(s, "claudeCode", sandboxDeps)));
  const late = (c: SandboxedChild) => (opts.readAfterExit === true ? Effect.promise(() => c.exited.then(() => new Promise((r) => setTimeout(r, 100))).then(() => c)) : Effect.succeed(c));
  const watched: SessionSandbox = {
    ...box,
    spawn: (argv, o) =>
      Effect.map(Effect.flatMap(box.spawn(argv, o), late), (child): SandboxedChild => {
        const spawn: Watched["spawns"][number] = { argv, opts: o, pid: child.pid, at: Date.now() };
        spawns.push(spawn);
        // The bytes go to the CLI, but a user line's write reports failure (the stream stays usable).
        const epipe = () => Object.assign(new Error("write EPIPE"), { code: "EPIPE" });
        const failing = (chunk: unknown, a?: unknown, b?: unknown) => {
          const done = (typeof a === "function" ? a : b) as ((e?: Error | null) => void) | undefined;
          const user = String(chunk).includes('"type":"user"');
          return child.stdin.write(chunk as string, (e) => done?.(user ? epipe() : e));
        };
        const stdin =
          opts.failUserLines === true
            ? new Proxy(child.stdin, {
                get: (t, k) => {
                  if (k === "write") return failing;
                  const v = Reflect.get(t, k, t) as unknown;
                  return typeof v === "function" ? (v as (...x: unknown[]) => unknown).bind(t) : v;
                },
              })
            : child.stdin;
        return {
          pid: child.pid,
          stdin,
          stdout: child.stdout,
          stderr: child.stderr,
          exited: child.exited.then((e) => ((spawn.exitedAt = Date.now()), e)),
          kill: (signal = "SIGTERM") => {
            kills.push({ signal, at: Date.now() });
            if (opts.keepAlive === true) return;
            if (opts.killDelayMs === undefined) child.kill(signal);
            else setTimeout(() => child.kill(signal), opts.killDelayMs).unref();
          },
        };
      }),
  };
  // No probe file there: only what the instances record answers.
  const models = new ClaudeModelCache(join(tmp, "models-only"));
  const adapter = ClaudeCodeAdapter({
    sandbox: sandboxDeps,
    sessions: { get: (id) => (id === s.id ? s : undefined) },
    models,
    interruptWaitMs: opts.interruptWaitMs ?? 300,
    sigintGraceMs: opts.sigintGraceMs ?? 300,
    ...(opts.idleCloseMs === undefined ? {} : { idleCloseMs: opts.idleCloseMs }),
    ...(opts.closeGraceMs === undefined ? {} : { closeGraceMs: opts.closeGraceMs }),
    ...(opts.exitWaitMs === undefined ? {} : { exitWaitMs: opts.exitWaitMs }),
    ...(opts.pidIo === undefined ? {} : { pidIo: opts.pidIo }),
    ...(opts.processStart === undefined ? {} : { processStart: opts.processStart }),
    ...(opts.nodes === undefined ? {} : { nodes: () => opts.nodes! }),
    enabled: () => opts.enabled ?? true,
    autoMode: () => opts.autoMode ?? false,
    bashSandbox: () => opts.bashSandbox ?? false,
    ...(opts.bashSandboxProof === undefined ? {} : { bashSandboxProof: opts.bashSandboxProof }),
    claudeSettingsFiles: () => opts.claudeSettingsFiles ?? [],
    ...(opts.toolRules === undefined ? {} : { toolRules: () => opts.toolRules! }),
    ...(opts.os === undefined ? {} : { os: opts.os }),
    ...(opts.initializeTimeoutMs === undefined ? {} : { initializeTimeoutMs: opts.initializeTimeoutMs }),
    detect: () => Effect.succeed({ path: binary, version: opts.version ?? VERSION, floor: CLAUDE_FLOOR, signedIn: opts.signedIn ?? true, ...(opts.accountHash === undefined ? {} : { accountHash: opts.accountHash }), ...(opts.authMethod === undefined ? {} : { authMethod: opts.authMethod }), ...(opts.gitBash === undefined ? {} : { gitBash: opts.gitBash }), ...(opts.probed?.(binary) ?? {}) }),
  });
  const ref = opts.resume === true ? { kind: "claudeCode", id: sessionUuid(s.id) } : null;
  const spec: SessionSpec = { sessionId: s.id, projectId: s.projectId, model: "default", role: "editor", mode: "draft", system: "You edit.", cwd: box.workspace, env: box.env, providerRef: ref, tools: opts.tools ?? ["Read", "Bash"], sandbox: watched, ...(opts.gate === undefined ? {} : { gate: opts.gate }) };
  const exit = await Effect.runPromiseExit(Scope.provide(scope)(adapter.open(spec)));
  if (Exit.isFailure(exit)) {
    await Effect.runPromise(Scope.close(scope, Exit.void));
    if (opts.mayFail !== true) throw new Error(`open failed: ${JSON.stringify(exit.cause)}`);
    const m = /"code":"([A-Z_]+)".*?"details":(\{[^{}]*\})/.exec(JSON.stringify(exit.cause));
    return { failure: { code: m?.[1] ?? "", details: m === null ? {} : (JSON.parse(m[2]!) as Record<string, unknown>) }, spawns };
  }
  const provider = exit.value;
  const events: ProviderEvent[] = [];
  const pump = Effect.runPromise(Stream.runForEach(provider.events, (b) => Effect.sync(() => events.push(b.event))));
  let closed = false;
  const close = async () => {
    if (closed) return;
    closed = true;
    await Effect.runPromise(Scope.close(scope, Exit.void));
    await Promise.race([pump, new Promise((r) => setTimeout(r, 3000))]);
  };
  cleanups.push(close);
  return { provider, events, kills, spawns, serverData, binary, models, close };
}

const run = <A>(e: Effect.Effect<A, unknown>) => Effect.runPromise(e as Effect.Effect<A>);
const waitFor = (w: Watched, type: ProviderEvent["type"]) => until(() => (w.events.some((e) => e.type === type) ? true : undefined));
const TOOL_THEN_WAIT = (over: Record<string, unknown>) => ({ ...over, steps: [{ expect: "user", emit: [assistant([{ type: "tool_use", id: "toolu_1", name: "Bash", input: { command: "sleep 600" } }])] }, { sleep: 60_000 }] });

describe("the interrupt (Decision 16)", () => {
  withFake("interrupt_order: the request, the result's wait, SIGINT, then the group kill; never SIGTERM", async () => {
    const w = await openWatched(TOOL_THEN_WAIT({ onInterrupt: "ignore", onSigint: "ignore" }), { interruptWaitMs: 400, sigintGraceMs: 300 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "toolStarted");
    const t0 = Date.now();
    await run(w.provider.interrupt());
    expect(w.kills.map((k) => k.signal)).toEqual(["SIGINT", "SIGKILL"]);
    expect(w.kills[0]!.at - t0).toBeGreaterThanOrEqual(390);
    expect(w.kills[1]!.at - w.kills[0]!.at).toBeGreaterThanOrEqual(290);
    const obs = observed(w.serverData, SESSION_ID);
    expect(obs.at(-1)!.controlRequests?.map((c) => c.subtype)).toEqual(["initialize", "interrupt"]);
    await waitFor(w, "exited");
    expect(w.events.at(-1)).toEqual({ type: "exited", code: null, signal: "SIGKILL" });
  });

  withFake("an answered interrupt sends no signal: the turn ends interrupted, never failed", async () => {
    // Verified on 2.1.321 (7D Task 0, s1b): the interrupt's own `aborted_tools` result (Decision 14).
    // Auto mode: the unprompted call is the CLI's own allow (in manual mode its group is reaped, below).
    const w = await openWatched(TOOL_THEN_WAIT({}), { interruptWaitMs: 5000, autoMode: true });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "toolStarted");
    await run(w.provider.interrupt());
    expect(w.kills).toEqual([]);
    await waitFor(w, "turnCompleted");
    expect(w.events.find((e) => e.type === "turnCompleted")).toEqual({ type: "turnCompleted", stopReason: "interrupted" });
    expect(w.events.some((e) => e.type === "turnFailed")).toBe(false);
  });

  withFake("a stray completion while an interrupt is in flight kills: the backstop is fed no interrupt flag", async () => {
    // The CLI ignores the interrupt; a hook ran the call, which finishes unmarked meanwhile.
    const go = join(tmp, "go");
    const command = `i=0; while [ ! -e '${go}' ] && [ $i -lt 600 ]; do sleep 0.05; i=$((i+1)); done; echo ran`;
    const w = await openWatched({ onInterrupt: "ignore", steps: [{ expect: "user", ask: { tool: "Bash", bash: true, toolUseId: "h1", input: { command }, hookAnswersFirst: true } }, { sleep: 60_000 }] }, { interruptWaitMs: 5000 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "request");
    const interrupted = run(w.provider.interrupt());
    await until(() => (observed(w.serverData, SESSION_ID).at(-1)?.controlRequests?.some((c) => c.subtype === "interrupt") ? true : undefined));
    writeFileSync(go, "");
    await interrupted;
    await waitFor(w, "turnFailed");
    expect(w.events).toContainEqual({ type: "notice", name: "unapprovedTool", details: { harness: "claudeCode", tool: "Bash", toolUseId: "h1", why: "notAllowed" } });
    expect(w.kills.map((k) => k.signal)).toEqual(["SIGKILL"]);
  });

  withFake("SIGINT ends a turn the request did not: no group kill", async () => {
    const w = await openWatched(TOOL_THEN_WAIT({ onInterrupt: "ignore" }), { interruptWaitMs: 300, sigintGraceMs: 5000, autoMode: true });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "toolStarted");
    await run(w.provider.interrupt());
    expect(w.kills.map((k) => k.signal)).toEqual(["SIGINT"]);
  });
});

describe("an interrupted call that was not allowed: its group is reaped (owner 2026-11-20)", () => {
  // The instance stays open after the interrupt (the runtime's own close is not modelled here),
  // so what the stopped command left in the background lives on unless the group is reaped.
  const alive = (pid: number) => {
    try {
      process.kill(pid, 0);
      return true;
    } catch {
      return false;
    }
  };
  const pids: number[] = [];
  afterEach(() => {
    for (const p of pids.splice(0)) if (alive(p)) process.kill(p, "SIGKILL");
  });
  /** A Bash call leaving a background child (its pid in `child.pid`), then running on in the foreground. */
  const spawning = (extra: Record<string, unknown> = {}) => ({
    steps: [{ expect: "user", ask: { tool: "Bash", bash: true, toolUseId: "r1", input: { command: `sleep 300 >/dev/null 2>&1 & echo $! > '${join(tmp, "child.pid")}'; sleep 300` }, ...extra } }, { sleep: 60_000 }],
  });
  const child = async () => {
    const p = join(tmp, "child.pid");
    const pid = await until(() => (existsSync(p) && /^\d+\n/.test(readFileSync(p, "utf8")) ? Number(readFileSync(p, "utf8").trim()) : undefined));
    pids.push(pid);
    return pid;
  };

  withFake("a hook ran the call, the interrupt stopped it mid-run: the background child is reaped at the turn's end, the turn not failed", async () => {
    const w = await openWatched(spawning({ hookAnswersFirst: true }), { interruptWaitMs: 5000 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    const pid = await child();
    expect(alive(pid)).toBe(true);
    await run(w.provider.interrupt());
    await waitFor(w, "turnCompleted");
    await until(() => (alive(pid) ? undefined : true), 10_000);
    expect(w.events.find((e) => e.type === "turnCompleted")).toEqual({ type: "turnCompleted", stopReason: "interrupted" });
    expect(w.events).toContainEqual({ type: "notice", name: "reapedAfterInterrupt", details: { harness: "claudeCode", toolUseId: "r1" } });
    expect(w.events.some((e) => e.type === "turnFailed" || (e.type === "notice" && e.name === "unapprovedTool"))).toBe(false);
    expect(w.kills.map((k) => k.signal)).toEqual(["SIGKILL"]);
  });

  withFake("SIGINT makes the CLI exit without a result (#395): the pending reap is acted on at the exit", async () => {
    // The request is ignored; SIGINT stops the call (its `user-rejected` result) and the CLI
    // exits 130 with no `result`, the exit-130 path (TODO(7D Task 0 Step 1)).
    const w = await openWatched({ onInterrupt: "ignore", onSigint: "exitWithoutResult", ...spawning({ hookAnswersFirst: true }) }, { interruptWaitMs: 300, sigintGraceMs: 5000 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    const pid = await child();
    await run(w.provider.interrupt());
    await waitFor(w, "exited");
    await until(() => (alive(pid) ? undefined : true), 10_000);
    // Exactly one notice, before `exited`.
    const at = w.events.map((e, i) => (e.type === "notice" && e.name === "reapedAfterInterrupt" ? i : -1)).filter((i) => i >= 0);
    expect(at).toHaveLength(1);
    expect(w.events[at[0]!]).toEqual({ type: "notice", name: "reapedAfterInterrupt", details: { harness: "claudeCode", toolUseId: "r1" } });
    expect(at[0]).toBeLessThan(w.events.findIndex((e) => e.type === "exited"));
    expect(w.events.find((e) => e.type === "exited")).toEqual({ type: "exited", code: 130, signal: null });
    expect(w.events.some((e) => e.type === "turnFailed" || (e.type === "notice" && e.name === "unapprovedTool"))).toBe(false);
    expect(w.kills.map((k) => k.signal)).toEqual(["SIGINT", "SIGKILL"]);
  });

  withFake("an allowed call stopped mid-run is not reaped: its background child lives on", async () => {
    const w = await openWatched(spawning(), { interruptWaitMs: 5000 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "request");
    const req = w.events.find((e) => e.type === "request") as { id: string };
    await run(w.provider.respond(req.id, { kind: "approval", allow: true }));
    const pid = await child();
    await run(w.provider.interrupt());
    await waitFor(w, "turnCompleted");
    await new Promise((r) => setTimeout(r, 1_000));
    expect(alive(pid)).toBe(true);
    expect(w.events.some((e) => e.type === "notice" && e.name === "reapedAfterInterrupt")).toBe(false);
    expect(w.kills).toEqual([]);
  });
});

describe("the instance", () => {
  withFake("replaced_instance_lines_dropped: a closed instance's later lines never reach the runtime", async () => {
    const w = await openWatched({ steps: [{ expect: "user", emit: [assistant([{ type: "text", text: "early" }])] }, { sleep: 800, emit: [assistant([{ type: "text", text: "late" }])] }] }, { keepAlive: true });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "message");
    // The instance closes; its process plays its turn out in the close's grace (writing "late")
    // and exits on stdin's end (the kill, were one needed, is swallowed; its sandbox stays open).
    await w.close();
    const count = w.events.length;
    await new Promise((r) => setTimeout(r, 1500));
    expect(w.events.length).toBe(count);
    expect(JSON.stringify(w.events)).toContain("early");
    expect(JSON.stringify(w.events)).not.toContain("late");
    expect(w.provider.instance).toMatch(/^[0-9A-HJKMNP-TV-Z]{26}$/);
  });

  withFake("spawn_only_through_sandbox: the gate passes, extraRead is the resolved install tree", async () => {
    // The spawn gate (scripts/check-agent-spawn.mjs) finds nothing in agent/claude/.
    const { checked, findings } = (await import(new URL("../../../scripts/check-agent-spawn.mjs", import.meta.url).href)) as { checked: (p: string) => boolean; findings: (p: string, text: string) => string[] };
    for (const f of ["adapter.ts", "session.ts", "map.ts"]) {
      const path = `apps/finisherd/src/agent/claude/${f}`;
      expect(checked(path)).toBe(true);
      expect(findings(path, readFileSync(fileURLToPath(new URL(`../src/agent/claude/${f}`, import.meta.url)), "utf8"))).toEqual([]);
    }
    const w = await openWatched({ steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] });
    expect(w.spawns).toHaveLength(1);
    expect(w.spawns[0]!.argv[0]).toBe(realpathSync(w.binary));
    // The native layout (`…/claude/versions/<v>`): its directory (any other binary is granted
    // alone, `agent-claude-install.test.ts`).
    expect(w.spawns[0]!.opts.extraRead).toEqual([dirname(realpathSync(w.binary))]);
    expect(w.spawns[0]!.opts.env).toMatchObject({ CLAUDE_CODE_DISABLE_BACKGROUND_TASKS: "1" });
    // Without its sandbox the adapter starts nothing.
    const adapter = ClaudeCodeAdapter({ sandbox: {} as SessionSandboxDeps, sessions: { get: () => undefined }, models: w.models });
    const spec = { sessionId: SESSION_ID, projectId: "p", model: "default", role: "editor", mode: "draft", system: "", cwd: tmp, env: {}, providerRef: null } as SessionSpec;
    const exit = await Effect.runPromiseExit(Effect.scoped(adapter.open(spec)));
    expect(JSON.stringify(exit)).toMatch(/SANDBOX_UNAVAILABLE/);
  });

  withFake("models recorded from initialize; a pending probe completed by the first init", async () => {
    const w = await openWatched({ steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] });
    await until(async () => ((await w.models.models(VERSION)).length > 0 ? true : undefined));
    // Under the account's keyed hash (Task 11), the one detection reports for the same label.
    const hash = accountCheck({ signedIn: true, label: ACCOUNT }, accountKey(w.serverData), null).hash;
    expect((await w.models.models(VERSION, hash)).map((m) => m.id)).toEqual(["default", "opus", "fable", "sonnet", "haiku"]);
    // The fake's `initialize` reports a sign-in: the probe sent no prompt and waits for an init.
    expect((await readProbeCache(w.serverData))[0]?.result.initPending).toBe(true);
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    await until(async () => ((await readProbeCache(w.serverData))[0]?.result.initPending === undefined ? true : undefined));
    // The gate held the instance's own events back until the init passed, then released them
    // first (the start notices, then `turnStarted`); the result's per-model split is a notice (Task 9).
    expect(w.events.map((e) => e.type)).toEqual(["notice", "notice", "turnStarted", "usage", "notice", "turnCompleted"]);
  });
});

describe("steers held host-side (Decision 13 as 7D Task 0 amended it)", () => {
  const usage = { inputTokens: 1, outputTokens: 1 };
  const lines = (w: Watched) => ((observed(w.serverData, SESSION_ID).at(-1)?.userLines ?? []) as { content: { text?: string }[] }[]).map((l) => l.content.map((b) => b.text));
  const types = (w: Watched) => w.events.map((e) => e.type);
  // Owner decision 2026-11-13 (Decision 13): held steers a turn cannot take are handed back whole.
  const returned = (w: Watched) => w.events.filter((e) => e.type === "notice" && e.name === "steerReturned").map((e) => (e as { details: unknown }).details);
  const back = (...texts: string[]) => [{ harness: "claudeCode", steers: texts.map((text) => ({ text })) }];
  const quiet = () => new Promise((r) => setTimeout(r, 400));

  withFake("a steer right after startTurn, before the turn's init, is the run's next CLI turn", async () => {
    const w = await openWatched({ steps: [{ expect: "user", cumulativeUsage: usage }, { expect: "user", emit: [assistant([{ type: "text", text: "second" }])], cumulativeUsage: usage }] });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await run(w.provider.steer({ text: "held" }));
    await waitFor(w, "turnCompleted");
    await quiet();
    expect(types(w).filter((t) => t === "turnCompleted" || t === "usage")).toEqual(["usage", "usage", "turnCompleted"]);
    expect(JSON.stringify(w.events)).toContain("second");
    expect(lines(w)).toEqual([["one"], ["held"]]);
  });

  withFake("two steers in one turn go as one user line", async () => {
    const w = await openWatched({ steps: [{ expect: "user", sleep: 500, cumulativeUsage: usage }, { expect: "user", cumulativeUsage: usage }] });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await run(w.provider.steer({ text: "a" }));
    await run(w.provider.steer({ text: "b" }));
    await waitFor(w, "turnCompleted");
    await quiet();
    expect(types(w).filter((t) => t === "turnCompleted")).toHaveLength(1);
    expect(lines(w)).toEqual([["one"], ["a", "b"]]);
  });

  withFake("a steer reaching an instance whose run ended is refused SESSION_BUSY and never written", async () => {
    const w = await openWatched({ steps: [{ expect: "user", cumulativeUsage: usage }, { expect: "user", cumulativeUsage: usage }] });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await waitFor(w, "turnCompleted");
    const exit = await Effect.runPromiseExit(w.provider.steer({ text: "late" }));
    expect(JSON.stringify(exit)).toMatch(/SESSION_BUSY.*runEnded|runEnded.*SESSION_BUSY/);
    await quiet();
    expect(lines(w)).toEqual([["one"]]);
  });

  withFake("a failed result hands the held steer back", async () => {
    const w = await openWatched({ steps: [{ expect: "user", sleep: 500, notLoggedIn: true }, { expect: "user", cumulativeUsage: usage }] });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await run(w.provider.steer({ text: "x" }));
    await waitFor(w, "turnFailed");
    await quiet();
    expect(returned(w)).toEqual(back("x"));
    // In the run: before its end.
    expect(w.events.findIndex((e) => e.type === "notice" && e.name === "steerReturned")).toBeLessThan(types(w).indexOf("turnFailed"));
    expect(lines(w)).toEqual([["one"]]);
  });

  withFake("an interrupt hands the held steers back, in order, with their nodes; nothing more is written", async () => {
    const w = await openWatched(TOOL_THEN_WAIT({}), { interruptWaitMs: 5000, autoMode: true });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "toolStarted");
    await run(w.provider.steer({ text: "x", nodeId: "01N0000000000000000000000X", at: 1_700_000_000_001 }));
    await run(w.provider.steer({ text: "y" }));
    await run(w.provider.interrupt());
    // Part B: the interrupt's aborted result ends the turn as interrupted, not failed.
    await waitFor(w, "turnCompleted");
    expect(w.events.find((e) => e.type === "turnCompleted")).toMatchObject({ stopReason: "interrupted" });
    await quiet();
    expect(returned(w)).toEqual([{ harness: "claudeCode", steers: [{ text: "x", nodeId: "01N0000000000000000000000X", at: 1_700_000_000_001 }, { text: "y" }] }]);
    expect(lines(w)).toEqual([["go"]]);
    expect(w.kills).toEqual([]);
  });

  withFake("an interrupt crossing a successful result hands the held steer back: the run ends there", async () => {
    const w = await openWatched({ onInterrupt: "ignore", steps: [{ expect: "user", sleep: 700, cumulativeUsage: usage }, { expect: "user", cumulativeUsage: usage }] }, { interruptWaitMs: 5000 });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await run(w.provider.steer({ text: "x" }));
    await run(w.provider.interrupt());
    await waitFor(w, "turnCompleted");
    await quiet();
    expect(returned(w)).toEqual(back("x"));
    expect(lines(w)).toEqual([["one"]]);
    expect(w.kills).toEqual([]);
  });

  withFake("each steer turn asks the budget gate; a refusal ends the run and hands the texts back", async () => {
    let calls = 0;
    const refuse = { code: "BUDGET_EXCEEDED", message: "over", details: { kind: "money" } } as unknown as FinError;
    const gate: CallGate = { beforeCall: () => (++calls === 2 ? { ok: false, error: refuse } : { ok: true }), release: () => undefined };
    const w = await openWatched({ steps: [{ expect: "user", sleep: 400, cumulativeUsage: usage }, { expect: "user", cumulativeUsage: usage }] }, { gate });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await run(w.provider.steer({ text: "x" }));
    await waitFor(w, "turnFailed");
    await quiet();
    expect(calls).toBe(2);
    expect(returned(w)).toEqual(back("x"));
    expect(w.events.find((e) => e.type === "turnFailed")).toMatchObject({ error: { code: "BUDGET_EXCEEDED" } });
    expect(types(w)).not.toContain("turnCompleted");
    expect(lines(w)).toEqual([["one"]]);
  });

  withFake("a process exit mid-turn hands the held steer back, before its exited", async () => {
    const w = await openWatched({ steps: [{ expect: "user", sleep: 500, crash: { code: 1 } }] });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await run(w.provider.steer({ text: "x" }));
    await waitFor(w, "exited");
    expect(returned(w)).toEqual(back("x"));
    expect(w.events.findIndex((e) => e.type === "notice" && e.name === "steerReturned")).toBeLessThan(types(w).indexOf("exited"));
    expect(lines(w)).toEqual([["one"]]);
  });

  withFake("a refused init hands the held steer back", async () => {
    const w = await openWatched({ init: { tools: ["Read", "Task"] }, steps: [{ expect: "user", cumulativeUsage: usage }] });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await run(w.provider.steer({ text: "x" }));
    await waitFor(w, "exited");
    expect(types(w)).toEqual(["notice", "turnFailed", "exited"]);
    expect(returned(w)).toEqual(back("x"));
  });

  withFake("a steer batch written at a result the CLI exits after is handed back (O1)", async () => {
    // The batch goes as the next CLI turn's line at the successful result; the CLI exits before
    // that turn's result, so the steers are handed back with the exit.
    const w = await openWatched({ steps: [{ expect: "user", sleep: 500, cumulativeUsage: usage, crash: { code: 1 } }] });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await run(w.provider.steer({ text: "x" }));
    await run(w.provider.steer({ text: "y" }));
    await waitFor(w, "exited");
    expect(returned(w)).toEqual(back("x", "y"));
    expect(types(w)).not.toContain("turnCompleted");
  });

  withFake("a steer batch whose turn ended is not handed back by the exit", async () => {
    const w = await openWatched({ steps: [{ expect: "user", sleep: 500, cumulativeUsage: usage }, { expect: "user", cumulativeUsage: usage, crash: { code: 1 } }] });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await run(w.provider.steer({ text: "x" }));
    await waitFor(w, "exited");
    expect(types(w).filter((t) => t === "turnCompleted")).toHaveLength(1);
    expect(returned(w)).toEqual([]);
    expect(lines(w)).toEqual([["one"], ["x"]]);
  });

  withFake("an interrupt answer still naming queued lines is a notice", async () => {
    const w = await openWatched(TOOL_THEN_WAIT({ interruptStillQueued: [{ uuid: "q1" }] }), { interruptWaitMs: 5000 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "toolStarted");
    await run(w.provider.interrupt());
    // Part B: the interrupt's aborted result ends the turn as interrupted, not failed.
    await waitFor(w, "turnCompleted");
    expect(w.events.find((e) => e.type === "turnCompleted")).toMatchObject({ stopReason: "interrupted" });
    expect(w.events.filter((e) => e.type === "notice" && e.name === "stillQueued")).toEqual([{ type: "notice", name: "stillQueued", details: { harness: "claudeCode", count: 1 } }]);
  });
});

describe("review of Task 7", () => {
  const TURN = { steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] };

  withFake("a claude.ai sign-in (apiKeySource none, a signed-in account) passes the gate and completes the probe", async () => {
    // As 2.1.321 reports it on a first start (7D Task 0, s1a): `initialize.account
    // {subscriptionType, apiProvider}`, no e-mail yet, `apiKeySource: "none"`.
    // Detection on the CLI's own home names the account (plan 7D Task 19).
    const w = await openWatched({ ...TURN, init: { apiKeySource: "none" }, initialize: { account: { email: "$remove" } } }, { authMethod: "claude.ai", accountHash: accountCheck({ signedIn: true, label: ACCOUNT }, Buffer.alloc(32), null).hash });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    expect(w.events.some((e) => e.type === "turnFailed")).toBe(false);
    await until(async () => ((await readProbeCache(w.serverData))[0]?.result.initPending === undefined ? true : undefined));
  });

  withFake("an ignored sign-in (signed in, initialize exactly unsigned, apiKeySource none) is refused oauth", async () => {
    // Unsigned as the probe sees it too (its one turn is the "Not logged in" one).
    const w = await openWatched({ steps: [{ expect: "user", notLoggedIn: true }], init: { apiKeySource: "none" }, initialize: { account: { tokenSource: "none", apiProvider: "firstParty" } } }, { accountHash: "0123abcd" });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "exited");
    expect(w.events.map((e) => e.type)).toEqual(["turnFailed", "exited"]);
    expect(w.events[0]).toMatchObject({ error: { code: "PROVIDER_VERSION", details: { missing: "oauth" } } });
  });

  withFake("a plan sign-in whose initialize.account names no plan is refused oauth", async () => {
    const w = await openWatched({ ...TURN, initialize: { account: { subscriptionType: "$remove" } } }, { authMethod: "claude.ai" });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "exited");
    expect(w.events.map((e) => e.type)).toEqual(["turnFailed", "exited"]);
    expect(w.events[0]).toMatchObject({ error: { code: "PROVIDER_VERSION", details: { missing: "oauth", item: "account" } } });
  });

  withFake("init_every_turn_rechecked: each turn's init passes once; a later one that differs stops the instance", async () => {
    const usage = { inputTokens: 1, outputTokens: 1 };
    const w = await openWatched({
      steps: [
        { expect: "user", cumulativeUsage: usage },
        // The user's own extensions may change between inits (plan 7D Task 19): a user MCP
        // server connecting late, its tool, another agent list. Only the stable keys must hold.
        { expect: "user", init: { agents: ["claude", "Explore", "reviewer"], mcp_servers: [{ name: "usersrv", status: "connected", source: "user" }, { name: "finisher", status: "connected", source: "sdk" }] }, cumulativeUsage: usage },
        { expect: "user", init: { output_style: "Explanatory" }, emit: [assistant([{ type: "text", text: "never" }])], cumulativeUsage: usage },
      ],
    });
    const completed = (n: number) => until(() => (w.events.filter((e) => e.type === "turnCompleted").length === n ? true : undefined));
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await completed(1);
    await run(w.provider.startTurn({ runId: "r2", text: "two" }));
    await completed(2);
    // Nothing held or released twice: each turn's events once (2.1.321 is tested: no untested notice).
    // The instance's start notices (`permissionMode`, `bashSandbox`: 7D Task 20) come first, once.
    expect(w.events.map((e) => e.type)).toEqual(["notice", "notice", "turnStarted", "usage", "notice", "turnCompleted", "turnStarted", "usage", "notice", "turnCompleted"]);
    await run(w.provider.startTurn({ runId: "r3", text: "three" }));
    await waitFor(w, "exited");
    expect(w.events.slice(10).map((e) => e.type)).toEqual(["turnStarted", "turnFailed", "exited"]);
    expect(w.events[11]).toMatchObject({ error: { code: "PROVIDER_VERSION", details: { missing: "isolation", item: "init:output_style" } } });
    expect(JSON.stringify(w.events)).not.toContain("never");
  });

  withFake("init_every_turn_rechecked: a later init naming another model is a notice, not a refusal", async () => {
    const usage = { inputTokens: 1, outputTokens: 1 };
    const w = await openWatched({ steps: [{ expect: "user", cumulativeUsage: usage }, { expect: "user", init: { model: "claude-sonnet-5-5" }, cumulativeUsage: usage }] });
    await run(w.provider.startTurn({ runId: "r1", text: "one" }));
    await waitFor(w, "turnCompleted");
    await run(w.provider.startTurn({ runId: "r2", text: "two" }));
    await until(() => (w.events.filter((e) => e.type === "turnCompleted").length === 2 ? true : undefined));
    expect(w.events.some((e) => e.type === "turnFailed")).toBe(false);
    expect(w.events.filter((e) => e.type === "notice" && e.name === "modelChanged")).toEqual([
      { type: "notice", name: "modelChanged", details: { harness: "claudeCode", from: expect.any(String), to: "claude-sonnet-5-5" } },
    ]);
  });

  withFake("an initialize that never answers fails the open closed (no sign-in or account check could run)", async () => {
    // The probe (cached per version) answered once; the instance's CLI then stays silent.
    await (await openWatched({ steps: [] })).close();
    const refused = await openWatched({ initializeSilent: true, steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] }, { mayFail: true, initializeTimeoutMs: 600 });
    expect(refused.failure).toMatchObject({ code: "PROVIDER_PROTOCOL", details: { reason: "initializeTimeout" } });
    expect(refused.spawns).toHaveLength(1);
  });

  withFake("can_use_tool is never answered on the adapter's own: it waits for the runtime's decision", async () => {
    const w = await openWatched({
      steps: [
        {
          expect: "user",
          ask: { tool: "Bash", input: { command: "ls" } },
          onAllow: [toolResult("toolu_fake_1", "ran")],
          onDeny: [toolResult("toolu_fake_1", "denied", true)],
          cumulativeUsage: { inputTokens: 1, outputTokens: 1 },
        },
      ],
    });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "request");
    const answered = () =>
      ((observed(w.serverData, SESSION_ID).at(-1) as { controlResponses?: { raw: string }[] } | undefined)?.controlResponses ?? [])
        .map((a) => JSON.parse(a.raw) as { response: { response?: { behavior?: string } } })
        .find((a) => a.response.response?.behavior !== undefined);
    // Nothing answered while the runtime has not decided (Task 8's port; Task 7's interim one denied at once).
    await new Promise((r) => setTimeout(r, 300));
    expect(answered()).toBeUndefined();
    expect(w.events.some((e) => e.type === "toolCompleted")).toBe(false);
    const req = w.events.find((e) => e.type === "request") as { id: string };
    await run(w.provider.respond(req.id, { kind: "approval", allow: false, message: "denied by the runtime" }));
    await waitFor(w, "turnCompleted");
    expect(answered()?.response.response?.behavior).toBe("deny");
    expect(w.events.filter((e) => e.type === "toolCompleted")).toEqual([{ type: "toolCompleted", providerId: "toolu_fake_1", ok: false, output: "denied" }]);
  });

  withFake("a refused init lets none of the adapter's own events through", async () => {
    // `NotATool` maps to no CLI tool: a `toolDropped` notice the gate holds.
    const w = await openWatched({ ...TURN, init: { tools: ["Read", "Task"] } }, { tools: ["Read", "Bash", "NotATool"] });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "exited");
    expect(w.events.map((e) => e.type)).toEqual(["turnFailed", "exited"]);
    expect(w.events[0]).toMatchObject({ error: { code: "PROVIDER_VERSION", details: { missing: "isolation", item: "tool:Task" } } });
  });

  withFake("account: a new session is refused while a change waits; a running session's resume is not", async () => {
    // The first session runs on ACCOUNT (recorded as the account) and leaves its transcript.
    const first = await openWatched(TURN);
    await run(first.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(first, "turnCompleted");
    await first.close();
    const recorded = new CliAccounts(first.serverData, { harness: "claudeCode" }).state().current?.hash;
    expect(recorded).toBe(accountCheck({ signedIn: true, label: ACCOUNT }, accountKey(first.serverData), null).hash);
    // The CLI is signed in to another account: the session's resume opens (the change is recorded) ...
    const resumed = await openWatched(TURN, { account: "other@example.invalid", resume: true });
    expect(resumed.spawns[0]!.argv.some((a) => a.startsWith("--resume="))).toBe(true);
    const waiting = new CliAccounts(first.serverData, { harness: "claudeCode" }).pending();
    expect(waiting).toBe(accountCheck({ signedIn: true, label: "other@example.invalid" }, accountKey(first.serverData), null).hash);
    await resumed.close();
    // ... a new session is refused until a person confirms.
    const refused = await openWatched(TURN, { account: "other@example.invalid", mayFail: true });
    expect(refused.failure).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED", details: { accountHash: waiting } });
  });

  withFake("account: a first start naming no account is refused on every OS; a running session's later process is not", async () => {
    // Plan 7D Task 19 (Decision 19 fails closed): neither detection nor the instance names the
    // account, so a new session cannot be told apart from another account's and is refused ...
    const first = await openWatched({ ...TURN, initialize: { account: { email: "$remove" } } }, { authMethod: "claude.ai", mayFail: true });
    expect(first.failure).toMatchObject({ code: "PROVIDER_AUTH", details: { reason: "noAccount" } });
    expect(first.spawns.length).toBeLessThanOrEqual(1);
    // ... while a resumed process (no new session) opens and records what it names.
    const resumed = await openWatched(TURN, { resume: true, authMethod: "claude.ai" });
    await resumed.close();
    expect(new CliAccounts(resumed.serverData, { harness: "claudeCode" }).state().current?.hash).toBe(accountCheck({ signedIn: true, label: ACCOUNT }, accountKey(resumed.serverData), null).hash);
  });

  withFake("account: naming no account, a new session is still refused while a change waits", async () => {
    let waiting = "";
    const refused = await openWatched(
      { ...TURN, initialize: { account: { email: "$remove" } } },
      {
        authMethod: "claude.ai",
        mayFail: true,
        before: (data) => {
          const accounts = new CliAccounts(data, { harness: "claudeCode" });
          accounts.observe({ signedIn: true, authMethod: "claude.ai", label: ACCOUNT }, accountKey(data));
          waiting = accounts.observe({ signedIn: true, authMethod: "claude.ai", label: "other@example.invalid" }, accountKey(data)).hash;
        },
      },
    );
    expect(refused.failure).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED", details: { accountHash: waiting } });
  });

  withFake("a closed instance gets its grace: a process that exits on stdin's end is not killed", async () => {
    const w = await openWatched(TURN);
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    await w.close();
    expect(w.kills).toEqual([]);
  });

  withFake("an interrupt after close sends nothing", async () => {
    const w = await openWatched(TOOL_THEN_WAIT({ onInterrupt: "ignore", onSigint: "ignore" }), { keepAlive: true, interruptWaitMs: 5000, exitWaitMs: 300 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "toolStarted");
    const interrupted = run(w.provider.interrupt());
    await new Promise((r) => setTimeout(r, 100));
    const t0 = Date.now();
    await w.close();
    await interrupted;
    // The wait ended with the close (no SIGINT); only the close's own kill after its grace.
    expect(w.kills.map((k) => k.signal)).toEqual(["SIGKILL"]);
    expect(Date.now() - t0).toBeLessThan(4000);
  });
});

describe("review of Task 10", () => {
  const TURN = { steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] };
  /** A turn, then a process that does not notice stdin's end for a minute (the close's grace runs out). */
  const TURN_THEN_DEAF = { steps: [...TURN.steps, { sleep: 60_000 }] };
  const turns = (w: Watched) => w.events.filter((e) => e.type === "turnCompleted").length;
  const killGroup = (pid: number) => {
    try {
      process.kill(-pid, "SIGKILL");
    } catch {
      // Gone.
    }
  };

  withFake("a process that cannot be recorded in provider.pid is killed and the open fails", async () => {
    // An injected write failure: the record's path is a directory the rename cannot replace.
    const failed = await openWatched(TURN, { mayFail: true, before: (serverData) => mkdirSync(join(serverData, "agents", SESSION_ID, PROVIDER_PID, "x"), { recursive: true }) });
    expect(failed.failure).toMatchObject({ code: "INTERNAL", details: { harness: "claudeCode", reason: "processNotRecorded" } });
    expect(failed.spawns).toHaveLength(1);
    const pid = failed.spawns[0]!.pid;
    // No process left: the group was killed and its exit awaited before the failure.
    expect(failed.spawns[0]!.exitedAt).toBeDefined();
    expect(processStart(pid)).toBeNull();
  });

  /** A file layer whose writes take at most `limit` bytes per call. */
  const shortWrites = (limit: number): KeyFs => ({ ...fs, writeSync: (fd, data) => fs.writeSync(fd, data, 0, Math.min(limit, data.byteLength)) });

  withFake("second review: a short write of provider.pid is completed; one that writes nothing kills the process and fails the open", async () => {
    const w = await openWatched(TURN, { pidIo: shortWrites(10) });
    const rec = JSON.parse(readFileSync(join(w.serverData, "agents", SESSION_ID, PROVIDER_PID), "utf8")) as { processes: { pid: number }[] };
    expect(rec.processes.map((p) => p.pid)).toEqual([w.spawns[0]!.pid]);
    await w.close();
    const failed = await openWatched(TURN, { mayFail: true, pidIo: shortWrites(0) });
    expect(failed.failure).toMatchObject({ code: "INTERNAL", details: { reason: "processNotRecorded" } });
    expect(failed.spawns).toHaveLength(1);
    expect(failed.spawns[0]!.exitedAt).toBeDefined();
    expect(processStart(failed.spawns[0]!.pid)).toBeNull();
  });

  withFake("second review: a note whose line never reached the CLI is not marked told, and the next resume tells it", async () => {
    const n = (seq: number, kind: string, extra: Record<string, unknown>) => ({ id: `n${seq}`, sessionId: SESSION_ID, runId: "r", seq, kind, createdAt: seq, ...extra }) as unknown as Node;
    const ns = [n(1, "toolCall", { providerId: "toolu_X", callId: "c1", payload: { tool: "Bash", input: {} } }), n(2, "toolResult", { callId: "c1", payload: { ok: false, code: "SESSION_INTERRUPTED", reason: "serverRestart", synthetic: true } })];
    const told = (w: Watched) => w.events.filter((e) => e.type === "notice" && e.name === "interruptedDelivered");
    const first = await openWatched(TURN);
    await run(first.provider.startTurn({ runId: "r0", text: "go" }));
    await waitFor(first, "turnCompleted");
    await first.close();
    // The write reports an asynchronous failure (EPIPE): no delivery is recorded, though the
    // turn ran (the gate opened, so a delivery notice would have reached the runtime).
    const broken = await openWatched(TURN, { resume: true, nodes: ns, failUserLines: true, closeGraceMs: 200 });
    await run(broken.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(broken, "turnCompleted");
    await new Promise((r) => setTimeout(r, 200));
    expect(told(broken)).toEqual([]);
    await broken.close();
    // The crash's recovery resumes again from the same nodes: the note is sent, and now told.
    const resumed = await openWatched(TURN, { resume: true, nodes: ns });
    await run(resumed.provider.startTurn({ runId: "r2", text: "again" }));
    await until(() => (told(resumed).length === 1 ? true : undefined));
    expect(told(resumed)[0]).toMatchObject({ details: { toolUseIds: ["toolu_X"] } });
    const lines = observed(resumed.serverData, SESSION_ID).at(-1)!.userLines as { content: { text?: string }[] }[];
    expect(lines[0]!.content.map((b) => b.text ?? "").join("\n")).toContain("toolu_X (Bash): SESSION_INTERRUPTED");
  });

  withFake("a lost transcript is refused as such when the CLI is gone before its lines are read", async () => {
    // A resume the CLI cannot find exits at once (Task 0) with its `No conversation found`
    // result; here the adapter reads only after that exit was seen. Node drains a child's stdout
    // nobody listens to at its exit (`child_process` `flushStdio`), so unless the sandbox keeps
    // the lines from the spawn on, the result is lost and the open reads as an exit, not as a
    // lost transcript (the `agent-claude-resume` flake under load).
    const failed = await openWatched(TURN, { mayFail: true, resume: true, readAfterExit: true });
    expect(failed.failure).toMatchObject({ code: "PROVIDER_EXITED", details: { reason: "transcriptLost", detail: expect.stringContaining("No conversation found") } });
  });

  withFake("third review: a process whose start time cannot be read is killed and the open fails", async () => {
    const failed = await openWatched(TURN, { mayFail: true, processStart: () => null });
    expect(failed.failure).toMatchObject({ code: "INTERNAL", details: { reason: "processNotRecorded" } });
    expect(failed.spawns).toHaveLength(1);
    expect(failed.spawns[0]!.exitedAt).toBeDefined();
    expect(processStart(failed.spawns[0]!.pid)).toBeNull();
  });

  withFake("third review: no process starts beside a recorded one still alive; each result's baseline is recorded", async () => {
    const sleeper = spawn("sleep", ["60"], { detached: true, stdio: "ignore" });
    sleeper.unref();
    try {
      const refused = await openWatched(TURN, {
        mayFail: true,
        resume: true,
        before: (serverData) => {
          const dir = join(serverData, "agents", SESSION_ID);
          mkdirSync(dir, { recursive: true });
          writeFileSync(join(dir, PROVIDER_PID), JSON.stringify({ v: 1, processes: [{ instance: "01OLD", pid: sleeper.pid, start: processStart(sleeper.pid!) }] }));
        },
      });
      expect(refused.failure).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "previousProcessAlive" } });
      expect(refused.spawns).toEqual([]);
    } finally {
      sleeper.kill("SIGKILL");
    }
    await until(() => (processStart(sleeper.pid!) === null ? true : undefined));
    const w = await openWatched({ steps: [{ expect: "user", cumulativeUsage: { inputTokens: 3, outputTokens: 1, costUsd: 0.002 } }, { sleep: 60_000 }] });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    const rec = JSON.parse(readFileSync(join(w.serverData, "agents", SESSION_ID, PROVIDER_PID), "utf8")) as { processes: { pid: number; baseline?: { cli: { costMicros: number; input: number } } }[] };
    expect(rec.processes.find((p) => p.pid === w.spawns[0]!.pid)?.baseline?.cli).toMatchObject({ input: 3, costMicros: 2_000 });
    try {
      process.kill(-w.spawns[0]!.pid, "SIGKILL");
    } catch {
      // Gone.
    }
  });

  withFake("the lazy resume starts only once the idle-closed process has exited", async () => {
    // The kill reaches the process 1.5 s after it is asked for (the launchers' SIGHUP, then the reap).
    const w = await openWatched(TURN_THEN_DEAF, { idleCloseMs: 200, closeGraceMs: 100, killDelayMs: 1500, exitWaitMs: 5000 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    await until(() => (w.kills.length === 1 ? true : undefined));
    expect(w.kills[0]!.signal).toBe("SIGKILL");
    await run(w.provider.startTurn({ runId: "r2", text: "again" }));
    expect(w.spawns).toHaveLength(2);
    expect(w.spawns[1]!.argv.some((a) => a.startsWith("--resume="))).toBe(true);
    // Never two processes on one transcript: the first one's exit came before the second spawn.
    expect(w.spawns[0]!.exitedAt).toBeDefined();
    expect(w.spawns[1]!.at).toBeGreaterThanOrEqual(w.spawns[0]!.exitedAt!);
    await until(() => (turns(w) === 2 ? true : undefined));
    killGroup(w.spawns[1]!.pid);
  });

  withFake("a closed process that never exits fails the reopen instead of overlapping it", async () => {
    const w = await openWatched(TURN_THEN_DEAF, { idleCloseMs: 200, closeGraceMs: 100, keepAlive: true, exitWaitMs: 300 });
    const pid = () => w.spawns[0]!.pid;
    try {
      await run(w.provider.startTurn({ runId: "r1", text: "go" }));
      await waitFor(w, "turnCompleted");
      await until(() => (w.kills.length === 1 ? true : undefined));
      const reopened = await Effect.runPromiseExit(w.provider.startTurn({ runId: "r2", text: "again" }));
      expect(Exit.isFailure(reopened)).toBe(true);
      expect(JSON.stringify(reopened)).toContain("previousProcessAlive");
      expect(w.spawns).toHaveLength(1);
      expect(processStart(pid())).not.toBeNull();
    } finally {
      killGroup(pid());
    }
    // Gone at last: the next turn resumes.
    await until(async () => (Exit.isSuccess(await Effect.runPromiseExit(w.provider.startTurn({ runId: "r3", text: "now" }))) ? true : undefined));
    expect(w.spawns).toHaveLength(2);
    await until(() => (turns(w) === 2 ? true : undefined));
    killGroup(w.spawns[1]!.pid);
  });
});

describe("auto mode's start notices and Windows' Git Bash (7D Task 20)", () => {
  const oneTurn = { steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] };
  const named = (w: Watched, name: string) => w.events.flatMap((e) => (e.type === "notice" && e.name === name ? [e.details] : []));

  withFake("permission_mode_notice_per_instance: each instance says which regime decides its calls", async () => {
    for (const autoMode of [true, false]) {
      const w = await openWatched(oneTurn, { autoMode });
      await run(w.provider.startTurn({ runId: "r1", text: "go" }));
      await waitFor(w, "turnCompleted");
      expect(named(w, "permissionMode")).toEqual([{ harness: "claudeCode", permissionMode: autoMode ? "auto" : "manual" }]);
      expect(w.spawns.at(-1)!.argv).toContain(autoMode ? "auto" : "manual");
      await w.close();
    }
  });

  withFake("bash_sandbox_notice_per_instance: the sandbox starts here (sandbox status) but is unproven: unavailable, with the residual", async () => {
    const w = await openWatched(oneTurn, { autoMode: true, bashSandbox: true, version: SANDBOX_STATUS_SINCE });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    expect(named(w, "bashSandbox")).toEqual([{ harness: "claudeCode", state: "unavailable", reason: "unproven", unconfined: true, residual: "am-qb-bash-unconfined" }]);
    // The keys are written (the CLI's own sandbox confines where it starts), escape off.
    const settings = JSON.parse(readFileSync(w.spawns.at(-1)!.argv[w.spawns.at(-1)!.argv.indexOf("--settings") + 1]!, "utf8")) as { sandbox?: Record<string, unknown> };
    expect(settings.sandbox).toMatchObject({ enabled: true, allowUnsandboxedCommands: false, autoAllowBashIfSandboxed: false });
    expect((await readProbeCache(w.serverData))[0]?.result.bashSandbox).toEqual({ enabled: true });
  });

  withFake("bash_sandbox_start_error: dependencies missing on this host: no keys, unavailable with the CLI's reason", async () => {
    const w = await openWatched({ ...oneTurn, bashSandbox: "missingDeps" }, { autoMode: true, bashSandbox: true, version: SANDBOX_STATUS_SINCE });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    expect(named(w, "bashSandbox")).toEqual([expect.objectContaining({ state: "unavailable", reason: "notStarting", detail: expect.stringMatching(/dependencies are missing/) })]);
    const argv = w.spawns.at(-1)!.argv;
    expect(JSON.parse(readFileSync(argv[argv.indexOf("--settings") + 1]!, "utf8")).sandbox).toBeUndefined();
  });

  withFake("bash_sandbox_session_check (#296 Q3, Q6): proved, but the user's settings loosened it: not on, setting and file named", async () => {
    const restrictions = { fs_allow_write: [], unix_sockets: [], allow_all_unix_sockets: false, network_allowed_domains: ["example.com"] };
    const sandboxDialog = { enabled: true, mode: "regular", unsandboxed_fallback: false, excluded_commands: ["docker"], policy_origins: [], restrictions };
    const file = join(tmp, "user-settings.json");
    writeFileSync(file, JSON.stringify({ sandbox: { excludedCommands: ["docker"] } }));
    const w = await openWatched({ ...oneTurn, sandboxDialog }, { autoMode: true, bashSandbox: true, version: SANDBOX_STATUS_SINCE, bashSandboxProof: async () => "pass", claudeSettingsFiles: [file] });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    const loosened = [{ setting: "sandbox.excludedCommands", values: ["docker"], from: [file] }];
    expect(named(w, "bashSandbox")).toEqual([expect.objectContaining({ state: "unavailable", reason: "loosened", loosened, sites: ["example.com"], unconfined: true })]);
  });

  withFake("read_denies_wired (#189): an unconfined session's settings deny server data, its own folders the holes; both reach its own check", async () => {
    const restrictions = { fs_allow_write: [], unix_sockets: [], allow_all_unix_sockets: false, network_allowed_domains: [] };
    const dialog = (r: Record<string, unknown>) => ({ enabled: true, mode: "regular", unsandboxed_fallback: false, excluded_commands: [], policy_origins: [], restrictions: { ...restrictions, ...r } });
    const open = (r: Record<string, unknown>) => openWatched({ ...oneTurn, sandboxDialog: dialog(r) }, { autoMode: true, bashSandbox: true, version: SANDBOX_STATUS_SINCE, bashSandboxProof: async () => "pass" });
    const turn = async (w: Watched) => {
      await run(w.provider.startTurn({ runId: "r1", text: "go" })).then(() => waitFor(w, "turnCompleted"));
      const argv = w.spawns.at(-1)!.argv;
      return JSON.parse(readFileSync(argv[argv.indexOf("--settings") + 1]!, "utf8")) as { permissions: { deny?: string[] }; sandbox?: { filesystem?: { allowRead: string[] } } };
    };
    const data = (mkdirSync(join(tmp, "data"), { recursive: true }), realpathSync(join(tmp, "data")));
    // 1. Server data denied in full; the session's own folders (its credential, its CLI temporary directory) the holes; on.
    const w = await open({}), s = await turn(w);
    expect(s.permissions.deny).toEqual(expect.arrayContaining([`Read(/${data})`, `Read(/${data}/**)`]));
    // Its CLI temporary directory outside server data (#189): read and written, its parent the shell's denyRead, no Read rule.
    const [own, holes] = [realpathSync(String(w.spawns.at(-1)!.opts.env?.CLAUDE_CODE_TMPDIR)), s.sandbox?.filesystem?.allowRead ?? []];
    expect([holes.includes(own), holes.some((h) => h.startsWith(join(data, "agents")) && h.endsWith("/credential.json"))]).toEqual([true, true]);
    expect([own.startsWith(data), holes.includes(data), s.permissions.deny!.some((r) => r.includes(basename(dirname(own))))]).toEqual([false, false, false]);
    expect(s.sandbox?.filesystem).toMatchObject({ denyRead: expect.arrayContaining([dirname(own)]), allowWrite: expect.arrayContaining([own]) });
    expect(named(w, "bashSandbox")).toEqual([expect.objectContaining({ state: "on", unconfined: false })]);
    await w.close();
    // 2. Holes and rules reach the check: exactly the holes loosen nothing, another is loosened, an ignored rule is read open.
    const checks: [Record<string, unknown>, Record<string, unknown>][] = [
      [{ fs_allow_read: holes }, { state: "on" }],
      [{ fs_allow_read: [...holes, "/u/.ssh"] }, { state: "unavailable", reason: "loosened", unconfined: true }],
      [{ ignored_glob_patterns: [`${data}/**`] }, { state: "unavailable", reason: "readOpen", unconfined: true }],
    ];
    for (const [r, want] of checks) {
      const v = await open(r);
      await turn(v).then(() => expect(named(v, "bashSandbox")).toEqual([expect.objectContaining(want)]));
      await v.close();
    }
  });

  withFake("bash_sandbox_status_skipped_before_2_1_321 (review S5): no keys, unavailable, the reason named", async () => {
    const w = await openWatched(oneTurn, { autoMode: true, bashSandbox: true, version: "2.1.320" });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    expect(named(w, "bashSandbox")).toEqual([expect.objectContaining({ state: "unavailable", reason: "notStarting", detail: "noStatusCommand" })]);
    const argv = w.spawns.at(-1)!.argv;
    expect(JSON.parse(readFileSync(argv[argv.indexOf("--settings") + 1]!, "utf8")).sandbox).toBeUndefined();
  });

  withFake("rules_advisory_notice_once: in auto mode tool rules apply only to escalated calls", async () => {
    const w = await openWatched({ steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }, { expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] }, { autoMode: true, toolRules: 2 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    expect(named(w, "rulesAdvisory")).toEqual([{ harness: "claudeCode", count: 2, message: "in auto mode, tool rules apply only to calls Claude Code escalates" }]);
    await w.close();
    const manual = await openWatched(oneTurn, { autoMode: false, toolRules: 2 });
    await run(manual.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(manual, "turnCompleted");
    expect(named(manual, "rulesAdvisory")).toEqual([]);
  });

  withFake("frames_withheld_per_instance (#365): settings.json withholds frames: Read of images denied, the note, the notice", async () => {
    // One server folder for both: each writes its own settings.json.
    const frames = (send: boolean) => (d: string) => writeFileSync(join(d, "settings.json"), JSON.stringify({ agents: { frames: { send } } }));
    for (const withheld of [true, false]) {
      let serverData = "";
      const w = await openWatched(oneTurn, { autoMode: true, before: (d) => ((serverData = d), frames(!withheld)(d)) });
      await run(w.provider.startTurn({ runId: "r1", text: "go" }));
      await waitFor(w, "turnCompleted");
      const argv = w.spawns.at(-1)!.argv;
      const deny = (JSON.parse(readFileSync(argv[argv.indexOf("--settings") + 1]!, "utf8")) as { permissions: { deny?: string[] } }).permissions.deny;
      const role = readFileSync(argv[argv.indexOf("--append-system-prompt-file") + 1]!, "utf8");
      expect(named(w, "framesWithheld")).toEqual(withheld ? [{ harness: "claudeCode", reason: "off" }] : []);
      expect(role.endsWith(FRAMES_CLI_NOTE)).toBe(withheld);
      // Frames sent: no image rule; the read denies of the unconfined CLI (#189) may be there.
      if (!withheld) expect((deny ?? []).filter((r) => r.endsWith(".png)"))).toEqual([]);
      else {
        // The CLI runs in the session workspace (its cwd): all of `workspace/`, and the resolved `shared/`.
        const ws = String(w.spawns.at(-1)!.opts.cwd);
        expect(deny).toContain(`Read(/${dirname(ws)}/**/*.png)`);
        expect(deny).toContain(`Read(/${join(dirname(ws), "shared")}/**/*.png)`);
        // And the server's held-frames root, where a withheld project's looks go (#365, 2026-11-26).
        expect(deny).toContain(`Read(/${join(serverData, "media", "held-frames")}/**/*.png)`);
      }
      await w.close();
    }
  });

  withFake("windows_session_refused_without_git_bash: no process starts, the fix names Git for Windows", async () => {
    const got = await openWatched(oneTurn, { os: "win32", gitBash: null, mayFail: true });
    expect(got.failure).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "gitBashMissing" } });
    expect(got.spawns).toHaveLength(0);
  });
});

describe("the launch runs what detection probed (#874, review of 014e68664)", () => {
  const oneTurn = { steps: [{ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] };

  withFake("launch_runs_the_probed_realpath: the same file starts; a changed identity is refused before any spawn", async () => {
    const probed = (shift: number) => (binary: string) => {
      const real = realpathSync(binary);
      const st = statSync(real);
      return { real, identity: { dev: st.dev, ino: st.ino, size: st.size, mtimeMs: st.mtimeMs - shift } };
    };
    const w = await openWatched(oneTurn, { probed: probed(0) });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, "turnCompleted");
    expect(w.spawns.at(-1)!.argv[0]).toBe(realpathSync(w.binary));
    await w.close();
    // Swapped or updated since the probe: refused, nothing started.
    const changed = await openWatched(oneTurn, { probed: probed(1000), mayFail: true });
    expect("failure" in changed ? changed.failure : undefined).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "binaryChanged" } });
    expect(changed.spawns).toEqual([]);
  });
});
