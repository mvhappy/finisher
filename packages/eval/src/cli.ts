// `pnpm eval plan|run|resume|report|check|fixtures` (plan 7H). The commands land task by task;
// until one does it exits 1 and names the task that builds it.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { runCheck } from "./check.ts";
import { renderReport } from "./report.ts";
import { findRunDir, readResults, ResultError, TASK_ID } from "./results.ts";
import { evalClean, evalPlan, evalResume, evalRun, type Terminal } from "./run.ts";

/** Each command, what it does and the plan 7H task that builds it (`null`: built). */
export const COMMANDS = {
  plan: { about: "print what a run would do: tasks x CLIs, skipped tasks, sign-in checks, removed variables, sessions left today", task: null },
  run: { about: "run the tasks after the plan and Proceed? [y/N] (--cli fake[:null]|local:<model>|claude[:<model>]|codex[:<model>], --model, --claude-path, --codex-bin, --only, --tasks, --fin, --run-id, --max-sessions, --yes …)", task: null },
  resume: { about: "continue a run without re-running scored work: resume <runId> [--abandon-running]", task: null },
  report: { about: "write the per-task report of a run: report <runId> [--against <runId>] [--root <checkout>]", task: null },
  check: { about: "validate tasks: schema, fixtures, oracle and null solution (--task <id>)", task: null },
  fixtures: { about: "fetch, derive or locate a fixture in the cache: fixtures fetch|derive|path <id>, or fetch a task font: fixtures font <entry>", task: null },
  clean: { about: "remove a run's server data kept outside archive/ (and stop its server): clean <runId>", task: null },
} as const;

type Command = keyof typeof COMMANDS;

export const USAGE = `usage: pnpm eval <command> [options]

commands:
${(Object.keys(COMMANDS) as Command[]).map((c) => `  ${c.padEnd(9)}${COMMANDS[c].about}`).join("\n")}

environment:
  FIN_EVAL_START_TIMEOUT_MS  how long the eval server may take to start, in ms (default 600000: 10 min)

Results go under archive/evals/ (git-ignored). See evals/README.md.
`;

export interface Out {
  log(s: string): void;
  error(s: string): void;
}

export interface Context {
  /** The checkout: where `archive/evals/` and `evals/tasks/` are (the repository root by default). */
  readonly root?: string;
  /** `run`'s `Proceed? [y/N]`: the terminal it asks on (stdin by default). */
  readonly terminal?: Terminal;
}

const REPO_ROOT = fileURLToPath(new URL("../../../", import.meta.url));

/** Runs the CLI; the returned number is the exit code (`run` and `resume` answer it when they end). */
export function main(argv: readonly string[], out: Out, ctx: Context = {}): number | Promise<number> {
  const [cmd, ...rest] = argv;
  if (cmd === undefined || cmd === "help" || cmd === "--help" || cmd === "-h") {
    out.log(USAGE.trimEnd());
    return 0;
  }
  if (!Object.hasOwn(COMMANDS, cmd)) {
    out.error(`eval: unknown command \`${cmd}\`\n${USAGE.trimEnd()}`);
    return 2;
  }
  const root = ctx.root ?? REPO_ROOT;
  if (cmd === "report") return report(rest, out, root);
  if (cmd === "fixtures") return fixtures(rest, out, root);
  if (cmd === "plan") return evalPlan(rest, out, root);
  if (cmd === "run") return evalRun(rest, out, root, ctx.terminal);
  if (cmd === "resume") return evalResume(rest, out, root);
  if (cmd === "clean") return evalClean(rest, out, root);
  if (cmd === "check") return runCheck(rest.includes("--root") ? rest : [...rest, "--root", root], out);
  out.error(`eval ${cmd}: not implemented yet (plan 7H Task ${COMMANDS[cmd as Command].task})`);
  return 1;
}

/** `evals/tasks/<id>/task.json`'s `catches` for each task the results name; a task without a file prints none. */
export function catchesOf(root: string, tasks: Iterable<string>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const id of tasks) {
    // The id is joined into a path: only a plain task id may be.
    if (!TASK_ID.test(id)) throw new ResultError("EVAL_RESULT_INVALID", `task ${JSON.stringify(id)} is not a task id`);
    const file = join(root, "evals", "tasks", id, "task.json");
    if (!existsSync(file)) continue;
    try {
      const c = (JSON.parse(readFileSync(file, "utf8")) as { catches?: unknown }).catches;
      if (typeof c === "string") out[id] = c;
    } catch {
      // An unreadable task file is `pnpm eval check`'s to report; the report just prints no catches line.
    }
  }
  return out;
}

/** `report <runId> [--against <runId>] [--root <checkout>]`: writes `summary.md` beside the run's `runs.jsonl`. */
function report(args: readonly string[], out: Out, defaultRoot: string): number {
  const fail = (msg: string): number => {
    out.error(`eval report: ${msg}\nusage: pnpm eval report <runId> [--against <runId>] [--root <checkout>]`);
    return 1;
  };
  let runId: string | undefined;
  let againstId: string | undefined;
  let root = defaultRoot;
  for (let i = 0; i < args.length; i++) {
    const a = args[i]!;
    if (a === "--against") {
      againstId = args[++i];
      if (againstId === undefined || againstId.startsWith("-")) return fail("--against needs a run id");
    } else if (a === "--root") {
      const r = args[++i];
      if (r === undefined || r.startsWith("-")) return fail("--root needs a checkout");
      root = resolve(r);
    } else if (a.startsWith("--")) return fail(`unknown option ${a}`);
    else if (runId === undefined) runId = a;
    else return fail(`unexpected argument ${a}`);
  }
  if (runId === undefined) return fail("a run id is needed");
  try {
    const dir = findRunDir(root, runId);
    const results = readResults(join(dir, "runs.jsonl"));
    if (results.length === 0) return fail(`no results in ${runId}`);
    const against = againstId === undefined ? undefined : { runId: againstId, results: readResults(join(findRunDir(root, againstId), "runs.jsonl")) };
    const md = renderReport({ runId, results, catches: catchesOf(root, new Set(results.map((r) => r.task))), ...(against ? { against } : {}) });
    const file = join(dir, "summary.md");
    writeFileSync(file, md);
    out.log(`eval report: wrote ${file}`);
    return 0;
  } catch (e) {
    if (e instanceof ResultError) return fail(e.message);
    throw e;
  }
}

/** `fixtures fetch|derive|path <id> [...]` and `fixtures font <entry> [...]`: `scripts/fixture-cache.mjs`, its output and exit code passed through. */
function fixtures(args: readonly string[], out: Out, root: string): number {
  const [sub, id] = args;
  if (!["fetch", "derive", "path", "font"].includes(sub ?? "") || id === undefined || id.startsWith("--")) {
    out.error("usage: pnpm eval fixtures fetch|derive|path <id> | font <entry> [--cache <dir>] [--root <checkout>]");
    return 2;
  }
  const withRoot = args.includes("--root") ? [...args] : [...args, "--root", root];
  const r = spawnSync(process.execPath, [join(root, "scripts", "fixture-cache.mjs"), ...withRoot], { encoding: "utf8", env: process.env });
  if (r.error) {
    out.error(`eval fixtures: ${r.error.message}`);
    return 1;
  }
  for (const line of r.stdout.split("\n").filter((l) => l !== "")) out.log(line);
  for (const line of r.stderr.split("\n").filter((l) => l !== "")) out.error(line);
  return r.status ?? 1;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  process.exitCode = await main(process.argv.slice(2), console);
}
