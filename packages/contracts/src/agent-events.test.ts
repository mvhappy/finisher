// The ProviderEvent schema and the runtime enums (plan 7A Task 6a).
import { Schema } from "effect";
import { describe, expect, it, test } from "vitest";
import { BudgetSpec, Harness, KnownNodeKind, Mode, PROVIDER_EVENT_TYPES, ProviderEvent, SessionStatus } from "./agent-events.ts";

const samples: ProviderEvent[] = [
  { type: "turnStarted" },
  { type: "turnStarted", providerTurnId: "019a-turn" },
  { type: "messageDelta", text: "Trim" },
  { type: "message", role: "assistant", blocks: [{ type: "text", text: "Trimmed." }, { type: "image", mediaType: "image/png", data: "iVBO" }] },
  { type: "reasoningDelta", text: "the intro" },
  { type: "reasoning", text: "think", summary: "s", encrypted: { opaque: [1, 2] } },
  { type: "reasoning" },
  { type: "plan", steps: [{ text: "look", status: "completed" }, { text: "trim", status: "inProgress" }] },
  { type: "toolStarted", providerId: "call_1", tool: "fin", input: { argv: ["view"] } },
  { type: "toolOutputDelta", providerId: "call_1", text: "{" },
  { type: "toolCompleted", providerId: "call_1", ok: true, output: { txId: "x" } },
  { type: "request", id: "r1", kind: "approval", tool: "fin", input: { argv: ["merge"] } },
  { type: "request", id: "r2", kind: "userInput" },
  { type: "request", id: "r3", kind: "approval", tool: "Bash", input: { command: "ls" }, providerId: "toolu_1", escalation: { type: "classifier", reason: "blocked twice", code: "denial_limit", classifierApprovable: false } },
  { type: "request", id: "r4", kind: "approval", tool: "Read", escalation: { type: "safetyCheck" } },
  { type: "requestCancelled", id: "r1" },
  { type: "harnessDecision", providerId: "toolu_1", decision: "deny", by: "classifier", reason: "touches credentials", code: "classifier" },
  { type: "harnessDecision", providerId: "item_2", decision: "allow", by: "guardian", risk: "low" },
  { type: "harnessDecision", providerId: "toolu_3", decision: "allow", by: "harness" },
  { type: "usage", input: 10, output: 2, cacheRead: 100, cacheWrite: 0, reasoning: 1, costMicros: 42 },
  { type: "usage", input: 0, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0 },
  { type: "usage", input: 3, output: 1, cacheRead: 0, cacheWrite: 0, reasoning: 0, costMicros: 4200, costBasis: "subscription" },
  { type: "usage", input: 3, output: 1, cacheRead: 0, cacheWrite: 0, reasoning: 0, costMicros: 0, costBasis: "reported" },
  { type: "turnCompleted", stopReason: "endTurn" },
  { type: "turnFailed", error: { code: "PROVIDER_EXITED", message: "exited 1", details: { code: 1 }, fix: "resume" } },
  { type: "exited", code: 1, signal: null },
  { type: "exited", code: null, signal: "SIGKILL" },
  { type: "capture", request: { model: "m" }, response: { id: "gen-1" } },
  { type: "notice", name: "retry", details: { attempt: 1, code: "PROVIDER_RATE_LIMITED", delayMs: 3000 } },
  { type: "notice", name: "marker" },
  { type: "summary", prompt: "compaction-v1", text: "The intro was trimmed; the outro is next." },
  { type: "unknown", name: "rateLimitUpdate" },
];

const decode = Schema.decodeUnknownSync(ProviderEvent);
const encode = Schema.encodeSync(ProviderEvent);

describe("ProviderEvent", () => {
  it("round-trips every variant", () => {
    const seen = new Set<string>();
    for (const e of samples) {
      const wire = JSON.parse(JSON.stringify(encode(e)));
      expect(decode(wire)).toEqual(e);
      seen.add(e.type);
    }
    expect([...seen].sort()).toEqual([...PROVIDER_EVENT_TYPES].sort());
    expect(ProviderEvent.members.length).toBe(PROVIDER_EVENT_TYPES.length);
  });

  it("refuses an unknown type, a missing field or a negative count", () => {
    expect(() => decode({ type: "fork" })).toThrow();
    expect(() => decode({ type: "toolStarted", tool: "fin", input: {} })).toThrow();
    expect(() => decode({ type: "usage", input: -1, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0 })).toThrow();
    expect(() => decode({ type: "usage", input: 1.5, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0 })).toThrow();
    // An adapter names how it knows the cost, never the runtime's own pricing bases.
    expect(() => decode({ type: "usage", input: 0, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0, costBasis: "priced" })).toThrow();
    expect(() => decode({ type: "message", role: "system", blocks: [] })).toThrow();
    // A provider turn id (plan 7E Decision 18) is a short, non-empty string.
    expect(() => decode({ type: "turnStarted", providerTurnId: "" })).toThrow();
    expect(() => decode({ type: "turnStarted", providerTurnId: "x".repeat(129) })).toThrow();
    expect(() => decode({ type: "turnStarted", providerTurnId: 7 })).toThrow();
  });
});

describe("auto-mode events (plan 7D/7E auto modes, AM-0)", () => {
  test("harness_decision_round_trips: a CLI's own decision, with who decided and its capped reason", () => {
    const e = { type: "harnessDecision", providerId: "toolu_1", decision: "deny", by: "classifier", reason: "r", code: "c", risk: "high" } as const;
    expect(decode(JSON.parse(JSON.stringify(encode(e))))).toEqual(e);
    expect(() => decode({ type: "harnessDecision", providerId: "x", decision: "ask", by: "harness" })).toThrow();
    expect(() => decode({ type: "harnessDecision", providerId: "x", decision: "allow", by: "policy" })).toThrow();
    expect(() => decode({ type: "harnessDecision", decision: "allow", by: "harness" })).toThrow();
    expect(() => decode({ ...e, reason: "x".repeat(4097) })).toThrow();
    expect(() => decode({ ...e, code: "x".repeat(129) })).toThrow();
  });

  test("request_escalation_round_trips: escalation is optional, typed and capped", () => {
    const e = { type: "request", id: "r1", kind: "approval", tool: "Bash", input: { command: "ls" }, escalation: { type: "classifier", reason: "r", code: "c", classifierApprovable: true } } as const;
    expect(decode(JSON.parse(JSON.stringify(encode(e))))).toEqual(e);
    expect(() => decode({ ...e, escalation: { reason: "no type" } })).toThrow();
    expect(() => decode({ ...e, escalation: { type: "x".repeat(65) } })).toThrow();
    expect(() => decode({ ...e, escalation: { type: "t", reason: "x".repeat(4097) } })).toThrow();
    expect(() => decode({ ...e, escalation: { type: "t", classifierApprovable: "yes" } })).toThrow();
  });
});

describe("runtime enums", () => {
  it("hold the spec's values", () => {
    expect(Harness.literals).toEqual(["builtin", "claudeCode", "codex", "fake", "plugin"]);
    expect(Mode.literals).toEqual(["plan", "draft", "auto"]);
    expect(SessionStatus.literals).toEqual(["starting", "idle", "running", "waitingApproval", "interrupted", "ended"]);
    expect(KnownNodeKind.literals).toContain("toolCall");
    expect(KnownNodeKind.literals).toHaveLength(13);
    expect(Schema.decodeUnknownSync(BudgetSpec)({ tokens: 5, moneyMicros: 0 })).toEqual({ tokens: 5, moneyMicros: 0 });
    expect(() => Schema.decodeUnknownSync(BudgetSpec)({ tokens: -5 })).toThrow();
  });
});
