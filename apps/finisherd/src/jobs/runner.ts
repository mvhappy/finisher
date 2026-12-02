// One attempt of one job (spec §6.2–6.4, 5C-1 plan Tasks 9a, 9b, 11): the job directory and
// its files → `prepare` (until it succeeds once per directory) → the worker's part. For a cold
// job (here): the helpers (hello, attach) → the worker in the job's group (hello, kinds check,
// start) → its messages → result, error or exit → the helpers shut down → the group gone; a
// warm job's part is in `warm-run.ts`, what both share in `attempt.ts`. Then, for a success, the result and
// `phase: hooks` are persisted and `onSucceeded` runs (Decision 40). The attempt's outcome
// carries what Task 10's isolation needs: the items acknowledged in this run and the items
// begun without an `item` (a set: a family may acknowledge a group of items after one reply,
// e.g. 5D's probe groups of up to 32). A `RunControl` stops the attempt (cancel, pause, close).
import type { Hello, HelperGrant } from "@finisher/core-types";
import type { FinError, HelperSpec, JobProgress, JobView, MappedFile } from "@finisher/contracts";
import { resolveMemoryRule } from "@finisher/fin-node";
import { Effect, type Fiber } from "effect";
import { finError, toFinError } from "../errors.ts";
import { childEnv, passEnv } from "../env.ts";
import { testHangScaleEnv } from "./test-hang-scale.ts";
import { AttemptBase, type AttemptSpec, type Facts, helloMismatch, type KillReason, type Outcome, stopped, usableNow } from "./attempt.ts";
import type { JobEventSink } from "./events.ts";
import type { RunFork } from "./calls.ts";
import { hookCtx, hookTimeoutOf, runHook } from "./hooks.ts";
import type { RunControl } from "./run-control.ts";
import { checkNoLinks, checkPrepared, createFiles, createJobDir, isPrepared, type JobDirs, jobDirs, mappedPath, markPrepared } from "./files.ts";
import { helperNames } from "./helpers.ts";
import { type EngineHost, type JobHostExitInfo, type JobSpawnRequest, type ProcEvent, exitVerdict, refusedBySandbox, sandboxRefusal } from "./host.ts";
import { type FamilySpec, hostMemoryRule, type ItemOutcome, type KindRegistry, type KindSpec, type MemoryAllowance, type MemoryRule, memoryOf, NO_EXTRAS, resolveOrFn, type SpawnExtras } from "./kinds.ts";
import { inputReadsOf, materialiseFor, withInputReads } from "./materialiser.ts";
import type { JobRow } from "./store.ts";
import type { WriterEnv } from "./writers.ts";

export { DEFAULT_STALL_S, MAX_ITEM_CHARS } from "./attempt.ts";

export const ALIVE_MS = 5000;
/** After a worker's answer, how long it may take to exit before its group is killed. */
export const EXIT_GRACE_MS = 2000;

type Log = (level: "debug" | "warning" | "error", message: string) => void;

/** What a runner needs from its engine. */
export interface RunnerEnv extends WriterEnv {
  readonly host: EngineHost;
  readonly registry: KindRegistry;
  readonly sink: JobEventSink;
  /** `<server-data>/jobs`. */
  readonly root: string;
  readonly totalMem: number;
  readonly run: RunFork;
  readonly diagnostics: () => boolean;
  /** fin-node is a test-hooks build: a non-`test` family that leaves foreign processes fails (Decision 22). */
  readonly testHooks: boolean;
  /** After a warm worker's `ready`, the files it holds under the job directory are checked (Decision 36). */
  readonly heldFilesCheck: boolean;
  readonly aliveMs: number;
  readonly log: Log;
  /** Hook fibers in flight (a simulated crash interrupts them). */
  readonly hooks: Set<Fiber.Fiber<unknown, unknown>>;
  progress(job: string, p: JobProgress): void;
  /** An item event: `job` is the view the attempt read once (CTRL-J4), the item its delta. */
  item(job: JobView, item: string, outcome: ItemOutcome): void;
  diagDropped(): void;
  /** A process of the job was abandoned (Decision 18). */
  abandoned(proc: number, job: string): void;
}

/** Why an attempt failed, for the retry policy (Task 10 classifies it, Decision 31). */
export type FailureCause =
  | "files"
  | "tampered"
  | "prepare"
  | "spawn"
  | "mismatch"
  | "worker"
  | "exit"
  | "foreign"
  | "helper"
  | "protocol"
  | "stopped"
  /** A warm worker held a file of the job directory past its `ready` (Decision 36, test-hooks builds). */
  | "heldFiles"
  /** The kind's memory preflight refused the job, at dispatch or after `prepare` (#224, `memoryPreflight`). */
  | "memory"
  /** The family refused the job right before its spawn or its `start` (`FamilySpec.usable`; a held library stage, #877): the same on every try. */
  | "refused";

export type AttemptOutcome = AttemptFacts & Outcome;

export interface AttemptFacts {
  /** Items acknowledged (`item`) in this run, in order. */
  readonly done: ReadonlyArray<string>;
  /** Items begun and not acknowledged when the run ended, in `begin` order (a set). */
  readonly inFlight: ReadonlyArray<string>;
  readonly runMicros: number;
  /** Helper processes started. */
  readonly helpers: number;
  /** A stop request reached the attempt before the worker answered (9b review M1). */
  readonly stopSent: boolean;
  /** The attempt ran on a warm worker that had served jobs before (Decision 31's `oomWarm`). */
  readonly warmReused?: boolean;
}

/** The memory rule of a job's group: the kind's, else the family's for its class (Decision 20). */
export function memoryRule(kind: KindSpec, family: FamilySpec, view: JobView): MemoryRule | undefined {
  if (kind.memory !== undefined) return memoryOf(kind, view);
  return view.priority === "interactive" ? family.memory?.interactive : family.memory?.batch;
}

/**
 * What the job's memory rule allows it, as this host resolves the rule for the job's group
 * (`KindSpec.memoryCheck`): `undefined` without a rule. The RAM's share bound it when the rule
 * has one and its cap (if any) is above it.
 */
export function memoryAllowance(env: Pick<RunnerEnv, "host" | "totalMem">, row: JobRow, kind: KindSpec, family: FamilySpec): MemoryAllowance | undefined {
  const rule = memoryRule(kind, family, row);
  if (rule === undefined) return undefined;
  const resolved = hostMemoryRule(rule, env.host.caps().cgroupMemory);
  const bytes = resolveMemoryRule(resolved, env.totalMem);
  if (bytes === undefined) return undefined;
  const ramBound = resolved.fixedMiB === undefined && resolved.ramFraction !== undefined && (resolved.capMiB === undefined || bytes < resolved.capMiB * 2 ** 20);
  return { bytes, ramBound };
}

/**
 * The kind's memory preflight (#224, `KindSpec.memoryCheck`) of a run of `params`, with
 * `prepare`'s `extra` once it ran: its refusal, or `undefined` (no check, no rule, no family).
 */
export function memoryPreflight(env: Pick<RunnerEnv, "host" | "totalMem" | "registry">, row: JobRow, kind: KindSpec, params: unknown, extra?: unknown): FinError | undefined {
  if (kind.memoryCheck === undefined) return undefined;
  const family = env.registry.family(kind.family);
  const allowed = family === undefined ? undefined : memoryAllowance(env, row, kind, family);
  return allowed === undefined ? undefined : kind.memoryCheck({ params, host: row.host, ...(extra === undefined ? {} : { extra }) }, allowed);
}

/** An attempt's job directory, files and `prepare` done: what the worker's part starts from. */
export interface Prepared {
  readonly dirs: JobDirs;
  readonly files: ReadonlyArray<MappedFile>;
  readonly helpers: ReadonlyArray<HelperSpec>;
  readonly extra: unknown;
  readonly facts: Facts;
}

/**
 * One attempt of the running job `row` (already `running`, its `attempts` counting this one):
 * the job directory, its files and `prepare`, then `body`, the worker's part. `params` are
 * what the worker runs (a batch's remaining items).
 */
export async function attemptWith(
  env: RunnerEnv,
  row: JobRow,
  kind: KindSpec,
  params: unknown,
  control: RunControl,
  body: (p: Prepared) => Promise<Outcome>,
): Promise<AttemptOutcome> {
  const t0 = performance.now();
  const facts: Facts = { done: [], inFlight: new Set<string>(), helpers: 0, stopSent: false };
  const finish = (o: Outcome): AttemptOutcome => ({
    ...o,
    done: facts.done,
    inFlight: [...facts.inFlight],
    helpers: facts.helpers,
    stopSent: facts.stopSent,
    runMicros: (performance.now() - t0) * 1000,
  });
  const dirs = jobDirs(env.root, row.id);
  let files: ReadonlyArray<MappedFile>;
  let helpers: ReadonlyArray<HelperSpec>;
  let extra = row.extra;
  try {
    files = resolveOrFn(kind.files ?? [], params as never);
    helpers = resolveOrFn(kind.helpers ?? [], params as never);
    // A directory a worker used may hold links it planted: refused before anything follows them (9a review B1).
    if (!(await createJobDir(dirs))) await checkNoLinks(dirs.job, ["tmp/", ...files.map((f) => f.name), ...helperNames(helpers)]);
  } catch (e) {
    const err = toFinError(e);
    return finish({ ok: false, error: err, cause: err.code === "JOB_FAILED" ? "tampered" : "files" });
  }
  try {
    await createFiles(dirs.job, files);
    // `prepare` runs until it succeeded once for this directory (9a review M3), or before every
    // attempt when the kind asks; bounded and stoppable (9b review M3).
    if (kind.prepare !== undefined && (kind.prepareEachAttempt === true || !(await isPrepared(dirs)))) {
      const prepare = kind.prepare;
      // The family's materialiser binds the job's inputs (#327); its grants stay with the job.
      const bound = materialiseFor(env.registry.family(kind.family)?.materialiser, row, kind, dirs);
      const ctx = { ...hookCtx(row, dirs, files, row.attempts), materialise: bound.materialise };
      const out = await runHook(env, "prepare", Effect.suspend(() => prepare(ctx)), hookTimeoutOf(kind, row.params, "prepare"), control);
      if (control.requested !== undefined) return finish({ ok: false, error: stopped(), cause: "stopped" });
      if (!out.ok) return finish({ ok: false, error: out.error, cause: "prepare" });
      const value = out.value as { extra?: unknown } | undefined;
      const prepared = bound.reads() === undefined ? value?.extra : withInputReads(value?.extra, bound.reads()!);
      if (prepared !== undefined && !env.dead()) {
        extra = prepared;
        env.store.transition(row.id, "running", { extra });
      }
      await markPrepared(dirs);
    }
    await checkPrepared(dirs.job, files);
  } catch (e) {
    const err = toFinError(e);
    return finish({ ok: false, error: err, cause: err.code === "JOB_FAILED" ? "tampered" : "files" });
  }
  if (control.requested !== undefined) return finish({ ok: false, error: stopped(), cause: "stopped" });
  // The memory preflight again with what `prepare` found (#224: the sources a look reads).
  const refused = extra === undefined ? undefined : memoryPreflight(env, row, kind, params, extra);
  if (refused !== undefined) return finish({ ok: false, error: refused, cause: "memory" });
  return body({ dirs, files, helpers, extra, facts }).then(finish);
}

/** One attempt of a cold job: its worker spawned in the job's group, ended by its exit. */
export function runAttempt(env: RunnerEnv, row: JobRow, kind: KindSpec, family: FamilySpec, params: unknown, control: RunControl): Promise<AttemptOutcome> {
  return attemptWith(env, row, kind, params, control, (p) => new ColdAttempt({ env, row, kind, family, params, control, ...p }).run(p.helpers));
}

class ColdAttempt extends AttemptBase {
  #group = -1;
  #foreign = 0;
  #cancelExit: (() => void) | undefined;

  constructor(a: AttemptSpec) {
    super(a, () => this.#group);
  }

  protected kill(reason: KillReason): void {
    void this.a.env.host.killGroup(this.#group, reason).catch(() => {});
  }

  async run(helpers: ReadonlyArray<HelperSpec>): Promise<Outcome> {
    const { env, row, kind, family, control } = this.a;
    const rule = memoryRule(kind, family, row);
    const memoryBytes = rule === undefined ? undefined : resolveMemoryRule(hostMemoryRule(rule, env.host.caps().cgroupMemory), env.totalMem);
    this.#group = env.host.openGroup({ label: `${kind.kind} ${row.id}`, qos: this.qos(), ...(memoryBytes === undefined ? {} : { memoryBytes }) });
    const done = new Promise<Outcome>((resolve) => {
      this.settle = resolve;
    });
    const unstop = control.bind((reason, graceMs) => this.stop(reason, graceMs));
    const unpromote = control.onPromote(() => this.promote());
    this.unbind = () => {
      unstop();
      unpromote();
    };
    let grants: HelperGrant[];
    try {
      grants = await this.helpers.start(helpers);
    } catch (e) {
      this.a.facts.helpers = this.helpers.started;
      await this.#endGroup();
      if (control.requested !== undefined) return { ok: false, error: stopped(), cause: "stopped" };
      // The helper's own failure counts, not a later error it caused (9b review L3).
      return this.fault === undefined ? { ok: false, error: toFinError(e), cause: "helper" } : { ok: false, ...this.fault };
    }
    this.a.facts.helpers = this.helpers.started;
    if (control.requested !== undefined || this.fault !== undefined) {
      await this.#endGroup();
      return this.fault === undefined ? { ok: false, error: stopped(), cause: "stopped" } : { ok: false, ...this.fault };
    }
    // The family's refusal (a plugin disabled, a library stage held, #877), asked with no await before the program resolves.
    const refused = usableNow(family, row);
    if (refused !== undefined) {
      await this.#endGroup();
      return { ok: false, error: refused, cause: "refused" };
    }
    try {
      const req = this.#request();
      this.spawnedAt(req.qos);
      await env.host.spawn(this.#group, req, (e, proc) => this.#onEvent(e, proc, memoryBytes, grants), row.id);
    } catch (e) {
      await this.#endGroup();
      const raw = toFinError(e);
      const info: JobHostExitInfo = { reason: "spawnFailed", what: raw.message, stderrTail: "", lifetimeMs: 0 };
      if (!refusedBySandbox(info)) return { ok: false, error: raw, cause: "spawn" };
      // A start the sandbox refused: the same error as the warm path's, and a plugin's still
      // ends in `plugin.exit {reason: sandbox}` (sp8b Task 16), its spawn having no exit.
      const error = sandboxRefusal(info);
      if (family.profile === "plugin") this.workerExit(info, { reason: "spawnFailed", error }, 0);
      return { ok: false, error, cause: "spawn" };
    }
    return done;
  }

  async #endGroup(): Promise<void> {
    this.unbind();
    try {
      await this.a.env.host.killGroup(this.#group, "jobEnded");
    } catch (e) {
      this.a.env.log("warning", `job ${this.a.row.id}: ending its group failed: ${toFinError(e).message}`);
    }
    await this.helpers.closeCalls();
    this.a.env.host.closeGroup(this.#group);
  }

  #request(): JobSpawnRequest {
    const { env, row, family, kind, dirs, files } = this.a;
    const program = env.registry.program(family.family, row, "cold");
    // A plugin family starts its process its own way (sp8b Task 4): its environment, `cwd`,
    // grants and limits, never the job directory's `tmp/`.
    const own = "path" in program ? program.process : undefined;
    // What the family (or this kind instead) adds: the shared shader cache's files and Mesa's
    // variables for a media process (spec 6 §26.7 answer 8).
    const extras: SpawnExtras = own !== undefined ? NO_EXTRAS : kind.spawnEnv !== undefined ? { env: kind.spawnEnv(dirs), reads: [] } : (family.spawnExtras?.(dirs.tmp) ?? NO_EXTRAS);
    return {
      role: "worker",
      profile: family.profile,
      family: family.family,
      program: "path" in program ? { path: program.path } : { bundled: program.binary },
      args: [...program.args],
      env: own?.env ?? { ...childEnv(), ...env.registry.familyEnv(family.family), ...passEnv(family.env), ...testHangScaleEnv(family.family), ...extras.env, TMPDIR: dirs.tmp, TEMP: dirs.tmp, TMP: dirs.tmp },
      cwd: own?.cwd ?? dirs.job,
      // `tmp/` read-write and each mapped file at its own mode (9a review H1); not the job
      // directory itself, which holds the helpers' own directories (9b review L4).
      grants: [
        ...(own?.grants ?? [{ path: dirs.tmp, mode: "readWrite" as const }]),
        ...files.map((f) => ({ path: mappedPath(dirs.job, f.name), mode: f.mode })),
        // What the worker reads outside its directory (sources, caches; plan 7C Task 7).
        ...[...new Set([...(kind.reads?.(this.a.extra, this.a.params as never) ?? []), ...inputReadsOf(this.a.extra), ...extras.reads])].map((path) => ({ path, mode: "read" as const })),
      ],
      ...(own?.limits === undefined ? {} : { limits: own.limits }),
      qos: this.qos(),
      label: `${kind.kind} ${row.id}`,
    };
  }

  #onEvent(e: ProcEvent, proc: number, memoryBytes: number | undefined, grants: HelperGrant[]): void {
    if (this.proc === undefined) {
      this.proc = proc;
      // Promoted between its spawn request (at background) and now: `promote` skips one spawned above.
      if (this.a.control.promoted) this.promote();
    }
    switch (e.type) {
      case "hello":
        // F2: asked for a sandbox, applied nothing (the host accepts it only where Landlock is off).
        if (e.hello.selfSandbox === "none") this.a.env.log("warning", `[job ${this.a.row.id} ${this.a.family.family}] the worker runs unconfined: the sandbox mechanism is disabled on this host`);
        return this.#onHello(e.hello, memoryBytes, grants);
      case "message":
        return this.onMessage(e.msg);
      case "stderr":
        return this.stderr(e.line);
      case "exit":
        return void this.#onExit(e.info);
    }
  }

  #onHello(hello: Hello, memoryBytes: number | undefined, grants: HelperGrant[]): void {
    const { kind, family, control } = this.a;
    if (this.started || this.fault !== undefined || this.proc === undefined) return;
    if (control.requested !== undefined) {
      this.kill("cancel");
      return;
    }
    const mismatch = helloMismatch(hello, family, kind, false);
    if (mismatch !== undefined) {
      this.failWith(mismatch, "mismatch", "jobEnded");
      return;
    }
    // The family's last word, synchronously before the `start` is written (#877: a library
    // stage's enabler revoked while the worker came up): no `start`; the cold worker goes.
    const refused = usableNow(family, this.a.row);
    if (refused !== undefined) {
      this.failWith(refused, "refused", "jobEnded");
      return;
    }
    this.sendStart(memoryBytes, grants);
  }

  protected afterAnswer(): void {
    // A cold worker exits once it answered; one that does not is ended with its group.
    this.#cancelExit = this.a.env.timers.after(EXIT_GRACE_MS, () => this.kill("jobEnded"));
  }

  async #onExit(info: JobHostExitInfo): Promise<void> {
    const { env, row, family } = this.a;
    let outcome: Outcome | undefined;
    try {
      this.#cancelExit?.();
      this.cancelKill?.();
      if (info.reason === "abandoned" && this.proc !== undefined) env.abandoned(this.proc, row.id);
      // Open host calls end before anything that reads the directory runs (9a review M1).
      await this.calls.close();
      const verdict = exitVerdict(info, this.answer !== undefined, env.host.caps().cgroupMemory);
      this.workerExit(info, verdict, this.started ? 1 : 0);
      this.#foreign = info.foreign ?? 0;
      if (this.answer !== undefined && "value" in this.answer) await this.helpers.shutdown();
      // Every process of the group, the worker's leftovers and the helpers too, is gone before the outcome counts.
      await this.#endGroup();
      if (this.#foreign > 0) env.log("warning", `job ${row.id} (${family.family}) left ${this.#foreign} foreign process(es)`);
      outcome = this.#outcome(info, verdict.error);
    } catch (e) {
      outcome = { ok: false, error: finError("INTERNAL", `the attempt's end failed: ${toFinError(e).message}`), cause: "exit", exit: info };
    } finally {
      this.flush();
      this.settle(outcome ?? { ok: false, error: finError("INTERNAL", "the attempt ended without an outcome"), cause: "exit", exit: info });
    }
  }

  #outcome(info: JobHostExitInfo, exitError: FinError): Outcome {
    const { env, family } = this.a;
    const a = this.answer;
    if (this.fault === undefined && a !== undefined && "value" in a && env.testHooks && this.#foreign > 0 && family.family !== "test") {
      return { ok: false, error: finError("WORKER_CRASHED", "the worker started processes", { foreign: this.#foreign }), cause: "foreign", exit: info };
    }
    return this.outcomeOf(info, exitError);
  }
}
