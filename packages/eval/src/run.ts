// `pnpm eval plan`, `run` and `resume` (plan 7H Tasks 7, 8): the commands around the driver
// (`drive.ts`), each behind the subscription guard (`guard.ts`, Decision 17).
//
// - **plan** prints the preflight: tasks x CLIs, the skipped tasks, each CLI's sign-in check, the
//   API-key variables removed from the environment, and the sessions the run may use against
//   today's ledger. It starts no session and takes no lock.
// - **run** prints the same, then asks `Proceed? [y/N]` (with no terminal it needs `--yes`), takes
//   the ledger's lock for the whole run, clamps every task's budget and drives the run with the
//   guard counting and stopping sessions.
// - **resume** continues a run under the caps it started with (`guard.json`), with the guard's
//   infra rules over the results so far; it asks nothing (the run was confirmed when it started).
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync } from "node:fs";
import { createInterface } from "node:readline/promises";
import { join, resolve } from "node:path";
import { blake3Of, findBinary, loadTasks, newRunId, readPlan, writePlan } from "./attempts.ts";
import { type DriveResult, drive, type Harness, type LoadedTask, MET_NEEDS } from "./drive.ts";
import { type Caps, capsOf, checkSignIn, checkVariant, clampBudget, type GuardRecord, GuardError, needsSignIn, preflight, type ProviderInfo, type SignInCheck, SubscriptionGuard } from "./guard.ts";
import { ledgerDir } from "./ledger.ts";
import { findRunDir, readResults } from "./results.ts";
import { berlinDate, checkRunDir, consoleCall, runDirOf, scrubEnv, shortServerData, startServer, stopServer } from "./server.ts";
import { FixtureMissing, taskFixtures } from "./setup.ts";

export interface CliOut {
  log(s: string): void;
  error(s: string): void;
}

/** What `run` needs of the terminal (tests answer for it). */
export interface Terminal {
  /** Whether stdin is a terminal (default: `process.stdin.isTTY`). */
  readonly stdinIsTTY?: boolean;
  /** Asks `question` and answers the line typed (default: a readline on stdin). */
  readonly ask?: (question: string) => Promise<string>;
}

const CAP_OPTS = "[--max-sessions <n>] [--allow-more-sessions] [--max-day-sessions <n>]";
const PLAN_USAGE = `usage: pnpm eval plan --cli fake[:null]|local:<model> [--cli …] [--only <task> …] [--tasks <dir>] ${CAP_OPTS} [--local-endpoint <url>] [--root <checkout>]`;
const RUN_USAGE = `usage: pnpm eval run --cli fake[:null]|local:<model> [--cli …] [--only <task> …] [--tasks <dir>] [--fin <path>] [--run-id <id>] ${CAP_OPTS} [--yes] [--local-endpoint <url>] [--root <checkout>]`;
const RESUME_USAGE = "usage: pnpm eval resume <runId> [--abandon-running] [--local-endpoint <url>] [--root <checkout>]";

class UsageError extends Error {}

/** Whether `p` exists, a dangling link included. */
const exists = (p: string): boolean => {
  try {
    lstatSync(p);
    return true;
  } catch {
    return false;
  }
};

/** The options of `args`: each `--name value` (repeatable ones collected) and the flags. */
function options(args: readonly string[], valued: readonly string[], flags: readonly string[]): { values: Map<string, string[]>; flags: Set<string>; rest: string[] } {
  const values = new Map<string, string[]>();
  const set = new Set<string>();
  const rest: string[] = [];
  for (let i = 0; i < args.length; i++) {
    const a = args[i]!;
    if (valued.includes(a)) {
      const v = args[++i];
      if (v === undefined || v.startsWith("--")) throw new UsageError(`${a} needs a value`);
      values.set(a, [...(values.get(a) ?? []), v]);
    } else if (flags.includes(a)) set.add(a);
    else if (a.startsWith("--")) throw new UsageError(`unknown option ${a}`);
    else rest.push(a);
  }
  return { values, flags: set, rest };
}

/** The harness a `--cli` spec names. */
async function harnessOf(spec: string, endpoint: string | undefined): Promise<Harness> {
  const [name, model] = spec.split(":", 2) as [string, string | undefined];
  if (name === "fake") {
    if (model !== undefined && model !== "oracle" && model !== "null") throw new UsageError(`--cli ${spec}: the fake runs oracle or null`);
    return (await import("./harness/fake.ts")).fakeHarness({ solution: model ?? "oracle" });
  }
  if (name === "local") {
    if (model === undefined || model === "") throw new UsageError(`--cli ${spec}: name the model, local:<model>`);
    return (await import("./harness/local.ts")).localHarness({ model, ...(endpoint === undefined ? {} : { endpoint }) });
  }
  if (name === "openrouter") throw new GuardError("EVAL_PAID_PROVIDER", `--cli ${spec}: OpenRouter bills per token; eval runs only on the CLIs' plans, the fake harness and the local preset`);
  if (name === "claude" || name === "codex") throw new UsageError(`--cli ${name}: not built yet (plan 7H Task ${name === "claude" ? 9 : 10})`);
  throw new UsageError(`--cli ${spec}: not a CLI (fake, local, claude, codex)`);
}

const count = (o: ReturnType<typeof options>, name: string): number | undefined => {
  const v = o.values.get(name)?.[0];
  if (v === undefined) return undefined;
  if (!/^[0-9]{1,6}$/.test(v)) throw new UsageError(`${name} ${v} is not a whole number`);
  return Number(v);
};

/**
 * `agent.providers` as an eval server with these harnesses' settings reports it, read on a
 * server of its own in a temp folder under `archive/evals/` (removed after). Only when a harness
 * needs a sign-in check (the CLIs, Tasks 9 and 10).
 */
async function readProviders(root: string, harnesses: readonly Harness[], fin: string): Promise<ProviderInfo[]> {
  const base = join(ledgerDir(root), "preflight");
  mkdirSync(base, { recursive: true });
  const dir = mkdtempSync(join(base, "p-"));
  const env: Record<string, string> = {};
  const agents: Record<string, unknown> = {};
  for (const h of harnesses) {
    Object.assign(env, h.serverEnv?.() ?? {});
    Object.assign(agents, h.agents?.() ?? {});
  }
  const server = await startServer({ dataDir: join(dir, "server"), settings: { finPath: fin, agents }, env });
  try {
    return (await consoleCall<{ providers: ProviderInfo[] }>(server, "agent.providers", {}, false)).providers;
  } finally {
    await stopServer(server);
    rmSync(dir, { recursive: true, force: true });
  }
}

interface Prepared {
  readonly harnesses: Harness[];
  readonly tasks: LoadedTask[];
  readonly removed: string[];
  readonly signIns: SignInCheck[];
  readonly lines: string[];
  readonly refused: string[];
  readonly fin: string;
  readonly finEval: string;
}

/** Everything a run needs checked before it starts, and the preflight it prints. */
async function prepare(o: { root: string; clis: readonly string[]; endpoint?: string | undefined; tasksDir: string; only: readonly string[]; fin?: string | undefined; caps: Caps }): Promise<Prepared> {
  // First, before any child starts: no eval process ever sees an API key.
  const removed = scrubEnv(process.env);
  const harnesses = await Promise.all(o.clis.map((c) => harnessOf(c, o.endpoint)));
  if (new Set(harnesses.map((h) => h.cli)).size !== harnesses.length) throw new UsageError("a CLI is named twice");
  const finEval = findBinary("fin-eval", o.root);
  const fin = o.fin ?? findBinary("fin", o.root);
  const tasks = loadTasks(o.tasksDir, finEval, o.only).map((t) => ({ ...t, task: { ...t.task, budget: clampBudget(t.task.budget) } }));
  for (const h of harnesses) for (const t of tasks) checkVariant(h, h.startFields(t.task));
  const skipped: Array<{ task: string; reason: string }> = [];
  for (const { task } of tasks) {
    const unmet = (task.needs ?? []).filter((n) => !MET_NEEDS.has(n));
    if (unmet.length > 0) {
      skipped.push({ task: task.id, reason: `needs ${unmet.join(", ")}` });
      continue;
    }
    try {
      taskFixtures(task, { root: o.root, env: process.env });
    } catch (e) {
      if (!(e instanceof FixtureMissing)) throw e;
      skipped.push({ task: task.id, reason: `fixture ${e.ref}` });
    }
  }
  const signing = harnesses.filter((h) => needsSignIn(h.harness));
  const providers = signing.length === 0 ? [] : await readProviders(o.root, harnesses, fin);
  const signIns = signing.map((h) => checkSignIn(h.harness, providers));
  const runnable = tasks.map((t) => t.task.id).filter((id) => !skipped.some((s) => s.task === id));
  const p = preflight({ harnesses, tasks: runnable, skipped, signIns, removed, caps: o.caps, ledgerDir: ledgerDir(o.root) });
  return { harnesses, tasks, removed, signIns, lines: p.lines, refused: p.refused, fin, finEval };
}

function capsOfArgs(o: ReturnType<typeof options>): Caps {
  return capsOf({ maxSessions: count(o, "--max-sessions"), maxDaySessions: count(o, "--max-day-sessions"), allowMoreSessions: o.flags.has("--allow-more-sessions") });
}

async function report(out: CliOut, runDir: string, r: DriveResult, guard: SubscriptionGuard): Promise<number> {
  const counts = new Map<string, number>();
  for (const e of r.results) {
    const k = e.score.status === "ok" ? (e.score.success ? "pass" : "fail") : e.score.status;
    counts.set(k, (counts.get(k) ?? 0) + 1);
  }
  out.log(`eval: ${[...counts].map(([k, n]) => `${n} ${k}`).join(", ") || "no results"}; results in ${join(runDir, "runs.jsonl")}`);
  for (const [cli, why] of guard.stopped) out.error(`eval: ${cli} stopped: ${why}`);
  if (r.stopped) out.error(`eval: ${r.stopped}`);
  return 0;
}

async function guarded(out: CliOut, usage: string, f: () => Promise<number>): Promise<number> {
  try {
    return await f();
  } catch (e) {
    if (e instanceof UsageError) {
      out.error(`eval: ${e.message}\n${usage}`);
      return 2;
    }
    if (e instanceof GuardError && (e.code === "EVAL_SESSION_CAP" || e.code === "EVAL_NEEDS_YES")) {
      out.error(`eval: ${e.code}: ${e.message}\n${usage}`);
      return 2;
    }
    const code = (e as { code?: unknown }).code;
    out.error(`eval: ${typeof code === "string" && code.startsWith("EVAL_") ? `${code}: ` : ""}${e instanceof Error ? e.message : String(e)}`);
    return 1;
  }
}

/** `pnpm eval plan`: the preflight only. Exit 1 when a run would be refused. */
export function evalPlan(args: readonly string[], out: CliOut, defaultRoot: string): Promise<number> {
  return guarded(out, PLAN_USAGE, async () => {
    const o = options(args, ["--cli", "--only", "--tasks", "--local-endpoint", "--root", "--max-sessions", "--max-day-sessions"], ["--allow-more-sessions"]);
    if (o.rest.length > 0) throw new UsageError(`unexpected argument ${o.rest[0]}`);
    const clis = o.values.get("--cli") ?? [];
    if (clis.length === 0) throw new UsageError("name at least one --cli");
    const root = resolve(o.values.get("--root")?.[0] ?? defaultRoot);
    const caps = capsOfArgs(o);
    const p = await prepare({ root, clis, endpoint: o.values.get("--local-endpoint")?.[0], tasksDir: resolve(o.values.get("--tasks")?.[0] ?? join(root, "evals", "tasks")), only: o.values.get("--only") ?? [], caps });
    for (const l of p.lines) out.log(l);
    for (const r of p.refused) out.error(`eval: ${r}`);
    return p.refused.length > 0 ? 1 : 0;
  });
}

/** Asks `Proceed? [y/N]`; with no terminal, `--yes` must have been given (`EVAL_NEEDS_YES`). */
async function confirm(term: Terminal, yes: boolean): Promise<boolean> {
  if (yes) return true;
  if (!(term.stdinIsTTY ?? process.stdin.isTTY === true)) throw new GuardError("EVAL_NEEDS_YES", "no terminal to ask on: add --yes to start the run");
  const ask =
    term.ask ??
    (async (q: string) => {
      const rl = createInterface({ input: process.stdin, output: process.stdout });
      try {
        return await rl.question(q);
      } finally {
        rl.close();
      }
    });
  return /^\s*y(es)?\s*$/i.test(await ask("Proceed? [y/N] "));
}

/** `pnpm eval run`. */
export function evalRun(args: readonly string[], out: CliOut, defaultRoot: string, term: Terminal = {}): Promise<number> {
  return guarded(out, RUN_USAGE, async () => {
    const o = options(args, ["--cli", "--only", "--tasks", "--fin", "--run-id", "--local-endpoint", "--root", "--repeat", "--against", "--max-sessions", "--max-day-sessions"], ["--allow-more-sessions", "--yes"]);
    if (o.values.has("--repeat") || o.values.has("--against")) throw new UsageError("--repeat and --against are not built yet (--against is `pnpm eval report`'s)");
    if (o.rest.length > 0) throw new UsageError(`unexpected argument ${o.rest[0]}`);
    const clis = o.values.get("--cli") ?? [];
    if (clis.length === 0) throw new UsageError("name at least one --cli");
    const root = resolve(o.values.get("--root")?.[0] ?? defaultRoot);
    const runId = o.values.get("--run-id")?.[0] ?? newRunId();
    if (!/^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$/.test(runId)) throw new UsageError(`--run-id ${runId} is not a plain name`);
    const caps = capsOfArgs(o);
    const candidate = o.values.get("--fin")?.[0];
    const tasksDir = resolve(o.values.get("--tasks")?.[0] ?? join(root, "evals", "tasks"));
    const p = await prepare({ root, clis, endpoint: o.values.get("--local-endpoint")?.[0], tasksDir, only: o.values.get("--only") ?? [], fin: candidate === undefined ? undefined : resolve(candidate), caps });
    for (const l of p.lines) out.log(l);
    if (p.refused.length > 0) {
      for (const r of p.refused) out.error(`eval: ${r}`);
      return 1;
    }
    if (!(await confirm(term, o.flags.has("--yes")))) {
      out.error("eval: not started");
      return 1;
    }
    const date = berlinDate();
    const runDir = runDirOf(root, date, runId);
    checkRunDir(root, runDir);
    if (existsSync(join(runDir, "run.json"))) throw new UsageError(`run ${runId} exists already: resume it (pnpm eval resume ${runId}) or pick another --run-id`);
    mkdirSync(runDir, { recursive: true });
    const guard = new SubscriptionGuard({ ledgerDir: ledgerDir(root), runId, runDir, caps, removed: p.removed, log: out.log });
    guard.open();
    try {
      const finBlake3 = candidate === undefined ? undefined : await blake3Of(p.fin);
      // A run folder too deep for a socket keeps its server data at a short path: `run.json` names it.
      const serverData = shortServerData(join(runDir, "server"));
      writePlan(runDir, {
        v: 1,
        runId,
        date,
        createdAt: Date.now(),
        clis,
        tasksDir,
        tasks: p.tasks.map((t) => t.task.id),
        ...(finBlake3 === undefined ? {} : { fin: { path: p.fin, blake3: finBlake3 } }),
        ...(serverData === join(runDir, "server") ? {} : { serverData }),
      });
      out.log(`eval: run ${runId}: ${p.tasks.length} tasks x ${p.harnesses.length} CLIs in ${runDir}`);
      const r = await drive({ root, runId, runDir, tasks: p.tasks, harnesses: p.harnesses, fin: p.fin, finEval: p.finEval, ...(finBlake3 === undefined ? {} : { finBlake3 }), guard, log: out.log });
      return report(out, runDir, r, guard);
    } finally {
      guard.close();
    }
  });
}

/** `pnpm eval resume <runId>`. */
export function evalResume(args: readonly string[], out: CliOut, defaultRoot: string): Promise<number> {
  return guarded(out, RESUME_USAGE, async () => {
    const o = options(args, ["--local-endpoint", "--root"], ["--abandon-running"]);
    const [runId, extra] = o.rest;
    if (runId === undefined || extra !== undefined) throw new UsageError("name one run id");
    const root = resolve(o.values.get("--root")?.[0] ?? defaultRoot);
    const runDir = findRunDir(root, runId);
    checkRunDir(root, runDir);
    const plan = readPlan(runDir);
    // The link to a short server data folder, put back when it went (a copied or moved run folder).
    if (plan.serverData !== undefined && !exists(join(runDir, "server"))) {
      if (!existsSync(plan.serverData)) throw new Error(`the run's server data ${plan.serverData} is gone: start a new run`);
      symlinkSync(plan.serverData, join(runDir, "server"), "dir");
    }
    let caps: Caps;
    try {
      caps = capsOf((JSON.parse(readFileSync(join(runDir, "guard.json"), "utf8")) as GuardRecord).caps);
    } catch {
      caps = capsOf({}); // a run from before the guard: the defaults
    }
    const p = await prepare({ root, clis: plan.clis, endpoint: o.values.get("--local-endpoint")?.[0], tasksDir: plan.tasksDir, only: plan.tasks, fin: plan.fin?.path, caps });
    if (plan.fin !== undefined && (await blake3Of(p.fin)) !== plan.fin.blake3) throw new Error(`the candidate fin ${p.fin} changed since the run started: start a new run`);
    for (const l of p.lines) out.log(l);
    if (p.refused.length > 0) {
      for (const r of p.refused) out.error(`eval: ${r}`);
      return 1;
    }
    const tasks = plan.tasks.map((id) => p.tasks.find((t) => t.task.id === id)!);
    const guard = new SubscriptionGuard({ ledgerDir: ledgerDir(root), runId, runDir, caps, removed: p.removed, history: readResults(join(runDir, "runs.jsonl")), log: out.log });
    guard.open();
    try {
      out.log(`eval: resuming ${runId}`);
      const r = await drive({ root, runId, runDir, tasks, harnesses: p.harnesses, fin: p.fin, finEval: p.finEval, ...(plan.fin ? { finBlake3: plan.fin.blake3 } : {}), guard, abandonRunning: o.flags.has("--abandon-running"), log: out.log });
      return report(out, runDir, r, guard);
    } finally {
      guard.close();
    }
  });
}
