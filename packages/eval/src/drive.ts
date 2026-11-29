// The run driver (plan 7H Task 7; Decisions 10, 13, 14, 16, 18): one eval server per run, and per
// key `(cli, task, attempt)`:
//
//   fresh project (fixtures from the cache; a missing one: `skipped: fixture`, a missing font file
//   `skipped: font`, the run's fonts seeded into the server's font cache at its boot; its tag learnt and
//   the task resolved to `<key>/task.json` when it names `<tag>`, `setup.ts`) → setup lines
//   (`setup.ts`) → the replays its `matchesReplay` checks need (`setup.ts`) → [guard] →
//   `agent.session.start` → `agent.session.wait`, answering every card that opens (Decision 14)
//   → `snapshot.get` of the session branch → injected inputs (`inputs.ts`) → word table →
//   `fin-eval score` → `appendResult` → [guard]
//
// Variants alternate per task (task 1 on every CLI, then task 2, ...). Progress is written to
// `attempts.jsonl` (`attempts.ts`) before each step goes on, so `pnpm eval resume` continues a run
// that stopped anywhere without running a finished key again (Decision 18).
//
// **Infra** (Decision 10): a setup failure, the server's crash, the provider's infra codes (the
// record's, `fin-eval`'s `status`) and `fin-eval score` exit 3 make the result `infra`; its key is
// retried once, as attempt 2, on a fresh project. `fin-eval score` exit 1 (the task or a check is
// wrong) stops the run: it is not a result. A start the server refuses with one of
// `START_INFRA_CODES` is infra too (a refused start's record: `REFUSED_SESSION`); any other
// refusal is the task's or the runner's and stops the run.
//
// **The guard** (`guard.ts`, Task 8): `RunGuard.beforeSession` runs right before every
// `agent.session.start` (never for a resumed session), with a CLI's sign-in read from the run's
// server just then (`agent.providers`), `afterSession` after the result of every session that
// started, and after a refused start or a crash during the start (the guard counted it: its stop
// rules apply as to a session that ended infra, so a signed-out CLI stops); either may stop the
// CLI or the run. Infra before the start (setup, a crash) never reaches `afterSession`.
// `pnpm eval run|resume` (`run.ts`) drive with the subscription guard; `NO_GUARD` is for the
// driver's own tests.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { evalAccountKey } from "./account-key.ts";
import { type AttemptLine, appendAttempt, keyState, readAttempts } from "./attempts.ts";
import { finSuffix } from "./eval-tag.ts";
import type { EvalTask, RunRecord, Score } from "./generated/eval-types.ts";
import { FontMissing, runFonts, taskFonts } from "./fonts.ts";
import { checkSignIn, GuardError, needsSignIn, type ProviderInfo, type SignInCheck } from "./guard.ts";
import { type FakeScriptJson, scriptsFile } from "./harness/fake.ts";
import { ledgerDir } from "./ledger.ts";
import { emptyProcess, infraRecord, REFUSED_SESSION, readHistory, readLayouts, writeJson, writeReference, writeWords } from "./inputs.ts";
import { readRecord, type SessionView } from "./record.ts";
import { appendResult, readResults, type ResultEntry, resultKey } from "./results.ts";
import { type AgentCli, type EvalServer, armNoChildren, attachServer, checkRunDir, consoleCall, localCall, portablePath, resolvePortable, startServer, stopServer } from "./server.ts";
import { listSessions } from "./session-list.ts";
import { FixtureMissing, SetupError, buildReplays, makeProject, projectName, runSetup, taskFixtures } from "./setup.ts";
import { resolveTask, usesTag } from "./tag.ts";

/**
 * The server takes `eval {runId, taskId, variant}` on `agent.session.start` and records the
 * session with `trigger: eval` (Task 6, Decision 12), so every eval session is tagged.
 */
export const EVAL_TAG_SUPPORTED = true;

/** What the server can do that a task may need (`needs`); unmet needs skip the task. `8C` (transcripts, word addressing) is merged (Task 12). */
export const MET_NEEDS: ReadonlySet<string> = new Set<string>(["8C"]);

/** The plan and rate limits (`fin-eval` `process.rs` `PLAN_LIMIT_CODES`, Decision 17): infra, and the guard stops the CLI. */
export const PLAN_LIMIT_CODES: ReadonlySet<string> = new Set(["PROVIDER_RATE_LIMITED", "PROVIDER_USAGE_LIMIT"]);

/**
 * The refusals of `agent.session.start` that are infra, not the task's (Decision 10): the
 * provider's codes, an account change waiting for a person (Task 10), a model the CLI does not
 * offer (the sign-in's, not the task's: a task names no model) and the plan limits.
 */
export const START_INFRA_CODES: ReadonlySet<string> = new Set([
  "PROVIDER_AUTH",
  "PROVIDER_UNAVAILABLE",
  "PROVIDER_PROTOCOL",
  "PROVIDER_EXITED",
  "PROVIDER_OVERLOADED",
  "PROVIDER_ACCOUNT_CHANGED",
  "MODEL_UNKNOWN",
  "INTERNAL",
  ...PLAN_LIMIT_CODES,
]);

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
  /** The session's harness (`Harness.harness`). */
  readonly harness: string;
  readonly task: string;
  readonly attempt: number;
  /** `beforeSession` only, for a harness that needs a plan sign-in: `agent.providers` of the run's server, read right before the start. */
  readonly signIn?: SignInCheck;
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
  /** The real CLIs the eval server may run (`server.ts` `checkCliSwitches`): `run.ts`'s permit, given after the preflight. */
  readonly realClis?: readonly AgentCli[];
  /** The fixture cache's environment (`FIN_MEDIA_FIXTURES`). */
  readonly env?: Readonly<Record<string, string | undefined>>;
  /** Resume: end a session still running instead of waiting for it. */
  readonly abandonRunning?: boolean;
  /** How long a session may run before the runner ends it (default 25 min; the server's caps are the guard's `SESSION_LIMITS`). */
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
  /** The fake's opens this boot foresaw (`undefined`: none, as for an attached server), their scripts, and the opens made. */
  boot: { queue: string[] | undefined; scripts: FakeScriptJson[]; opens: number } = { queue: undefined, scripts: [], opens: 0 };
  plans: KeyPlan[];

  constructor(o: DriveOptions) {
    this.o = o;
    this.attemptsFile = join(o.runDir, "attempts.jsonl");
    this.resultsFile = join(o.runDir, "runs.jsonl");
    this.guard = o.guard ?? NO_GUARD;
    this.log = o.log ?? (() => {});
    const tag = o.finBlake3 === undefined ? "" : finSuffix(o.finBlake3);
    this.plans = o.tasks.flatMap((t) => o.harnesses.map((h) => ({ h, t, variant: `${h.variant}${tag}` })));
  }

  get dataDir(): string {
    return join(this.o.runDir, "server");
  }

  keyDir(key: string): string {
    return join(this.o.runDir, "keys", key.replaceAll(":", "-"));
  }

  /** The key's task: the resolved copy its setup wrote (`<key>/task.json`, `setup.ts`), else the task as loaded. */
  taskOf(key: string, task: EvalTask): EvalTask {
    const file = join(this.keyDir(key), "task.json");
    return existsSync(file) ? (JSON.parse(readFileSync(file, "utf8")) as EvalTask) : task;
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
      // A key not yet set up has no tag yet: its `<tag>` script is replaced by a boot before its open (`start`).
      scripts.push(p.h.fakeScript(this.taskOf(key, p.t.task), this.o.fin));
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
    const fonts = runFonts(this.o.tasks.map((t) => t.task), this.o.env ?? process.env);
    const server = await startServer({ dataDir: this.dataDir, settings: { finPath: this.o.fin, agents }, env, fonts, accountKey: evalAccountKey(ledgerDir(this.o.root)), ...(this.o.realClis === undefined ? {} : { realClis: this.o.realClis }) });
    this.server = server;
    this.boot = { queue: queue.keys, scripts: queue.scripts, opens: 0 };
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
        armNoChildren(this.dataDir); // an older runner's server may have none (#464)
        this.server = attached;
        this.boot = { queue: undefined, scripts: [], opens: 0 };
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
    return { key: resultKey(p.h.cli, p.t.task.id, attempt), cli: p.h.cli, variant: p.variant, harness: p.h.harness, task: p.t.task.id, attempt };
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

  /** An infra result; with a session (or `REFUSED_SESSION`), the guard's `afterSession` follows. */
  async infra(p: KeyPlan, attempt: number, code: string, sessionId?: string): Promise<Outcome> {
    const proc = { ...emptyProcess(code), ...(PLAN_LIMIT_CODES.has(code) ? { planLimit: true } : {}) };
    const entry = this.append(p, attempt, { task: p.t.task.id, checks: [], success: false, process: proc, status: "infra" }, infraRecord(p.h.harness, code, sessionId));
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
      else if (task.words?.source === "transcript") throw new TaskError(`${task.id}: a word table from the project's transcript is not built (Task 12's tasks take theirs from a corpus fixture)`);
      taskFonts(task, this.o.env ?? process.env); // copied into the server's font cache when it starts (`startServer`)
    } catch (e) {
      if (e instanceof FixtureMissing) return this.skip(p, attempt, `fixture ${e.ref}`);
      if (e instanceof FontMissing) return this.skip(p, attempt, `font ${e.entry}`);
      throw e;
    }
    const server = await this.ensureServer(i, attempt);
    const keyDir = this.keyDir(key);
    mkdirSync(keyDir, { recursive: true });
    let state = keyState(this.lines(), key);
    try {
      if (state.projectId === undefined || (!state.setupDone && state.sessionId === undefined)) {
        let n = 1;
        while (existsSync(join(this.o.runDir, "projects", `${key.replaceAll(":", "-")}-${n}`))) n++;
        const projectDir = join(this.o.runDir, "projects", `${key.replaceAll(":", "-")}-${n}`);
        mkdirSync(join(this.o.runDir, "projects"), { recursive: true });
        const { projectId, tag } = await makeProject(server, projectDir, projectName(task), fixtures, usesTag(task));
        appendAttempt(this.attemptsFile, { type: "project", key, projectId });
        // The key's own task (its tag in every string): the setup, the oracle, the prompt and the score's.
        const resolved = tag === undefined ? task : resolveTask(task, tag);
        writeJson(keyDir, "task.json", resolved);
        const setup = await runSetup({ fin: this.o.fin, server, projectId, projectDir, lines: resolved.setup, tag });
        writeJson(keyDir, "setup.json", setup);
        const replays = await buildReplays({ fin: this.o.fin, server, task, projectDir, setup: setup.snapshot, tag });
        if (replays !== undefined) writeJson(keyDir, "replays.json", replays);
        writeJson(keyDir, "project.json", { projectId, dir: portablePath(projectDir, this.o.runDir), ...(tag === undefined ? {} : { tag }) });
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
    const stored = (JSON.parse(readFileSync(join(keyDir, "project.json"), "utf8")) as { dir: string }).dir;
    // Relative to the run folder (an absolute one, from an older run folder, as is).
    const pDir = resolvePortable(stored, this.o.runDir);
    let sessionId = state.sessionId;
    let resumed = sessionId !== undefined;
    // The guard counted a start that gave no session id yet: a crash during it is a counted session too.
    let counted = false;
    try {
      if (sessionId === undefined) {
        // A session started before its `started` line was written is found here, not started again.
        sessionId = (await listSessions(server, projectId)).find((s) => s.parent === undefined)?.id; // newest first; never a child
        if (sessionId !== undefined) {
          resumed = true;
          this.log(`eval: ${key} found its session ${sessionId} (started before the runner stopped)`);
        } else {
          const signIn = needsSignIn(p.h.harness) ? await this.signIn(server, p.h.harness) : undefined;
          const v = await this.guard.beforeSession({ ...this.ctx(p, attempt), ...(signIn === undefined ? {} : { signIn }) });
          if ("stop" in v) {
            this.log(`eval: ${key} not started: ${v.reason}`);
            return v.stop === "run" ? "stopRun" : "stopCli";
          }
          counted = true;
          armNoChildren(this.dataDir); // the deny, written again right before the start (#464)
          const started = await this.start(i, p, attempt, projectId);
          if (typeof started !== "string") {
            this.log(`eval: ${key} start refused: ${started.refused}`);
            return await this.infra(p, attempt, started.refused, REFUSED_SESSION);
          }
          sessionId = started;
        }
        appendAttempt(this.attemptsFile, { type: "started", key, sessionId });
        crashPoint("running");
      }
      const waited = await this.wait(sessionId, task, resumed);
      if (waited === "crashed") return this.infra(p, attempt, "SERVER_CRASHED", sessionId);
      crashPoint("afterEnd");
      await this.noChildren(key, projectId, sessionId);
      return await this.score(p, attempt, { server: this.server!, sessionId, projectId, projectDir: pDir, keyDir, dir, words });
    } catch (e) {
      if (this.server?.dead() ?? true) return this.infra(p, attempt, "SERVER_CRASHED", sessionId ?? (counted ? REFUSED_SESSION : undefined));
      throw e;
    }
  }

  /**
   * Decision 17 (#464): a child session the server reports in the key's project was counted by no
   * guard, so the run stops (`EVAL_CHILD_SESSION`), the session ended first (which ends its children).
   */
  async noChildren(key: string, projectId: string, sessionId: string): Promise<void> {
    const server = this.server!;
    const children = (await listSessions(server, projectId)).filter((s) => s.parent !== undefined).map((s) => s.id);
    if (children.length === 0) return;
    await consoleCall(server, "agent.session.end", { sessionId }).catch(() => undefined);
    throw new GuardError("EVAL_CHILD_SESSION", `${key}: the server reports child sessions of the eval session (${children.join(", ")}) that no guard counted: the run stops`);
  }

  /**
   * The harness's sign-in as the run's own server reports it now (a sign-in can change after the
   * preflight's): the guard refuses the start unless it is a plan's. A report that cannot be read
   * is a refusal too (fail closed); a dead server is the caller's `SERVER_CRASHED`.
   */
  async signIn(server: EvalServer, harness: string): Promise<SignInCheck> {
    try {
      // `fresh` (#474): the CLIs asked again, not detection's 30 s cache, which the start then reads.
      const { providers } = await consoleCall<{ providers: ProviderInfo[] }>(server, "agent.providers", { fresh: true }, false);
      return checkSignIn(harness, providers);
    } catch (e) {
      if (server.dead()) throw e;
      return { harness, ok: false, reason: `agent.providers failed (${errCode(e) ?? "error"})` };
    }
  }

  /**
   * `agent.session.start` for the key: the fake's boot first, when it did not foresee this open.
   * The session's id, or the code of a refusal that is infra (`START_INFRA_CODES`).
   */
  async start(i: number, p: KeyPlan, attempt: number, projectId: string): Promise<string | { readonly refused: string }> {
    const key = resultKey(p.h.cli, p.t.task.id, attempt);
    let server = this.server!;
    const t = this.taskOf(key, p.t.task);
    if (p.h.fakeScript !== undefined) {
      // Booted again when this boot did not foresee the open, or foresaw it before the key's tag was known.
      const foreseen = this.boot.queue?.[this.boot.opens] === key && JSON.stringify(this.boot.scripts[this.boot.opens]) === JSON.stringify(p.h.fakeScript(t, this.o.fin));
      if (!foreseen) server = await this.startServer(this.fakeQueue(i, attempt));
      this.boot.opens++;
    }
    crashPoint("beforeStart");
    const budget = Object.fromEntries(Object.entries(t.budget).filter(([, v]) => v !== null && v !== undefined));
    const payload = {
      projectId,
      ...p.h.startFields(t),
      role: t.role,
      mode: t.mode,
      title: `eval ${t.id}`,
      prompt: t.brief,
      ...(Object.keys(budget).length > 0 ? { budget } : {}),
      // The tag goes on the start payload (Decision 12, Task 6).
      ...(EVAL_TAG_SUPPORTED ? { eval: { runId: this.o.runId, taskId: t.id, variant: p.variant } } : {}),
    };
    let started: { sessionInfo: { id: string } };
    try {
      started = await consoleCall<{ sessionInfo: { id: string } }>(server, "agent.session.start", payload);
    } catch (e) {
      const code = errCode(e);
      if (code !== undefined && START_INFRA_CODES.has(code) && !server.dead()) return { refused: code };
      throw e;
    }
    crashPoint("afterStart");
    return started.sessionInfo.id;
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
      if (!["idle", "interrupted", "ended"].includes(got.sessionInfo.status)) {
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
    const get = (id: string) => consoleCall<SessionView & { sessionInfo: { rootBranch?: string } }>(server, "agent.session.get", { sessionId: id }, false);
    const view = await get(sessionId);
    const branch = view.sessionInfo.rootBranch ?? "main";
    const snap = await localCall<{ project: unknown }>(server, "snapshot.get", { projectId: k.projectId, branch });
    const fin = { fin: this.o.fin, server, projectDir: k.projectDir };
    const files = {
      snapshot: writeJson(keyDir, "snapshot.json", snap.project),
      history: writeJson(keyDir, "history.json", readHistory(fin, branch)),
      layouts: writeJson(keyDir, "layouts.json", readLayouts(fin, branch, snap.project)),
      record: writeJson(keyDir, "record.json", await readRecord(get, server.dataDir, sessionId)),
    };
    // The project's tag, for the word table and the reference (a run folder from before it was kept has none).
    const { tag } = JSON.parse(readFileSync(join(keyDir, "project.json"), "utf8")) as { tag?: string };
    const words = k.words === undefined ? undefined : writeWords(keyDir, k.words, tag);
    const reference = p.t.task.reference ? writeReference(keyDir, join(k.dir, p.t.task.reference), tag) : undefined;
    const resolved = join(keyDir, "task.json");
    const args = ["score", "--task", existsSync(resolved) ? resolved : join(k.dir, "task.json"), "--snapshot", files.snapshot, "--setup", join(keyDir, "setup.json"), "--layouts", files.layouts, "--history", files.history, "--record", files.record];
    if (words !== undefined) args.push("--words", words);
    if (existsSync(join(keyDir, "replays.json"))) args.push("--replays", join(keyDir, "replays.json"));
    if (reference !== undefined) args.push("--reference", reference);
    const r = spawnSync(this.o.finEval, args, { encoding: "utf8", timeout: 120_000 });
    if (r.status === 3) return this.infra(p, attempt, "SCORE_INPUT", sessionId);
    if (r.status !== 0) throw new TaskError(`fin-eval score ${p.t.task.id} exited ${r.status ?? r.error?.message}: ${r.stderr.trim().slice(0, 500)}`);
    const score = JSON.parse(r.stdout) as Score;
    writeJson(keyDir, "score.json", score);
    const record = JSON.parse(readFileSync(files.record, "utf8")) as RunRecord;
    const entry = this.append(p, attempt, score, record);
    try {
      if (view.sessionInfo.status !== "ended") await consoleCall(server, "agent.session.end", { sessionId });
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
