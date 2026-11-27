// The per-task report of a run (plan 7H Decision 11), `summary.md`: one row per task x CLI, the
// failed checks with their reasons and the task's `catches` line, skipped tasks, a totals line
// per CLI, and with an earlier run its column and `fixed` / `broke` marks. No statistics.
//
// A report holds metrics, codes and hashes only: never a prompt, model output or key. Rows are
// read from scores (counts, codes) and a check's reason has its quoted text taken out (a reason
// such as `reads "Hola", want "Hello"` quotes what the agent wrote).
import type { CheckResult } from "./generated/eval-types.ts";
import { plainReason, type ResultEntry } from "./results.ts";

export interface ReportInput {
  readonly runId: string;
  readonly results: readonly ResultEntry[];
  /** Task id → its `catches` line (`evals/tasks/<id>/task.json`); a task not listed prints none. */
  readonly catches?: Readonly<Record<string, string>>;
  readonly against?: { readonly runId: string; readonly results: readonly ResultEntry[] };
}

export interface Ambiguous {
  readonly task: string;
  readonly cli: string;
  readonly reasons: readonly string[];
}

type Outcome = "pass" | "FAIL" | "infra";

const outcomeOf = (e: ResultEntry): Outcome => (e.score.status === "infra" ? "infra" : e.score.success ? "pass" : "FAIL");

/** Each (task, CLI)'s standing result: its highest attempt (a retry replaces an infra result). */
function standing(results: readonly ResultEntry[]): Map<string, ResultEntry> {
  const out = new Map<string, ResultEntry>();
  for (const e of results) {
    if (e.score.status === "skipped") continue;
    const k = `${e.task}\0${e.cli}`;
    const have = out.get(k);
    if (have === undefined || e.attempt > have.attempt) out.set(k, e);
  }
  return out;
}

/** The standing results in the order the runner produced them (variants alternate per task). */
function rowsOf(results: readonly ResultEntry[]): ResultEntry[] {
  const by = standing(results);
  const seen = new Set<string>();
  const rows: ResultEntry[] = [];
  for (const e of results) {
    const k = `${e.task}\0${e.cli}`;
    if (seen.has(k) || !by.has(k)) continue;
    seen.add(k);
    rows.push(by.get(k)!);
  }
  return rows;
}

const earlierOf = (e: ResultEntry, against: readonly ResultEntry[] | undefined): ResultEntry | undefined => standing(against ?? []).get(`${e.task}\0${e.cli}`);

/** `fixed` / `broke` when both runs have a pass or a fail for it and they differ. */
function change(now: ResultEntry, before: ResultEntry | undefined): "fixed" | "broke" | undefined {
  if (before === undefined) return undefined;
  const [a, b] = [outcomeOf(before), outcomeOf(now)];
  if (a === "infra" || b === "infra" || a === b) return undefined;
  return b === "pass" ? "fixed" : "broke";
}

/**
 * The results that should be repeated before they are believed (Decision 11): infra after its
 * retry, a stop by a per-session cap, or a pass-or-fail that differs from the earlier run's.
 */
export function ambiguousOf(results: readonly ResultEntry[], against?: readonly ResultEntry[]): Ambiguous[] {
  const out: Ambiguous[] = [];
  for (const e of rowsOf(results)) {
    const reasons: string[] = [];
    const stop = e.score.process.stopReason ?? undefined;
    if (outcomeOf(e) === "infra") reasons.push(`infra (${stop ?? "no code"})${e.attempt > 1 ? ` after ${e.attempt} tries` : ""}`);
    // A stop by a per-session cap: the checks are scored as they stand, but the run did not finish.
    // `fin-eval` decides (`BUDGET_STOP_CODES`); a code that only mentions a timeout is not one.
    else if (e.score.process.budgetStop) reasons.push(`stopped by ${stop ?? "a cap"}`);
    const before = earlierOf(e, against);
    if (change(e, before) !== undefined) reasons.push(`differs from the earlier run: ${outcomeOf(before!)} → ${outcomeOf(e)}`);
    if (reasons.length) out.push({ task: e.task, cli: e.cli, reasons });
  }
  return out;
}

/**
 * A new run of the given tasks with the given CLIs, one session each (`run` has no `--repeat`
 * yet: the hint starts a fresh run, to compare with `pnpm eval report <new> --against <runId>`). A CLI's model and `--fin` are not carried over: add them as the run had them.
 */
export const repeatCommand = (clis: readonly string[], tasks: readonly string[]): string => `pnpm eval run ${clis.map((c) => `--cli ${c}`).join(" ")} --only ${tasks.join(" ")}`;

/**
 * The commands that repeat exactly the ambiguous results: one command when every CLI of the run
 * has the same ambiguous tasks, else one per CLI with `--cli`, so no session is spent on a CLI
 * whose result was not ambiguous. `clis` are all the CLIs of the run.
 */
export function repeatCommands(amb: readonly Ambiguous[], clis: readonly string[]): string[] {
  const by = new Map<string, string[]>();
  for (const a of amb) {
    const tasks = by.get(a.cli) ?? [];
    if (!tasks.includes(a.task)) tasks.push(a.task);
    by.set(a.cli, tasks);
  }
  if (by.size === 0) return [];
  const sets = [...by.values()].map((t) => [...t].sort().join("\0"));
  if (by.size === clis.length && sets.every((s) => s === sets[0])) {
    // Run order of the first CLI's tasks (the others hold the same set).
    return [repeatCommand(clis, [...by.values()][0]!)];
  }
  return [...by].map(([cli, tasks]) => repeatCommand([cli], tasks));
}

const cell = (s: string): string => s.replace(/\|/g, "\\|");
/** Text shown literally in markdown: its markdown characters escaped, then `&` and `@` as entities (no entity or address autolink; a variant may hold `[1m]`, #621). */
const md = (s: string): string => s.replace(/[\\`*_[\]<>|~#!(){}]/g, "\\$&").replace(/&/g, "&amp;").replace(/@/g, "&#64;");
const count = (n: number): string => (n >= 1_000_000 ? `${(n / 1_000_000).toFixed(1)}M` : n >= 1_000 ? `${(n / 1_000).toFixed(1)}k` : String(n));
function wall(ms: number): string {
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)}s`;
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)}m${String(s % 60).padStart(2, "0")}s`;
}
const errors = (e: ResultEntry): string =>
  Object.entries(e.score.process.finErrors)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([code, n]) => `${code}×${n}`)
    .join(", ") || "—";

function resultCell(e: ResultEntry): string {
  const o = outcomeOf(e);
  if (e.attempt === 1) return o;
  return o === "infra" ? `infra (${e.attempt} tries)` : `${o} (try ${e.attempt})`;
}

const checkLine = (c: CheckResult): string => `- ✗ ${c.id}${c.required ? "" : " (optional)"}: ${plainReason(c.reason)}`;

/** The text of `summary.md`. */
export function renderReport(input: ReportInput): string {
  const { runId, results, against } = input;
  const rows = rowsOf(results);
  const clis = [...new Set(results.map((e) => e.cli))];
  const lines: string[] = [`# Eval report ${runId}`, ""];
  if (against) lines.push(`Against: ${against.runId}`);
  lines.push(`Variants: ${clis.map((c) => `${c} = ${[...new Set(results.filter((e) => e.cli === c).map((e) => md(e.variant)))].join(", ")}`).join(" · ")}`, "");

  lines.push("## Totals", "");
  for (const cli of clis) {
    const mine = rows.filter((e) => e.cli === cli);
    const all = results.filter((e) => e.cli === cli && e.score.status !== "skipped");
    const n = (o: Outcome) => mine.filter((e) => outcomeOf(e) === o).length;
    const sum = (f: (e: ResultEntry) => number) => all.reduce((a, e) => a + f(e), 0);
    lines.push(
      `- **${cli}**: ${n("pass")} passed, ${n("FAIL")} failed, ${n("infra")} infra of ${mine.length} tasks · ${all.length} sessions · model calls ${sum((e) => e.score.process.modelCalls)}, tool calls ${sum((e) => e.score.process.toolCalls)}, tokens ${count(sum((e) => e.score.process.tokens))}, wall ${wall(sum((e) => e.score.process.wallMs))}`,
    );
  }
  lines.push("", "## Results", "");
  const head = ["Task", "CLI", "Result", ...(against ? [`Earlier (${against.runId})`] : []), "Word F1", "Model", "Tools", "fin errors", "Retries", "Undos", "Tokens", "Wall", "Stop"];
  lines.push(`| ${head.join(" | ")} |`, `|${head.map(() => "---").join("|")}|`);
  for (const e of rows) {
    const p = e.score.process;
    const before = earlierOf(e, against?.results);
    const mark = change(e, before);
    lines.push(
      `| ${[
        e.task,
        e.cli,
        resultCell(e),
        ...(against ? [before === undefined ? "—" : `${outcomeOf(before)}${mark ? ` → ${mark}` : ""}`] : []),
        e.score.wordF1 ? e.score.wordF1.f1.toFixed(2) : "—",
        String(p.modelCalls),
        String(p.toolCalls),
        errors(e),
        String(p.retries),
        String(p.undos),
        count(p.tokens),
        wall(p.wallMs),
        p.stopReason ?? "—",
      ]
        .map(cell)
        .join(" | ")} |`,
    );
  }

  lines.push("", "## Failures", "");
  const failed = rows.filter((e) => outcomeOf(e) === "FAIL");
  if (failed.length === 0) lines.push("None.");
  failed.forEach((e, i) => {
    if (i > 0) lines.push("");
    lines.push(`### ${e.task} · ${e.cli}`, "");
    const catches = input.catches?.[e.task];
    if (catches !== undefined) lines.push(`Catches: ${catches.replace(/\s+/g, " ").trim()}`, "");
    lines.push(...e.score.checks.filter((c) => !c.pass).map(checkLine));
  });

  const amb = ambiguousOf(results, against?.results);
  lines.push("", "## Ambiguous", "");
  if (amb.length === 0) lines.push("None.");
  else {
    lines.push(...amb.map((a) => `- ${a.task} · ${a.cli}: ${a.reasons.join("; ")}`));
    const cmds = repeatCommands(amb, clis);
    if (cmds.length === 1) lines.push("", `Repeat once more: \`${cmds[0]}\``);
    else lines.push("", "Repeat once more, per CLI:", ...cmds.map((c) => `- \`${c}\``));
  }

  lines.push("", "## Skipped", "");
  const skipped = [...new Set(results.filter((e) => e.score.status === "skipped").map((e) => `- ${e.task}: ${e.reason ?? "no reason recorded"}`))];
  lines.push(...(skipped.length ? skipped : ["None."]));
  return `${lines.join("\n")}\n`;
}
