// The agent runtime's core RPC-facing records and watch items (split out of `agent.ts`, 8J Task 12):
// sessions, runs, nodes, approvals and the watch stream's items. TS-owned control-plane records, so
// Effect Schemas (the enums and `ProviderEvent` are in `agent-events.ts`). Times are ms since the
// epoch; ids are ULIDs; sizes and counts are non-negative integers.
import { Schema } from "effect";
import { BudgetSpec, Harness, KnownNodeKind, Mode, SessionStatus } from "./agent-events.ts";
import { nodeOut } from "./agent-payloads.ts";
import { anyObject, open, otherTyped } from "./agent-nodes.ts";
import { PrincipalKind } from "./auth.ts";
import { ApprovalKindSchema, CostBasisSchema, WeightsSchema } from "./generated/schemas.ts";

const Count = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0));
const Id = Schema.String;

/** Where a session's model runs: `openrouter` and `local` for the built-in agent, the maker for a CLI. */
export const AgentProvider = Schema.Literals(["openrouter", "anthropic", "openai", "local"]);
export type AgentProvider = typeof AgentProvider.Type;

/** The two presets of the built-in agent's one client (plan 7A Decision 8): what `start` may ask for. */
export const BuiltinPreset = Schema.Literals(["openrouter", "local"]);
export type BuiltinPreset = typeof BuiltinPreset.Type;

/**
 * Whether a model's weights are published (`open`), not (`closed`), or not known (`unknown`):
 * a provenance tag on every session and turn (spec §12.7; owner decision 1), never a licence
 * statement. A local model is never `closed`. fin-core's `Weights`, generated (#618).
 */
export const Weights = WeightsSchema;
export type Weights = typeof Weights.Type;

/** What the agent's work cost: how the figure was known (plan 7A Decisions 8, 19). fin-core's `CostBasis`, generated (#618). */
export const CostBasis = CostBasisSchema;
export type CostBasis = typeof CostBasis.Type;

/** Tokens and money used by a run or a session; money in millionths of a USD. */
export const Usage = Schema.Struct({
  input: Count,
  output: Count,
  cacheRead: Count,
  cacheWrite: Count,
  reasoning: Count,
  moneyMicros: Count,
  costBasis: Schema.optionalKey(CostBasis),
  /** Tokens counted by Finisher (characters ÷ 4), not reported by the server. */
  estimated: Schema.optionalKey(Schema.Boolean),
});
export type Usage = typeof Usage.Type;

/**
 * What one run or session may still spend: the limit and what is used, per kind. On the wire
 * each is `<kind>Use` (#571: `tokens`, `moneyMicros` and `wallMs` are a budget's numbers).
 */
export const BudgetState = Schema.Struct({
  tokens: Schema.Struct({ limit: Count, used: Count }),
  moneyMicros: Schema.Struct({ limit: Count, used: Count }),
  wallMs: Schema.Struct({ limit: Count, used: Count }),
}).pipe(Schema.encodeKeys({ tokens: "tokensUse", moneyMicros: "moneyMicrosUse", wallMs: "wallMsUse" }));
export type BudgetState = typeof BudgetState.Type;

/**
 * An eval session's tag (plan 7H Decision 12; `console`/`local` set it): three bounded tokens
 * without whitespace, control (C0, DEL, C1), zero-width or bidi characters, not identifiers only. `runId` and `taskId` are
 * `packages/eval`'s ids; `variant` is `<harness>:<model>[+fin=<hash>]`, whose model is any id
 * the planner takes (a local model's: up to 200 characters, not only ASCII), so ≤ 256.
 */
export const EvalTag = Schema.Struct({
  runId: Schema.String.check(Schema.isPattern(/^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$/)),
  taskId: Schema.String.check(Schema.isPattern(/^[a-z0-9-]{1,64}$/)),
  variant: Schema.String.check(Schema.isPattern(/^[A-Za-z0-9][^\s\u0000-\u001f\u007f-\u009f\u200b-\u200f\u202a-\u202e\u2066-\u2069]{0,255}$/)),
});
export type EvalTag = typeof EvalTag.Type;

/** Who started a session: the principal, and the actor it acted for (a device, a person), if known. */
export const SessionCreator = Schema.Struct({
  principal: Schema.Struct({ kind: PrincipalKind, id: Id }),
  actor: Schema.optionalKey(Schema.Struct({ kind: Schema.String, id: Id })),
});

const sessionFields = {
  id: Id,
  projectId: Id,
  harness: Harness,
  provider: AgentProvider,
  model: Schema.String,
  weights: Weights,
  role: Schema.String,
  /** The role's qualified id (`@publisher/name:<local>`) and RFC 8785 hash as started (agent 0022, 8J Task 12); absent on pre-0022 sessions. */
  roleId: Schema.optionalKey(Schema.String),
  roleSha256: Schema.optionalKey(Schema.String),
  /** The saved prompt's id and RFC 8785 hash when started from one (agent 0025, 8J Task 12). */
  promptId: Schema.optionalKey(Schema.String),
  promptSha256: Schema.optionalKey(Schema.String),
  mode: Mode,
  /**
   * The id of the branch the session writes (named `agent.<role>-<n>`; 7A Task 7); absent in
   * `plan` mode, which creates none.
   */
  rootBranch: Schema.optionalKey(Schema.String),
  /** The branch and revision it was started from. */
  /** `hash`: the head's hash, recorded for a critic on a branch under review (7B Task 12: `criticStale`). */
  base: Schema.Struct({ branch: Schema.String, seq: Count, hash: Schema.optionalKey(Schema.String) }),
  parent: Schema.optionalKey(Id),
  /** A child's (7B): the session at the top of its tree, and how far below it (1–3). Absent on a root. */
  rootSession: Schema.optionalKey(Id),
  depth: Schema.optionalKey(Count),
  status: SessionStatus,
  /** The code that interrupted or ended it (`serverRestart`, `BUDGET_EXCEEDED`, …). */
  statusReason: Schema.optionalKey(Schema.String),
  /** The credential the session runs as: its id is the session's. */
  credentialId: Id,
  budget: BudgetSpec,
  usage: Usage,
  createdBy: SessionCreator,
  createdAt: Count,
  endedAt: Schema.optionalKey(Count),
  title: Schema.optionalKey(Schema.String),
  /** `savedPrompt` when started from one (7B Task 10), `eval` with an eval tag (7H Task 6); absent otherwise. */
  trigger: Schema.optionalKey(Schema.Literals(["savedPrompt", "eval"])),
  eval: Schema.optionalKey(EvalTag),
};
/**
 * A session; its `harness` is open in results (D39), closed in requests (`AgentSessionStartPayload`).
 * Its stored `createdBy` is `creator` on the wire (#571: `createdBy` is a principal's `kind:id`).
 */
export const Session = Schema.Struct({ ...sessionFields, harness: open(Harness) }).pipe(Schema.encodeKeys({ createdBy: "creator" }));
/** What the server writes: `harness` is one this build knows. A decoded result's is open (`typeof Session.Type`). */
export type Session = typeof KnownSession.Type;
const KnownSession = Schema.Struct(sessionFields);

export const RunTrigger = Schema.Literals(["prompt", "steer", "subagentResult", "reviewFeedback", "hook", "eval"]);
export type RunTrigger = typeof RunTrigger.Type;

export const RunStatus = Schema.Literals(["running", "completed", "interrupted", "failed"]);
export type RunStatus = typeof RunStatus.Type;

const runFields = {
  id: Id,
  sessionId: Id,
  seq: Count,
  trigger: RunTrigger,
  status: RunStatus,
  startedAt: Count,
  endedAt: Schema.optionalKey(Count),
  /** The root branch's revision when the run began. */
  headAtStart: Schema.optionalKey(Count),
  stopReason: Schema.optionalKey(Schema.String),
  usage: Usage,
};
/**
 * A run; its `trigger` is open in results (D39). Stored with `sessionId`; on the wire its session
 * is `session` (#571: a session id's key, renamed at the edge, as `Node`'s and `Approval`'s).
 */
export const Run = Schema.Struct({ ...runFields, trigger: open(RunTrigger) }).pipe(Schema.encodeKeys({ sessionId: "session" }));
/** What the server writes: `trigger` is one this build knows. A decoded result's is open (`typeof Run.Type`). */
export type Run = typeof KnownRun.Type;
const KnownRun = Schema.Struct(runFields);

/**
 * One item of the conversation. Small payloads are inline (`payload`); larger ones are kept
 * beside the session and named by `blobRef` (a BLAKE3 hex), readable through the same call.
 * `callId` is the Finisher call id of a `toolCall` node (`FIN_CALL`). A `toolCall`'s payload is
 * always the neutral v2 (`ToolCallPayload`, #322); a large one keeps its neutral part inline and
 * `raw.input` alone in the blob (`payload` and `blobRef` both set). `kind` is open (D39); results
 * type each known kind's payload (`Node`).
 */
const nodeFields = {
  id: Id,
  runId: Id,
  sessionId: Id,
  seq: Count,
  kind: KnownNodeKind,
  providerId: Schema.optionalKey(Schema.String),
  callId: Schema.optionalKey(Id),
  payload: Schema.optionalKey(Schema.Unknown),
  blobRef: Schema.optionalKey(Schema.String),
  createdAt: Count,
  /** Its run was rolled back (7B Decision 23): kept for display and audit, out of the model's next request. */
  rolledBack: Schema.optionalKey(Schema.Boolean),
};
/**
 * A node in results: tagged by its `kind`, each known kind with its payload, a node of another
 * kind kept whole (D39, #740: `agent-payloads.ts`); its session is `session` on the wire (#571).
 */
export const Node = nodeOut(nodeFields);
/** What the server writes: `kind` is one this build knows. A decoded result's is open (`typeof Node.Type`). */
export type Node = typeof KnownNode.Type;
const KnownNode = Schema.Struct(nodeFields);

/** fin-core's `ApprovalKind`, generated (#618): the journal writer sends it on fin-core's wire forms. */
export const ApprovalKind = ApprovalKindSchema;
export type ApprovalKind = typeof ApprovalKind.Type;

/** An answer: fin-core's `ApprovalDecision` less `expired`, which the journal takes from the status (#618 pins it). */
export const ApprovalDecision = Schema.Literals(["allow", "deny"]);
export type ApprovalDecision = typeof ApprovalDecision.Type;

/** `open` until answered; `expired` when its time ran out or its run is gone. */
export const ApprovalStatus = Schema.Literals(["open", "answered", "expired"]);
export type ApprovalStatus = typeof ApprovalStatus.Type;

/**
 * What an answer may add as a rule (spec §7.3; plan 7B Decision 12): `session` (the user's
 * `local` layer, for this session), `projectLocal` (the `local` layer, for the project; never
 * travels) or `project` (the project's shared `finisher.remembered.json`, which travels with the
 * project and applies with any trust of it on a server; #678, never `finisher.rules.json`).
 */
export const RememberScope = Schema.Literals(["session", "project", "projectLocal"]);
export type RememberScope = typeof RememberScope.Type;

const Micros = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(Number.MAX_SAFE_INTEGER));
/**
 * A paid call's cost on a `plugin` card's subject (`subject.cost`, 8G Decision 5): the estimate
 * and the ceiling its caller stated, in integer micros of an ISO 4217 currency, and how the
 * estimate was made (`catalog`, `plugin`). A `plugin` card's subject also names the plugin
 * (`plugin {id, version}`), its entry (`gen:<provider>/<model>`, `file:<command>`) and always
 * `remember: false` (OD3 (a): publish and every paid call are each one person's yes).
 */
export const ApprovalCost = Schema.Struct({
  estimateMicros: Micros,
  currency: Schema.String.check(Schema.isPattern(/^[A-Z]{3}$/)),
  basis: Schema.String.check(Schema.isPattern(/^[a-z][a-zA-Z0-9]{0,31}$/)),
  maxCostMicros: Micros,
});
export type ApprovalCost = typeof ApprovalCost.Type;

/** An `ask` waiting for a person (spec §7.3). The subject is written by the server, never by the agent. */
const approvalFields = {
  id: Id,
  sessionId: Id,
  kind: ApprovalKind,
  status: ApprovalStatus,
  /** The command and its resolved arguments, or the budget kind and amount: what the card shows (an object). */
  subject: anyObject,
  argsHash: Schema.String,
  requestedAt: Count,
  expiresAt: Count,
  decision: Schema.optionalKey(ApprovalDecision),
  /** The principal that answered (`kind:id`), or `policy`. */
  by: Schema.optionalKey(Schema.String),
  answeredAt: Schema.optionalKey(Count),
  consumedAt: Schema.optionalKey(Count),
};
/** An approval; its `kind` is open in results (D39); its session is `session` on the wire (#571). */
export const Approval = Schema.Struct({ ...approvalFields, kind: open(ApprovalKind) }).pipe(Schema.encodeKeys({ sessionId: "session" }));
/** What the server writes: `kind` is one this build knows. A decoded result's is open (`typeof Approval.Type`). */
export type Approval = typeof KnownApproval.Type;
const KnownApproval = Schema.Struct(approvalFields);

// The watch stream (`agent.watch`): nodes, deltas, status, usage and approvals. Partial deltas
// are streamed, not stored; the completed node is (spec §3.5).
const item = <T extends string, F extends Schema.Struct.Fields>(type: T, fields: F) =>
  Schema.Struct({ type: Schema.Literal(type), ...fields });

export const DeltaKind = Schema.Literals(["message", "reasoning", "toolOutput"]);
const deltaFields = {
  runId: Id,
  text: Schema.String,
  /** The tool call a `toolOutput` delta belongs to. */
  callId: Schema.optionalKey(Id),
};
/** A delta as the server writes it: `kind` is one this build knows. */
export const Delta = item("delta", { ...deltaFields, kind: DeltaKind });
/** A delta as results decode it: `kind` is open (D39, #611). */
const OpenDelta = item("delta", { ...deltaFields, kind: open(DeltaKind) });
export const StatusChanged = item("statusChanged", {
  status: SessionStatus,
  reason: Schema.optionalKey(Schema.String),
  runId: Schema.optionalKey(Id),
});
/** The run's usage and the session's (`sessionUsage` on the wire, #571: `session` is a session id). */
export const UsageUpdated = item("usageUpdated", { runId: Schema.optionalKey(Id), usage: Usage, session: Usage, budget: BudgetState }).pipe(Schema.encodeKeys({ session: "sessionUsage" }));
/** The items, over a node and an approval schema: the known ones (what the server writes) or the open ones (results). */
const watchItems = <N extends Schema.Top, D extends Schema.Top, A extends Schema.Top>(node: N, delta: D, approval: A) =>
  // `nodeInfo` on the wire (#571: `node` is a node's id elsewhere).
  [item("nodeAdded", { node }).pipe(Schema.encodeKeys({ node: "nodeInfo" })), delta, StatusChanged, UsageUpdated, item("approvalOpened", { approval })] as const;

/** The items this build writes. */
export const KnownWatchItem = Schema.Union(watchItems(KnownNode, Delta, KnownApproval));
/** A known item: what the server writes and what a reader switches on. */
export type WatchItem = typeof KnownWatchItem.Type;

/** Every `WatchItem` type, in union order. */
export const WATCH_ITEM_TYPES = ["nodeAdded", "delta", "statusChanged", "usageUpdated", "approvalOpened"] as const satisfies readonly WatchItem["type"][];

/** The watch stream's items as results decode them (D39): the known ones, then an item of any other `type` kept whole. */
export const WatchItem = Schema.Union([...watchItems(Node, OpenDelta, Approval), otherTyped(WATCH_ITEM_TYPES)]);
