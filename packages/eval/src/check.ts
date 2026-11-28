// `pnpm eval check [--task <id> …] [--root <checkout>]` (plan 7H Task 11, Decision 3): proves each
// task of `evals/tasks/` well-formed, solvable and discriminating, at no cost.
//
// Per task:
//   1. `fin-eval check-task <dir>` (the schema and the format's rules);
//   2. the kit's own rules: the id is its folder's; a `reference` is a file inside the task's own
//      folder; every `needs` is one the harness knows (an unknown one would skip the task forever);
//      every `fonts` entry is in the built-in font catalog; every `--generate` setup line names a
//      kind `media.ts` writes; no other task names the same
//      `catches` (compared after case and whitespace normalisation, across every task);
//   3. the fixture gate (`scripts/check-eval-fixtures.mjs`) over the checkout;
//   4. one run on the fake harness, on its own eval server under `archive/evals/` (git-ignored):
//      the **oracle** (`fake:oracle`) must pass every required check, with word keep F1 = 1.0
//      when the task has a reference; the **null solution** (`fake:null`, no edits) must fail at
//      least one required check. A task whose needs are unmet or whose fixture is not in the cache
//      is reported as skipped (unproven, not failed); an infra result fails the check.
//
// Exit 0 when every task checked passes (skipped ones included), 1 when any fails, 2 on bad usage.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, realpathSync } from "node:fs";
import { isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { checkEvalFixtures } from "../../../scripts/check-eval-fixtures.mjs";
import { catalogFiles, readCatalog } from "../../../scripts/fixture-fonts.mjs";
import { findBinary, newRunId } from "./attempts.ts";
import { drive, type LoadedTask, MET_NEEDS } from "./drive.ts";
import type { EvalTask } from "./generated/eval-types.ts";
import { fakeAvailable, fakeHarness } from "./harness/fake.ts";
import { GENERATE, mediaKind } from "./media.ts";
import type { ResultEntry } from "./results.ts";
import { berlinDate, checkRunDir, removeServerData, runDirOf } from "./server.ts";

/**
 * Every need a task may name: what the harness can tell met from unmet (`drive.ts` `MET_NEEDS`).
 * `speakerLabels` (who said each word, in fin's own transcript) is known but not met: 8C v1 has
 * no diarization, so a task that needs it (`ami-one-speaker`) is skipped until it exists.
 */
export const KNOWN_NEEDS: ReadonlySet<string> = new Set(["8C", "speakerLabels", ...MET_NEEDS]);

export interface Out {
  log(s: string): void;
  error(s: string): void;
}

const REPO_ROOT = fileURLToPath(new URL("../../../", import.meta.url));
const USAGE = "usage: pnpm eval check [--task <id> …] [--root <checkout>]";
const plainCatches = (s: string): string => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();
const firstLine = (s: string): string => s.trim().split("\n").slice(0, 3).join(" ");

/** `p` resolved through links as far as it exists. */
function real(p: string): string {
  try {
    return realpathSync.native(p);
  } catch {
    return resolve(p);
  }
}

/** The task in `dir`, and what is wrong with it by `fin-eval check-task` and the kit's rules. */
export function taskProblems(dir: string, finEval: string): { task?: EvalTask; problems: string[] } {
  const r = spawnSync(finEval, ["check-task", dir], { encoding: "utf8" });
  if (r.status !== 0) return { problems: [`fin-eval check-task: ${firstLine(r.stderr || r.error?.message || `exit ${r.status}`)}`] };
  const task = JSON.parse(readFileSync(join(dir, "task.json"), "utf8")) as EvalTask;
  const problems: string[] = [];
  const folder = dir.split(sep).filter(Boolean).at(-1);
  if (task.id !== folder) problems.push(`its id is ${JSON.stringify(task.id)}, not its folder's (${folder})`);
  if (task.reference != null) {
    const rel = relative(real(dir), real(join(dir, task.reference)));
    if (isAbsolute(task.reference) || rel === "" || rel.startsWith("..") || isAbsolute(rel)) problems.push(`reference ${JSON.stringify(task.reference)} is outside the task's folder: a reference sits beside task.json`);
  }
  for (const n of task.needs ?? []) if (!KNOWN_NEEDS.has(n)) problems.push(`unknown need ${JSON.stringify(n)} (known: ${[...KNOWN_NEEDS].join(", ")})`);
  for (const f of task.fonts ?? []) {
    try {
      catalogFiles(readCatalog(), f);
    } catch (e) {
      problems.push(`fonts: ${(e as Error).message}`);
    }
  }
  task.setup.forEach((line, i) => {
    if (line[0] === GENERATE && (line.length !== 3 || !mediaKind(line[1] ?? ""))) problems.push(`setup line ${i + 1}: no generated media kind ${JSON.stringify(line[1] ?? "")} (${GENERATE} <mp4:s|wav:s|dotlottie|png> <path>)`);
  });
  return { task, problems };
}

/** For each task naming the same failure mode as another, what it collides with. */
export function catchesProblems(tasks: readonly { id: string; catches: string }[]): Map<string, string[]> {
  const out = new Map<string, string[]>();
  for (const a of tasks) {
    const same = tasks.filter((b) => b.id !== a.id && plainCatches(b.catches) === plainCatches(a.catches)).map((b) => b.id);
    if (same.length > 0) out.set(a.id, [`\`catches\` names the same failure mode as ${same.join(", ")}: each task catches its own`]);
  }
  return out;
}

/** The last attempt of each `(cli, task)`. */
function lastOf(results: readonly ResultEntry[], cli: string, task: string): ResultEntry | undefined {
  return results.filter((r) => r.cli === cli && r.task === task).sort((a, b) => a.attempt - b.attempt).at(-1);
}

const failedRequired = (e: ResultEntry) => e.score.checks.filter((c) => c.required && !c.pass);

/** What the oracle's result says is wrong with the task (Decision 3), or nothing. */
export function judgeOracle(task: EvalTask, e: ResultEntry | undefined): string[] {
  if (e === undefined) return ["the oracle did not run"];
  if (e.score.status === "infra") return [`the oracle's run was infra (${e.score.process.stopReason ?? "no code"})`];
  const out = failedRequired(e).map((c) => `the oracle must pass every required check: ${c.id}: ${c.reason}`);
  if (task.reference != null && e.score.wordF1?.f1 !== 1) out.push(`the oracle must keep exactly the reference's words: word keep F1 ${e.score.wordF1?.f1 ?? "missing"}`);
  return out;
}

/** What the null solution's result says is wrong with the task, or nothing. */
export function judgeNull(e: ResultEntry | undefined): string[] {
  if (e === undefined) return ["the null solution did not run"];
  if (e.score.status === "infra") return [`the null solution's run was infra (${e.score.process.stopReason ?? "no code"})`];
  if (failedRequired(e).length === 0) return ["the null solution must fail a required check, but all passed: a check that nothing fails proves nothing"];
  return [];
}

interface Verdict {
  status: "ok" | "failed" | "skipped";
  detail: string;
}

/** Runs the oracle and the null solution of `tasks` on one fake eval server; a verdict per task id. */
async function solve(root: string, fin: string, finEval: string, tasks: readonly LoadedTask[], out: Out): Promise<Map<string, Verdict>> {
  const verdicts = new Map<string, Verdict>();
  const runId = `check-${newRunId()}`;
  const runDir = runDirOf(root, berlinDate(), runId);
  checkRunDir(root, runDir);
  out.log(`check: oracle and null solution of ${tasks.length} task(s) on the fake harness (${relative(root, runDir)})`);
  let results: ResultEntry[];
  try {
    ({ results } = await drive({ root, runId, runDir, tasks, harnesses: [fakeHarness({ solution: "oracle" }), fakeHarness({ solution: "null" })], fin, finEval, env: process.env }));
  } catch (e) {
    // `fin-eval score` refused a task (exit 1) or the run broke: no task of it is proven.
    const why = `the fake run stopped: ${firstLine((e as Error).message)}`;
    for (const t of tasks) verdicts.set(t.task.id, { status: "failed", detail: why });
    return verdicts;
  } finally {
    // A check run is never resumed: its server data (outside `archive/` when the run folder is too deep for a socket) goes now.
    await removeServerData(runDir);
  }
  for (const { task } of tasks) {
    const oracle = lastOf(results, "fake", task.id);
    const none = lastOf(results, "fake-null", task.id);
    const skipped = [oracle, none].find((e) => e?.score.status === "skipped");
    if (skipped !== undefined) {
      verdicts.set(task.id, { status: "skipped", detail: `skipped: ${skipped.reason ?? "unknown"}` });
      continue;
    }
    const problems = [...judgeOracle(task, oracle), ...judgeNull(none)];
    if (problems.length > 0) {
      verdicts.set(task.id, { status: "failed", detail: problems.join("; ") });
      continue;
    }
    const f1 = oracle?.score.wordF1 ? `, word keep F1 ${oracle.score.wordF1.f1}` : "";
    const why = failedRequired(none!).map((c) => `${c.id}: ${c.reason}`).join("; ");
    verdicts.set(task.id, { status: "ok", detail: `oracle passes${f1}; the null solution fails ${why}` });
  }
  return verdicts;
}

function parseArgs(argv: readonly string[]): { only: string[]; root: string } | string {
  const only: string[] = [];
  let root = REPO_ROOT;
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i]!;
    const v = argv[i + 1];
    if (a !== "--task" && a !== "--root") return `unknown argument ${a}`;
    if (v === undefined || v.startsWith("-")) return `${a} needs a value`; // any `-` token is an option (#587)
    if (a === "--task") only.push(v);
    else root = resolve(v);
    i++;
  }
  return { only, root };
}

/** `pnpm eval check`; answers the exit code. */
export async function runCheck(argv: readonly string[], out: Out): Promise<number> {
  const args = parseArgs(argv);
  if (typeof args === "string") {
    out.error(`eval check: ${args}\n${USAGE}`);
    return 2;
  }
  const { only, root } = args;
  const tasksDir = join(root, "evals", "tasks");
  const ids = existsSync(tasksDir)
    ? readdirSync(tasksDir, { withFileTypes: true })
        .filter((d) => d.isDirectory() && existsSync(join(tasksDir, d.name, "task.json")))
        .map((d) => d.name)
        .sort()
    : [];
  const unknown = only.filter((id) => !ids.includes(id));
  if (unknown.length > 0 || ids.length === 0) {
    out.error(`eval check: ${unknown.length > 0 ? `no task ${unknown.join(", ")}` : "no task"} in ${tasksDir}`);
    return 1;
  }
  let finEval: string;
  let fin: string;
  try {
    finEval = findBinary("fin-eval", root);
    fin = findBinary("fin", root);
  } catch (e) {
    out.error(`eval check: ${(e as Error).message}`);
    return 1;
  }
  // Every task is read for the `catches` rule; only the named ones are checked.
  const read = new Map(ids.map((id) => [id, taskProblems(join(tasksDir, id), finEval)]));
  const catches = catchesProblems([...read].flatMap(([id, r]) => (r.task ? [{ id, catches: r.task.catches }] : [])));
  const gate = checkEvalFixtures(root);
  const checked = only.length > 0 ? only : ids;
  const problems = new Map<string, string[]>();
  const general: string[] = [];
  for (const g of gate) {
    const id = /^evals\/tasks\/([^/]+)\//.exec(g)?.[1];
    if (id !== undefined && checked.includes(id)) problems.set(id, [...(problems.get(id) ?? []), `fixture gate: ${g}`]);
    else if (id === undefined) general.push(`fixture gate: ${g}`);
  }
  for (const id of checked) problems.set(id, [...read.get(id)!.problems, ...(catches.get(id) ?? []), ...(problems.get(id) ?? [])]);
  const runnable = checked.filter((id) => problems.get(id)!.length === 0 && general.length === 0).map((id) => ({ task: read.get(id)!.task!, dir: join(tasksDir, id) }));
  let verdicts = new Map<string, Verdict>();
  if (runnable.length > 0) {
    if (!fakeAvailable()) {
      out.error("eval check: the fake harness needs fin-node's test-hooks build (pnpm --filter @finisher/fin-node build:test)");
      return 1;
    }
    verdicts = await solve(root, fin, finEval, runnable, out);
  }
  const counts = { ok: 0, failed: 0, skipped: 0 };
  for (const g of general) out.log(`check: FAIL: ${g}`);
  for (const id of checked) {
    const p = problems.get(id)!;
    const v: Verdict = p.length > 0 || general.length > 0 ? { status: "failed", detail: p.join("; ") || "not run (see the fixture gate above)" } : verdicts.get(id)!;
    counts[v.status]++;
    out.log(v.status === "failed" ? `check ${id}: FAIL: ${v.detail}` : `check ${id}: ${v.status} (${v.detail})`);
  }
  out.log(`check: ${counts.ok} ok, ${counts.failed} failed, ${counts.skipped} skipped`);
  return counts.failed > 0 || general.length > 0 ? 1 : 0;
}
