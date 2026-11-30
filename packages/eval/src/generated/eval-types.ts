/* eslint-disable */
/**
 * Generated from the JSON Schema of the fin-eval types crates/fin-eval/examples/export_eval_schema.rs lists, by scripts/generate.mjs.
 * Do not edit by hand: change the Rust types and run `pnpm --filter @finisher/eval generate`.
 */

/**
 * How a card that still opens in an unattended run is answered (Decision 14). Budget cards are
 * always denied, whatever this says.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "ApprovalPolicy".
 */
export type ApprovalPolicy = "deny" | "allowRules";
/**
 * The state predicates (Decision 7): a closed set, each a pass or a fail with a reason. A new
 * one is added in `checks.rs` with its tests, never in a task file; naming one that is not here
 * is a parse error.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "Pred".
 */
export type Pred =
  | {
      kind: string;
      n: number;
      op: CmpOp;
      timeline?: string | null;
      track?: string | null;
      type: "itemCount";
    }
  | {
      kind: string;
      range: TimeRange;
      tolFrames: number;
      track?: string | null;
      type: "itemAt";
    }
  | {
      targetUs: number;
      timeline?: string | null;
      tolUs?: number;
      type: "duration";
    }
  | {
      height: number;
      timeline?: string | null;
      type: "timelineFormat";
      width: number;
    }
  | {
      durationFrames: number;
      kind: string;
      track?: string | null;
      type: "transitionAll";
    }
  | {
      min: number;
      range: TimeRange;
      type: "captionCoverage";
    }
  | {
      range: TimeRange;
      text: string;
      type: "captionText";
    }
  | {
      selector: string;
      text: string;
      type: "textEquals";
    }
  | {
      db: number;
      range: TimeRange;
      track: string;
      type: "gainBelow";
    }
  | {
      occurrence?: number | null;
      quote: string;
      type: "wordsKept";
    }
  | {
      occurrence?: number | null;
      quote: string;
      type: "wordsDropped";
    }
  | {
      type: "noFiller";
    }
  | {
      maxOthers: number;
      minKept: number;
      speaker: string;
      type: "speakerKept";
    }
  | {
      range?: TimeRange | null;
      type: "noOverflow";
    }
  | {
      kinds: string[];
      range?: TimeRange | null;
      type: "unchangedExcept";
    }
  | {
      label: string;
      type: "onlyUndone";
    }
  | {
      type: "matchesReplay";
      without: string;
    };
/**
 * How `itemCount` compares the count with `n`.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "CmpOp".
 */
export type CmpOp = "eq" | "ne" | "lt" | "le" | "gt" | "ge";
/**
 * What a task exercises; the report groups by it.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "TaskKind".
 */
export type TaskKind = "speech" | "structure" | "recovery";
/**
 * Where a task's word table comes from (Decision 5).
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "WordSourceKind".
 */
export type WordSourceKind = "fixture" | "transcript";
/**
 * Whether a result counts: `infra` (the provider, the server or the setup failed, Decision 10)
 * and `skipped` (unmet needs) are never task failures.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "ResultStatus".
 */
export type ResultStatus = "ok" | "infra" | "skipped";

export interface FinEval {
  [k: string]: unknown;
}
/**
 * One scored statement about the final state. `required` checks decide `success`; the others
 * are reported only.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "Check".
 */
export interface Check {
  id: string;
  pred: Pred;
  required: boolean;
}
/**
 * A half-open range of microseconds on the scored timeline (or, for word predicates, on the
 * source).
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "TimeRange".
 */
export interface TimeRange {
  endUs: number;
  startUs: number;
}
/**
 * One check's verdict, with the reason a failure is printed with.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "CheckResult".
 */
export interface CheckResult {
  id: string;
  pass: boolean;
  reason: string;
  required: boolean;
}
/**
 * `task.json` v1 (Decision 1).
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "EvalTask".
 */
export interface EvalTask {
  /**
   * How a card that still opens in an unattended run is answered (Decision 14). Budget cards are
   * always denied, whatever this says.
   */
  approvals?: "deny" | "allowRules";
  brief: string;
  budget: TaskBudget;
  /**
   * One sentence naming the failure mode the task exists to catch; the report prints it beside
   * a failure. Required and not blank.
   */
  catches: string;
  checks: Check[];
  fixtures: FixtureUse[];
  /**
   * Font catalog entries (`crates/fin-fonts/catalog/catalog.json` ids) whose pinned files the
   * runner copies from the fixture cache into the eval server's font cache before it starts,
   * so the task's captions are measured (the server never fetches a font). A file missing
   * from the fixture cache skips the task, as a missing fixture does.
   */
  fonts?: string[];
  id: string;
  kind: TaskKind;
  mode: string;
  /**
   * What must exist for the task to run (`"8C"`); unmet needs skip it, never fail it.
   */
  needs?: string[];
  /**
   * The scripted solution: `fin` argv lines the `fake` harness runs (Decision 3).
   */
  oracle: string[][];
  /**
   * A `reference.json` beside the task (mechanical source-time ranges only).
   */
  reference?: string | null;
  role: string;
  /**
   * `fin` argv lines run on a fresh project before the session; each must exit 0.
   */
  setup: string[][];
  title: string;
  /**
   * The format version; only 1 is read.
   */
  v: number;
  words?: WordSource | null;
}
/**
 * The session budget a task asks for; the runner clamps it (Decision 17). Absent fields take
 * the server's defaults. Mirrors the agent contract's `BudgetSpec`.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "TaskBudget".
 */
export interface TaskBudget {
  modelCallsPerRun?: number | null;
  moneyMicros?: number | null;
  tokens?: number | null;
  toolCallsPerRun?: number | null;
  wallMs?: number | null;
}
/**
 * A fixture a task uses: the manifest item `ref` (`evals/fixtures.json`), imported as `as`.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "FixtureUse".
 */
export interface FixtureUse {
  /**
   * The file name it carries in the task's project.
   */
  as: string;
  /**
   * The fixture's id in `evals/fixtures.json`.
   */
  ref: string;
}
/**
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "WordSource".
 */
export interface WordSource {
  /**
   * The fixture holding the words, when `source` is `fixture`.
   */
  fixture?: string | null;
  source: WordSourceKind;
}
/**
 * Word keep precision, recall and F1 (Decision 8).
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "Prf".
 */
export interface Prf {
  f1: number;
  precision: number;
  recall: number;
}
/**
 * Process metrics read from the run record (Decision 9); counts and codes, never content.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "Process".
 */
export interface Process {
  approvalsAsked: number;
  /**
   * The session or its last run was stopped by a per-session cap (`process::BUDGET_STOP_CODES`).
   */
  budgetStop: boolean;
  costBasis?: string | null;
  /**
   * `fin` error codes the session met, with their counts.
   */
  finErrors: {
    [k: string]: number;
  };
  modelCalls: number;
  /**
   * A plan or rate limit stopped the session (`process::plan_limit`): the result is `infra`
   * and the subscription guard stops that CLI. Written only when set.
   */
  planLimit?: boolean;
  /**
   * The same `fin` command run right after a failed one.
   */
  retries: number;
  stopReason?: string | null;
  /**
   * Every required check passed (the same value as [`Score::success`]).
   */
  success: boolean;
  tokens: number;
  toolCalls: number;
  /**
   * The session's own undo or revert outcomes.
   */
  undos: number;
  wallMs: number;
}
/**
 * One approval card. `by` is the answering principal's kind (`console`, `local`, …) or the
 * store's own value for a decision no principal made (`harness`); absent while unanswered.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "RecordApproval".
 */
export interface RecordApproval {
  by?: string | null;
  decision?: string | null;
  kind: string;
  status: string;
}
/**
 * A `fin` call without its arguments.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "RecordFinCall".
 */
export interface RecordFinCall {
  /**
   * A hash of the whole argv, keyed per record: equal within one record exactly when the
   * argv is, and never reversible to the text.
   */
  argvHash: string;
  /**
   * The command words (`item.trim`), when the argv starts with some.
   */
  command?: string | null;
}
/**
 * One conversation node: its kind and, for calls and errors, what can be counted.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "RecordNode".
 */
export interface RecordNode {
  callId?: string | null;
  /**
   * A failed `toolResult`'s or an `error` node's code (`OTHER` when it is not one); for a
   * `notice`, its name ([`PLAN_LIMIT_NOTICE`], the only notice a record keeps).
   */
  code?: string | null;
  /**
   * A `toolCall` that runs `fin`.
   */
  fin?: RecordFinCall | null;
  kind: string;
  /**
   * A `toolResult`'s outcome.
   */
  ok?: boolean | null;
  seq: number;
  /**
   * A `toolCall`'s tool name (`other` when it is not a plain name).
   */
  tool?: string | null;
}
/**
 * What became of one of the session's transactions (`via`, `verdict`, `by` as the store has them).
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "RecordOutcome".
 */
export interface RecordOutcome {
  by: string;
  verdict: string;
  via: string;
}
/**
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "RecordRun".
 */
export interface RecordRun {
  endedAt?: number | null;
  seq: number;
  startedAt: number;
  status: string;
  stopReason?: string | null;
  trigger: string;
}
/**
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "RecordSession".
 */
export interface RecordSession {
  createdAt: number;
  endedAt?: number | null;
  harness: string;
  id: string;
  provider: string;
  status: string;
  /**
   * The code that interrupted or ended it (`BUDGET_EXCEEDED`, `serverRestart`, `userEnded`).
   */
  statusReason?: string | null;
  usage: RecordUsage;
}
/**
 * The session's running total (contracts `Usage`).
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "RecordUsage".
 */
export interface RecordUsage {
  cacheRead: number;
  cacheWrite: number;
  costBasis?: string | null;
  input: number;
  moneyMicros: number;
  output: number;
  reasoning: number;
}
/**
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "RecordTx".
 */
export interface RecordTx {
  attribution: string;
  callId?: string | null;
}
/**
 * One session's run record.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "RunRecord".
 */
export interface RunRecord {
  approvals: RecordApproval[];
  nodes: RecordNode[];
  /**
   * The `session_tx_outcomes` rows of the session's transactions.
   */
  outcomes: RecordOutcome[];
  /**
   * Oldest first.
   */
  runs: RecordRun[];
  session: RecordSession;
  /**
   * The session's `session_txs` rows.
   */
  txs: RecordTx[];
  v: number;
}
/**
 * The result of scoring one run of one task.
 *
 * This interface was referenced by `FinEval`'s JSON-Schema
 * via the `definition` "Score".
 */
export interface Score {
  checks: CheckResult[];
  process: Process;
  status: ResultStatus;
  /**
   * Every required check passed.
   */
  success: boolean;
  task: string;
  wordF1?: Prf | null;
}
