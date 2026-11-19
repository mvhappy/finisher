// The run driver (plan 7H Task 7; Decisions 10, 13, 14, 16, 18): one eval server per run, and per
// key `(cli, task, attempt)`:
//
//   fresh project (fixtures from the cache; a missing one: `skipped: fixture`) → setup lines
//   (`setup.ts`) → [guard] → `agent.session.start` → `agent.session.wait`, answering every card
//   that opens (Decision 14) → `snapshot.get` of the session branch → injected inputs
//   (`inputs.ts`) → word table → `fin-eval score` → `appendResult` → [guard]
//
// Variants alternate per task (task 1 on every CLI, then task 2, ...). Progress is written to
// `attempts.jsonl` (`attempts.ts`) before each step goes on, so `pnpm eval resume` continues a run
// that stopped anywhere without running a finished key again (Decision 18).
//
// **Infra** (Decision 10): a setup failure, the server's crash, the provider's infra codes (the
// record's, `fin-eval`'s `status`) and `fin-eval score` exit 3 make the result `infra`; its key is
// retried once, as attempt 2, on a fresh project. `fin-eval score` exit 1 (the task or a check is
// wrong) stops the run: it is not a result.
//
// **The guard** (Task 8 plugs in here): `RunGuard.beforeSession` runs right before every
// `agent.session.start` (never for a resumed session), `afterSession` after the result of every
// session that started; either may stop the CLI or the run.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { type AttemptLine, appendAttempt, blake3Of, findBinary, keyState, loadTasks, newRunId, readAttempts, readPlan, writePlan } from "./attempts.ts";
import type { EvalTask, RunRecord, Score } from "./generated/eval-types.ts";
import { type FakeScriptJson, scriptsFile } from "./harness/fake.ts";
import { emptyProcess, infraRecord, readHistory, readLayouts, writeJson, writeWords } from "./inputs.ts";
import { readRecord, type SessionView } from "./record.ts";
import { appendResult, findRunDir, readResults, type ResultEntry, resultKey } from "./results.ts";
import { type EvalServer, attachServer, berlinDate, checkRunDir, consoleCall, localCall, runDirOf, startServer, stopServer } from "./server.ts";
import { FixtureMissing, SetupError, makeProject, runSetup, taskFixtures } from "./setup.ts";

/**
 * Task 6: the server takes `eval {runId, taskId, variant}` on `agent.session.start` (and records
 * `trigger: eval`) once Task 6 lands; until then the start payload must not carry it (the
 * contract refuses unknown keys). Task 6: set this to true and assert the tag in the driver test.
 */
export const EVAL_TAG_SUPPORTED = false;

/** What the server can do that a task may need (`needs`); unmet needs skip the task. Task 12 adds `8C`. */
export const MET_NEEDS: ReadonlySet<string> = new Set<string>();

/** One way to run a session: `harness/fake.ts`, `harness/local.ts` (Tasks 9, 10: the CLIs). */
export interface Harness {
  /** The results' `cli`: `fake`, `fake-null`, `local`, `claude`, `codex`. */
  readonly cli: string;
  /** `harness:model`; the driver adds `+fin=<hash>` for a candidate `fin`. */
  readonly variant: string;
  /** The session's harness, as a record names it. */
  readonly harness: string;
  /** Variables the server needs for this harness (merged over the runner's environment). */
  serverEnv?(): Record<string, string>;
  /** Settings under `agents` (a CLI on for this server only). */
  agents?(): Record<string, unknown>;
  /** After each boot of the server. */
  afterStart?(server: EvalServer): Promise<void>;
  /** The harness fields of `agent.session.start`. */
  startFields(task: EvalTask): { readonly harness: string; readonly provider?: string; readonly model?: string };
  /** The fake's script for one session of `task`, its `fin` calls run with `fin` (`harness/fake.ts`). */
  fakeScript?(task: EvalTask, fin: string): FakeScriptJson;
}

export interface LoadedTask {
  readonly task: EvalTask;
  /** The folder holding `task.json` (and `reference.json`). */
  readonly dir: string;
}

export interface SessionContext {
  readonly key: string;
  readonly cli: string;
  readonly variant: string;
  readonly task: string;
  readonly attempt: number;
}

export type GuardVerdict = { readonly go: true } | { readonly stop: "cli" | "run"; readonly reason: string };

/** The seam of the subscription guard (Task 8). */
export interface RunGuard {
  beforeSession(s: SessionContext): GuardVerdict | Promise<GuardVerdict>;
  afterSession(s: SessionContext & { readonly result: ResultEntry }): GuardVerdict | Promise<GuardVerdict>;
}

export const NO_GUARD: RunGuard = { beforeSession: () => ({ go: true }), afterSession: () => ({ go: true }) };

export interface DriveOptions {
  /** The checkout (`evals/fixtures.json`; the run folder is under its `archive/`). */
  readonly root: string;
  readonly runId: string;
  /** `archive/evals/<date>/<runId>`, already checked (`checkRunDir`). */
  readonly runDir: string;
  readonly tasks: readonly LoadedTask[];
  readonly harnesses: readonly Harness[];
  /** The `fin` setup and the agent run; `finBlake3` when it is a candidate (`--fin`). */
  readonly fin: string;
  readonly finBlake3?: string;
  readonly finEval: string;
  readonly guard?: RunGuard;
  /** The fixture cache's environment (`FIN_MEDIA_FIXTURES`). */
  readonly env?: Readonly<Record<string, string | undefined>>;
  /** Resume: end a session still running instead of waiting for it. */
  readonly abandonRunning?: boolean;
  /** How long a session may run before the runner ends it (default 25 min; the server's caps are Task 8's). */
  readonly sessionTimeoutMs?: number;
  readonly log?: (line: string) => void;
}

export interface DriveResult {
  readonly results: ResultEntry[];
  readonly stopped?: string;
}

/** The test hook of the resume tests: the runner kills itself at `point` (`FIN_TEST_HOOKS=1` only). */
function crashPoint(point: string): void {
  if (process.env.FIN_TEST_HOOKS === "1" && process.env.FIN_EVAL_TEST_CRASH === point) process.kill(process.pid, "SIGKILL");
}

const errCode = (e: unknown): string | undefined => /"code":"([A-Z_]+)"/.exec(e instanceof Error ? e.message : String(e))?.[1];

class TaskError extends Error {
  readonly code = "EVAL_TASK_ERROR";
}

interface KeyPlan {
  readonly h: Harness;
  readonly t: LoadedTask;
  readonly variant: string;
}

type Outcome = "ok" | "infra" | "skipped" | "stopRun" | "stopCli";

class Driver {
  readonly o: DriveOptions;
  readonly attemptsFile: string;
  readonly resultsFile: string;
  readonly guard: RunGuard;
  readonly log: (line: string) => void;
  server: EvalServer | undefined;
  /** The fake's opens this boot foresaw (`undefined`: none, as for an attached server), and the opens made. */
  boot: { queue: string[] | undefined; opens: number } = { queue: undefined, opens: 0 };
  plans: KeyPlan[];

  constructor(o: DriveOptions) {
    this.o = o;
    this.attemptsFile = join(o.runDir, "attempts.jsonl");
    this.resultsFile = join(o.runDir, "runs.jsonl");
    this.guard = o.guard ?? NO_GUARD;
    this.log = o.log ?? (() => {});
    const tag = o.finBlake3 === undefined ? "" : `+fin=${o.finBlake3.slice(0, 12)}`;
    this.plans = o.tasks.flatMap((t) => o.harnesses.map((h) => ({ h, t, variant: `${h.variant}${tag}` })));
  }

  get dataDir(): string {
    return join(this.o.runDir, "server");
  }

  lines(): AttemptLine[] {
    return readAttempts(this.attemptsFile);
  }

  scoredKeys(): Map<string, ResultEntry> {
    return new Map(readResults(this.resultsFile).map((r) => [r.key, r]));
  }

  /** The attempt a plan is at: 1, or 2 after an infra attempt 1; undefined when it is done. */
  nextAttempt(p: KeyPlan, scored: Map<string, ResultEntry>): number | undefined {
    const first = scored.get(resultKey(p.h.cli, p.t.task.id, 1));
    if (first === undefined) return 1;
    if (first.score.status !== "infra") return undefined;
    return scored.has(resultKey(p.h.cli, p.t.task.id, 2)) ? undefined : 2;
  }

  /** The fake sessions still to open, from plan `from` (its attempt `attempt`) on, in run order. */
  fakeQueue(from: number, attempt: number): { keys: string[]; scripts: FakeScriptJson[] } {
    const scored = this.scoredKeys();
    const lines = this.lines();
    const keys: string[] = [];
    const scripts: FakeScriptJson[] = [];
    this.plans.slice(from).forEach((p, i) => {
      const n = i === 0 ? attempt : this.nextAttempt(p, scored);
      if (n === undefined || p.h.fakeScript === undefined || !this.needsMet(p.t.task)) return;
      const key = resultKey(p.h.cli, p.t.task.id, n);
      if (keyState(lines, key).sessionId !== undefined) return;
      keys.push(key);
      scripts.push(p.h.fakeScript(p.t.task, this.o.fin));
    });
    return { keys, scripts };
  }

  needsMet(task: EvalTask): boolean {
    return (task.needs ?? []).every((n) => MET_NEEDS.has(n));
  }

  /** Boots the server (again) on the run's data; `queue` is what the fake will open on this boot. */
  async startServer(queue: { keys: string[]; scripts: FakeScriptJson[] }): Promise<EvalServer> {
    if (this.server !== undefined) await stopServer(this.server);
    const env: Record<string, string> = {};
    const agents: Record<string, unknown> = {};
    for (const h of this.o.harnesses) {
      Object.assign(env, h.serverEnv?.() ?? {});
      Object.assign(agents, h.agents?.() ?? {});
    }
    Object.assign(env, scriptsFile(this.o.runDir, queue.scripts));
    const server = await startServer({ dataDir: this.dataDir, settings: { finPath: this.o.fin, agents }, env });
    this.server = server;
    this.boot = { queue: queue.keys, opens: 0 };
    for (const h of this.o.harnesses) await h.afterStart?.(server);
    this.log(`eval: server pid ${server.pid} on ${this.o.runId}`);
    return server;
  }

  /** The live server: the one this runner started, an earlier runner's still running, or a new boot. */
  async ensureServer(from: number, attempt: number): Promise<EvalServer> {
    if (this.server !== undefined && !this.server.dead()) return this.server;
    if (this.server === undefined) {
      const attached = await attachServer(this.dataDir);
      if (attached !== undefined) {
        this.server = attached;
        this.boot = { queue: undefined, opens: 0 };
        for (const h of this.o.harnesses) await h.afterStart?.(attached);
        this.log(`eval: attached to the running server pid ${attached.pid}`);
        return attached;
      }
    }
    return this.startServer(this.fakeQueue(from, attempt));
  }

  async run(): Promise<DriveResult> {
    mkdirSync(this.o.runDir, { recursive: true });
    const stoppedClis = new Set<string>();
    let stopped: string | undefined;
    try {
      plans: for (const [i, p] of this.plans.entries()) {
        if (stoppedClis.has(p.h.cli)) continue;
        for (;;) {
          const attempt = this.nextAttempt(p, this.scoredKeys());
          if (attempt === undefined) break;
          const out = await this.attemptKey(i, p, attempt);
          if (out === "stopRun") {
            stopped = `the guard stopped the run at ${resultKey(p.h.cli, p.t.task.id, attempt)}`;
            break plans;
          }
          if (out === "stopCli") {
            stoppedClis.add(p.h.cli);
            break;
          }
        }
      }
    } finally {
      // A resume with nothing left to run still stops the server an earlier runner left running.
      const left = this.server ?? (await attachServer(this.dataDir));
      if (left !== undefined) await stopServer(left);
      this.server = undefined;
    }
    return { results: readResults(this.resultsFile), ...(stopped ? { stopped } : {}) };
  }

  ctx(p: KeyPlan, attempt: number): SessionContext {
    return { key: resultKey(p.h.cli, p.t.task.id, attempt), cli: p.h.cli, variant: p.variant, task: p.t.task.id, attempt };
  }

  append(p: KeyPlan, attempt: number, score: Score, record: RunRecord | null, reason?: string): ResultEntry {
    const c = this.ctx(p, attempt);
    const entry: ResultEntry = { key: c.key, cli: c.cli, variant: c.variant, task: c.task, attempt, score, record, ...(reason === undefined ? {} : { reason }) };
    appendResult(this.resultsFile, entry);
    crashPoint("afterResult");
    appendAttempt(this.attemptsFile, { type: "scored", key: c.key });
    this.log(`eval: ${c.key} ${score.status}${score.status === "ok" ? (score.success ? " pass" : " fail") : ""}${reason ? ` (${reason})` : ""}`);
    return entry;
  }

  skip(p: KeyPlan, attempt: number, reason: string): Outcome {
    this.append(p, attempt, { task: p.t.task.id, checks: [], success: false, process: emptyProcess(), status: "skipped" }, null, reason);
    return "skipped";
  }

  async infra(p: KeyPlan, attempt: number, code: string, sessionId?: string): Promise<Outcome> {
    const entry = this.append(p, attempt, { task: p.t.task.id, checks: [], success: false, process: emptyProcess(code), status: "infra" }, infraRecord(p.h.harness, code, sessionId));
    if (sessionId === undefined) return "infra";
    return this.after(p, attempt, entry);
  }

  async after(p: KeyPlan, attempt: number, result: ResultEntry): Promise<Outcome> {
    const v = await this.guard.afterSession({ ...this.ctx(p, attempt), result });
    if ("stop" in v) return v.stop === "run" ? "stopRun" : "stopCli";
    return result.score.status === "infra" ? "infra" : "ok";
  }

  /** One attempt of one key, from wherever `attempts.jsonl` left it. */
  async attemptKey(i: number, p: KeyPlan, attempt: number): Promise<Outcome> {
    const { task, dir } = p.t;
    const key = resultKey(p.h.cli, task.id, attempt);
    const unmet = (task.needs ?? []).filter((n) => !MET_NEEDS.has(n));
    if (unmet.length > 0) return this.skip(p, attempt, `needs ${unmet.join(", ")}`);
    let words: string | undefined;
    let fixtures;
    try {
      fixtures = taskFixtures(task, { root: this.o.root, env: this.o.env ?? process.env });
      if (task.words?.source === "fixture") words = taskFixtures({ ...task, fixtures: [{ ref: task.words.fixture ?? "", as: "words.json" }] }, { root: this.o.root, env: this.o.env ?? process.env })[0]!.path;
      else if (task.words?.source === "transcript") throw new TaskError(`${task.id}: a transcript word table needs 8C (Task 12)`);
    } catch (e) {
      if (e instanceof FixtureMissing) return this.skip(p, attempt, `fixture ${e.ref}`);
      throw e;
    }
    const server = await this.ensureServer(i, attempt);
    const keyDir = join(this.o.runDir, "keys", key.replaceAll(":", "-"));
    mkdirSync(keyDir, { recursive: true });
    let state = keyState(this.lines(), key);
    try {
      if (state.projectId === undefined || (!state.setupDone && state.sessionId === undefined)) {
        let n = 1;
        while (existsSync(join(this.o.runDir, "projects", `${key.replaceAll(":", "-")}-${n}`))) n++;
        const projectDir = join(this.o.runDir, "projects", `${key.replaceAll(":", "-")}-${n}`);
        mkdirSync(join(this.o.runDir, "projects"), { recursive: true });
        const projectId = await makeProject(server, projectDir, `eval ${task.id}`, fixtures);
        appendAttempt(this.attemptsFile, { type: "project", key, projectId });
        const setup = await runSetup({ fin: this.o.fin, server, projectId, projectDir, lines: task.setup });
        writeJson(keyDir, "setup.json", setup);
        writeJson(keyDir, "project.json", { projectId, dir: projectDir });
        appendAttempt(this.attemptsFile, { type: "setup", key });
        state = keyState(this.lines(), key);
      }
    } catch (e) {
      if (e instanceof SetupError) {
        this.log(`eval: ${key} setup failed: ${e.message}`);
        return this.infra(p, attempt, "SETUP_FAILED");
      }
      if (server.dead()) return this.infra(p, attempt, "SERVER_CRASHED");
      throw e;
    }
    const projectId = state.projectId!;
    const { dir: pDir } = JSON.parse(readFileSync(join(keyDir, "project.json"), "utf8")) as { dir: string };
    let sessionId = state.sessionId;
    let resumed = sessionId !== undefined;
    try {
      if (sessionId === undefined) {
        // A session started before its `started` line was written is found here, not started again.
        const listed = await consoleCall<{ sessions: Array<{ id: string }> }>(server, "agent.session.list", { projectId }, false);
        sessionId = listed.sessions[0]?.id; // newest first
        if (sessionId !== undefined) {
          resumed = true;
          this.log(`eval: ${key} found its session ${sessionId} (started before the runner stopped)`);
        } else {
          const v = await this.guard.beforeSession(this.ctx(p, attempt));
          if ("stop" in v) {
            this.log(`eval: ${key} not started: ${v.reason}`);
            return v.stop === "run" ? "stopRun" : "stopCli";
          }
          sessionId = await this.start(i, p, attempt, projectId);
        }
        appendAttempt(this.attemptsFile, { type: "started", key, sessionId });
        crashPoint("running");
      }
      const waited = await this.wait(sessionId, task, resumed);
      if (waited === "crashed") return this.infra(p, attempt, "SERVER_CRASHED", sessionId);
      crashPoint("afterEnd");
      return await this.score(p, attempt, { server: this.server!, sessionId, projectId, projectDir: pDir, keyDir, dir, words });
    } catch (e) {
      if (this.server?.dead() ?? true) return this.infra(p, attempt, "SERVER_CRASHED", sessionId);
      throw e;
    }
  }

  /** `agent.session.start` for the key: the fake's boot first, when it did not foresee this open. */
  async start(i: number, p: KeyPlan, attempt: number, projectId: string): Promise<string> {
    const key = resultKey(p.h.cli, p.t.task.id, attempt);
    let server = this.server!;
    if (p.h.fakeScript !== undefined) {
      if (this.boot.queue?.[this.boot.opens] !== key) server = await this.startServer(this.fakeQueue(i, attempt));
      this.boot.opens++;
    }
    crashPoint("beforeStart");
    const t = p.t.task;
    const budget = Object.fromEntries(Object.entries(t.budget).filter(([, v]) => v !== null && v !== undefined));
    const payload = {
      projectId,
      ...p.h.startFields(t),
      role: t.role,
      mode: t.mode,
      title: `eval ${t.id}`,
      prompt: t.brief,
      ...(Object.keys(budget).length > 0 ? { budget } : {}),
      // Task 6: the tag goes on the start payload (Decision 12).
      ...(EVAL_TAG_SUPPORTED ? { eval: { runId: this.o.runId, taskId: t.id, variant: p.variant } } : {}),
    };
    const started = await consoleCall<{ session: { id: string } }>(server, "agent.session.start", payload);
    crashPoint("afterStart");
    return started.session.id;
  }

  /**
   * Waits until the session is done (idle after its run, interrupted or ended), answering every
   * card that opens meanwhile (Decision 14: budget cards always denied; others per the task's
   * `approvals`, `deny` by default). `crashed` when the server died.
   */
  async wait(sessionId: string, task: EvalTask, resumed: boolean): Promise<"done" | "crashed"> {
    const server = this.server!;
    const deadline = Date.now() + (this.o.sessionTimeoutMs ?? 25 * 60_000);
    let ended = false;
    const end = async () => {
      if (ended) return;
      ended = true;
      await consoleCall(server, "agent.session.end", { sessionId });
    };
    if (resumed && this.o.abandonRunning === true) {
      const got = await consoleCall<SessionView>(server, "agent.session.get", { sessionId }, false);
      if (!["idle", "interrupted", "ended"].includes(got.session.status)) {
        this.log(`eval: ending the running session of ${task.id} (--abandon-running)`);
        await end();
      }
    }
    for (;;) {
      if (server.dead()) return "crashed";
      const open = await consoleCall<{ approvals: Array<{ id: string; kind: string }> }>(server, "agent.approval.list", { sessionId, status: "open" }, false);
      for (const a of open.approvals) {
        const allow = a.kind === "rule" && task.approvals === "allowRules";
        try {
          await consoleCall(server, "agent.approval.answer", { id: a.id, decision: allow ? "allow" : "deny" });
        } catch (e) {
          // Settled meanwhile (expired, withdrawn): the card is on the record either way.
          if (server.dead()) return "crashed";
          this.log(`eval: card ${a.kind} not answered (${errCode(e) ?? "error"})`);
        }
      }
      try {
        await consoleCall(server, "agent.session.wait", { ids: [sessionId], timeoutMs: 1000 }, false);
        return "done";
      } catch (e) {
        if (errCode(e) !== "WAIT_TIMEOUT") throw e;
      }
      if (Date.now() > deadline) await end();
    }
  }

  /** Reads the final state and the inputs, scores them with `fin-eval` and appends the result. */
  async score(p: KeyPlan, attempt: number, k: { server: EvalServer; sessionId: string; projectId: string; projectDir: string; keyDir: string; dir: string; words: string | undefined }): Promise<Outcome> {
    const { server, sessionId, keyDir } = k;
    const get = (id: string) => consoleCall<SessionView & { session: { rootBranch?: string } }>(server, "agent.session.get", { sessionId: id }, false);
    const view = await get(sessionId);
    const branch = view.session.rootBranch ?? "main";
    const snap = await localCall<{ project: unknown }>(server, "snapshot.get", { projectId: k.projectId, branch });
    const fin = { fin: this.o.fin, server, projectDir: k.projectDir };
    const files = {
      snapshot: writeJson(keyDir, "snapshot.json", snap.project),
      history: writeJson(keyDir, "history.json", readHistory(fin, branch)),
      layouts: writeJson(keyDir, "layouts.json", readLayouts(fin, branch, snap.project)),
      record: writeJson(keyDir, "record.json", await readRecord(get, server.dataDir, sessionId)),
    };
    const words = k.words === undefined ? undefined : writeWords(keyDir, k.words);
    const reference = p.t.task.reference ? join(k.dir, p.t.task.reference) : undefined;
    const args = ["score", "--task", join(k.dir, "task.json"), "--snapshot", files.snapshot, "--setup", join(keyDir, "setup.json"), "--layouts", files.layouts, "--history", files.history, "--record", files.record];
    if (words !== undefined) args.push("--words", words);
    if (reference !== undefined) args.push("--reference", reference);
    const r = spawnSync(this.o.finEval, args, { encoding: "utf8", timeout: 120_000 });
    if (r.status === 3) return this.infra(p, attempt, "SCORE_INPUT", sessionId);
    if (r.status !== 0) throw new TaskError(`fin-eval score ${p.t.task.id} exited ${r.status ?? r.error?.message}: ${r.stderr.trim().slice(0, 500)}`);
    const score = JSON.parse(r.stdout) as Score;
    writeJson(keyDir, "score.json", score);
    const record = JSON.parse(readFileSync(files.record, "utf8")) as RunRecord;
    const entry = this.append(p, attempt, score, record);
    try {
      if (view.session.status !== "ended") await consoleCall(server, "agent.session.end", { sessionId });
    } catch {
      // The session stays idle: nothing more runs in it.
    }
    return this.after(p, attempt, entry);
  }
}

/** Runs (or continues) a run: every key not yet scored, in run order. */
export async function drive(o: DriveOptions): Promise<DriveResult> {
  checkRunDir(o.root, o.runDir);
  return new Driver(o).run();
}

// ---- `pnpm eval run` and `pnpm eval resume` ---------------------------------------------------

interface CliOut {
  log(s: string): void;
  error(s: string): void;
}

const RUN_USAGE = "usage: pnpm eval run --cli fake[:null]|local:<model> [--cli …] [--only <task> …] [--tasks <dir>] [--fin <path>] [--run-id <id>] [--local-endpoint <url>] [--root <checkout>]";
const RESUME_USAGE = "usage: pnpm eval resume <runId> [--abandon-running] [--local-endpoint <url>] [--root <checkout>]";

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

class UsageError extends Error {}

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
  if (name === "claude" || name === "codex") throw new UsageError(`--cli ${name}: not built yet (plan 7H Task ${name === "claude" ? 9 : 10})`);
  throw new UsageError(`--cli ${spec}: not a CLI (fake, local, claude, codex)`);
}

async function report(out: CliOut, runDir: string, r: DriveResult): Promise<number> {
  const counts = new Map<string, number>();
  for (const e of r.results) counts.set(e.score.status === "ok" ? (e.score.success ? "pass" : "fail") : e.score.status, (counts.get(e.score.status === "ok" ? (e.score.success ? "pass" : "fail") : e.score.status) ?? 0) + 1);
  out.log(`eval: ${[...counts].map(([k, n]) => `${n} ${k}`).join(", ") || "no results"}; results in ${join(runDir, "runs.jsonl")}`);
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
    out.error(`eval: ${e instanceof Error ? e.message : String(e)}`);
    return 1;
  }
}

/** `pnpm eval run`. */
export function evalRun(args: readonly string[], out: CliOut, defaultRoot: string): Promise<number> {
  return guarded(out, RUN_USAGE, async () => {
    const o = options(args, ["--cli", "--only", "--tasks", "--fin", "--run-id", "--local-endpoint", "--root", "--repeat", "--against"], []);
    if (o.values.has("--repeat") || o.values.has("--against")) throw new UsageError("--repeat and --against are not built yet (--against is `pnpm eval report`'s)");
    if (o.rest.length > 0) throw new UsageError(`unexpected argument ${o.rest[0]}`);
    const clis = o.values.get("--cli") ?? [];
    if (clis.length === 0) throw new UsageError("name at least one --cli");
    const root = resolve(o.values.get("--root")?.[0] ?? defaultRoot);
    const endpoint = o.values.get("--local-endpoint")?.[0];
    const harnesses = await Promise.all(clis.map((c) => harnessOf(c, endpoint)));
    if (new Set(harnesses.map((h) => h.cli)).size !== harnesses.length) throw new UsageError("a CLI is named twice");
    const finEval = findBinary("fin-eval", root);
    const candidate = o.values.get("--fin")?.[0];
    const fin = candidate === undefined ? findBinary("fin", root) : resolve(candidate);
    const tasksDir = resolve(o.values.get("--tasks")?.[0] ?? join(root, "evals", "tasks"));
    const tasks = loadTasks(tasksDir, finEval, o.values.get("--only") ?? []);
    const runId = o.values.get("--run-id")?.[0] ?? newRunId();
    if (!/^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$/.test(runId)) throw new UsageError(`--run-id ${runId} is not a plain name`);
    const date = berlinDate();
    const runDir = runDirOf(root, date, runId);
    checkRunDir(root, runDir);
    const finBlake3 = candidate === undefined ? undefined : await blake3Of(fin);
    writePlan(runDir, { v: 1, runId, date, createdAt: Date.now(), clis, tasksDir, tasks: tasks.map((t) => t.task.id), ...(finBlake3 === undefined ? {} : { fin: { path: fin, blake3: finBlake3 } }) });
    out.log(`eval: run ${runId}: ${tasks.length} tasks x ${harnesses.length} CLIs in ${runDir}`);
    const r = await drive({ root, runId, runDir, tasks, harnesses, fin, finEval, ...(finBlake3 === undefined ? {} : { finBlake3 }), log: out.log });
    return report(out, runDir, r);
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
    const endpoint = o.values.get("--local-endpoint")?.[0];
    const harnesses = await Promise.all(plan.clis.map((c) => harnessOf(c, endpoint)));
    const finEval = findBinary("fin-eval", root);
    const fin = plan.fin?.path ?? findBinary("fin", root);
    if (plan.fin !== undefined && (await blake3Of(fin)) !== plan.fin.blake3) throw new Error(`the candidate fin ${fin} changed since the run started: start a new run`);
    const tasks = loadTasks(plan.tasksDir, finEval, plan.tasks);
    out.log(`eval: resuming ${runId}`);
    const r = await drive({ root, runId, runDir, tasks, harnesses, fin, finEval, ...(plan.fin ? { finBlake3: plan.fin.blake3 } : {}), abandonRunning: o.flags.has("--abandon-running"), log: out.log });
    return report(out, runDir, r);
  });
}
