// The results of a run (plan 7H Decision 11): `runs.jsonl` beside the run's other files, under
// `archive/evals/<date>/<runId>/` (git-ignored). Append-only, one result per line:
//
//   {key, cli, variant, task, attempt, score, record, reason?}
//
// - `key` is `<cli>:<task>:<attempt>` (the runner's key, Decision 18) and is written once: a
//   second result with the same key is refused. Attempt 2 is the infra retry (Decision 10).
// - `score` is `fin-eval score`'s answer; `record` is the run record (`record.ts`), null for a
//   task the runner skipped, and then `reason` says why (`needs 8C`, `fixture <id>`).
// - No content: a record may carry only the fields `record.ts` writes, so a field that could
//   hold text (a prompt, model output, a tool's input) is refused here even if a bug added it.
import { closeSync, existsSync, fsyncSync, mkdirSync, openSync, readdirSync, readFileSync, writeSync } from "node:fs";
import { dirname, join } from "node:path";
import type { RunRecord, Score } from "./generated/eval-types.ts";

export interface ResultEntry {
  readonly key: string;
  /** The CLI the variant belongs to: `claude`, `codex`, `local` or `fake`. */
  readonly cli: string;
  /** `harness:model[+fin=<hash>]`. */
  readonly variant: string;
  readonly task: string;
  readonly attempt: number;
  readonly score: Score;
  readonly record: RunRecord | null;
  /** Why the task was skipped; present exactly for a skipped result. */
  readonly reason?: string | undefined;
}

export type ResultCode = "EVAL_RESULT_DUPLICATE" | "EVAL_RESULT_INVALID" | "EVAL_RESULT_FILE" | "EVAL_RUN_UNKNOWN" | "EVAL_RUN_ID";

export class ResultError extends Error {
  readonly code: ResultCode;
  constructor(code: ResultCode, message: string) {
    super(message);
    this.name = "ResultError";
    this.code = code;
  }
}

const NAME = /^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$/;
const VARIANT = /^[A-Za-z0-9][A-Za-z0-9_.:+=/-]{0,159}$/;
/** A skip reason is a short plain phrase the runner wrote, never text from a session. */
const REASON = /^[A-Za-z0-9][A-Za-z0-9 _.:,;+=/-]{0,159}$/;
const RUN_ID = /^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$/;
/** A task id (`evals/tasks/<id>/`): lower-case words joined by dashes. */
export const TASK_ID = /^[a-z0-9-]{1,64}$/;
/** A stop reason or a `fin` error code: `endTurn`, `modelCallCap`, `CAPTION_OVERFLOW`; never a sentence. */
const CODE = /^[A-Za-z0-9_.:-]{1,64}$/;

export const resultKey = (cli: string, task: string, attempt: number): string => `${cli}:${task}:${attempt}`;

/** The fields each object of a run record may have (`crates/fin-eval/src/process.rs`). */
const RECORD_SHAPE: Readonly<Record<string, readonly string[]>> = {
  record: ["v", "session", "runs", "nodes", "txs", "outcomes", "approvals"],
  session: ["id", "harness", "provider", "status", "statusReason", "createdAt", "endedAt", "usage"],
  usage: ["input", "output", "cacheRead", "cacheWrite", "reasoning", "moneyMicros", "costBasis"],
  run: ["seq", "trigger", "status", "startedAt", "endedAt", "stopReason"],
  node: ["seq", "kind", "callId", "tool", "fin", "ok", "code"],
  fin: ["command", "argvHash"],
  tx: ["callId", "attribution"],
  outcome: ["via", "verdict", "by"],
  approval: ["kind", "status", "decision", "by"],
};

/** The fields each part of a result may have (`crates/fin-eval/src/task.rs`): nothing else is stored. */
const RESULT_SHAPE: Readonly<Record<string, readonly string[]>> = {
  entry: ["key", "cli", "variant", "task", "attempt", "score", "record", "reason"],
  score: ["task", "checks", "success", "wordF1", "process", "status"],
  process: ["success", "modelCalls", "toolCalls", "finErrors", "retries", "undos", "tokens", "costBasis", "wallMs", "approvalsAsked", "stopReason", "budgetStop", "planLimit"],
  check: ["id", "required", "pass", "reason"],
  wordF1: ["precision", "recall", "f1"],
};

const isObj = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

function onlyKeys(what: string, v: unknown, shape: string): void {
  if (!isObj(v)) throw invalid(`record: ${what} is not an object`);
  const extra = Object.keys(v).filter((k) => !RECORD_SHAPE[shape]!.includes(k));
  if (extra.length) throw invalid(`record: ${what} has fields a record does not have (${extra.join(", ")})`);
}

function onlyFields(what: string, v: unknown, shape: string): Record<string, unknown> {
  if (!isObj(v)) throw invalid(`${what} is not an object`);
  const extra = Object.keys(v).filter((k) => !RESULT_SHAPE[shape]!.includes(k));
  if (extra.length) throw invalid(`${what} has fields a result does not have (${extra.join(", ")})`);
  return v;
}

function checkScore(score: unknown): void {
  const s = onlyFields("score", score, "score");
  if (!Array.isArray(s.checks)) throw invalid("score.checks is not a list");
  s.checks.forEach((c, i) => onlyFields(`score.checks[${i}]`, c, "check"));
  if (s.wordF1 !== undefined && s.wordF1 !== null) onlyFields("score.wordF1", s.wordF1, "wordF1");
  const p = onlyFields("score.process", s.process, "process");
  const stop = p.stopReason;
  if (stop !== undefined && stop !== null && !(typeof stop === "string" && CODE.test(stop))) throw invalid("score.process.stopReason is not a code");
  if (!isObj(p.finErrors)) throw invalid("score.process.finErrors is not an object");
  for (const code of Object.keys(p.finErrors)) if (!CODE.test(code)) throw invalid("score.process.finErrors has a key that is not a code");
}

function checkRecord(r: unknown): void {
  onlyKeys("the record", r, "record");
  const rec = r as Record<string, unknown>;
  onlyKeys("session", rec.session, "session");
  onlyKeys("session.usage", (rec.session as Record<string, unknown>).usage, "usage");
  const lists: ReadonlyArray<readonly [string, string]> = [
    ["runs", "run"],
    ["nodes", "node"],
    ["txs", "tx"],
    ["outcomes", "outcome"],
    ["approvals", "approval"],
  ];
  for (const [field, shape] of lists) {
    const list = rec[field];
    if (!Array.isArray(list)) throw invalid(`record: ${field} is not a list`);
    list.forEach((item, i) => onlyKeys(`${field}[${i}]`, item, shape));
  }
  for (const [i, n] of (rec.nodes as Array<Record<string, unknown>>).entries()) if (n.fin !== undefined) onlyKeys(`nodes[${i}].fin`, n.fin, "fin");
}

const invalid = (message: string): ResultError => new ResultError("EVAL_RESULT_INVALID", message);

/** Throws unless `value` is a well-formed result, whatever it was read from. */
export function checkEntry(value: unknown): asserts value is ResultEntry {
  const e = onlyFields("result", value, "entry") as unknown as ResultEntry;
  if (typeof e.cli !== "string" || !NAME.test(e.cli)) throw invalid(`cli ${JSON.stringify(e.cli)} is not a plain name`);
  if (typeof e.task !== "string" || !TASK_ID.test(e.task)) throw invalid(`task ${JSON.stringify(e.task)} is not a task id`);
  if (typeof e.variant !== "string" || !VARIANT.test(e.variant)) throw invalid("variant is not a plain variant name");
  if (!Number.isInteger(e.attempt) || e.attempt < 1) throw invalid(`attempt ${e.attempt} is not a positive integer`);
  if (e.key !== resultKey(e.cli, e.task, e.attempt)) throw invalid(`key ${e.key} is not ${resultKey(e.cli, e.task, e.attempt)}`);
  checkScore(e.score);
  if (e.score.task !== e.task) throw invalid(`score is ${JSON.stringify(e.score.task)}'s, not ${e.task}'s`);
  if (e.score.status === "skipped") {
    if (e.record !== null) throw invalid("a skipped result has no record");
    if (e.reason === undefined) throw invalid("a skipped result needs a reason");
  } else if (e.record === null) {
    throw invalid("a result that ran needs its record");
  } else {
    checkRecord(e.record);
  }
  if (e.reason !== undefined && (typeof e.reason !== "string" || !REASON.test(e.reason))) throw invalid("reason is not a short plain phrase");
}

/** The results of `file` in the order they were written, each checked as `appendResult` checks one; a bad line names itself. */
export function readResults(file: string): ResultEntry[] {
  if (!existsSync(file)) return [];
  const out: ResultEntry[] = [];
  readFileSync(file, "utf8")
    .split("\n")
    .forEach((line, i) => {
      if (line === "") return;
      try {
        const entry: unknown = JSON.parse(line);
        checkEntry(entry);
        out.push(entry);
      } catch (e) {
        const why = e instanceof ResultError ? `: ${e.message}` : "";
        throw new ResultError("EVAL_RESULT_FILE", `${file}: line ${i + 1} is not a result${why}`);
      }
    });
  return out;
}

const MAX_REASON = 200;

/**
 * A check's reason on one line with its quoted text taken out, bounded. A reason such as
 * `reads "Hola", want "Hello"` quotes what the agent wrote, and results hold no model output.
 */
export function plainReason(reason: string): string {
  const flat = reason.replace(/"(?:[^"\\]|\\.)*"/g, (q) => `"…(${q.length - 2} chars)"`).replace(/\s+/g, " ").trim();
  return flat.length > MAX_REASON ? `${flat.slice(0, MAX_REASON)}…` : flat;
}

/**
 * Appends `entry` to `file` (made with its folder if absent) and syncs it; a key already in the
 * file is refused. The check reasons are stored as [`plainReason`] makes them.
 */
export function appendResult(file: string, given: ResultEntry): void {
  checkEntry(given);
  const entry: ResultEntry = { ...given, score: { ...given.score, checks: given.score.checks.map((c) => ({ ...c, reason: plainReason(c.reason) })) } };
  if (readResults(file).some((r) => r.key === entry.key)) throw new ResultError("EVAL_RESULT_DUPLICATE", `${entry.key} is already in ${file}`);
  mkdirSync(dirname(file), { recursive: true });
  const fd = openSync(file, "a");
  try {
    writeSync(fd, `${JSON.stringify(entry)}\n`);
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
}

/** `<root>/archive/evals/<date>/<runId>`. */
export function findRunDir(root: string, runId: string): string {
  if (!RUN_ID.test(runId)) throw new ResultError("EVAL_RUN_ID", `${JSON.stringify(runId)} is not a run id (a plain name)`);
  const base = join(root, "archive", "evals");
  const found = existsSync(base)
    ? readdirSync(base)
        .map((date) => join(base, date, runId))
        .filter((p) => existsSync(p))
    : [];
  if (found.length === 0) throw new ResultError("EVAL_RUN_UNKNOWN", `no run ${runId} under ${base}`);
  if (found.length > 1) throw new ResultError("EVAL_RUN_UNKNOWN", `run ${runId} exists on more than one date under ${base}`);
  return found[0]!;
}
