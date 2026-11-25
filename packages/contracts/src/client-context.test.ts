import { Schema } from "effect";
import { expect, test } from "vitest";
import { AgentSessionPromptPayload, AgentSessionResumePayload, AgentSessionStartPayload, AgentSessionSteerPayload, CLIENT_ID_MAX, CLIENT_SELECTION_MAX, ClientContext } from "./index.ts";

const decode = Schema.decodeUnknownSync(ClientContext);

test("client_context_takes_the_editor_state_ids_only", () => {
  const ctx = { timeline: "tl1", selection: [{ kind: "item", id: "c1" }, { kind: "marker", id: "m1" }], playhead: "25/2", visible: { from: "10", to: "20" } };
  expect(decode(ctx)).toEqual(ctx);
  expect(decode({})).toEqual({});
  // Unknown fields are tolerated (arch D39).
  expect(decode({ timeline: "tl1", zoom: 3 })).toMatchObject({ timeline: "tl1" });
});

test("client_context_bounds", () => {
  const many = Array.from({ length: CLIENT_SELECTION_MAX + 1 }, (_, i) => ({ kind: "item", id: `c${i}` }));
  expect(() => decode({ selection: many })).toThrow();
  expect(() => decode({ selection: many.slice(1) })).not.toThrow();
  expect(() => decode({ selection: [{ kind: "item", id: "x".repeat(CLIENT_ID_MAX + 1) }] })).toThrow();
  for (const id of ["", "a b", "a\nb", "a<b", "a>b", "a\u0000b"]) expect(() => decode({ timeline: id }), JSON.stringify(id)).toThrow();
  expect(() => decode({ selection: [{ kind: "effect", id: "e1" }] })).toThrow();
  expect(() => decode({ playhead: "1.5" })).toThrow();
  expect(() => decode({ visible: { from: "1" } })).toThrow();
});

test("client_context_on_the_four_prompt_payloads", () => {
  const context = { selection: [{ kind: "item", id: "c1" }] };
  expect(Schema.decodeUnknownSync(AgentSessionPromptPayload)({ sessionId: "01s", text: "caption these", context }).context).toEqual(context);
  expect(Schema.decodeUnknownSync(AgentSessionSteerPayload)({ sessionId: "01s", text: "and these", context }).context).toEqual(context);
  expect(Schema.decodeUnknownSync(AgentSessionResumePayload)({ sessionId: "01s", prompt: "go on", context }).context).toEqual(context);
  expect(Schema.decodeUnknownSync(AgentSessionStartPayload)({ projectId: "01p", prompt: "hi", context }).context).toEqual(context);
  // Without it, as before.
  expect(Schema.decodeUnknownSync(AgentSessionPromptPayload)({ sessionId: "01s", text: "t" })).toEqual({ sessionId: "01s", text: "t" });
});

// #319 (arch D41): where the ids were read, each optional and valid alone; never validated against the branch.
test("branch_and_rev_accepted_each_alone", () => {
  expect(decode({ branch: "main" })).toEqual({ branch: "main" });
  expect(decode({ rev: 12 })).toEqual({ rev: 12 });
  expect(decode({ selection: [{ kind: "item", id: "c1" }], branch: "br1", rev: 0 })).toEqual({ selection: [{ kind: "item", id: "c1" }], branch: "br1", rev: 0 });
});

test("rev_bounds", () => {
  expect(decode({ rev: Number.MAX_SAFE_INTEGER })).toEqual({ rev: Number.MAX_SAFE_INTEGER });
  for (const rev of [-1, 1.5, Number.MAX_SAFE_INTEGER + 1, Number.POSITIVE_INFINITY, Number.NaN, "3"]) expect(() => decode({ rev }), String(rev)).toThrow();
});

test("branch_too_long_refused", () => {
  expect(() => decode({ branch: "b".repeat(CLIENT_ID_MAX + 1) })).toThrow();
  expect(() => decode({ branch: "b".repeat(CLIENT_ID_MAX) })).not.toThrow();
  for (const branch of ["", "a b", "a<b", "a\nb"]) expect(() => decode({ branch }), JSON.stringify(branch)).toThrow();
});
