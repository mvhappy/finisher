// A review item's `subject` keeps its stored shape (`{conflicts}` or `{pluginId}`) and is a union
// tagged by `kind` on the wire (#571 re-check); its actors are `{kind, session?, call?}`.
import { Schema } from "effect";
import { expect, test } from "vitest";
import { CommentSchema, ReviewItemSchema } from "./reviews.ts";

const item = (subject?: unknown) => ({
  id: "r1",
  projectId: "p1",
  kind: subject !== undefined && "pluginId" in (subject as object) ? "pluginSuggestion" : "mergeConflict",
  state: "open",
  title: "t",
  requestedBy: { principal: "agent:a1", actor: { kind: "agent", session: "s1", call: "c1" } },
  createdAt: 1,
  updatedAt: 1,
  rederived: false,
  ...(subject === undefined ? {} : { subject }),
});

test("a stored subject is tagged by kind on the wire and read back as stored", () => {
  const encode = Schema.encodeUnknownSync(ReviewItemSchema);
  const decode = Schema.decodeUnknownSync(ReviewItemSchema);
  const conflicts = { conflicts: [{ txId: "t1", reason: "deleted" }] };
  const wire = encode(item(conflicts)) as { subject: unknown; requestedBy: unknown };
  expect(wire.subject).toEqual({ kind: "conflicts", conflicts: conflicts.conflicts });
  expect(wire.requestedBy).toEqual({ principalId: "agent:a1", actor: { kind: "agent", session: "s1", call: "c1" } });
  expect(decode(wire).subject).toEqual(conflicts);

  const plugin = { pluginId: "@pub/p" };
  const pw = encode(item(plugin)) as { subject: unknown };
  expect(pw.subject).toEqual({ kind: "plugin", pluginId: "@pub/p" });
  expect(decode(pw).subject).toEqual(plugin);
  expect(encode(item())).not.toHaveProperty("subject");
});

test("a subject of neither stored shape does not encode", () => {
  expect(() => Schema.encodeUnknownSync(ReviewItemSchema)(item({ other: 1 }))).toThrow();
});

test("a comment's actor is typed", () => {
  const c = { id: "c1", itemId: "r1", principal: "local:local", actor: { kind: "user" }, body: "b", createdAt: 1 };
  expect(Schema.encodeUnknownSync(CommentSchema)(c)).toEqual({ ...c, principal: undefined, principalId: "local:local" } as never);
  expect(() => Schema.encodeUnknownSync(CommentSchema)({ ...c, actor: { session: "s" } })).toThrow();
});
