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

/** One budget kind: `left` is `limit − used − reserved`, never below 0. */
export const ContextBudgetLine = Schema.Struct({ limit: Count, used: Count, reserved: Count, left: Count });
export type ContextBudgetLine = typeof ContextBudgetLine.Type;

export const ContextBudget = Schema.Struct({
  tokens: ContextBudgetLine,
  moneyMicros: ContextBudgetLine,
  wallMs: ContextBudgetLine,
  /** The current run's model calls against the per-run cap (0 used between runs). */
  modelCalls: ContextBudgetLine,
  toolCalls: ContextBudgetLine,
});
export type ContextBudget = typeof ContextBudget.Type;

export const AgentContextSuccess = Schema.Struct({
  project: Schema.optionalKey(Schema.Struct({ id: Schema.String, name: Schema.String })),
  /** The branch the caller's commands act on by default: its reference (`display`) and head. */
  branch: Schema.optionalKey(Schema.Struct({ name: Schema.String, head: Count })),
  session: Schema.optionalKey(
    Schema.Struct({ id: Schema.String, mode: Mode, role: Schema.String, harness: Harness, model: Schema.String, parent: Schema.optionalKey(Schema.String) }),
  ),
  budget: Schema.optionalKey(ContextBudget),
  /** The session's own open cards: how many, and the newest. */
  approvals: Schema.optionalKey(
    Schema.Struct({ open: Count, newest: Schema.Array(Schema.Struct({ id: Schema.String, kind: Schema.String, command: Schema.optionalKey(Schema.String) })) }),
  ),
  /** The session's own children: how many, and the newest. */
  children: Schema.optionalKey(Schema.Struct({ count: Count, newest: Schema.Array(Schema.Struct({ id: Schema.String, role: Schema.String, status: SessionStatus })) })),
  /** The session's notes (`fin note`, 7G Task 7): how many, and the newest, text ≤ 200 chars. */
  notes: Schema.optionalKey(Schema.Struct({ count: Count, newest: Schema.Array(Schema.Struct({ node: Schema.String, at: Count, text: Schema.String })) })),
  /** The session's recorded tries (branch references). */
  tries: Schema.optionalKey(Schema.Array(Schema.String)),
});
export type AgentContextSuccess = typeof AgentContextSuccess.Type;
