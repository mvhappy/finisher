// The browser client's wire (#317, arch D49) against the frames `fin` is tested against
// (`crates/fin/tests/fixtures/rpc/*.ndjson`, read-only; `crates/fin/tests/rpc_contract.rs`).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { PROTOCOL_MIN, PROTOCOL_VERSION, WS_PROTOCOL_PREFIX, WS_TICKET_PREFIX } from "@finisher/contracts";
import { describe, expect, it } from "vitest";
import { CLIENT_PROTOCOL, decodeFrames, encodeAck, encodeInterrupt, encodeRequest, exitResult, PROTOCOL_PREFIX, TICKET_PREFIX } from "../src/rpc/wire.ts";

const FIXTURES = join(import.meta.dirname, "../../../crates/fin/tests/fixtures/rpc");
const fixture = (name: string): string => readFileSync(join(FIXTURES, name), "utf8");
const lines = (name: string): string[] => fixture(name).split("\n").filter((l) => l.length > 0);
const SUBSCRIBE = { projectId: "01fixtureproject0000000000", branch: "main", fromRev: 1, generation: { incarnation: "01fixtureincarnation000000", n: 0 } };

describe("wire", () => {
  it("constants_match_contracts", () => {
    // The page loads nothing of `@finisher/contracts` at run time (types only), so the wire
    // keeps its own copies; they must be the contracts' values.
    expect(CLIENT_PROTOCOL).toEqual({ min: PROTOCOL_MIN, max: PROTOCOL_VERSION });
    expect(PROTOCOL_PREFIX).toBe(WS_PROTOCOL_PREFIX);
    expect(TICKET_PREFIX).toBe(WS_TICKET_PREFIX);
  });

  it("hello_request_matches_fixture", () => {
    // Byte-equal: the encoder writes the frame's keys in the order `fin` does.
    expect(lines("hello.request.ndjson")).toEqual([encodeRequest("1", "server.hello", {}).trimEnd()]);
  });

  it("subscribe_request_matches_fixture", () => {
    // Byte-equal, the whole client side of the captured exchange: the request, one `Ack` per
    // chunk (two chunks answered), then the `Interrupt` of a consumer that stopped.
    const sent = [encodeRequest("1", "ops.subscribe", SUBSCRIBE), encodeAck("1"), encodeAck("1"), encodeInterrupt("1")].map((f) => f.trimEnd());
    expect(sent).toEqual(lines("ops-subscribe.request.ndjson"));
    const stale = { ...SUBSCRIBE, generation: { incarnation: "an-older-database", n: 0 } };
    expect([encodeRequest("1", "ops.subscribe", stale).trimEnd()]).toEqual(lines("ops-subscribe-stale.request.ndjson"));
  });

  it("frames_end_with_a_newline", () => {
    // NDJSON (`RpcSerialization.layerNdjson`, `apps/finisherd/src/transport.ts`).
    expect(encodeRequest("7", "x", {}).endsWith("}\n")).toBe(true);
    expect(encodeAck("7")).toBe('{"_tag":"Ack","requestId":"7"}\n');
  });

  it("stale_subscribe_error_decodes", () => {
    const { frames, skipped } = decodeFrames(fixture("ops-subscribe-stale.response.ndjson"));
    expect(skipped).toBe(0);
    expect(frames).toHaveLength(1);
    const exit = frames[0]!;
    if (exit._tag !== "Exit") throw new Error("not an Exit");
    expect(exit.requestId).toBe("1");
    const result = exitResult(exit.exit);
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.error).toEqual({
      code: "HISTORY_REWOUND",
      message: "the history of main was rewound or rebuilt since the caller read it",
      details: {
        branch: "main",
        rev: 0,
        reason: "GENERATION",
        generation: 0,
        incarnation: "01fixtureincarnation000000",
        expected: 0,
        expectedIncarnation: "an-older-database",
      },
      fix: "read main again (snapshot.get) and subscribe from that rev",
      // The class the server stamped (#323 Task 3b).
      class: "conflict",
    });
  });

  it("subscribe_answers_decode", () => {
    const { frames } = decodeFrames(fixture("ops-subscribe.response.ndjson"));
    expect(frames.map((f) => f._tag)).toEqual(["Chunk", "Chunk", "Exit"]);
    const revs = frames.flatMap((f) => (f._tag === "Chunk" ? f.values.map((v) => (v as { rev: number }).rev) : []));
    expect(revs).toEqual([2, 3, 4]);
    const last = frames[2]!;
    if (last._tag !== "Exit") throw new Error("not an Exit");
    // An exit of interrupts only (the client stopped the stream): not a `FinError`.
    const result = exitResult(last.exit);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.error).toBeInstanceOf(Error);
  });

  it("unary_answers_decode", () => {
    const hello = decodeFrames(fixture("hello.response.ndjson")).frames[0]!;
    if (hello._tag !== "Exit") throw new Error("not an Exit");
    const ok = exitResult(hello.exit);
    expect(ok.ok).toBe(true);
    if (ok.ok) expect((ok.value as { protocolVersion: number }).protocolVersion).toBe(2);
    const missing = decodeFrames(fixture("subscribe-error.response.ndjson")).frames[0]!;
    if (missing._tag !== "Exit") throw new Error("not an Exit");
    const err = exitResult(missing.exit);
    expect(err.ok ? undefined : err.error).toMatchObject({ code: "PROJECT_NOT_FOUND", details: { projectId: "nope" } });
    const commit = decodeFrames(fixture("tx-commit.response.ndjson")).frames[0]!;
    if (commit._tag !== "Exit") throw new Error("not an Exit");
    const record = exitResult(commit.exit);
    expect(record.ok ? record.value : undefined).toMatchObject({ rev: 1, bindings: { $a: "a1_fxtg" } });
  });

  it("unknown_frame_skipped", () => {
    // Arch D39: a frame of an unknown `_tag` is skipped and counted; an unknown field is ignored.
    const text = [
      '{"_tag":"Hint","requestId":"1","whatever":true}',
      '{"_tag":"Chunk","requestId":"1","values":[{"rev":2}],"weight":3}',
      '{"_tag":"Pong"}',
      '{"_tag":"Exit","requestId":"1","exit":{"_tag":"Success","value":null},"extra":{}}',
      "",
    ].join("\n");
    const { frames, skipped } = decodeFrames(text);
    expect(skipped).toBe(1);
    expect(frames.map((f) => f._tag)).toEqual(["Chunk", "Pong", "Exit"]);
    expect(frames[0]).toEqual({ _tag: "Chunk", requestId: "1", values: [{ rev: 2 }] });
  });

  it("malformed_frames_throw", () => {
    expect(() => decodeFrames("not json\n")).toThrow();
    expect(() => decodeFrames('{"_tag":"Chunk","requestId":"1"}\n')).toThrow();
    expect(() => decodeFrames('{"_tag":"Exit","requestId":"1","exit":{"_tag":"Maybe"}}\n')).toThrow();
    expect(() => decodeFrames("[1]\n")).toThrow();
  });

  it("die_and_uncoded_fail_are_internal", () => {
    // As `fin` (`crates/fin/src/client.rs` `failure`): a defect is the server's bug, not a
    // transport failure a session would retry.
    const die = exitResult({ _tag: "Failure", cause: [{ _tag: "Die", defect: "boom" }] });
    expect(die.ok ? undefined : die.error).toMatchObject({ code: "INTERNAL", details: { defect: "boom" } });
    const uncoded = exitResult({ _tag: "Failure", cause: [{ _tag: "Fail", error: { reason: "x" } }] });
    expect(uncoded.ok ? undefined : uncoded.error).toMatchObject({ code: "INTERNAL", details: { error: { reason: "x" } } });
    // The first `Fail` carrying a `FinError` wins over defects and interrupts beside it.
    const mixed = exitResult({
      _tag: "Failure",
      cause: [{ _tag: "Interrupt", fiberId: 1 }, { _tag: "Die", defect: "d" }, { _tag: "Fail", error: { _tag: "FinError", code: "ENGINE_CLOSED", message: "closed" } }],
    });
    expect(mixed.ok ? undefined : mixed.error).toEqual({ code: "ENGINE_CLOSED", message: "closed", details: {} });
  });

  it("a_failure_keeps_the_class_the_server_stamped", () => {
    // #323 Task 3b: what to do about a code this page does not know; a non-string class is dropped.
    const fail = (error: unknown) => exitResult({ _tag: "Failure", cause: [{ _tag: "Fail", error }] });
    const stamped = fail({ _tag: "FinError", code: "NEWER_CODE", message: "m", details: {}, class: "unavailable" });
    expect(stamped.ok ? undefined : stamped.error).toEqual({ code: "NEWER_CODE", message: "m", details: {}, class: "unavailable" });
    const odd = fail({ _tag: "FinError", code: "NEWER_CODE", message: "m", details: {}, class: 5 });
    expect(odd.ok ? undefined : odd.error).toEqual({ code: "NEWER_CODE", message: "m", details: {} });
  });

  it("interrupt_only_exit_is_not_coded", () => {
    const r = exitResult({ _tag: "Failure", cause: [{ _tag: "Interrupt", fiberId: 1 }] });
    expect(r.ok ? undefined : r.error).toBeInstanceOf(Error);
    expect(r.ok ? undefined : (r.error as { code?: unknown }).code).toBeUndefined();
  });

  it("failure_cause_as_object_decodes", () => {
    // `fin` accepts a cause given as one reason object as well as an array of them.
    const text = '{"_tag":"Exit","requestId":"1","exit":{"_tag":"Failure","cause":{"_tag":"Fail","error":{"_tag":"FinError","code":"CONFLICT","message":"m"}}}}\n';
    const frame = decodeFrames(text).frames[0]!;
    if (frame._tag !== "Exit") throw new Error("not an Exit");
    const r = exitResult(frame.exit);
    expect(r.ok ? undefined : r.error).toEqual({ code: "CONFLICT", message: "m", details: {} });
    expect(() => decodeFrames('{"_tag":"Exit","requestId":"1","exit":{"_tag":"Failure","cause":"x"}}\n')).toThrow();
  });
});
