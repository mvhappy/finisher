/* eslint-disable */
/**
 * Generated from the JSON Schema of crates/fin-eval's EvalTask and Score by scripts/generate.mjs.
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
      type: "unchangedExcept";
    }
  | {
      label: string;
      type: "onlyUndone";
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
  costBasis?: string | null;
  /**
   * `fin` error codes the session met, with their counts.
   */
  finErrors: {
    [k: string]: number;
  };
  modelCalls: number;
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
