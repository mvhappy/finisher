// The agent runtime's RPC-facing schemas (sub-project 7 §3.2, §3.5, §5.1; plan 7A Task 2,
// Decisions 6, 14a, 15): sessions, runs, nodes, approvals, the watch stream's items, the
// provider overview and the calling session's own state. TS-owned control-plane records, so
// Effect Schemas (the enums and `ProviderEvent` are in `agent-events.ts`). Times are ms since
// the epoch; ids are ULIDs; sizes and counts are non-negative integers.
import { Schema } from "effect";
import { BUDGETS } from "./budgets.ts";
import { BudgetSpec, ContentBlock, Harness, KnownNodeKind, Mode, SessionStatus } from "./agent-events.ts";
import { nodeOut } from "./agent-payloads.ts";
import { anyObject, open, otherTyped } from "./agent-nodes.ts";
import { ChallengeField, PrincipalKind } from "./auth.ts";
import { ListedRule, ProjectRulesStatus } from "./rules.ts";
import { ClientContext } from "./client-context.ts";
import { ApprovalKindSchema, CostBasisSchema, WeightsSchema } from "./generated/schemas.ts";
import { WorkspaceGcSuccess } from "./workspace.ts";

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

// Payloads and answers, one per RPC (spec §3.5). `challenge` is the console's challenge code on the
// human-only calls (5A Decision 30).

/** The longest prompt, steer or title text, in characters. */
export const AGENT_TEXT_MAX = 200_000;
export const AGENT_TITLE_MAX = 200;
/** At most this many attachments with a prompt. */
export const AGENT_ATTACHMENTS_MAX = 8;
/** At most this many sessions or approvals in one list page. */
export const AGENT_PAGE_MAX = 200;

const Text = Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(AGENT_TEXT_MAX));
const Attachments = Schema.Array(ContentBlock).check(Schema.isMaxLength(AGENT_ATTACHMENTS_MAX));
const SessionIdPayload = Schema.Struct({ sessionId: Id });

/**
 * `agent.session.start`: every field but `projectId` takes the role's or the server's default
 * (role `editor`, mode `draft`, harness `builtin`, preset `openrouter`). `base` is a branch
 * reference (default: `main`'s head). Answers the new session, and its first run when `prompt`
 * is given. `coWriter` (arch D42): from a running session only, its child joins the caller's
 * root branch as a co-writer instead of a child branch of its own (never in `plan` mode); a
 * person's is `INVALID_REQUEST {field: coWriter, reason: noParent}`. Absent or false: a fork.
 */
export const AgentSessionStartPayload = Schema.Struct({
  projectId: Id,
  harness: Schema.optionalKey(Harness),
  /** The built-in agent's preset; ignored by a CLI harness. */
  provider: Schema.optionalKey(BuiltinPreset),
  model: Schema.optionalKey(Schema.String),
  role: Schema.optionalKey(Schema.String),
  mode: Schema.optionalKey(Mode),
  base: Schema.optionalKey(Schema.String),
  title: Schema.optionalKey(Schema.String.check(Schema.isMaxLength(AGENT_TITLE_MAX))),
  prompt: Schema.optionalKey(Text),
  attachments: Schema.optionalKey(Attachments),
  /** The editor's state (#319): the provider gets it as a `<client-context>` block after the prompt's text; the node stores it apart. */
  context: Schema.optionalKey(ClientContext),
  budget: Schema.optionalKey(BudgetSpec),
  coWriter: Schema.optionalKey(Schema.Boolean),
  eval: Schema.optionalKey(EvalTag),
});
/**
 * A persistent status warning (spec §8.9, §15): never an error, the call went ahead. Before 7C
 * every server answers `SANDBOX_DISABLED` for agent tools (owner decision F2): they run as the
 * user, unconfined, and can reach `local.key`, so agent scopes bind only well-behaved tools.
 */
export const AgentWarning = Schema.Struct({
  code: Schema.String,
  message: Schema.String,
  details: Schema.Record(Schema.String, Schema.Unknown),
  fix: Schema.optionalKey(Schema.String),
});
export type AgentWarning = typeof AgentWarning.Type;

/** On the wire the session record is `sessionInfo` (#571: `session` is a session's id), in every answer that returns one. */
/** Likewise a run record is `runInfo` (#571: `run` is a run's id, as `fin agent resume` answers it). */
export const AgentSessionStartSuccess = Schema.Struct({ session: Session, run: Schema.optionalKey(Run), warnings: Schema.optionalKey(Schema.Array(AgentWarning)) }).pipe(Schema.encodeKeys({ session: "sessionInfo", run: "runInfo" }));

/** `agent.session.prompt`: starts a run; `SESSION_BUSY` while one runs (use `steer`). */
export const AgentSessionPromptPayload = Schema.Struct({
  sessionId: Id,
  text: Text,
  attachments: Schema.optionalKey(Attachments),
  /** The editor's state (#319): the provider gets it as a `<client-context>` block after the prompt's text; the node stores it apart. */
  context: Schema.optionalKey(ClientContext),
});
export const AgentSessionPromptSuccess = Schema.Struct({ run: Run }).pipe(Schema.encodeKeys({ run: "runInfo" }));

/** `agent.session.steer`: into the running turn where the provider supports it, else queued. */
export const AgentSessionSteerPayload = Schema.Struct({ sessionId: Id, text: Text, context: Schema.optionalKey(ClientContext) });
export const AgentSessionSteerSuccess = Schema.Struct({ queued: Schema.Boolean });

/** `agent.session.interrupt|resume|end`: the session after the change. Interrupting keeps the branch. */
export const AgentSessionControlPayload = SessionIdPayload;
export const AgentSessionControlSuccess = Schema.Struct({ session: Session }).pipe(Schema.encodeKeys({ session: "sessionInfo" }));

/**
 * `agent.session.resume`, with `prompt` a run started on it at once (one call: e.g. the texts of a
 * `notice {steerReturned}` sent again, plan 7D Decision 13, owner decision 2026-11-13);
 * `resendReturned` instead takes those texts from the last run's notice (joined by a blank line).
 * An agent resumes only its own child, and only after its own interrupt (7B Decision 16 amended).
 */
export const AgentSessionResumePayload = Schema.Struct({ sessionId: Id, prompt: Schema.optionalKey(Text), resendReturned: Schema.optionalKey(Schema.Boolean), context: Schema.optionalKey(ClientContext) });
export const AgentSessionResumeSuccess = Schema.Struct({ session: Session, run: Schema.optionalKey(Run) }).pipe(Schema.encodeKeys({ session: "sessionInfo", run: "runInfo" }));

/** `agent.session.list`: newest first; `cursor` is a page's `next`; `limit` 1–200 (default 50). */
export const AgentSessionListPayload = Schema.Struct({
  projectId: Schema.optionalKey(Id),
  status: Schema.optionalKey(SessionStatus),
  cursor: Schema.optionalKey(Schema.String),
  limit: Schema.optionalKey(Count.check(Schema.isBetween({ minimum: 1, maximum: AGENT_PAGE_MAX }))),
});
export const AgentSessionListSuccess = Schema.Struct({ sessions: Schema.Array(Session), next: Schema.optionalKey(Schema.String) });

/** `agent.session.get`: the session, its runs and the approvals still open. Nodes come through `agent.watch`. */
export const AgentSessionGetPayload = SessionIdPayload;
/** `warnings`: the persistent sandbox warnings of a CLI harness's session (spec §8.9; plan 7C Task 11). */
export const AgentSessionGetSuccess = Schema.Struct({
  session: Session,
  runs: Schema.Array(Run),
  approvals: Schema.Array(Approval),
  /** Whether the project's `finisher.rules.json` applies (7B): `untrusted` and `changed` mean it is ignored. */
  projectRules: Schema.optionalKey(ProjectRulesStatus),
  warnings: Schema.optionalKey(Schema.Array(AgentWarning)),
}).pipe(Schema.encodeKeys({ session: "sessionInfo" }));

/**
 * `agent.session.delete` (owner, challenge code): removes the session's product state at once.
 * `gcWorkspace` (#731): then collects the session's folder `workspace/<session>/` as `workspace gc
 * --session` would, listing and deleting in this call (`gc`); the session is deleted whatever the
 * gc does, and a gc that fails is `gcError`, as `{code, message, fix?}` (an embedded error, as
 * `ProviderInfo`'s; its folder stays tombstoned for a later gc).
 */
export const AgentSessionDeletePayload = Schema.Struct({ sessionId: Id, challenge: ChallengeField, gcWorkspace: Schema.optionalKey(Schema.Boolean) });
export const AgentSessionDeleteSuccess = Schema.Struct({
  deleted: Schema.Literal(true),
  gc: Schema.optionalKey(WorkspaceGcSuccess),
  gcError: Schema.optionalKey(Schema.Struct({ code: Schema.String, message: Schema.String, fix: Schema.optionalKey(Schema.String) })),
});

/** `agent.watch` (stream): the nodes after `fromNode` (a node id; default: all), then live items. */
export const AgentWatchPayload = Schema.Struct({ sessionId: Id, fromNode: Schema.optionalKey(Id) });

export const AgentApprovalListPayload = Schema.Struct({
  sessionId: Schema.optionalKey(Id),
  projectId: Schema.optionalKey(Id),
  status: Schema.optionalKey(ApprovalStatus),
});
export const AgentApprovalListSuccess = Schema.Struct({ approvals: Schema.Array(Approval) });

/**
 * `agent.approval.answer` (human, challenge code): `remember` adds a visible, revocable rule for
 * the session or the project (never a standing grant); `add` raises a `budget` approval's limits.
 */
export const AgentApprovalAnswerPayload = Schema.Struct({
  id: Id,
  decision: ApprovalDecision,
  remember: Schema.optionalKey(RememberScope),
  add: Schema.optionalKey(
    Schema.Struct({ tokens: Schema.optionalKey(Count), moneyMicros: Schema.optionalKey(Count), wallMs: Schema.optionalKey(Count) }),
  ),
  challenge: ChallengeField,
});
/**
 * `rule`: the rule a `remember` added; `notice`: why it does not apply now (a shared project
 * file of an untrusted project: `projectUntrusted`), the answer's one-time grant still does.
 */
export const AgentApprovalAnswerSuccess = Schema.Struct({
  approval: Approval,
  rule: Schema.optionalKey(ListedRule),
  notice: Schema.optionalKey(Schema.String),
});

/** The longest `agent.approval.wait` (spec §7.3): below every CLI tool timeout (120 s). */
export const APPROVAL_WAIT_MAX_MS = BUDGETS.serverWaitMs.approval;

/**
 * `agent.approval.wait` (sub-project 7B Decision 11): blocks at most `timeoutMs` (≤ 90 s) for
 * an answer; `APPROVAL_PENDING` on timeout, repeatable.
 */
export const AgentApprovalWaitPayload = Schema.Struct({
  id: Id,
  timeoutMs: Count.check(Schema.isLessThanOrEqualTo(APPROVAL_WAIT_MAX_MS)),
});
export type AgentApprovalWaitPayload = typeof AgentApprovalWaitPayload.Type;
/** An allowed approval (deny or expiry is `APPROVAL_DENIED`, a timeout `APPROVAL_PENDING`). */
export const AgentApprovalWaitSuccess = Schema.Struct({ approval: Approval });

/** At most this many sessions in one `agent.session.wait`. */
export const AGENT_WAIT_IDS_MAX = 16;
/** The longest `agent.session.wait` (7B Decision 21), as `agent.approval.wait`'s. */
export const SESSION_WAIT_MAX_MS = BUDGETS.serverWaitMs.agentWait;

/**
 * What became of a child (7B Decisions 20, 21): its status (`ended` with reason `briefDone`
 * when its brief ran to the end), its root branch (absent in `plan`) and its summary, the final
 * assistant message of its last run. Also the payload of the parent's `subagent` node.
 */
export const ChildResult = Schema.Struct({
  child: Id,
  status: SessionStatus,
  reason: Schema.optionalKey(Schema.String),
  branch: Schema.optionalKey(Schema.String),
  summary: Schema.optionalKey(Schema.String),
});
export type ChildResult = typeof ChildResult.Type;
export const SubagentNodePayload = ChildResult;

/**
 * `agent.session.wait {ids, any, timeoutMs ≤ 90000}` (`fin agent wait`): blocks until every child
 * (`any`: one) is done (idle after a run, interrupted or ended), at most `timeoutMs`; then
 * `WAIT_TIMEOUT` (exit 5, repeatable). A session waits on its own children only.
 */
export const AgentSessionWaitPayload = Schema.Struct({
  ids: Schema.Array(Id).check(Schema.isMinLength(1), Schema.isMaxLength(AGENT_WAIT_IDS_MAX)),
  any: Schema.optionalKey(Schema.Boolean),
  timeoutMs: Count.check(Schema.isLessThanOrEqualTo(SESSION_WAIT_MAX_MS)),
});
export type AgentSessionWaitPayload = typeof AgentSessionWaitPayload.Type;
/** On the wire a child's id is `session` (#571); the `subagent` node's stored payload keeps `child`. */
export const AgentSessionWaitSuccess = Schema.Struct({ children: Schema.Array(ChildResult.pipe(Schema.encodeKeys({ child: "session" }))) });

/**
 * `agent.session.rollback {sessionId, toRun}` (7B Decision 23; `fin agent rollback`, console
 * `agent rollback`): the session back to the end of its run `toRun` (its `seq`; 0: before its
 * first). People, and a parent session for its own direct children. Refused while it runs or
 * has a live child (`SESSION_BUSY`). Its transactions of the later runs are undone, and its
 * later undos and redos reversed, on every branch, all or nothing (`CONFLICT` leaves every
 * branch as it was; `details.partial` when restoring one failed too); then its conversation.
 */
export const AgentSessionRollbackPayload = Schema.Struct({ sessionId: Id, toRun: Count });
export type AgentSessionRollbackPayload = typeof AgentSessionRollbackPayload.Type;
/**
 * `undone`: the units taken back (the session's transactions, newest first per branch);
 * `branches`: the branches written (one undo record each, or the redos of its later undos);
 * `conversation`: `rolledBack` (the provider, or the built-in loop's next request) or `kept` (a
 * provider without the capability: its history stays, a `notice` says so). `restored`: the
 * session's later undo records redone (what they took back is back); `archivedBranches`: branches with
 * later-run transactions left as they were; `warnings`: what failed after the undos landed
 * (`ROLLBACK_INCOMPLETE {session, failed}`, the one warning shape, #571).
 */
export const AgentSessionRollbackSuccess = Schema.Struct({
  session: Session,
  undone: Schema.Array(Id),
  branches: Schema.Array(Id),
  conversation: Schema.Literals(["rolledBack", "kept"]),
  restored: Schema.optionalKey(Schema.Array(Id)),
  archivedBranches: Schema.optionalKey(Schema.Array(Id)),
  warnings: Schema.optionalKey(Schema.Array(AgentWarning)),
}).pipe(Schema.encodeKeys({ session: "sessionInfo" }));

/**
 * What an adapter can do (spec §4.1). A provider's are `harnessCapabilities` on the wire (#571:
 * `capabilities` is a list of names elsewhere), `reasoning` there `reasoningSupported`
 * (`reasoning` is a usage's token count).
 */
export const Capabilities = Schema.Struct({
  steer: Schema.Boolean,
  rollback: Schema.Boolean,
  resume: Schema.Boolean,
  reasoning: Schema.Boolean,
  images: Schema.Boolean,
  parallelTools: Schema.Boolean,
  costReported: Schema.Boolean,
  exactCapture: Schema.Boolean,
  nativeSubagents: Schema.Boolean,
});
export type Capabilities = typeof Capabilities.Type;
/** `Capabilities` as an answer shows them. */
const CapabilitiesOut = Capabilities.pipe(Schema.encodeKeys({ reasoning: "reasoningSupported" }));

/**
 * A harness as detection finds it: whether it is installed, its version, whether the version is
 * supported, and sign-in state and account label **as the CLI reports them**. Never a credential.
 */
export const ProviderInfo = Schema.Struct({
  harness: Harness,
  detected: Schema.Boolean,
  version: Schema.optionalKey(Schema.String),
  supported: Schema.optionalKey(Schema.Boolean),
  signedIn: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  account: Schema.optionalKey(Schema.String),
  capabilities: CapabilitiesOut,
  /** The lowest CLI version this Finisher supports (plan 7D Decision 9), when it has one. */
  floor: Schema.optionalKey(Schema.String),
  /**
   * The CLI binary this server runs, resolved (#874): what `provider signin` prints. Sent to a
   * person only; an agent's or MCP client's answer leaves it out.
   */
  path: Schema.optionalKey(Schema.String),
  /** How the CLI says it is signed in (`claude.ai`, `console`, …): a word, never a label or token. */
  authMethod: Schema.optionalKey(Schema.String),
  /** A keyed hash of the signed-in account (8 hex characters, plan 7D Task 11): never the label. */
  accountHash: Schema.optionalKey(Schema.String.check(Schema.isPattern(/^[0-9a-f]{8}$/))),
  /** A ChatGPT sign-in's plan (`plus`, `pro`, …; plan 7E Task 6): one word, never the account. */
  planType: Schema.optionalKey(Schema.String),
  /** Facts about the sign-in that are not failures (`accountUnidentified`, 7E Owner Q7a). */
  warnings: Schema.optionalKey(Schema.Array(AgentWarning)),
  /** Whether sessions may start on the harness (`agents.<harness>.enabled`, on by default since the owner's 2026-11-16 "ship"; only an explicit `false` turns it off). */
  enabled: Schema.optionalKey(Schema.Boolean),
  /** Why detection failed, as `{code, message, details, fix?}`; `error` on the wire (#571: a plugin's `problem` is a code). */
  problem: Schema.optionalKey(Schema.Struct({ code: Schema.String, message: Schema.String, fix: Schema.optionalKey(Schema.String) })),
}).pipe(Schema.encodeKeys({ capabilities: "harnessCapabilities", problem: "error" }));
export type ProviderInfo = typeof ProviderInfo.Type;

/** The local endpoint's preset: shown, never its address (no record holds its host or port). */
export const LocalPreset = Schema.Literals(["ollama", "lmstudio", "custom"]);

/**
 * `agent.providers {fresh?}`: `fresh` asks the CLIs again (`--version`, `auth status`) instead of
 * reading the detection cache (`AUTH_TTL_MS`, 30 s), and the cache keeps that answer: plan 7H's
 * check right before an eval session's start (#474). An agent's or MCP client's `fresh` is ignored (it reads the cache).
 */
export const AgentProvidersPayload = Schema.Struct({ fresh: Schema.optionalKey(Schema.Boolean) });

/**
 * `agent.providers`: the harnesses, whether an OpenRouter key is set (never the key), and the
 * local endpoint's preset and whether it answers (never its address).
 */
export const AgentProvidersSuccess = Schema.Struct({
  providers: Schema.Array(ProviderInfo),
  /** `keySet`: the server's default key; `projects`: those in the caller's reach with a key of their own. */
  openrouter: Schema.Struct({ keySet: Schema.Boolean, projects: Schema.optionalKey(Schema.Array(Id)) }),
  local: Schema.Struct({ configured: Schema.Boolean, preset: Schema.optionalKey(LocalPreset), reachable: Schema.optionalKey(Schema.Boolean) }),
  /** Persistent status warnings (`SANDBOX_DISABLED` until 7C). */
  warnings: Schema.optionalKey(Schema.Array(AgentWarning)),
});

/** One recorded `fin try`: its branch and the default it replaced, restored when the try ends. */
export const SessionTry = Schema.Struct({ branch: Schema.String, previousDefault: Schema.String });

/**
 * `agent.self` (agent principals only, plan 7A Decision 14a): the calling session's own default
 * branch and try list, which `fin` uses in place of `fin-config.json`.
 */
export const AgentSelfSuccess = Schema.Struct({
  session: Id,
  projectId: Id,
  rootBranch: Schema.optionalKey(Schema.String),
  defaultBranch: Schema.String,
  tries: Schema.Array(SessionTry),
});

export const SelfTryAction = Schema.Literals(["record", "setDefault", "clear"]);
export type SelfTryAction = typeof SelfTryAction.Type;

/**
 * `agent.self.try`: `record` notes a try branch (it must be in the session's subtree) with the
 * default it would replace; `setDefault` makes a recorded (or the root) branch the default;
 * `clear` ends a try and, if it was the default, restores the default it replaced. `fin try`
 * records, then sets the default.
 */
export const AgentSelfTryPayload = Schema.Struct({ action: SelfTryAction, branch: Schema.String });
