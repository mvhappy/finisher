// The neutral `toolCall` payload and the open kind lists of results (arch D51, D39; #322).
import { Schema } from "effect";
import { RpcSchema } from "effect/rpc";
import { describe, expect, it } from "vitest";
import { ContentBlock, ContentBlockOut, KnownNodeKind } from "./agent-events.ts";
import { AgentSessionPromptPayload, AgentSessionStartPayload, Approval, Node, Run, Session, WatchItem } from "./agent.ts";
import { KnownToolKind, NEUTRAL_MAX, ToolCallPayload } from "./agent-nodes.ts";
import { FinRpcs } from "./rpc.ts";

const decode = <A>(schema: Schema.Codec<A, unknown>, v: unknown) => Schema.decodeUnknownSync(schema as Schema.Codec<A, unknown, never, never>)(v);
const roundTrip = <A>(schema: Schema.Codec<A, unknown>, value: A) => {
  const s = schema as Schema.Codec<A, unknown, never, never>;
  expect(decode(s, JSON.parse(JSON.stringify(Schema.encodeSync(s)(value))))).toEqual(value);
};

const usage = { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0, moneyMicros: 0, estimated: false } as const;
const node = { id: "n1", runId: "r1", sessionId: "s1", seq: 3, kind: "toolCall", providerId: "call_1", callId: "c1", createdAt: 3 } as const;
/** The node as the wire carries it: its session is `session` (#571). */
const { sessionId: _sessionId, ...nodeRest } = node;
const wireNode = { ...nodeRest, session: node.sessionId };
const v2 = {
  v: 2,
  kind: "fin",
  commands: [
    { id: "clip.insert", name: "clip.insert", argv: ["clip", "insert", "a1", "--at", "1s"], args: { args: ["a1"], flags: { at: ["1s"] } } },
    { id: "future.cmd", name: "future.cmd", argv: ["future", "cmd"], argvMore: 3, unknown: true },
  ],
  more: 1,
  raw: { tool: "fin", input: { argv: ["clip", "insert", "a1", "--at", "1s"] } },
} as const;

describe("the neutral toolCall payload", () => {
  it("a v2 payload round-trips, alone and as a node's", () => {
    roundTrip(ToolCallPayload, v2);
    roundTrip(ToolCallPayload, { v: 2, kind: "shell", commands: [], opaque: true, raw: { tool: "Bash" } });
    roundTrip(Node, { ...node, payload: v2 });
    expect(NEUTRAL_MAX).toBe(2048);
  });

  it("types unknown and the parse's shape", () => {
    expect(() => decode(ToolCallPayload, { ...v2, v: 1 })).toThrow();
    expect(() => decode(ToolCallPayload, { ...v2, commands: [{ ...v2.commands[1], unknown: false }] })).toThrow();
    expect(() => decode(ToolCallPayload, { ...v2, commands: [{ ...v2.commands[0], args: { args: "a1", flags: {} } }] })).toThrow();
  });

  it("the kind is the journal's vocabulary, and open", () => {
    expect(KnownToolKind.literals).toEqual(["fin", "shell", "read", "write", "edit", "search", "webFetch", "webSearch", "mcp", "workspace", "other"]);
    expect(decode(ToolCallPayload, { ...v2, kind: "browser" }).kind).toBe("browser");
  });
});

describe("result kind lists are open; request lists are not (D39)", () => {
  it("a node of an unknown kind decodes with its payload", () => {
    expect(decode(Node, { ...wireNode, kind: "somethingNew", payload: { a: 1 } })).toEqual({ ...node, kind: "somethingNew", payload: { a: 1 } });
    expect(KnownNodeKind.literals).toContain("toolCall");
  });

  it("a session's harness, a run's trigger and an approval's kind take new values", () => {
    const session = {
      id: "s1", projectId: "p1", harness: "somethingNew", provider: "openai", model: "m", weights: "unknown", role: "editor", mode: "draft",
      base: { branch: "main", seq: 1 }, status: "idle", credentialId: "s1", budget: {}, usage, creator: { principal: { kind: "local", id: "local" } }, createdAt: 1,
    };
    expect(decode(Session, session).harness).toBe("somethingNew");
    expect(decode(Run, { id: "r1", session: "s1", seq: 1, trigger: "somethingNew", status: "completed", startedAt: 1, usage }).trigger).toBe("somethingNew");
    expect(decode(Approval, { id: "a1", session: "s1", kind: "somethingNew", status: "open", subject: {}, argsHash: "x", requestedAt: 1, expiresAt: 2 }).kind).toBe("somethingNew");
  });

  it("a request naming an unknown harness or attachment type is refused", () => {
    expect(() => decode(AgentSessionStartPayload, { projectId: "p", harness: "somethingNew" })).toThrow();
    expect(() => decode(AgentSessionPromptPayload, { sessionId: "s", text: "hi", attachments: [{ type: "video", data: "x" }] })).toThrow();
    expect(() => decode(ContentBlock, { type: "video", data: "x" })).toThrow();
  });

  it("a result's content block of an unknown type is kept whole", () => {
    expect(decode(ContentBlockOut, { type: "video", data: "x", seconds: 3 })).toEqual({ type: "video", data: "x", seconds: 3 });
    expect(decode(ContentBlockOut, { type: "text", text: "hi" })).toEqual({ type: "text", text: "hi" });
    expect(() => decode(ContentBlockOut, { type: "text", text: 3 })).toThrow();
  });

  it("a watch item of an unknown type is kept whole, through the stream's schema; a known one is still checked", () => {
    const success = FinRpcs.requests.get("agent.watch")!.successSchema;
    const item = (RpcSchema.isStreamSchema(success) ? success.success : success) as Schema.Codec<unknown, unknown>;
    expect(decode(item, { type: "presenceChanged", who: "x", at: [1] })).toEqual({ type: "presenceChanged", who: "x", at: [1] });
    expect(decode(WatchItem, { type: "nodeAdded", nodeInfo: { ...wireNode, kind: "handoff", payload: { to: "b" } } })).toMatchObject({ node: { kind: "handoff" } });
    expect(() => decode(item, { type: "statusChanged", status: 3 })).toThrow();
    // A delta of a kind this build does not know decodes through the stream (#611); its other fields are still checked.
    expect(decode(item, { type: "delta", runId: "r", kind: "plan", text: "x" })).toEqual({ type: "delta", runId: "r", kind: "plan", text: "x" });
    expect(() => decode(item, { type: "delta", runId: "r", kind: 3, text: "x" })).toThrow();
    expect(() => decode(item, { type: "delta", runId: "r", kind: "plan" })).toThrow();
    expect(() => decode(item, { type: 7 })).toThrow();
  });
});
