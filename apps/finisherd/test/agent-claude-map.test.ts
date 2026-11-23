// Claude Code's lines as `ProviderEvent`s (plan 7D Task 7, Decision 14): `map.ts` over the
// hand-written fixtures and single lines, every event checked against the contract.
import { readFileSync } from "node:fs";
import { FinError, ProviderEvent } from "@finisher/contracts";
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import { LineMapper, resultError, SIGNIN_FIX } from "../src/agent/claude/map.ts";
import { ClaudeUsage } from "../src/agent/claude/usage.ts";
import { type CliLine, decodeLine, type ResultMsg } from "../src/agent/claude/protocol.ts";

const decodeEvent = Schema.decodeUnknownSync(ProviderEvent);

function line(o: Record<string, unknown>): CliLine {
  const l = decodeLine(JSON.stringify(o));
  if (l instanceof FinError) throw new Error(`bad fixture: ${l.message}`);
  return l;
}
const fixture = (name: string): CliLine[] =>
  readFileSync(new URL(`./fixtures/claude/${name}.jsonl`, import.meta.url), "utf8")
    .split("\n")
    .filter((l) => l.trim() !== "")
    .map((raw) => {
      const l = decodeLine(raw);
      if (l instanceof FinError) throw new Error(`bad fixture: ${l.message}`);
      return l;
    });

/** Every event `m` makes of `lines`, each one valid under the contract. */
function all(m: LineMapper, lines: readonly CliLine[], interrupting = false): ProviderEvent[] {
  const out = lines.flatMap((l) => m.map(l, interrupting));
  for (const e of out) expect(() => decodeEvent(e)).not.toThrow();
  return out;
}

const result = (over: Record<string, unknown> = {}) =>
  line({ type: "result", subtype: "success", is_error: false, result: "done", stop_reason: "end_turn", total_cost_usd: 0, usage: { input_tokens: 0, output_tokens: 0 }, queued_turn_count: 0, ...over }) as ResultMsg;

describe("the session fixture", () => {
  test("prompt_to_nodes: reasoning with its signature, a message, a tool call and its results, notices, usage and the end", () => {
    const mapped = all(new LineMapper(), fixture("session"));
    // Live usage (Task 9: `message_start`/`message_delta`) is checked below; the rest in order.
    const events = mapped.filter((e) => e.type !== "usage" || mapped.indexOf(e) > mapped.findIndex((x) => x.type === "toolCompleted"));
    expect(mapped.filter((e) => e.type === "usage").slice(0, 2)).toEqual([
      { type: "usage", input: 12, output: 1, cacheRead: 3400, cacheWrite: 0, reasoning: 0, costMicros: 0, costBasis: "reported" },
      { type: "usage", input: 0, output: 86, cacheRead: 0, cacheWrite: 0, reasoning: 0, costMicros: 0, costBasis: "reported" },
    ]);
    const types = events.map((e) => e.type);
    // The init is the gate's; message_start/stop and signature/json deltas add nothing.
    expect(types.slice(0, 7)).toEqual(["reasoningDelta", "messageDelta", "reasoning", "message", "toolStarted", "toolCompleted", "toolCompleted"]);
    expect(events[2]).toEqual({ type: "reasoning", text: "The timeline needs a trim.", encrypted: { signature: "c2lnbmF0dXJl" } });
    expect(events[3]).toEqual({ type: "message", role: "assistant", blocks: [{ type: "text", text: "I will read the cut list." }] });
    expect(events[4]).toEqual({ type: "toolStarted", providerId: "toolu_01", tool: "Read", input: { file_path: "/srv/finisher/workspace/s1/cuts.txt" } });
    expect(events[5]).toEqual({ type: "toolCompleted", providerId: "toolu_01", ok: true, output: "00:00:01.000 00:00:04.500\n" });
    expect(events[6]).toMatchObject({ type: "toolCompleted", providerId: "toolu_02", ok: false });
    expect(events).toContainEqual({ type: "notice", name: "retry", details: { attempt: 1, code: "PROVIDER_OVERLOADED", delayMs: 1200 } });
    expect(events).toContainEqual({ type: "notice", name: "compacted", details: { trigger: "auto", preTokens: 158000 } });
    const done = events.findIndex((e) => e.type === "turnCompleted");
    // The result adds what the stream did not show, and the turn's money; then its per-model split.
    expect(events[done - 2]).toEqual({ type: "usage", input: 12, output: 73, cacheRead: 3400, cacheWrite: 0, reasoning: 0, costMicros: 21300, costBasis: "reported" });
    expect(events[done - 1]).toEqual({ type: "notice", name: "modelUsage", details: { "test-claude-big": { input: 24, output: 160, cacheRead: 6800, cacheWrite: 0, costMicros: 21300 } } });
    expect(events[done]).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
  });

  test("deltas_streamed_not_stored: only text and thinking deltas stream", () => {
    const m = new LineMapper();
    const ev = (event: Record<string, unknown>) => m.map(line({ type: "stream_event", session_id: "s", parent_tool_use_id: null, event }));
    expect(ev({ type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "Hi" } })).toEqual([{ type: "messageDelta", text: "Hi" }]);
    expect(ev({ type: "content_block_delta", index: 0, delta: { type: "thinking_delta", thinking: "hm" } })).toEqual([{ type: "reasoningDelta", text: "hm" }]);
    expect(ev({ type: "content_block_delta", index: 0, delta: { type: "input_json_delta", partial_json: "{" } })).toEqual([]);
    // A message's usage is live usage (Task 9), never a delta.
    expect(ev({ type: "message_start", message: { id: "m", usage: { input_tokens: 3 } } })).toEqual([{ type: "usage", input: 3, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0, costMicros: 0, costBasis: "reported" }]);
    expect(ev({ type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "" } })).toEqual([]);
  });
});

describe("results", () => {
  test("usage is what each result added (verified 2.1.321, Task 0: `usage` per turn, `total_cost_usd` cumulative)", () => {
    const u = new ClaudeUsage();
    const ev = (input: number, output: number, cacheRead: number, costMicros: number) => ({ type: "usage", input, output, cacheRead, cacheWrite: 0, reasoning: 0, costMicros, costBasis: "reported" });
    expect(u.usage(result({ total_cost_usd: 0.001, usage: { input_tokens: 10, output_tokens: 2, cache_read_input_tokens: 5 } }))).toEqual([ev(10, 2, 5, 1000)]);
    expect(u.usage(result({ total_cost_usd: 0.003, usage: { input_tokens: 15, output_tokens: 4 } }))).toEqual([ev(15, 4, 0, 2000)]);
    // Nothing added: no event; a total that goes back charges nothing.
    expect(u.usage(result({ total_cost_usd: 0.003, usage: { input_tokens: 0, output_tokens: 0 } }))).toEqual([]);
    expect(u.usage(result({ total_cost_usd: 0.001, usage: { input_tokens: 0, output_tokens: 0 } }))).toEqual([]);
  });

  test("queued_turn_count_never_holds_the_end: a successful result ends the turn whatever it counts", () => {
    // Verified on 2.1.321 (7D Task 0, s1b/s1d): the CLI writes `queued_turn_count: 0` even with a
    // steer queued; the session holds steers itself (`session.ts`) and withholds the end there.
    const m = new LineMapper();
    for (const queued of [1, 3, 0]) {
      const out = m.map(result({ queued_turn_count: queued, total_cost_usd: 0.001 * (queued + 1), usage: { input_tokens: 4, output_tokens: 1 } }));
      expect(out.map((e) => e.type), String(queued)).toEqual(["usage", "turnCompleted"]);
    }
  });

  test("not_logged_in_is_provider_auth_with_fix: keyed on is_error, not subtype", () => {
    const events = all(new LineMapper(), fixture("session").filter((l) => l.kind === "result" && l.is_error));
    const failed = events.find((e) => e.type === "turnFailed");
    expect(failed).toMatchObject({ type: "turnFailed", error: { code: "PROVIDER_AUTH", fix: SIGNIN_FIX, details: { reason: "notLoggedIn" } } });
    // The synthetic assistant that precedes it maps to nothing.
    expect(new LineMapper().map(line({ type: "assistant", session_id: "s", parent_tool_use_id: null, message: { model: "<synthetic>", content: [{ type: "text", text: "Not logged in · Please run /login" }] }, error: "authentication_failed", is_api_error_message: true }))).toEqual([]);
  });

  test("errors by status and subtype", () => {
    const code = (over: Record<string, unknown>, interrupting = false) => resultError(result({ is_error: true, ...over }), interrupting).code;
    expect(code({ api_error_status: 401 })).toBe("PROVIDER_AUTH");
    expect(code({ api_error_status: 403 })).toBe("PROVIDER_AUTH");
    expect(code({ api_error_status: 429 })).toBe("PROVIDER_RATE_LIMITED");
    expect(code({ api_error_status: 529 })).toBe("PROVIDER_OVERLOADED");
    expect(code({ subtype: "error_max_budget_usd" })).toBe("BUDGET_EXCEEDED");
    expect(code({ subtype: "error_during_execution", result: "" }, true)).toBe("SESSION_INTERRUPTED");
    expect(code({ subtype: "error_during_execution", result: "boom" })).toBe("PROVIDER_UNAVAILABLE");
  });
});

describe("notices", () => {
  test("api_retry_is_notice", () => {
    expect(new LineMapper().map(line({ type: "system", subtype: "api_retry", attempt: 2, retry_delay_ms: 500, error_status: 429 }))).toEqual([{ type: "notice", name: "retry", details: { attempt: 2, code: "PROVIDER_RATE_LIMITED", delayMs: 500 } }]);
  });

  test("unknown_line_is_notice: once per name; status lines are silent", () => {
    const m = new LineMapper();
    const unknown = all(m, fixture("unknown"));
    expect(unknown.length).toBeGreaterThan(0);
    for (const e of unknown) expect(e.type).toBe("unknown");
    expect(m.map(line({ type: "fake_future_type" }))).toEqual([{ type: "unknown", name: "fake_future_type" }]);
    expect(m.map(line({ type: "fake_future_type" }))).toEqual([]);
    expect(m.map(line({ type: "system", subtype: "status", status: "requesting" }))).toEqual([]);
    expect(m.map(line({ type: "system", subtype: "ui_invalidate" }))).toEqual([]);
    expect(m.map(line({ type: "system", subtype: "permission_denied" }))).toEqual([]);
    expect(m.map(line({ type: "system", subtype: "brand_new" }))).toEqual([{ type: "unknown", name: "system/brand_new" }]);
  });

  test("unexpected_subagent_line_is_notice: a subagent's message is never content", () => {
    const m = new LineMapper();
    const sub = m.map(line({ type: "assistant", session_id: "s", parent_tool_use_id: "toolu_9", message: { content: [{ type: "tool_use", id: "toolu_10", name: "Bash", input: {} }] } }));
    expect(sub).toEqual([{ type: "notice", name: "unexpectedSubagent", details: { parentToolUseId: "toolu_9" } }]);
    expect(m.map(line({ type: "user", session_id: "s", parent_tool_use_id: "toolu_9", message: { content: [{ type: "tool_result", tool_use_id: "toolu_10", content: "x" }] } }))[0]).toMatchObject({ name: "unexpectedSubagent" });
    expect(m.map(line({ type: "stream_event", session_id: "s", parent_tool_use_id: "toolu_9", event: { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "x" } } }))).toEqual([]);
  });
});

describe("the signed-in CLI's lines (7D Task 0, 2.1.321)", () => {
  // Scrubbed copies: s1a's rate_limit_event, s2a's refused outside writes and its result, s1b's
  // interrupt (two user lines and the aborted result), s1f's budget stop.
  const real = fixture("signed-in");
  const results = real.filter((l): l is ResultMsg => l.kind === "result");

  test("rate_limit_event_is_silent_while_allowed: a notice once it is not", () => {
    const m = new LineMapper();
    expect(real[0]).toMatchObject({ kind: "rateLimit", rate_limit_info: { status: "allowed_warning", rateLimitType: "seven_day", utilization: 0.29 } });
    expect(all(m, [real[0]!])).toEqual([]);
    expect(all(m, [line({ type: "rate_limit_event", rate_limit_info: { status: "allowed" } })])).toEqual([]);
    expect(all(m, [line({ type: "rate_limit_event", rate_limit_info: { status: "rejected", resetsAt: 1795093200, rateLimitType: "five_hour", utilization: 1 } })])).toEqual([
      { type: "notice", name: "rateLimit", details: { harness: "claudeCode", status: "rejected", window: "five_hour", resetsAt: 1795093200, utilization: 1 } },
    ]);
  });

  test("interrupt_result_ends_the_turn_interrupted: only while Finisher interrupts; an abort it did not ask for fails the turn", () => {
    const tail = real.slice(-4, -1);
    expect(tail.map((l) => l.kind)).toEqual(["user", "user", "result"]);
    const content = (interrupting: boolean) => all(new LineMapper(), tail, interrupting).filter((e) => e.type !== "usage" && !(e.type === "notice" && e.name === "modelUsage"));
    expect(content(true)).toEqual([
      { type: "toolCompleted", providerId: "toolu_01S", ok: false, output: expect.stringMatching(/^The user doesn't want to proceed/) },
      { type: "turnCompleted", stopReason: "interrupted" },
    ]);
    // Review of part B (S1): fail closed, so a held steer never starts a run of its own.
    const unasked = content(false);
    expect(unasked.some((e) => e.type === "turnCompleted")).toBe(false);
    expect(unasked.at(-1)).toMatchObject({ type: "turnFailed", error: { code: "PROVIDER_UNAVAILABLE", details: { terminalReason: "aborted_tools" } } });
    // Absent, not null (s1b): the key is not there at all.
    expect(Object.hasOwn(results[1]!, "result")).toBe(false);
    // Unverified: an interrupt with no tool running; counted only while Finisher interrupts.
    const streaming = result({ is_error: true, subtype: "error_during_execution", result: undefined, stop_reason: null });
    expect(new LineMapper().map(streaming, true).at(-1)).toEqual({ type: "turnCompleted", stopReason: "interrupted" });
    expect(new LineMapper().map(streaming, false).at(-1)).toMatchObject({ type: "turnFailed", error: { code: "PROVIDER_UNAVAILABLE" } });
  });

  test("outside_write_is_cli_denied: a notice per denial no prompt asked about, never an approval", () => {
    const asked = new Set(["toolu_01B"]);
    let ended = 0;
    const events = all(new LineMapper(undefined, { asked: (d) => d.tool_use_id !== undefined && asked.has(d.tool_use_id), turnEnded: () => void ended++ }), real.slice(1, 6));
    // The prompts' memory is per turn: dropped at each result.
    expect(ended).toBe(1);
    expect(events.filter((e) => e.type === "request")).toEqual([]);
    expect(events.filter((e) => e.type === "toolCompleted").map((e) => e.type === "toolCompleted" && [e.providerId, e.ok])).toEqual([
      ["toolu_01W", false],
      ["toolu_01E", false],
    ]);
    expect(events.filter((e) => e.type === "notice" && e.name === "cliDenied")).toEqual([
      { type: "notice", name: "cliDenied", details: { harness: "claudeCode", tool: "Write", toolUseId: "toolu_01W", path: "/srv/finisher/proj/out.txt" } },
      { type: "notice", name: "cliDenied", details: { harness: "claudeCode", tool: "Edit", toolUseId: "toolu_01E", path: "/srv/finisher/proj/b.txt" } },
    ]);
    expect(events.at(-1)).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
    // Review of part B (O1): a malformed entry is skipped with a notice; the result (its usage)
    // still decodes and ends the turn. An entry without a `tool_use_id` is still a denial.
    const odd = line({ ...JSON.parse(JSON.stringify(results[0])), kind: undefined, type: "result", permission_denials: [{ tool_name: 7 }, "x", null, { tool_name: "Write", tool_input: { file_path: "/x" } }] });
    const oddEvents = all(new LineMapper(), [odd]);
    expect(oddEvents.filter((e) => e.type === "notice" && (e.name === "cliDenied" || e.name === "malformedDenials"))).toEqual([
      { type: "notice", name: "cliDenied", details: { harness: "claudeCode", tool: "Write", toolUseId: null, path: "/x" } },
      { type: "notice", name: "malformedDenials", details: { harness: "claudeCode", count: 3 } },
    ]);
    expect(oddEvents.at(-1)).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
  });

  test("budget_stop_is_budget_exceeded: keyed on terminal_reason too", () => {
    const budget = results[2]!;
    expect(budget).toMatchObject({ subtype: "error_max_budget_usd", terminal_reason: "budget_exhausted", errors: ["Reached maximum budget ($0.0002)"] });
    expect(Object.hasOwn(budget, "result")).toBe(false);
    expect(all(new LineMapper(), [budget]).at(-1)).toMatchObject({ type: "turnFailed", error: { code: "BUDGET_EXCEEDED", details: { kind: "money" } } });
    expect(resultError(result({ is_error: true, subtype: "error_during_execution", terminal_reason: "budget_exhausted" }), false).code).toBe("BUDGET_EXCEEDED");
  });

  test("thinking_tokens_is_silent (review of part B: s2a, s2c, s3A, s3C, s3D)", () => {
    const m = new LineMapper();
    // A scrubbed copy of s2a's line.
    const real = line({ type: "system", subtype: "thinking_tokens", estimated_tokens: 50, estimated_tokens_delta: 50, session_id: "01890a5d-ac96-774b-bcce-b302099a8057", uuid: "5b1c3e1a-0d55-4a8f-9d4c-2c1f8e9e1100" });
    expect(all(m, [real, real])).toEqual([]);
  });

  test("background_task_lines_are_unsolicited_turn_notices", () => {
    const m = new LineMapper();
    for (const sub of ["task_started", "task_updated", "task_notification", "background_tasks_changed"]) {
      expect(all(m, [line({ type: "system", subtype: sub, session_id: "s" })])).toEqual([{ type: "notice", name: "unsolicitedTurn", details: { harness: "claudeCode", line: `system/${sub}` } }]);
    }
  });
});

describe("the backstop and a Bash error result (7D Task 20, review B1)", () => {
  const dec = (o: unknown): CliLine => decodeLine(JSON.stringify(o)) as CliLine;
  const use = (id: string, input: Record<string, unknown> = { command: "exit 1" }) => dec({ type: "assistant", session_id: "s", parent_tool_use_id: null, message: { id: "m", model: "claude-opus-5-5", role: "assistant", content: [{ type: "tool_use", id, name: "Bash", input }] } });
  const result = (id: string, meta?: unknown) => dec({ type: "user", session_id: "s", parent_tool_use_id: null, message: { role: "user", content: [{ type: "tool_result", tool_use_id: id, content: "x", is_error: true }] }, ...(meta === undefined ? {} : { tool_result_meta: meta }) });
  const plan = (mode: "auto" | "manual") => ({ mode, tools: ["Bash", "Skill"], mcpTools: [], asked: mode === "auto" ? [] : ["Bash", "Skill"] });
  const prompts = (o: { prompted?: string[]; approved?: string[] } = {}) => ({
    asked: () => false,
    turnEnded: () => undefined,
    prompted: (id: string) => (o.prompted ?? []).includes(id),
    approved: (id: string) => (o.approved ?? []).includes(id),
  });

  test("an error result of a Bash call that ran is a completion: stray in manual mode, recorded in auto mode", () => {
    const manual = new LineMapper(undefined, prompts(), plan("manual"));
    manual.map(use("t1"));
    expect(manual.unapproved(result("t1"))).toEqual({ tool: "Bash", toolUseId: "t1", why: "unapproved" });
    const hook = new LineMapper(undefined, prompts({ prompted: ["t2"] }), plan("auto"));
    hook.map(use("t2"));
    expect(hook.unapproved(result("t2"))).toEqual({ tool: "Bash", toolUseId: "t2", why: "notAllowed" });
    const auto = new LineMapper(undefined, prompts(), plan("auto"));
    auto.map(use("t3"));
    expect(auto.unapproved(result("t3"))).toBeNull();
    expect(auto.map(result("t3"))[0]).toEqual({ type: "harnessDecision", providerId: "t3", decision: "allow", by: "harness" });
  });

  test("only the CLI's own mark says a Bash call did not run (review of 7D Task 20)", () => {
    const m = new LineMapper(undefined, prompts({ prompted: ["t5", "t5m"] }), plan("manual"));
    // 2.1.321's own mark of a refusal (`tool_result_meta`, recorded s2a).
    m.map(use("t4"));
    expect(m.unapproved(result("t4", [{ id: "t4", non_execution_kind: "permission-rule" }]))).toBeNull();
    // Another call's mark names nothing here.
    m.map(use("t4b"));
    expect(m.unapproved(result("t4b", [{ id: "t4", non_execution_kind: "permission-rule" }]))).toMatchObject({ toolUseId: "t4b" });
    // Finisher denied it, but a hook ran it while the prompt waited: no mark, a completion.
    m.map(use("t5"));
    expect(m.unapproved(result("t5"))).toEqual({ tool: "Bash", toolUseId: "t5", why: "notAllowed" });
    // Finisher's deny as the CLI writes it (2.1.321 `permission.jsonl`): marked.
    m.map(use("t5m"));
    expect(m.unapproved(result("t5m", [{ id: "t5m", non_execution_kind: "permission-rule", permission_decision: { decision: "reject", source: "user_reject" } }]))).toBeNull();
    // A background-flagged call: the flag is the model's, so only the mark counts.
    m.map(use("t6", { command: "sleep 9", run_in_background: true }));
    expect(m.unapproved(result("t6"))).toEqual({ tool: "Bash", toolUseId: "t6", why: "unapproved" });
    m.map(use("t6m", { command: "sleep 9", run_in_background: true }));
    expect(m.unapproved(result("t6m", [{ id: "t6m", non_execution_kind: "permission-rule" }]))).toBeNull();
    // The CLI marks the call its interrupt stopped (2.1.321 `interrupt.jsonl`), also one that was
    // running: not a completion, but one not allowed (here unprompted in manual mode) has its
    // group reaped at the turn's end (owner 2026-11-20); an unmarked one that finished while the
    // interrupt was in flight is a completion (agent-claude-session).
    m.map(use("t7m"));
    const rejected = result("t7m", [{ id: "t7m", non_execution_kind: "user-rejected" }]);
    expect(m.unapproved(rejected)).toBeNull();
    expect(m.reaped(rejected)).toEqual(["t7m"]);
    // Prompted and never allowed (a hook ran it, or the CLI never started it): reaped too.
    m.map(use("t5"));
    expect(m.reaped(result("t5", [{ id: "t5", non_execution_kind: "user-rejected" }]))).toEqual(["t5"]);
    // Another mark is no interrupt: nothing reaped.
    expect(m.reaped(result("t5m", [{ id: "t5m", non_execution_kind: "permission-rule" }]))).toEqual([]);
    // Allowed by Finisher: not reaped.
    const allowed = new LineMapper(undefined, prompts({ prompted: ["t9"], approved: ["t9"] }), plan("manual"));
    allowed.map(use("t9"));
    expect(allowed.reaped(result("t9", [{ id: "t9", non_execution_kind: "user-rejected" }]))).toEqual([]);
    // The CLI's own denial line.
    m.map(dec({ type: "system", subtype: "permission_denied", tool_name: "Bash", tool_use_id: "t8", decision_reason_type: "classifier" }));
    m.map(use("t8"));
    expect(m.unapproved(result("t8"))).toBeNull();
  });

  test("an input-validation error has no mark in what is vendored: counted as run, its text never read (#390 residual)", () => {
    // A missing `command`, a wrong type: refused before any prompt, nothing run; the result is an
    // unmarked error with a string `tool_use_result`, as a call the CLI marked has too.
    const rejected = (id: string) => dec({ type: "user", session_id: "s", parent_tool_use_id: null, message: { role: "user", content: [{ type: "tool_result", tool_use_id: id, content: "<tool_use_error>InputValidationError: Bash failed</tool_use_error>", is_error: true }] }, tool_use_result: "InputValidationError: Bash failed" });
    const m = new LineMapper(undefined, prompts(), plan("manual"));
    m.map(use("v1", {}));
    expect(m.unapproved(rejected("v1"))).toEqual({ tool: "Bash", toolUseId: "v1", why: "unapproved" });
    m.map(use("v2", { command: 5 }));
    expect(m.unapproved(rejected("v2"))).toEqual({ tool: "Bash", toolUseId: "v2", why: "unapproved" });
    const auto = new LineMapper(undefined, prompts(), plan("auto"));
    auto.map(use("v3", {}));
    expect(auto.unapproved(rejected("v3"))).toBeNull();
    expect(auto.map(rejected("v3"))[0]).toEqual({ type: "harnessDecision", providerId: "v3", decision: "allow", by: "harness" });
  });

  test("an interrupt in flight changes nothing: an unmarked result is a completion", () => {
    // The session's wiring (no interrupt flag fed to the backstop) is checked over fake-claude in
    // agent-claude-session ("a stray completion while an interrupt is in flight kills").
    const m = new LineMapper(undefined, prompts({ prompted: ["t7"] }), plan("manual"));
    m.map(use("t7"));
    expect(m.map(result("t7"), true).find((e) => e.type === "toolCompleted")).toBeDefined();
    expect(m.unapproved(result("t7"))).toEqual({ tool: "Bash", toolUseId: "t7", why: "notAllowed" });
  });

  test("auto mode: an unmarked background or interrupted call that completes is the CLI's own allow, recorded", () => {
    const auto = new LineMapper(undefined, prompts(), plan("auto"));
    auto.map(use("a1", { command: "sleep 9", run_in_background: true }));
    expect(auto.map(result("a1"))[0]).toEqual({ type: "harnessDecision", providerId: "a1", decision: "allow", by: "harness" });
    auto.map(use("a2"));
    expect(auto.map(result("a2"), true)[0]).toEqual({ type: "harnessDecision", providerId: "a2", decision: "allow", by: "harness" });
    // Marked `user-rejected`: no completion to record; unprompted in auto mode it is the CLI's own
    // allow, so nothing is reaped either (owner 2026-11-20).
    auto.map(use("a3"));
    const a3 = result("a3", [{ id: "a3", non_execution_kind: "user-rejected" }]);
    expect(auto.map(a3, true).filter((e) => e.type === "harnessDecision")).toEqual([]);
    expect(auto.reaped(a3)).toEqual([]);
    // Escalated to Finisher and never allowed: reaped in auto mode too.
    const asked = new LineMapper(undefined, prompts({ prompted: ["a4"] }), plan("auto"));
    asked.map(use("a4"));
    expect(asked.reaped(result("a4", [{ id: "a4", non_execution_kind: "user-rejected" }]))).toEqual(["a4"]);
  });
});

describe("system/permission_denied's decision_reason, either form (review S2)", () => {
  const denied = (decision_reason: unknown, extra: Record<string, unknown> = {}) => decodeLine(JSON.stringify({ type: "system", subtype: "permission_denied", tool_name: "Bash", tool_use_id: "t1", decision_reason_type: "classifier", decision_reason, ...extra }));

  test("a string and an object `{type, reason}` both decode and give the classifier's reason", () => {
    for (const [form, want] of [
      ["sends the workspace out", "sends the workspace out"],
      [{ type: "classifier", reason: "sends the workspace out" }, "sends the workspace out"],
    ] as const) {
      const l = denied(form);
      expect(l instanceof FinError, JSON.stringify(form)).toBe(false);
      const m = new LineMapper();
      expect(m.map(l as CliLine)).toEqual([{ type: "harnessDecision", providerId: "t1", decision: "deny", by: "classifier", reason: want }]);
    }
  });

  test("an object form's type stands in for a missing decision_reason_type; null and other shapes decode with no reason", () => {
    const l = decodeLine(JSON.stringify({ type: "system", subtype: "permission_denied", tool_name: "Bash", tool_use_id: "t2", decision_reason: { type: "classifier", reason: "r" } }));
    expect(new LineMapper().map(l as CliLine)).toEqual([{ type: "harnessDecision", providerId: "t2", decision: "deny", by: "classifier", reason: "r" }]);
    for (const form of [null, 7, ["x"], { other: 1 }]) {
      const d = denied(form);
      expect(d instanceof FinError, JSON.stringify(form)).toBe(false);
      expect(new LineMapper().map(d as CliLine), JSON.stringify(form)).toEqual([{ type: "harnessDecision", providerId: "t1", decision: "deny", by: "classifier" }]);
    }
  });
});

describe("the backstop's nits (review of 7D Task 20)", () => {
  const dec = (o: unknown): CliLine => decodeLine(JSON.stringify(o)) as CliLine;
  const use = (id: string, name: string, input: Record<string, unknown>) => dec({ type: "assistant", session_id: "s", parent_tool_use_id: null, message: { id: "m", model: "claude-opus-5-5", role: "assistant", content: [{ type: "tool_use", id, name, input }] } });
  const done = (id: string) => dec({ type: "user", session_id: "s", parent_tool_use_id: null, message: { role: "user", content: [{ type: "tool_result", tool_use_id: id, content: "ok", is_error: false }] } });

  test("a tool outside the launch set is stray even when Finisher allowed it", () => {
    const m = new LineMapper(undefined, { asked: () => false, turnEnded: () => undefined, approved: () => true, prompted: () => true }, { mode: "auto", tools: ["Read"], mcpTools: [], asked: [] });
    m.map(use("t1", "Task", { prompt: "x" }));
    expect(m.unapproved(done("t1"))).toEqual({ tool: "Task", toolUseId: "t1", why: "outsideLaunch" });
  });

  test("an MCP approve prompt with no tool_use_id still names its call by tool and input", async () => {
    const { claudePermissions } = await import("../src/agent/claude/permissions.ts");
    const input = { skill: "x" };
    const approve = (rpc: number) => ({ subtype: "mcp_message" as const, server_name: "finisher", message: { jsonrpc: "2.0", id: rpc, method: "tools/call", params: { name: "approve", arguments: { tool_name: "Skill", input } } } });
    // Denied, then run anyway (auto mode): stray (i).
    const port = claudePermissions();
    const ev = port.request("m1", approve(1)).events!.find((e) => e.type === "request")!;
    port.respond((ev as { id: string }).id, { kind: "approval", allow: false });
    const auto = new LineMapper(undefined, port as never, { mode: "auto", tools: ["Skill"], mcpTools: ["mcp__finisher__approve"], asked: [] });
    auto.map(use("t2", "Skill", input));
    expect(auto.unapproved(done("t2"))).toEqual({ tool: "Skill", toolUseId: "t2", why: "notAllowed" });
    // Allowed (manual mode): no stray.
    const port2 = claudePermissions();
    const ev2 = port2.request("m2", approve(2)).events!.find((e) => e.type === "request")!;
    port2.respond((ev2 as { id: string }).id, { kind: "approval", allow: true });
    const manual = new LineMapper(undefined, port2 as never, { mode: "manual", tools: ["Skill"], mcpTools: ["mcp__finisher__approve"], asked: ["Skill"] });
    manual.map(use("t3", "Skill", input));
    expect(manual.unapproved(done("t3"))).toBeNull();
  });

  test("an id-less allow covers one call: a second unprompted call of the same command is stray; a turn's end clears it", async () => {
    const { claudePermissions } = await import("../src/agent/claude/permissions.ts");
    const input = { command: "make build" };
    const approve = (rpc: number) => ({ subtype: "mcp_message" as const, server_name: "finisher", message: { jsonrpc: "2.0", id: rpc, method: "tools/call", params: { name: "approve", arguments: { tool_name: "Bash", input } } } });
    const answer = (port: ReturnType<typeof claudePermissions>, cli: string, rpc: number, allow: boolean) => {
      const ev = port.request(cli, approve(rpc)).events!.find((e) => e.type === "request")!;
      port.respond((ev as { id: string }).id, { kind: "approval", allow });
    };
    for (const mode of ["auto", "manual"] as const) {
      const port = claudePermissions();
      answer(port, "m1", 1, true);
      const m = new LineMapper(undefined, port as never, { mode, tools: ["Bash"], mcpTools: ["mcp__finisher__approve"], asked: mode === "manual" ? ["Bash"] : [] });
      m.map(use("b1", "Bash", input));
      expect(m.unapproved(done("b1")), mode).toBeNull();
      // Asked again of the same call: still the one it was allowed for.
      expect(port.approved!("b1", "Bash", input), mode).toBe(true);
      m.map(use("b2", "Bash", input));
      expect(m.unapproved(done("b2")), mode).toEqual({ tool: "Bash", toolUseId: "b2", why: "notAllowed" });
    }
    // An allow unused at the turn's end does not carry into the next turn.
    const port = claudePermissions();
    answer(port, "m2", 2, true);
    port.turnEnded!();
    const m = new LineMapper(undefined, port as never, { mode: "manual", tools: ["Bash"], mcpTools: ["mcp__finisher__approve"], asked: ["Bash"] });
    m.map(use("b3", "Bash", input));
    expect(m.unapproved(done("b3"))).toEqual({ tool: "Bash", toolUseId: "b3", why: "unapproved" });
  });
});
