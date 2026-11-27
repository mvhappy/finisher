// Codex's notifications as `ProviderEvent`s (plan 7E Task 10, Decision 14): `codex/map.ts` over
// the protocol fixtures (Task 0's capture and Task 3's hand-written messages) and single
// notifications decoded with the generated schemas, every event checked against the contract.
import { readFileSync } from "node:fs";
import { FinError, ProviderEvent } from "@finisher/contracts";
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import { CodexUsage } from "../src/agent/codex/usage.ts";
import { CodexMapper, COMMAND_OUTPUT_MAX, GUARDIAN_REASON_MAX, SIGNIN_FIX, turnEnd, turnError } from "../src/agent/codex/map.ts";
import { decodeIncoming, decodeNotification, type ServerNotification } from "../src/agent/codex/rpc.ts";

const decodeEvent = Schema.decodeUnknownSync(ProviderEvent);
const T = "01a1d879-9522-7233-8cfb-c561a1b84de0";
const U = "01a1d879-95aa-7233-8cfb-c561a1b84de1";

function note(method: string, params: Record<string, unknown>): ServerNotification {
  const n = decodeNotification(method, params);
  if (n instanceof FinError) throw new Error(`bad notification ${method}: ${n.message}`);
  return n;
}
const item = (kind: "started" | "completed", it: Record<string, unknown>) =>
  note(`item/${kind}`, { item: it, threadId: T, turnId: U, ...(kind === "started" ? { startedAtMs: 1 } : { completedAtMs: 2 }) });

/** What `m` makes of `ns`, each event valid under the contract; the kills apart. */
function all(m: CodexMapper, ns: readonly ServerNotification[]) {
  const events: ProviderEvent[] = [];
  const kills: FinError[] = [];
  for (const n of ns) {
    const r = m.map(n);
    for (const e of r.events) expect(() => decodeEvent(e)).not.toThrow();
    events.push(...r.events);
    if (r.kill !== undefined) kills.push(r.kill);
  }
  return { events, kills };
}

const fixtureNotes = (name: string): ServerNotification[] =>
  readFileSync(new URL(`./fixtures/codex/${name}`, import.meta.url), "utf8")
    .split("\n")
    .filter((l) => l.trim() !== "")
    .map((raw) => decodeIncoming(raw))
    .flatMap((m) => (!(m instanceof FinError) && m.kind === "notification" ? [m.notification] : []));

const usage = (total: Record<string, number>, last: Record<string, number> = total) => {
  const b = (x: Record<string, number>) => ({ inputTokens: 0, cachedInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0, totalTokens: 0, ...x });
  return note("thread/tokenUsage/updated", { threadId: T, turnId: U, tokenUsage: { total: b(total), last: b(last), modelContextWindow: 272000 } });
};

describe("the fixtures", () => {
  test("every captured and hand-written notification maps to contract events without a throw", () => {
    const m = new CodexMapper();
    const ns = [...fixtureNotes("captured-0.167.0.jsonl"), ...fixtureNotes("messages.jsonl")];
    expect(ns.length).toBeGreaterThan(40);
    const { events } = all(m, ns);
    // `remoteControl/status/changed` names the host: it never becomes an event (Task 0).
    expect(JSON.stringify(events)).not.toMatch(/serverName|installationId/);
  });
});

describe("prompt_to_nodes: the turn's content", () => {
  test("deltas are streamed; completed items become a message, reasoning and a patch tool pair", () => {
    const m = new CodexMapper();
    const { events, kills } = all(m, [
      note("item/reasoning/summaryTextDelta", { delta: "Look", itemId: "r1", summaryIndex: 0, threadId: T, turnId: U }),
      item("completed", { type: "reasoning", id: "r1", summary: ["Look first.", "Then act."], content: [] }),
      note("item/agentMessage/delta", { delta: "Hel", itemId: "m1", threadId: T, turnId: U }),
      item("completed", { type: "agentMessage", id: "m1", text: "Hello" }),
      item("started", { type: "fileChange", id: "fc_1", status: "inProgress", changes: [{ path: "notes.txt", kind: { type: "add" }, diff: "x\n" }] }),
      note("item/fileChange/outputDelta", { delta: "applied", itemId: "fc_1", threadId: T, turnId: U }),
      item("completed", { type: "fileChange", id: "fc_1", status: "declined", changes: [{ path: "notes.txt", kind: { type: "add" }, diff: "x\n" }] }),
      item("completed", { type: "userMessage", id: "u1", content: [{ type: "text", text: "go" }] }),
    ]);
    expect(kills).toEqual([]);
    expect(events).toEqual([
      { type: "reasoningDelta", text: "Look" },
      { type: "reasoning", summary: "Look first.\n\nThen act." },
      { type: "messageDelta", text: "Hel" },
      { type: "message", role: "assistant", blocks: [{ type: "text", text: "Hello" }] },
      { type: "toolStarted", providerId: "fc_1", tool: "apply_patch", input: { changes: [{ path: "notes.txt", kind: { type: "add" }, diff: "x\n" }] } },
      { type: "toolOutputDelta", providerId: "fc_1", text: "applied" },
      { type: "toolCompleted", providerId: "fc_1", ok: false, output: { status: "declined" } },
    ]);
  });

  test("raw reasoning content is kept where Codex emits it; an empty message is nothing", () => {
    const { events } = all(new CodexMapper(), [item("completed", { type: "reasoning", id: "r2", summary: [], content: ["raw one", "raw two"] }), item("completed", { type: "agentMessage", id: "m2", text: "" })]);
    expect(events).toEqual([{ type: "reasoning", text: "raw one\nraw two" }]);
  });

  test("a web search is a tool pair; a completed item without its start still pairs", () => {
    const { events } = all(new CodexMapper(), [item("started", { type: "webSearch", id: "ws1", query: "fin docs" }), item("completed", { type: "webSearch", id: "ws1", query: "fin docs" }), item("completed", { type: "webSearch", id: "ws2", query: "late" })]);
    expect(events).toEqual([
      { type: "toolStarted", providerId: "ws1", tool: "WebSearch", input: { query: "fin docs" } },
      { type: "toolCompleted", providerId: "ws1", ok: true, output: { query: "fin docs" } },
      { type: "toolStarted", providerId: "ws2", tool: "WebSearch", input: { query: "late" } },
      { type: "toolCompleted", providerId: "ws2", ok: true, output: { query: "late" } },
    ]);
  });

  test("plans and compaction", () => {
    const { events } = all(new CodexMapper(), [
      note("turn/plan/updated", { threadId: T, turnId: U, explanation: null, plan: [{ step: "cut", status: "completed" }, { step: "mix", status: "inProgress" }, { step: "grade", status: "someFutureStatus" }] }),
      item("completed", { type: "plan", id: "p1", text: "1. cut" }),
      item("completed", { type: "contextCompaction", id: "c1" }),
      note("thread/compacted", { threadId: T, turnId: U }),
    ]);
    expect(events).toEqual([
      { type: "plan", steps: [{ text: "cut", status: "completed" }, { text: "mix", status: "inProgress" }, { text: "grade", status: "pending" }] },
      { type: "plan", steps: [{ text: "1. cut", status: "pending" }] },
      // One compaction, however Codex announces it.
      { type: "notice", name: "compacted", details: { harness: "codex" } },
    ]);
  });

  // Decision 14 as amended (owner, 2026-11-14): the user's own extensions are legitimate.
  test("user_mcp_tool_call_is_a_tool_pair and hook_prompt_is_a_notice: never a kill", () => {
    const { events, kills } = all(new CodexMapper(), [
      item("started", { type: "mcpToolCall", id: "mcp1", server: "docs", tool: "search", arguments: { q: "x" }, status: "inProgress" }),
      item("completed", { type: "mcpToolCall", id: "mcp1", server: "docs", tool: "search", arguments: { q: "x" }, status: "failed", error: { message: "no" } }),
      item("completed", { type: "hookPrompt", id: "h1", fragments: [] }),
      note("hook/started", { threadId: T }),
      note("mcpServer/startupStatus/updated", { threadId: T, name: "docs", status: "ready", error: null }),
    ]);
    expect(kills).toEqual([]);
    expect(events).toEqual([
      { type: "toolStarted", providerId: "mcp1", tool: "mcp:docs/search", input: { q: "x" } },
      { type: "toolCompleted", providerId: "mcp1", ok: false, output: { error: { message: "no" } } },
      { type: "notice", name: "hook", details: "hookPrompt" },
      { type: "notice", name: "hook", details: "hook/started" },
      { type: "notice", name: "mcpServer", details: { method: "mcpServer/startupStatus/updated", name: "docs", status: "ready" } },
    ]);
  });
});

describe("usage (Task 13's `usage.ts` through the mapper)", () => {
  test("each update is the delta of total over the instance's last total; cached input is cacheRead", () => {
    const m = new CodexMapper(new CodexUsage({ cost: () => ({}) }));
    const { events } = all(m, [usage({ inputTokens: 1200, cachedInputTokens: 400, outputTokens: 80, reasoningOutputTokens: 16 }), usage({ inputTokens: 1500, cachedInputTokens: 400, outputTokens: 100, reasoningOutputTokens: 16 }), usage({ inputTokens: 1500, cachedInputTokens: 400, outputTokens: 100, reasoningOutputTokens: 16 })]);
    expect(events).toEqual([
      { type: "usage", input: 800, output: 80, cacheRead: 400, cacheWrite: 0, reasoning: 16 },
      { type: "usage", input: 300, output: 20, cacheRead: 0, cacheWrite: 0, reasoning: 0 },
    ]);
  });
});

describe("notices", () => {
  test("retry_is_notice: error {willRetry: true} is a retry notice (401 as PROVIDER_AUTH); the final error is the turn's", () => {
    const err = (willRetry: boolean, info: unknown) => note("error", { error: { message: "Reconnecting... 1/5", codexErrorInfo: info }, threadId: T, turnId: U, willRetry });
    const m = new CodexMapper();
    const { events } = all(m, [err(true, { responseStreamDisconnected: { httpStatusCode: 401 } }), err(true, "serverOverloaded"), err(false, "other")]);
    expect(events).toEqual([
      { type: "notice", name: "retry", details: { attempt: 1, code: "PROVIDER_AUTH" } },
      { type: "notice", name: "retry", details: { attempt: 2, code: "PROVIDER_OVERLOADED" } },
    ]);
    m.turnEnded();
    expect(all(m, [err(true, "rateLimitExceeded")]).events).toEqual([{ type: "notice", name: "retry", details: { attempt: 1, code: "PROVIDER_RATE_LIMITED" } }]);
  });

  test("warnings, config warnings, deprecations and reroutes are notices", () => {
    const { events } = all(new CodexMapper(), [
      note("warning", { threadId: T, message: "Code Mode is unavailable because code-mode host is disabled" }),
      note("configWarning", { summary: "Project-local config is disabled", details: null }),
      note("deprecationNotice", { summary: "old flag", details: null }),
      note("model/rerouted", { threadId: T, turnId: U, fromModel: "a", toModel: "b", reason: "highRiskCyberActivity" }),
    ]);
    expect(events.map((e) => (e.type === "notice" ? e.name : e.type))).toEqual(["warning", "configWarning", "deprecation", "modelRerouted"]);
    expect(events[3]).toEqual({ type: "notice", name: "modelRerouted", details: { from: "a", to: "b", reason: "highRiskCyberActivity" } });
  });

  test("unknown_notification_is_notice: once per name; known housekeeping is silent", () => {
    const m = new CodexMapper();
    const { events } = all(m, [
      note("fake/unknownNotification", { threadId: T }),
      note("fake/unknownNotification", { threadId: T }),
      note("remoteControl/status/changed", { status: "disabled", serverName: "host", installationId: "i", environmentId: null }),
      note("thread/status/changed", { threadId: T, status: { type: "idle" } }),
      note("thread/section/changed", { threadId: T, sectionId: null }),
      note("turn/started", { threadId: T, turn: { id: U, status: "inProgress", items: [] } }),
      note("serverRequest/resolved", { threadId: T, requestId: 3 }),
    ]);
    expect(events).toEqual([
      { type: "unknown", name: "fake/unknownNotification" },
    ]);
  });

  test("an item kind this pin does not know is unknown once", () => {
    const { events, kills } = all(new CodexMapper(), [item("completed", { type: "hologram", id: "x1" }), item("completed", { type: "hologram", id: "x2" })]);
    expect(kills).toEqual([]);
    expect(events).toEqual([{ type: "unknown", name: "item/hologram" }]);
  });
});

describe("unexpected_item_kills_instance", () => {
  // Decision 14 as amended: native subagents, Codex's own shell, image generation and review mode
  // are off by design; their items mean the design no longer holds, so the instance is killed.
  const cases: [string, Record<string, unknown>][] = [
    ["collabAgentToolCall", { type: "collabAgentToolCall", id: "k1", agentsStates: {}, receiverThreadIds: [], senderThreadId: T, status: "inProgress", tool: "spawnAgent" }],
    // Codex's own shell is on since D2b (a tool pair); a user-shell command comes only from
    // `thread/shellCommand`, which Finisher never sends (AM-12).
    ["commandExecution", { type: "commandExecution", id: "k2", command: "ls", commandActions: [], cwd: "/w", status: "inProgress", source: "userShell" }],
    ["subAgentActivity", { type: "subAgentActivity", id: "k3", agentPath: "a", agentThreadId: T, kind: "started" }],
    ["imageGeneration", { type: "imageGeneration", id: "k5", fileId: "f", status: "generating" }],
    ["enteredReviewMode", { type: "enteredReviewMode", id: "k6", review: "r" }],
  ];
  for (const [kind, it] of cases) {
    test(kind, () => {
      for (const phase of ["started", "completed"] as const) {
        const { events, kills } = all(new CodexMapper(), [item(phase, it)]);
        expect(events).toEqual([{ type: "notice", name: "unexpected", details: { harness: "codex", kind } }]);
        expect(kills).toHaveLength(1);
        expect(kills[0]).toMatchObject({ code: "PROVIDER_VERSION", details: { harness: "codex", missing: "unexpectedItem", item: kind } });
      }
    });
  }

  test("the end of a review or an image view is noticed, not killed", () => {
    const { events, kills } = all(new CodexMapper(), [
      item("completed", { type: "exitedReviewMode", id: "e1", review: "r" }),
      item("completed", { type: "imageView", id: "e2", path: "/w/a.png" }),
      // No dynamic tool is declared since D2b: one cannot run.
      item("completed", { type: "dynamicToolCall", id: "e3", tool: "shell", arguments: { command: "ls" }, status: "completed" }),
    ]);
    expect(kills).toEqual([]);
    expect(events.map((e) => (e.type === "notice" ? e.details : e))).toEqual([
      { harness: "codex", kind: "exitedReviewMode" },
      { harness: "codex", kind: "imageView" },
      { harness: "codex", kind: "dynamicToolCall" },
    ]);
  });
});

describe("the turn's end", () => {
  const turn = (status: string, error?: unknown) => ({ id: U, status, items: [], ...(error === undefined ? {} : { error }) });
  const decodeTurn = (t: Record<string, unknown>) => {
    const n = note("turn/completed", { threadId: T, turn: t });
    if (n.method !== "turn/completed") throw new Error("not a turn");
    return n.params.turn;
  };

  test("completed is turnCompleted; interrupted while Finisher interrupts is a stop, not a failure", () => {
    expect(turnEnd(decodeTurn(turn("completed")), false)).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
    expect(turnEnd(decodeTurn(turn("interrupted")), true)).toEqual({ type: "turnCompleted", stopReason: "interrupted" });
  });

  test("unrequested_interrupt_is_failure", () => {
    expect(turnEnd(decodeTurn(turn("interrupted")), false)).toMatchObject({ type: "turnFailed", error: { code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "interruptedByCodex" } } });
  });

  test("unauthorized_is_provider_auth_with_fix: unauthorized and any 401 (the unsigned turn's httpConnectionFailed)", () => {
    for (const info of ["unauthorized", { httpConnectionFailed: { httpStatusCode: 401 } }, { responseStreamDisconnected: { httpStatusCode: 401 } }]) {
      const e = turnEnd(decodeTurn(turn("failed", { message: "unexpected status 401", codexErrorInfo: info })), false);
      expect(e, JSON.stringify(info)).toMatchObject({ type: "turnFailed", error: { code: "PROVIDER_AUTH", fix: SIGNIN_FIX } });
    }
    expect(SIGNIN_FIX).toBe("finisherd provider signin codex");
  });

  test("each codexErrorInfo maps to the runtime's code", () => {
    const code = (info: unknown) => turnError({ message: "m", codexErrorInfo: info } as never).code;
    expect(code("usageLimitExceeded")).toBe("PROVIDER_RATE_LIMITED");
    expect(code("rateLimitExceeded")).toBe("PROVIDER_RATE_LIMITED");
    expect(code({ httpConnectionFailed: { httpStatusCode: 429 } })).toBe("PROVIDER_RATE_LIMITED");
    expect(code("serverOverloaded")).toBe("PROVIDER_OVERLOADED");
    expect(code("modelNotFound")).toBe("MODEL_UNKNOWN");
    expect(code("sessionBudgetExceeded")).toBe("BUDGET_EXCEEDED");
    expect(turnError({ message: "m", codexErrorInfo: "contextWindowExceeded" } as never)).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "contextWindow" } });
    expect(turnError({ message: "m", codexErrorInfo: "other" } as never)).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "turnError", codexErrorInfo: "other" } });
    expect(turnError(null)).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "turnError" } });
    // A failure a newer pin names decodes as unknown and still fails the turn, closed.
    const decoded = decodeTurn(turn("failed", { message: "m", codexErrorInfo: "brandNewFailure" }));
    expect(turnEnd(decoded, false)).toMatchObject({ type: "turnFailed", error: { code: "PROVIDER_UNAVAILABLE", details: { codexErrorInfo: "brandNewFailure" } } });
  });
});

// Codex's own shell and its guardian (owner D2b; auto-modes plan §3.2's notification table).
describe("commands and the guardian", () => {
  const cmd = (id: string, status: string, extra: Record<string, unknown> = {}) => ({ type: "commandExecution", id, command: "/bin/bash -lc 'ls -la'", commandActions: [], cwd: "/w", status, source: "agent", ...extra });

  test("command_item_is_a_tool_pair: agent and unified-exec commands are the shell tool, never a kill", () => {
    const { events, kills } = all(new CodexMapper(), [
      item("started", cmd("c1", "inProgress")),
      item("completed", cmd("c1", "completed", { exitCode: 0, aggregatedOutput: "a\nb\n", durationMs: 4 })),
      item("started", cmd("c2", "inProgress", { source: "unifiedExecStartup" })),
      item("completed", cmd("c2", "failed", { source: "unifiedExecStartup", exitCode: 2, aggregatedOutput: "no" })),
      item("completed", cmd("c3", "declined", { source: "unifiedExecInteraction" })),
    ]);
    expect(kills).toEqual([]);
    expect(events).toEqual([
      { type: "toolStarted", providerId: "c1", tool: "shell", input: { command: "/bin/bash -lc 'ls -la'", cwd: "/w" } },
      { type: "toolCompleted", providerId: "c1", ok: true, output: { status: "completed", exitCode: 0, output: "a\nb\n" } },
      { type: "toolStarted", providerId: "c2", tool: "shell", input: { command: "/bin/bash -lc 'ls -la'", cwd: "/w" } },
      { type: "toolCompleted", providerId: "c2", ok: false, output: { status: "failed", exitCode: 2, output: "no" } },
      { type: "toolStarted", providerId: "c3", tool: "shell", input: { command: "/bin/bash -lc 'ls -la'", cwd: "/w" } },
      { type: "toolCompleted", providerId: "c3", ok: false, output: { status: "declined", exitCode: null, output: "" } },
    ]);
  });

  test("a command's output on its tool result is capped", () => {
    const long = "x".repeat(COMMAND_OUTPUT_MAX + 10);
    const { events } = all(new CodexMapper(), [item("completed", cmd("c4", "completed", { exitCode: 0, aggregatedOutput: long }))]);
    expect((events[1] as { output: { output: string } }).output.output).toHaveLength(COMMAND_OUTPUT_MAX);
  });

  test("command_output_streamed_not_stored and terminal_interaction_is_output", () => {
    const { events } = all(new CodexMapper(), [
      note("item/commandExecution/outputDelta", { delta: "line 1\n", itemId: "c1", threadId: T, turnId: U }),
      note("item/commandExecution/outputDelta", { delta: "", itemId: "c1", threadId: T, turnId: U }),
      note("item/commandExecution/terminalInteraction", { itemId: "c1", processId: "p7", stdin: "y\n", threadId: T, turnId: U }),
    ]);
    expect(events).toEqual([
      { type: "toolOutputDelta", providerId: "c1", text: "line 1\n" },
      { type: "toolOutputDelta", providerId: "c1", text: "y\n" },
    ]);
  });

  test("a fileChange is apply_patch {changes: [{path, kind, diff}]}, plain, every move_path kept (#175)", () => {
    const changes = [
      { path: "a.txt", kind: { type: "add" }, diff: "x\n" },
      { path: "b.txt", kind: { type: "update", move_path: "../out/b.txt" }, diff: "y\n" },
      { path: "c.txt", kind: { type: "delete" }, diff: "" },
      { path: "d.txt", kind: { type: "update", move_path: null }, diff: "z\n" },
    ];
    const { events } = all(new CodexMapper(), [item("started", { type: "fileChange", id: "fc9", status: "inProgress", changes })]);
    expect(events).toEqual([{ type: "toolStarted", providerId: "fc9", tool: "apply_patch", input: { changes } }]);
    expect(Object.getPrototypeOf((events[0] as { input: { changes: object[] } }).input.changes[1])).toBe(Object.prototype);
  });

  test("a change kind this pin does not know is still {type} by its name", () => {
    const changes = [{ path: "a.txt", kind: { type: "rename", to: "b.txt" }, diff: "" }];
    const { events } = all(new CodexMapper(), [item("started", { type: "fileChange", id: "fc10", status: "inProgress", changes })]);
    expect(events).toEqual([{ type: "toolStarted", providerId: "fc10", tool: "apply_patch", input: { changes: [{ path: "a.txt", kind: { type: "rename" }, diff: "" }] } }]);
  });

  const review = (status: string, extra: Record<string, unknown> = {}) =>
    note("item/autoApprovalReview/completed", {
      threadId: T,
      turnId: U,
      reviewId: "rev_1",
      targetItemId: "c1",
      startedAtMs: 1,
      completedAtMs: 2,
      decisionSource: "agent",
      action: { type: "command", command: "rm -rf build", cwd: "/w", source: "shell" },
      review: { status, riskLevel: status === "approved" ? "low" : "high", userAuthorization: "unknown", rationale: "outside the task" },
      ...extra,
    });

  test("guardian_review_becomes_approval_node: each completed review is a harnessDecision by the guardian", () => {
    const started = note("item/autoApprovalReview/started", { threadId: T, turnId: U, reviewId: "rev_1", targetItemId: "c1", startedAtMs: 1, action: { type: "command", command: "ls", cwd: "/w", source: "shell" }, review: { status: "inProgress" } });
    const { events, kills } = all(new CodexMapper(), [started, review("approved"), review("denied"), review("timedOut"), review("aborted")]);
    expect(kills).toEqual([]);
    expect(events).toEqual([
      { type: "harnessDecision", providerId: "c1", decision: "allow", by: "guardian", reason: "outside the task", risk: "low" },
      { type: "harnessDecision", providerId: "c1", decision: "deny", by: "guardian", reason: "outside the task", risk: "high" },
      { type: "harnessDecision", providerId: "c1", decision: "deny", by: "guardian", reason: "outside the task", risk: "high" },
      { type: "harnessDecision", providerId: "c1", decision: "deny", by: "guardian", reason: "outside the task", risk: "high" },
    ]);
  });

  test("a review without a target is keyed by its review id; its rationale is capped at 1 KiB", () => {
    const long = "r".repeat(5000);
    const n = note("item/autoApprovalReview/completed", {
      threadId: T,
      turnId: U,
      reviewId: "rev_9",
      targetItemId: null,
      startedAtMs: 1,
      completedAtMs: 2,
      decisionSource: "agent",
      action: { type: "networkAccess", target: "example.com", host: "example.com", protocol: "https", port: 443 },
      review: { status: "denied", rationale: long },
    });
    const { events } = all(new CodexMapper(), [n]);
    expect(events).toEqual([{ type: "harnessDecision", providerId: "rev_9", decision: "deny", by: "guardian", reason: "r".repeat(GUARDIAN_REASON_MAX) }]);
  });

  test("guardian_unstable_shape_is_a_notice: a review that does not decode is a notice, the client goes on", () => {
    const bad = decodeIncoming(JSON.stringify({ method: "item/autoApprovalReview/completed", params: { threadId: T, reviewId: 7, review: "approved" } }));
    expect(bad).not.toBeInstanceOf(FinError);
    if (bad instanceof FinError || bad.kind !== "notification") throw new Error("not a notification");
    const { events, kills } = all(new CodexMapper(), [bad.notification]);
    expect(kills).toEqual([]);
    expect(events).toEqual([{ type: "notice", name: "guardianUnstable", details: { harness: "codex", method: "item/autoApprovalReview/completed" } }]);
    // Any other notice that does not decode still stops the client (Review Focus 6).
    expect(decodeIncoming(JSON.stringify({ method: "turn/completed", params: { threadId: T } }))).toBeInstanceOf(FinError);
  });

  test("guardian_warning_is_notice and strict_review_is_notice", () => {
    const { events } = all(new CodexMapper(), [
      note("guardianWarning", { threadId: T, message: "w".repeat(3000) }),
      note("autoApprovalReview/strictReviewRequired", { threadId: T, turnId: U, startedAtMs: 1 }),
    ]);
    expect(events).toEqual([
      { type: "notice", name: "guardianWarning", details: { harness: "codex", message: "w".repeat(1024) } },
      { type: "notice", name: "strictReview", details: { harness: "codex" } },
    ]);
  });

  test("Codex's Windows sandbox notices are surfaced (Q-W)", () => {
    const { events } = all(new CodexMapper(), [note("windowsSandbox/setupCompleted", { mode: "elevated", success: false, error: "denied" })]);
    expect(events).toEqual([{ type: "notice", name: "codexWindowsSandbox", details: { event: "setupCompleted", mode: "elevated", success: false, error: "denied" } }]);
  });
});
