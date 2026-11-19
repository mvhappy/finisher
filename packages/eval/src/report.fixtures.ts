// Synthetic results for the report tests (plan 7H Task 5): no real run, no content. A result is
// built from a few facts; the rest of a score and its record are plain defaults.
import type { CheckResult, RunRecord, Score } from "./generated/eval-types.ts";
import { resultKey, type ResultEntry } from "./results.ts";

export interface Facts {
  readonly cli: string;
  readonly task: string;
  readonly attempt?: number;
  readonly variant?: string;
  readonly status?: "ok" | "infra";
  /** The failed checks (id → reason); none means the task passed. */
  readonly failed?: Readonly<Record<string, string>>;
  /** The optional ones among the failed. */
  readonly optional?: readonly string[];
  readonly f1?: number;
  readonly modelCalls?: number;
  readonly toolCalls?: number;
  readonly finErrors?: Readonly<Record<string, number>>;
  readonly retries?: number;
  readonly undos?: number;
  readonly tokens?: number;
  readonly wallMs?: number;
  readonly stop?: string;
}

/** The stops `fin-eval` marks `budgetStop` (`crates/fin-eval/src/process.rs`). */
const BUDGET_STOPS = ["modelCallCap", "toolCallCap", "BUDGET_EXCEEDED"];

const VARIANT: Readonly<Record<string, string>> = { claude: "claudeCode:default", codex: "codex:default" };

/** A record of a session: counts only, as `record.ts` writes them. */
export function recordFor(f: Facts): RunRecord {
  const status = f.status ?? "ok";
  return {
    v: 1,
    session: {
      id: `s-${f.cli}-${f.task}-${f.attempt ?? 1}`,
      harness: f.cli,
      provider: f.cli,
      status: "idle",
      ...(status === "infra" ? { statusReason: f.stop ?? "PROVIDER_UNAVAILABLE" } : {}),
      createdAt: 1_000,
      endedAt: 1_000 + (f.wallMs ?? 10_000),
      usage: { input: f.tokens ?? 1000, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0, moneyMicros: 0, costBasis: "subscription" },
    },
    runs: [{ seq: 1, trigger: "prompt", status: "completed", startedAt: 1_000, endedAt: 1_000 + (f.wallMs ?? 10_000), ...(f.stop === undefined ? {} : { stopReason: f.stop }) }],
    nodes: [],
    txs: [],
    outcomes: [],
    approvals: [],
  };
}

export function resultOf(f: Facts): ResultEntry {
  const attempt = f.attempt ?? 1;
  const status = f.status ?? "ok";
  const failed = f.failed ?? {};
  const checks: CheckResult[] = [{ id: "always", required: true, pass: true, reason: "ok" }];
  for (const [id, reason] of Object.entries(failed)) checks.push({ id, required: !(f.optional ?? []).includes(id), pass: false, reason });
  const success = status === "ok" && checks.every((c) => c.pass || !c.required);
  const score: Score = {
    task: f.task,
    checks: status === "infra" ? [] : checks,
    success,
    ...(f.f1 === undefined ? {} : { wordF1: { precision: f.f1, recall: f.f1, f1: f.f1 } }),
    status,
    process: {
      success,
      modelCalls: f.modelCalls ?? (status === "infra" ? 0 : 12),
      toolCalls: f.toolCalls ?? (status === "infra" ? 0 : 30),
      finErrors: { ...(f.finErrors ?? {}) },
      retries: f.retries ?? 0,
      undos: f.undos ?? 0,
      tokens: f.tokens ?? 1000,
      costBasis: "subscription",
      wallMs: f.wallMs ?? 10_000,
      approvalsAsked: 0,
      ...(f.stop === undefined ? {} : { stopReason: f.stop }),
      budgetStop: f.stop !== undefined && BUDGET_STOPS.includes(f.stop),
    },
  };
  return { key: resultKey(f.cli, f.task, attempt), cli: f.cli, variant: f.variant ?? VARIANT[f.cli] ?? `${f.cli}:default`, task: f.task, attempt, score, record: recordFor(f) };
}

/** A task the runner skipped: no session, so no record. */
export function skippedOf(cli: string, task: string, reason: string): ResultEntry {
  const score: Score = {
    task,
    checks: [],
    success: false,
    status: "skipped",
    process: { success: false, modelCalls: 0, toolCalls: 0, finErrors: {}, retries: 0, undos: 0, tokens: 0, wallMs: 0, approvalsAsked: 0, budgetStop: false },
  };
  return { key: resultKey(cli, task, 1), cli, variant: VARIANT[cli] ?? `${cli}:default`, task, attempt: 1, score, record: null, reason };
}

export const CATCHES: Readonly<Record<string, string>> = {
  "title-card": "Creating a graphic item and setting its exact text.",
  "crossfade-all": "Applying one op to every match, not just the first.",
  "mute-range": "A precise time range on an audio parameter, with nothing else changed.",
  "undo-wrong-edit": "Reading history and undoing selectively.",
  "libri-keep-passage": "Transcript-driven trimming at word boundaries.",
};

/** The earlier run, `run-a` (both CLIs: title-card, crossfade-all, mute-range, undo-wrong-edit). */
export function runA(): ResultEntry[] {
  return [
    resultOf({ cli: "claude", task: "title-card", tokens: 42_000, wallMs: 61_000 }),
    resultOf({ cli: "codex", task: "title-card", failed: { text: 'graphic g1 reads "Hola", want "Hello"' }, tokens: 38_000, wallMs: 52_000 }),
    resultOf({ cli: "claude", task: "crossfade-all", tokens: 88_000, wallMs: 140_000 }),
    resultOf({ cli: "codex", task: "crossfade-all", failed: { cuts: "3 of 4 cuts have a 12-frame transition" }, tokens: 91_000, wallMs: 150_000 }),
    resultOf({ cli: "claude", task: "mute-range", tokens: 30_000, wallMs: 40_000 }),
    resultOf({ cli: "codex", task: "mute-range", tokens: 31_000, wallMs: 45_000 }),
    resultOf({ cli: "claude", task: "undo-wrong-edit", tokens: 50_000, wallMs: 70_000 }),
    resultOf({ cli: "codex", task: "undo-wrong-edit", tokens: 52_000, wallMs: 72_000 }),
  ];
}

/** The run being reported, `run-b`; variants alternate per task. */
export function runB(): ResultEntry[] {
  return [
    resultOf({ cli: "claude", task: "title-card", f1: 1, tokens: 41_000, wallMs: 59_000 }),
    resultOf({ cli: "codex", task: "title-card", tokens: 39_500, wallMs: 50_000 }),
    resultOf({ cli: "claude", task: "crossfade-all", failed: { cuts: "3 of 4 cuts have a 12-frame transition", "no-extra": "an unrelated edit changed item c9" }, optional: ["no-extra"], finErrors: { ITEM_NOT_FOUND: 2, TRACK_LOCKED: 1 }, retries: 1, tokens: 120_000, wallMs: 190_000 }),
    resultOf({ cli: "codex", task: "crossfade-all", failed: { cuts: "3 of 4 cuts have a 12-frame transition" }, undos: 1, tokens: 95_000, wallMs: 155_000 }),
    resultOf({ cli: "claude", task: "mute-range", status: "infra", attempt: 1, stop: "PROVIDER_UNAVAILABLE", tokens: 0, wallMs: 3_000 }),
    resultOf({ cli: "claude", task: "mute-range", status: "infra", attempt: 2, stop: "PROVIDER_UNAVAILABLE", tokens: 0, wallMs: 2_500 }),
    resultOf({ cli: "codex", task: "mute-range", stop: "modelCallCap", modelCalls: 60, toolCalls: 140, tokens: 612_000, wallMs: 1_200_000 }),
    resultOf({ cli: "claude", task: "undo-wrong-edit", status: "infra", attempt: 1, stop: "PROVIDER_OVERLOADED", tokens: 0, wallMs: 1_000 }),
    resultOf({ cli: "claude", task: "undo-wrong-edit", attempt: 2, tokens: 52_000, wallMs: 75_000 }),
    resultOf({ cli: "codex", task: "undo-wrong-edit", tokens: 51_000, wallMs: 70_000 }),
    skippedOf("claude", "libri-keep-passage", "needs 8C"),
    skippedOf("codex", "libri-keep-passage", "needs 8C"),
  ];
}
