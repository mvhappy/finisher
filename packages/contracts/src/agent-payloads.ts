// A node's payload in results, one schema per kind, and the node as results carry it: a union
// tagged by the node's `kind` with D39's open last member (#740; agent spec §3.2, §11.2).
//
// - **Kept whole.** A payload is relayed as stored: its keys in its writer's order, members this
//   build does not name kept (D39). Effect's structs write their own field order and drop other
//   keys, so each payload's schema (`kept`) checks the value against its kind's tolerant record
//   and passes the object through untouched; its JSON Schema is that record.
// - **Named members.** Each kind names the members Finisher's writers give it a type for. A
//   member stays in the record's rest, unnamed, where it is the provider's or a tool's own value
//   (a call's `raw.input`, a result's `output`, reasoning's `encrypted`, an approval's `input`)
//   or where a notice is an adapter's (`{<name>: details}`).
// - **Stored keys.** A stored key whose name breaks a convention another output's key sets keeps
//   its name, as stored shapes never change (#771 renamed the media results only): it is typed
//   and marked stored (`storedKey`, `"x-stored": "<Name>"` that `STORED_KEYS` in
//   `scripts/output-conventions.mjs` lists), outside the key-type and session rules
//   (`STORED_CLASHES`; agent spec §11.2).
// - **Strict in tests only.** A payload that does not match its kind's record fails only under
//   `FIN_STRICT_ERRORS=1` (tests, the switch the RPC errors' strict check reads); in production it
//   passes through as stored, so a stored payload never ends `agent.watch`'s stream.
// - **The tag.** The payload has no tag of its own; its node's `kind` is the tag. So the node,
//   not the payload, is the union: one branch per known kind with that kind's payload, and an
//   unknown kind's node kept whole (its payload in the rest), as `otherTyped` keeps an item.
import { Schema, SchemaTransformation } from "effect";
import { ContentBlockOut, KnownNodeKind } from "./agent-events.ts";
import { ToolKind } from "./agent-nodes.ts";

const Count = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0));
const Str = Schema.String;
const opt = Schema.optionalKey;
const rest = [Schema.Record(Schema.String, Schema.Unknown)] as const;

/** A tolerant record: `fields` typed, any other member kept (D39). */
const tolerant = <F extends Schema.Struct.Fields>(fields: F) => Schema.StructWithRest(Schema.Struct(fields), rest);

/** The JSON Schema of `s`, inline (a payload's schemas name no definitions). */
function inline(s: Schema.Top): Record<string, unknown> {
  const doc = Schema.toJsonSchemaDocument(s);
  if (Object.keys(doc.definitions ?? {}).length > 0) throw new Error("a kept payload's schema must not reference definitions");
  return doc.schema as Record<string, unknown>;
}

/**
 * Whether payloads are checked against their kind (#771): only under `FIN_STRICT_ERRORS=1`, the
 * tests' switch (`vitest.config.ts`, `scripts/e2e.mjs`, `fin`'s test server), read at each check.
 */
export const strictPayloads = (): boolean => (globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env?.FIN_STRICT_ERRORS === "1";

/**
 * An object passed through untouched (its key order and members it does not name kept): typed as
 * `typed`'s type; its JSON Schema `typed`'s. Checked against `typed` only when `strictPayloads()`:
 * a test fails on a writer that broke its kind's record, production relays the payload as stored.
 */
export function kept<S extends Schema.Top>(typed: S): Schema.Codec<S["Type"], { readonly [k: string]: unknown }> {
  const is = Schema.is(typed as unknown as Schema.Codec<unknown>);
  const json = inline(typed);
  // On `Any` (`{}`), the filter's JSON Schema is the whole schema, not an `allOf` member (`Unknown` drops it).
  return Schema.Any.check(Schema.makeFilter((v) => !strictPayloads() || is(v), { expected: "the payload of its kind", toJsonSchema: () => json })) as unknown as Schema.Codec<S["Type"], { readonly [k: string]: unknown }>;
}

/**
 * A stored key's value: typed by `s`, its JSON Schema marked `"x-stored": name` (a name
 * `STORED_KEYS` lists), so the output conventions see it as stored, not unnamed (#771).
 */
const storedKey = <S extends Schema.Top>(name: keyof typeof STORED_CLASHES, s: S): S =>
  (s as unknown as Schema.Codec<unknown>).check(Schema.makeFilter(() => true, { toJsonSchema: () => ({ "x-stored": name }) })) as unknown as S;

const Blocks = Schema.Array(ContentBlockOut);

/**
 * The stored payload keys whose names break a convention another output's key sets, kept as
 * stored (#771: the ruling renamed the media results only; stored shapes never change), by the
 * name their `x-stored` marker gives (`STORED_KEYS` in `scripts/output-conventions.mjs` lists the
 * same): where each stands and its clash.
 */
export const STORED_CLASHES = {
  NodeBlocks: "userMessage's and assistantMessage's `blocks`, a list of content blocks; a number in apply, batch and caption.import (resolved.blocks)",
  NodePlayhead: "userMessage's `clientContext.playhead`, a Rational string; an object in presence.subscribe",
  NodeCommandArgs: "toolCall's `commands[].args`, fin's parse, an object; a list in the parse's own `args`",
  NodeMore: "toolCall's `more`, a count; a boolean in workspace.gc, agent.session.delete and library.lookup",
  NodeApprovalRule: "approval's `rule`, a rule's name; an object in agent.approval.answer and agent.rules.add",
  NodeSubagentChild: "subagent's `child`, a session id under OUTPUT_SESSION_KEY's `child` (agent.session.wait renames it `session`)",
  NodeSandboxProfile: "notice's `sandboxViolation.profile`, a sandbox profile's name; a number in asset.probe",
  NodeNoticeBudget: "notice's `budget`, a budget kind; an object in agent.context and the session records",
} as const;

/** What a person said (`saidPayload`), a hook's context, or a CLI's echoed user message (`{role, blocks}`). */
const UserMessagePayload = tolerant({
  text: opt(Str),
  clientContext: opt(tolerant({ timeline: opt(Str), selection: opt(Schema.Array(tolerant({ kind: Str, id: Str }))), visible: opt(tolerant({ from: Str, to: Str })), playhead: opt(storedKey("NodePlayhead", Str)), branch: opt(Str), rev: opt(Count) })),
  clientContextHead: opt(Count),
  trigger: opt(Str),
  attachments: opt(Blocks),
  hookContext: opt(tolerant({ event: Str })),
  role: opt(Str),
  blocks: opt(storedKey("NodeBlocks", Blocks)),
});
const AssistantMessagePayload = tolerant({ role: Str, blocks: opt(storedKey("NodeBlocks", Blocks)) });
const ReasoningPayload = tolerant({ text: opt(Str), summary: opt(Str) });
const PlanPayload = tolerant({ steps: Schema.Array(tolerant({ text: Str, status: Str })) });
/** `ToolCallPayload` as results read it: its lists open, `raw` the provider's form. */
const ToolCallOut = tolerant({
  v: Count,
  kind: ToolKind,
  commands: Schema.Array(tolerant({ id: Str, name: Str, argv: Schema.Array(Str), argvMore: opt(Count), unknown: opt(Schema.Boolean), args: opt(storedKey("NodeCommandArgs", tolerant({ args: Schema.Array(Str), flags: Schema.Record(Str, Schema.Array(Str)) }))) })),
  opaque: opt(Schema.Boolean),
  more: opt(storedKey("NodeMore", Count)),
  raw: tolerant({ tool: Str }),
});
const ToolResultPayload = tolerant({ ok: Schema.Boolean });
/** A decision on a provider's request, a CLI's own (`by: harness`) or a lifted rule's (#747). */
const ApprovalPayload = tolerant({
  kind: Str,
  decision: opt(Str),
  by: opt(Str),
  reason: opt(Str),
  status: opt(Str),
  approvalId: opt(Str),
  requestId: opt(Str),
  tool: opt(Str),
  providerId: opt(Str),
  callId: opt(Str),
  answeredBy: opt(Str),
  reviewer: opt(Str),
  code: opt(Str),
  risk: opt(Str),
  layer: opt(Str),
  command: opt(Str),
  spelling: opt(Str),
  rule: opt(storedKey("NodeApprovalRule", Str)),
  escalation: opt(tolerant({ type: Str, reason: opt(Str), code: opt(Str), classifierApprovable: opt(Schema.Boolean) })),
});
/** `ChildResult`. */
const SubagentPayload = tolerant({ status: Str, reason: opt(Str), branch: opt(Str), summary: opt(Str), child: opt(storedKey("NodeSubagentChild", Str)) });
const UsagePayload = tolerant({ input: Count, output: Count, cacheRead: Count, cacheWrite: Count, reasoning: Count, moneyMicros: Count, costBasis: opt(Str), estimated: opt(Schema.Boolean) });
/** The runtime's own notices; an adapter's (`{<name>: details}`) and the rest are kept unnamed. */
const NoticePayload = tolerant({
  duplicateToolCall: opt(Str),
  unmatchedToolResult: opt(Str),
  unknownEvent: opt(Str),
  review: opt(tolerant({ itemId: opt(Str), branch: Str, headSeq: Count })),
  sandboxViolation: opt(tolerant({ op: Str, rootKind: Str, profile: opt(storedKey("NodeSandboxProfile", Str)) })),
  budget: opt(storedKey("NodeNoticeBudget", Str)),
});
const ErrorPayload = tolerant({ code: Str, message: Str, details: opt(Schema.Record(Schema.String, Schema.Unknown)), fix: opt(Str) });
const SummaryPayload = tolerant({ prompt: Str, text: Str });
const NotePayload = tolerant({ text: Str });

/** Each known node kind's payload, as results read it. */
export const NODE_PAYLOADS = {
  userMessage: UserMessagePayload,
  assistantMessage: AssistantMessagePayload,
  reasoning: ReasoningPayload,
  plan: PlanPayload,
  toolCall: ToolCallOut,
  toolResult: ToolResultPayload,
  approval: ApprovalPayload,
  subagent: SubagentPayload,
  usage: UsagePayload,
  notice: NoticePayload,
  error: ErrorPayload,
  summary: SummaryPayload,
  note: NotePayload,
} as const satisfies Record<KnownNodeKind, Schema.Top>;

/**
 * The node as results carry it (D39): one branch per known kind, its `kind` the literal and its
 * payload that kind's, then a node of any other kind kept whole. `fields` are the node's own (its
 * `kind` and `payload` replaced); the session is `session` on the wire (#571).
 */
export function nodeOut<F extends Schema.Struct.Fields>(fields: F) {
  const known = KnownNodeKind.literals.map((k) =>
    Schema.Struct({ ...fields, kind: Schema.Literal(k), payload: opt(kept(NODE_PAYLOADS[k])) }).pipe(Schema.encodeKeys({ sessionId: "session" })),
  );
  return Schema.Union([...known, otherNode(fields)]);
}

/** A node's type with `kind` any string and its payload unknown (`session` its wire name). */
type Other<T> = { readonly [K in keyof T as K extends "kind" | "payload" ? never : K]: T[K] } & { readonly kind: string; readonly payload?: unknown };
type Wire<T> = { readonly [K in keyof T as K extends "sessionId" ? "session" : K]: T[K] };

/** A node of a kind this build does not know: its named fields typed, the rest (its payload) kept, in its writer's order. */
function otherNode<F extends Schema.Struct.Fields>(fields: F): Schema.Codec<Other<Schema.Struct<F>["Type"]>, Wire<Other<Schema.Struct<F>["Type"]>>> {
  const known = new Set<string>(KnownNodeKind.literals);
  const kind = Str.check(Schema.makeFilter((k: string) => !known.has(k), { expected: `a kind other than ${KnownNodeKind.literals.join(", ")}` }));
  const { sessionId, payload: _p, ...others } = fields as Schema.Struct.Fields;
  const wire = tolerant({ ...others, session: sessionId!, kind });
  const is = Schema.is(wire as unknown as Schema.Codec<unknown>);
  const json = inline(wire);
  const rename = (from: string, to: string) => (o: unknown): unknown => Object.fromEntries(Object.entries(o as object).map(([k, v]) => [k === from ? to : k, v]));
  return Schema.Any.check(Schema.makeFilter((v) => is(v), { expected: "a node of another kind", toJsonSchema: () => json })).pipe(
    Schema.decodeTo(Schema.Unknown, SchemaTransformation.transform<unknown, unknown>({ decode: rename("session", "sessionId"), encode: rename("sessionId", "session") })),
  ) as unknown as Schema.Codec<Other<Schema.Struct<F>["Type"]>, Wire<Other<Schema.Struct<F>["Type"]>>>;
}
