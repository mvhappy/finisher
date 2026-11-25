// A node's typed payload in results changes no byte (#740): a node of every known kind, as its
// writer gives it (keys in the writer's order, members no schema names), and one of an unknown
// kind, come back unchanged through `agent.watch`'s element.
import { Schema } from "effect";
import { describe, expect, it } from "vitest";
import { KnownNodeKind } from "./agent-events.ts";
import { STORED_CLASHES, strictPayloads } from "./agent-payloads.ts";
import { WatchItem } from "./agent.ts";

const Item = WatchItem as unknown as Schema.Codec<unknown, unknown, never, never>;
/** A node in the order the node's schema writes its fields (`nodeFields`); the payload in its writer's. */
const wire = (kind: string, payload?: unknown, ids: Record<string, unknown> = {}, blobRef?: string) => ({
  id: "n1",
  runId: "r1",
  session: "s1",
  seq: 4,
  kind,
  ...ids,
  ...(payload === undefined ? {} : { payload }),
  ...(blobRef === undefined ? {} : { blobRef }),
  createdAt: 1_700_000_000_000,
});

/** One node per known kind, each payload as its writer in finisherd builds it. */
const NODES: Record<KnownNodeKind, ReadonlyArray<ReturnType<typeof wire>>> = {
  userMessage: [
    wire("userMessage", { text: "cut the intro", clientContext: { timeline: "t1", selection: [{ kind: "item", id: "c1" }], playhead: "3/2", branch: "main", rev: 7 }, clientContextHead: 9, trigger: "prompt", attachments: [{ type: "image", mediaType: "image/png", data: "AA==" }] }),
    wire("userMessage", { text: "<hook-context>…</hook-context>", trigger: "hook", hookContext: { event: "SessionStart", hooks: ["h1"] } }),
    wire("userMessage", { role: "user", blocks: [{ type: "text", text: "hi" }] }),
  ],
  assistantMessage: [wire("assistantMessage", { role: "assistant", blocks: [{ type: "text", text: "done" }, { type: "audio", ref: "x" }] })],
  reasoning: [wire("reasoning", { text: "think", encrypted: { signature: "sig" } }), wire("reasoning", { encrypted: [{ type: "reasoning.encrypted", data: "x" }] })],
  plan: [wire("plan", { steps: [{ text: "probe", status: "completed" }, { text: "cut", status: "inProgress" }] })],
  toolCall: [
    wire("toolCall", { v: 2, kind: "fin", commands: [{ id: "clip.insert", name: "clip.insert", argv: ["clip", "insert"], args: { args: ["a1"], flags: { at: ["1s"] } } }], raw: { tool: "fin", input: { argv: ["clip", "insert"] } } }, { providerId: "call_1", callId: "c1" }),
    wire("toolCall", { v: 2, kind: "shell", commands: [], opaque: true, more: 2, raw: { tool: "Bash" } }, { providerId: "call_2", callId: "c2" }, "ab12"),
  ],
  toolResult: [wire("toolResult", { ok: true, output: { rev: 3 } }, { providerId: "call_1", callId: "c1" }), wire("toolResult", { ok: false, output: null }), wire("toolResult", { ok: true, output: "text" })],
  approval: [
    wire("approval", { requestId: "q1", kind: "provider", tool: "Bash", input: { command: "ls" }, decision: "allow", by: "policy", reason: "rule", rule: "allow-ls", layer: "user", escalation: { type: "classifier", reason: "r" } }),
    wire("approval", { approvalId: "a1", requestId: "q1", kind: "provider", tool: "Bash", status: "expired", reason: "runClosed", stop: true }),
    wire("approval", { kind: "harness", providerId: "p1", callId: "c1", decision: "deny", by: "harness", reviewer: "classifier", code: "X", risk: "high" }),
    wire("approval", { kind: "rule", decision: "allow", by: "policy", reason: "remembered", rule: "r1", layer: "local", command: "clip.insert", spelling: "clip.add" }),
  ],
  subagent: [wire("subagent", { child: "s2", status: "ended", reason: "briefDone", branch: "b2", summary: "ok" })],
  usage: [wire("usage", { input: 10, output: 5, cacheRead: 0, cacheWrite: 0, reasoning: 1, moneyMicros: 20, costBasis: "priced" })],
  notice: [
    wire("notice", { retry: { attempt: 1, code: "RATE", delayMs: 500 } }),
    wire("notice", { budget: "tokens", used: 80, limit: 100, at: 0.8 }),
    wire("notice", { review: { itemId: "i1", branch: "b1", headSeq: 4 } }),
    wire("notice", { sandboxViolation: { op: "write", profile: "agent", rootKind: "project" } }),
    wire("notice", { hook: "hookPrompt" }),
    wire("notice", { duplicateToolCall: "p1" }),
  ],
  error: [wire("error", { code: "BUDGET_EXCEEDED", message: "over", details: { kind: "tokens" }, fix: "raise it" })],
  summary: [wire("summary", { prompt: "compact-v1", text: "so far" })],
  note: [wire("note", { text: "remember this" })],
};

const roundTrip = (v: unknown) => {
  const json = JSON.stringify(v);
  const decoded = Schema.decodeUnknownSync(Item)(JSON.parse(json));
  expect(JSON.stringify(Schema.encodeUnknownSync(Item)(decoded))).toBe(json);
  return decoded as { node: { kind: string; sessionId: string; payload?: unknown } };
};

describe("agent.watch's node, typed by its kind (#740)", () => {
  it("a node of every known kind comes back byte for byte", () => {
    expect(Object.keys(NODES).sort()).toEqual([...KnownNodeKind.literals].sort());
    for (const nodes of Object.values(NODES)) {
      for (const n of nodes) {
        const d = roundTrip({ type: "nodeAdded", nodeInfo: n });
        expect(d.node).toEqual({ ...n, session: undefined, sessionId: "s1" } as unknown);
      }
    }
  });

  it("a node without its payload (kept in a blob) comes back unchanged", () => {
    roundTrip({ type: "nodeAdded", nodeInfo: wire("toolResult", undefined, {}, "cd34") });
  });

  it("a node of an unknown kind is kept whole, in its writer's order", () => {
    const n = { id: "n9", runId: "r1", session: "s1", seq: 9, kind: "handoff", payload: { to: "b", nested: [1, { x: null }] }, createdAt: 5, later: true };
    const d = roundTrip({ type: "nodeAdded", nodeInfo: n });
    expect(d.node.kind).toBe("handoff");
    expect(d.node.sessionId).toBe("s1");
    expect(d.node.payload).toEqual(n.payload);
  });

  it("strict (tests, FIN_STRICT_ERRORS=1): a known kind's payload that is not its kind's is refused", () => {
    expect(strictPayloads()).toBe(true);
    expect(() => Schema.decodeUnknownSync(Item)({ type: "nodeAdded", nodeInfo: wire("note", { text: 3 }) })).toThrow();
    expect(() => Schema.decodeUnknownSync(Item)({ type: "nodeAdded", nodeInfo: wire("toolResult", { output: 1 }) })).toThrow();
    expect(() => Schema.encodeUnknownSync(Item)({ type: "nodeAdded", node: { ...wire("toolCall", { v: 2, kind: "shell", commands: [], raw: { tool: "Bash" }, more: true }), session: undefined, sessionId: "s1" } })).toThrow();
  });

  it("production: a stored payload that is not its kind's passes through as stored (#771)", () => {
    const was = process.env.FIN_STRICT_ERRORS;
    process.env.FIN_STRICT_ERRORS = "0";
    try {
      expect(strictPayloads()).toBe(false);
      for (const n of [wire("note", { text: 3 }), wire("toolResult", { output: 1 }), wire("toolCall", { v: 2, kind: "shell", commands: [], raw: { tool: "Bash" }, more: true })]) {
        const d = roundTrip({ type: "nodeAdded", nodeInfo: n });
        expect(d.node.payload).toEqual(n.payload);
      }
    } finally {
      if (was === undefined) delete process.env.FIN_STRICT_ERRORS;
      else process.env.FIN_STRICT_ERRORS = was;
    }
  });

  it("the stored keys are typed and marked stored in the payload's JSON Schema (#771)", () => {
    const json = JSON.stringify(Schema.toJsonSchemaDocument(Item as unknown as Schema.Top));
    for (const name of Object.keys(STORED_CLASHES)) expect(json).toContain(`{"x-stored":"${name}"}`);
  });
});
