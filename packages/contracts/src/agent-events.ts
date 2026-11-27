// The agent runtime's provider events and enums (sub-project 7 §3.2, §4.1; plan 7A Decision 5).
// TS-owned control-plane state, so Effect Schemas here rather than generated types, except the
// enums the journal sends on fin-core's wire forms (`Harness`, `Mode`: generated, #618). Adapters
// emit only `ProviderEvent`s; the runtime turns them into nodes.
import { Schema } from "effect";
import { open, otherTyped } from "./agent-nodes.ts";
import { AgentModeSchema, HarnessSchema } from "./generated/schemas.ts";

/** fin-core's `Harness`, generated (#618): the journal writer sends it on fin-core's wire forms. */
export const Harness = HarnessSchema;
export type Harness = typeof Harness.Type;

/** fin-core's `AgentMode`, generated (#618). */
export const Mode = AgentModeSchema;
export type Mode = typeof Mode.Type;

export const SessionStatus = Schema.Literals(["starting", "idle", "running", "waitingApproval", "interrupted", "ended"]);
export type SessionStatus = typeof SessionStatus.Type;

/** The node kinds this build writes (the server's writer type). */
export const KnownNodeKind = Schema.Literals([
  "userMessage",
  "assistantMessage",
  "reasoning",
  "plan",
  "toolCall",
  "toolResult",
  "approval",
  "subagent",
  "usage",
  "notice",
  "error",
  "summary",
  "note", // `fin note` (7G Task 7): payload `{text}`
]);
export type KnownNodeKind = typeof KnownNodeKind.Type;
/** A result's node kind: open (D39), so a reader one version behind keeps a newer kind's node. */
export const NodeKind = open(KnownNodeKind);
export type NodeKind = typeof NodeKind.Type;

const Count = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0));

/** A starter's or a role's budget for a session; absent fields take the defaults. */
export const BudgetSpec = Schema.Struct({
  tokens: Schema.optionalKey(Count),
  moneyMicros: Schema.optionalKey(Count),
  wallMs: Schema.optionalKey(Count),
  modelCallsPerRun: Schema.optionalKey(Count),
  toolCallsPerRun: Schema.optionalKey(Count),
});
export type BudgetSpec = typeof BudgetSpec.Type;

/** `{code, message, details, fix?}`, as a plain value inside an event. */
export const ErrorShape = Schema.Struct({
  code: Schema.String,
  message: Schema.String,
  details: Schema.Unknown,
  fix: Schema.optionalKey(Schema.String),
});

export const ContentBlock = Schema.Union([
  Schema.Struct({ type: Schema.Literal("text"), text: Schema.String }),
  Schema.Struct({ type: Schema.Literal("image"), mediaType: Schema.String, data: Schema.String }),
]);
export type ContentBlock = typeof ContentBlock.Type;
/** A result's content block (D39): the known ones, checked, and a block of any other `type` kept whole. Requests take `ContentBlock`. */
export const ContentBlockOut = Schema.Union([...ContentBlock.members, otherTyped(["text", "image"])]);
export type ContentBlockOut = typeof ContentBlockOut.Type;

const ev = <T extends string, F extends Schema.Struct.Fields>(type: T, fields: F) =>
  Schema.Struct({ type: Schema.Literal(type), ...fields });

/**
 * A turn began. `providerTurnId` (plan 7E Decision 18): the provider's own id for it, where the
 * provider names its turns (Codex: one event per Codex turn, once `turn/start` named it); the
 * runtime records each with the run it started in (`run_provider_turns`), for a rollback.
 */
const TurnStarted = ev("turnStarted", { providerTurnId: Schema.optionalKey(Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(128))) });
const MessageDelta = ev("messageDelta", { text: Schema.String });
const Message = ev("message", { role: Schema.Literals(["assistant", "user"]), blocks: Schema.Array(ContentBlock) });
const ReasoningDelta = ev("reasoningDelta", { text: Schema.String });
const Reasoning = ev("reasoning", {
  text: Schema.optionalKey(Schema.String),
  summary: Schema.optionalKey(Schema.String),
  /** Opaque provider reasoning, sent back unchanged on the next call. */
  encrypted: Schema.optionalKey(Schema.Unknown),
});
const Plan = ev("plan", {
  steps: Schema.Array(Schema.Struct({ text: Schema.String, status: Schema.Literals(["pending", "inProgress", "completed"]) })),
});
const ToolStarted = ev("toolStarted", { providerId: Schema.String, tool: Schema.String, input: Schema.Unknown });
const ToolOutputDelta = ev("toolOutputDelta", { providerId: Schema.String, text: Schema.String });
const ToolCompleted = ev("toolCompleted", { providerId: Schema.String, ok: Schema.Boolean, output: Schema.Unknown });
/** The most characters a CLI's word on a decision may hold (its reason; a type or code is shorter). */
export const DECISION_REASON_MAX = 4096;
const DECISION_CODE_MAX = 128;
const Capped = (n: number) => Schema.String.check(Schema.isMaxLength(n));
/**
 * Why a CLI escalated a call to the host (plan 7D/7E auto modes, AM-0): Claude Code's
 * `can_use_tool` `decision_reason_type`, `decision_reason`, `decision_reason_code` and
 * `classifier_approvable`. The CLI's data, carried to the card's subject; Codex's is its request's `reason` (`type: "codexReason"`).
 */
export const Escalation = Schema.Struct({
  type: Capped(64),
  reason: Schema.optionalKey(Capped(DECISION_REASON_MAX)),
  code: Schema.optionalKey(Capped(DECISION_CODE_MAX)),
  classifierApprovable: Schema.optionalKey(Schema.Boolean),
});
export type Escalation = typeof Escalation.Type;
const Request = ev("request", {
  id: Schema.String,
  kind: Schema.Literals(["approval", "userInput"]),
  tool: Schema.optionalKey(Schema.String),
  input: Schema.optionalKey(Schema.Unknown),
  /** The tool call it asks about (its `toolStarted.providerId`), when the provider names it. */
  providerId: Schema.optionalKey(Schema.String),
  /** Why the CLI asks (an escalation in auto mode), when it says. */
  escalation: Schema.optionalKey(Escalation),
});
/**
 * A CLI's own decision on one of its calls (plan 7D/7E auto modes, AM-3): Claude Code's
 * classifier, Codex's guardian, or `harness` when the CLI ran a call Finisher was never asked
 * about (a classifier allow, a shortcut, a sandbox permit, a known-safe command). The runtime
 * records it as an `approval` session node `by: "harness"`; it opens no card and is never
 * journaled. `providerId` joins it to its call, which may come after it.
 */
const HarnessDecision = ev("harnessDecision", {
  providerId: Schema.String,
  decision: Schema.Literals(["allow", "deny"]),
  by: Schema.Literals(["classifier", "guardian", "harness"]),
  reason: Schema.optionalKey(Capped(DECISION_REASON_MAX)),
  code: Schema.optionalKey(Capped(DECISION_CODE_MAX)),
  risk: Schema.optionalKey(Capped(64)),
});
/**
 * The provider withdrew request `id` before it was answered (Claude Code's
 * `control_cancel_request`): its card is expired (`withdrawn`) and no answer is sent.
 */
const RequestCancelled = ev("requestCancelled", { id: Schema.String });
const UsageEvent = ev("usage", {
  input: Count,
  output: Count,
  cacheRead: Count,
  cacheWrite: Count,
  reasoning: Count,
  costMicros: Schema.optionalKey(Count),
  /**
   * How the adapter knows `costMicros` (plan 7D Decision 15): `reported` by the provider, or
   * `subscription` (a plan sign-in: the money is shown, never charged against money budgets).
   * Absent: the runtime's pricing decides.
   */
  costBasis: Schema.optionalKey(Schema.Literals(["reported", "subscription"])),
});
const TurnCompleted = ev("turnCompleted", { stopReason: Schema.String });
const TurnFailed = ev("turnFailed", { error: ErrorShape });
const Exited = ev("exited", { code: Schema.NullOr(Schema.Number), signal: Schema.NullOr(Schema.String) });
/** The exact model traffic of one call (built-in only): the body as sent and the response. */
const Capture = ev("capture", { request: Schema.Unknown, response: Schema.Unknown });
/**
 * Something the adapter wants on the record that is not a turn's content (Decision 9: each
 * model-call retry): becomes a `notice` node `{[name]: details}`.
 */
const Notice = ev("notice", { name: Schema.String, details: Schema.optionalKey(Schema.Unknown) });
/**
 * The built-in loop's compaction (7B Decision 24): the summary that stands for the runs before
 * the current one from here on, written with the versioned `prompt`. Becomes a `summary` node.
 */
const Summary = ev("summary", { prompt: Schema.String, text: Schema.String });
/** A provider message the adapter does not know: becomes a `notice` node, never a failure. */
const UnknownEvent = ev("unknown", { name: Schema.String });

export const ProviderEvent = Schema.Union([
  TurnStarted,
  MessageDelta,
  Message,
  ReasoningDelta,
  Reasoning,
  Plan,
  ToolStarted,
  ToolOutputDelta,
  ToolCompleted,
  Request,
  RequestCancelled,
  HarnessDecision,
  UsageEvent,
  TurnCompleted,
  TurnFailed,
  Exited,
  Capture,
  Notice,
  Summary,
  UnknownEvent,
]);
export type ProviderEvent = typeof ProviderEvent.Type;

/** Every `ProviderEvent` type, in union order. */
export const PROVIDER_EVENT_TYPES = [
  "turnStarted",
  "messageDelta",
  "message",
  "reasoningDelta",
  "reasoning",
  "plan",
  "toolStarted",
  "toolOutputDelta",
  "toolCompleted",
  "request",
  "requestCancelled",
  "harnessDecision",
  "usage",
  "turnCompleted",
  "turnFailed",
  "exited",
  "capture",
  "notice",
  "summary",
  "unknown",
] as const satisfies readonly ProviderEvent["type"][];
