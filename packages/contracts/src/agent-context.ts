// `agent.context` (plan 7G Task 6, Decision 15; spec 7 §11.2): where the caller is and what is
// open, in one server view that `fin context` prints in ≤ 800 tokens and `fin budget` prints
// the budget part of (`only: "budget"`). For a session: its project, default branch, own
// session, budget, open approval cards, children and notes; for a person: the project and its
// `main` branch only (a person's default branch and tries are `fin`'s own `fin-config.json`, so
// `fin` puts them in). There is no render-minute kind (OD10).
import { Schema } from "effect";
import { Harness, Mode, SessionStatus } from "./agent-events.ts";

const Count = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0));

/** How many of each list the answer carries: the newest. */
export const CONTEXT_NEWEST = 5;
/** The longest note text the answer carries, in characters (cut at a character boundary). */
export const CONTEXT_NOTE_CHARS = 200;

/** The kinds `budget` answers, in this order: the ledger's three and the run's two call caps. */
export const CONTEXT_BUDGET_KINDS = ["tokens", "moneyMicros", "wallMs", "modelCalls", "toolCalls"] as const;
export type ContextBudgetKind = (typeof CONTEXT_BUDGET_KINDS)[number];

export const AgentContextPayload = Schema.Struct({
  projectId: Schema.String,
  /** `budget`: the budget part only (`fin budget`). */
  only: Schema.optionalKey(Schema.Literal("budget")),
});
export type AgentContextPayload = typeof AgentContextPayload.Type;

/** One budget kind (`CONTEXT_BUDGET_KINDS`, in that order): `left` is `limit − used −
 * reserved`, never below 0. `modelCalls` and `toolCalls` are the current run's against the
 * per-run caps (0 used between runs). */
export const ContextBudgetLine = Schema.Struct({ kind: Schema.Literals(CONTEXT_BUDGET_KINDS), limit: Count, used: Count, reserved: Count, left: Count });
export type ContextBudgetLine = typeof ContextBudgetLine.Type;

/** The budget, one line per kind (#571: a list, so a kind's name is never a key). */
export const ContextBudget = Schema.Array(ContextBudgetLine);
export type ContextBudget = typeof ContextBudget.Type;

/**
 * Each list is the newest first and at most `CONTEXT_NEWEST` long; `<list>Total` says how many
 * there are (#571: a count beside its list, never a count and a list under one key). `branch`
 * and `session` are references, as everywhere: the branch's (`display`) with its `head`, the
 * session's id with its `mode`, `role`, `harness`, `model` and `parent`. On the wire the
 * budget's lines are `budgets` (#571: a session's `budget` is its spec, an object).
 */
export const AgentContextSuccess = Schema.Struct({
  project: Schema.optionalKey(Schema.Struct({ id: Schema.String, name: Schema.String })),
  /** The branch the caller's commands act on by default, and its head. */
  branch: Schema.optionalKey(Schema.String),
  head: Schema.optionalKey(Count),
  session: Schema.optionalKey(Schema.String),
  mode: Schema.optionalKey(Mode),
  role: Schema.optionalKey(Schema.String),
  harness: Schema.optionalKey(Harness),
  model: Schema.optionalKey(Schema.String),
  parent: Schema.optionalKey(Schema.String),
  budget: Schema.optionalKey(ContextBudget),
  /** The session's own open cards. */
  approvals: Schema.optionalKey(Schema.Array(Schema.Struct({ id: Schema.String, kind: Schema.String, command: Schema.optionalKey(Schema.String) }))),
  approvalsTotal: Schema.optionalKey(Count),
  /** The session's own children. */
  children: Schema.optionalKey(Schema.Array(Schema.Struct({ session: Schema.String, role: Schema.String, status: SessionStatus }))),
  childrenTotal: Schema.optionalKey(Count),
  /** The session's notes (`fin note`, 7G Task 7), text ≤ 200 chars. */
  notes: Schema.optionalKey(Schema.Array(Schema.Struct({ node: Schema.String, createdAt: Count, text: Schema.String }))),
  notesTotal: Schema.optionalKey(Count),
  /** The session's recorded tries (branch references). */
  tries: Schema.optionalKey(Schema.Array(Schema.String)),
  triesTotal: Schema.optionalKey(Count),
}).pipe(Schema.encodeKeys({ budget: "budgets" }));
export type AgentContextSuccess = typeof AgentContextSuccess.Type;
