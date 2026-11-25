// Stream readers skip union and enum members they do not know (arch D39, #299): a newer server
// may send them on any stream, and an older reader must keep working.
import { AgentSessionPromptPayload, ContentBlockOut, FinRpcs, type Node, type PendingView } from "@finisher/contracts";
import type { WireWatchItem as WatchItem } from "../src/agent/console-wire.ts";
import { Schema } from "effect";
import { RpcSchema } from "effect/rpc";
import { describe, expect, test } from "vitest";
import { itemLine, nodeLine } from "../src/agent/console.ts";
import { Requests } from "../src/console/commands/pair.ts";

const pending = (pendingId: string) => ({ pendingId }) as unknown as PendingView;

describe("the console's stream readers", () => {
  test("pair_pending_unknown_kind_is_skipped", () => {
    const r = new Requests();
    r.take({ kind: "snapshot", pending: [pending("a")] } as never);
    // A kind this console does not know, even one naming the request, does not end it.
    r.take({ kind: "moved", pendingId: "a" } as never);
    r.take({ kind: "added", pending: pending("b") } as never);
    expect(r.next()?.view.pendingId).toBe("a");
    expect(r.next()?.view.pendingId).toBe("b");
    expect(r.next()).toBeUndefined();
    // The known end still drops a request.
    r.take({ kind: "added", pending: pending("c") } as never);
    r.take({ kind: "ended", pendingId: "c", state: "expired" } as never);
    expect(r.next()).toBeUndefined();
  });

  test("agent_watch_unknown_item_type_has_no_line", () => {
    expect(itemLine({ type: "presenceChanged", who: "x" } as unknown as WatchItem)).toBeUndefined();
    expect(itemLine({ type: "statusChanged", status: "idle" } as unknown as WatchItem)).toBe("-- idle");
  });

  test("agent_node_of_an_unknown_kind_is_shown_generically", () => {
    const n = { seq: 7, kind: "handoff", payload: { to: "b" } } as unknown as Node;
    expect(nodeLine(n)).toBe('#7 handoff  {"to":"b"}');
  });

  test("agent_tool_call_line_reads_v2 (#322): the provider's form, the blob named when the input is in it", () => {
    const v2 = { v: 2, kind: "fin", commands: [{ id: "undo", name: "undo", argv: ["undo"] }], raw: { tool: "fin", input: { argv: ["undo"] } } };
    expect(nodeLine({ seq: 3, kind: "toolCall", payload: v2 } as unknown as Node)).toBe('#3 toolCall  fin {"argv":["undo"]}');
    const split = { seq: 4, kind: "toolCall", payload: { ...v2, raw: { tool: "fin" } }, blobRef: "ab".repeat(32) } as unknown as Node;
    expect(nodeLine(split)).toBe(`#4 toolCall  fin (large: ${"ab".repeat(6)}…)`);
  });
});

describe("agent.watch's items (#322, D39)", () => {
  const success = FinRpcs.requests.get("agent.watch")!.successSchema;
  const decode = Schema.decodeUnknownSync((RpcSchema.isStreamSchema(success) ? success.success : success) as Schema.Codec<unknown, unknown, never, never>);

  test("a result's content block of an unknown type is kept whole (ContentBlockOut)", () => {
    // Node payloads are `Unknown` today, so no result schema closes content blocks yet: this is
    // the schema a client reads a block with.
    const block = Schema.decodeUnknownSync(ContentBlockOut);
    expect(block({ type: "video", uri: "x", seconds: 3 })).toEqual({ type: "video", uri: "x", seconds: 3 });
    expect(block({ type: "text", text: "hi" })).toEqual({ type: "text", text: "hi" });
    expect(() => block({ type: "image", data: "x" })).toThrow();
  });

  test("agent_watch_keeps_unknown_item_types", () => {
    const newer = { type: "presenceChanged", who: { kind: "person", id: "u" } };
    expect(decode(newer)).toEqual(newer);
    expect(itemLine(decode(newer) as WatchItem)).toBeUndefined();
  });

  test("a prompt with an unknown attachment type is refused", () => {
    const prompt = Schema.decodeUnknownSync(AgentSessionPromptPayload);
    expect(() => prompt({ sessionId: "s", text: "hi", attachments: [{ type: "text", text: "a" }] })).not.toThrow();
    expect(() => prompt({ sessionId: "s", text: "hi", attachments: [{ type: "video", uri: "x" }] })).toThrow();
  });
});
