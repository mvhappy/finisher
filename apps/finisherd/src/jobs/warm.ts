// Warm workers (spec §6.3, 5C-1 plan Decisions 6, 20, 31, 35, 36; Task 11). Per family, the
// pool's workers, each bound to the warm key of the job it was spawned for: `spawning` until
// its `hello`, then `ready` or `busy`, then `retiring` once it was asked to go. A job whose key
// has a ready worker is handed to it in the submit's own turn (`handOff`, no `schedule()`);
// queued warm jobs, spawns and the retirement of another key's worker come from `schedule()`.
// A worker idle for `idleS` (60 s) gets `shutdown` (`idleExpired`); one that served `maxJobs`
// (500), lived `maxAgeS` (30 min) or reported at its `ready` more than 80 % of its group's
// limit is recycled: its replacement is spawned first and it serves until the replacement's
// `hello`, then it gets `shutdown` (`recycled`). A worker that crashes or is killed during a
// job is lost; the job's retry (once, at once) runs on a worker that has served no job. A
// worker that dies before its `hello` fails the attempt of its key's oldest queued job, as a
// cold spawn would, and so does one whose `hello` is not a warm worker of its family (Task 11
// review B1). Each worker has its own group (the family's interactive memory rule) and
// directory (`warm-<run>-<n>/`, its cwd; `tmp/` in it, emptied after each job, H2), and is
// granted that directory, never the jobs root: each job visits its `jobs/` for the attempt and
// leaves after (plan 7C Decision 19, `warm-run.ts`). Under an applied profile a warm key is per
// project and the worker reads only that project's roots (`FamilySpec.warmReads`); with the
// host's `perJobGrants` (the `worker` profile on Linux and macOS) warm kinds run warm, without them
// (Windows until the ACL broker's per-job grants, warm plugins) they run cold (owner decision,
// H3; `warm-policy.ts`). Times come from the engine's clock.
import { randomBytes } from "node:crypto";
import { basename, join } from "node:path";
import type { Hello, JobHostExitInfo, JobHostKillReason } from "@finisher/core-types";
import { FinError, type JobView } from "@finisher/contracts";
import { resolveMemoryRule } from "@finisher/fin-node";
import { finError, toFinError } from "../errors.ts";
import { helloMismatch, sendWorkerExit } from "./attempt.ts";
import type { WarmLease } from "./attempt-flow.ts";
import type { Engine } from "./engine.ts";
import { removeJobDir } from "./files.ts";
import { mkdirSafe } from "./fsafe.ts";
import { exitVerdict, type ProcEvent } from "./host.ts";
import { exitPluginId, familyStderr, type FamilySpec, type KindSpec, type ProgramSpec, programFor, projectOfJob } from "./kinds.ts";
import type { RunControl } from "./run-control.ts";
import { type AttemptOutcome, runAttempt } from "./runner.ts";
import { MAX_OVERRUN_SLOTS, type SchedState, type WarmWorkerView } from "./schedule.ts";
import type { JobRow } from "./store.ts";
import { runWarmAttempt } from "./warm-run.ts";
import { recycleDue, warmConfined, warmSandboxed, warmSelfConfinementExpected } from "./warm-policy.ts";
import { emptyTmp, noRun, RETIRE_GRACE_MS, spawnRequest, VISIT_DIR, WARM_DIR_PREFIX, WARM_IDLE_S, WARM_SLOTS, type WarmWorkerInfo, type Worker, workerInfo } from "./warm-worker.ts";

export { RECYCLE_MEMORY_SHARE, RETIRE_GRACE_MS, WARM_DIR_PREFIX, WARM_IDLE_S, WARM_MAX_AGE_S, WARM_MAX_JOBS, WARM_SLOTS, type WarmWorkerInfo } from "./warm-worker.ts";

export class WarmPools {
  readonly #e: Engine;
  readonly #byFamily = new Map<string, Worker[]>();
  /** The workers behind the last `schedState()`'s views, for its retirements. */
  #viewed = new Map<string, Worker[]>();
  #families: { n: number; map: Map<string, FamilySpec> } | undefined;
  #nextId = 1;
  /** This engine run's part of the directory names (H2): a leftover of another run never matches. */
  readonly #runId = randomBytes(4).toString("hex");
  /** Jobs whose last attempt lost its worker: their retry takes a fresh one (M2). */
  readonly #lostOn = new Set<string>();
  /** Jobs a confined warm worker could not serve (their reads are outside its roots): cold from now on. */
  readonly #coldOnly = new Set<string>();
  /** A worker's `hello` reported a self-applied sandbox: warm kinds run cold from now on (H3). */
  #selfSandboxed = false;
  /** The directories of lost workers not yet removed (the hourly sweep keeps them, S5). */
  readonly #removing = new Set<string>();
  /** Directory removals in flight (`close` waits for them, H2). */
  readonly #removals = new Set<Promise<void>>();

  constructor(e: Engine) {
    this.#e = e;
  }

  /** Families that serve a warm kind (with their slots, the scheduler's warm pools). */
  families(): ReadonlyMap<string, FamilySpec> {
    const kinds = this.#e.kinds.kinds();
    if (this.#families?.n !== kinds.length) {
      const map = new Map<string, FamilySpec>();
      for (const k of kinds) {
        const f = k.warm === true ? this.#e.kinds.family(k.family) : undefined;
        if (f !== undefined) map.set(f.family, f);
      }
      this.#families = { n: kinds.length, map };
    }
    return this.#families.map;
  }

  #list(family: string): Worker[] {
    let list = this.#byFamily.get(family);
    if (list === undefined) {
      list = [];
      this.#byFamily.set(family, list);
    }
    return list;
  }

  /** Whether a sandbox is in force for `profile`'s warm workers: then warm kinds run cold (`warmSandboxed`). */
  sandboxed(profile: "worker" | "plugin"): boolean {
    return warmSandboxed(this.#e.d.host.caps(), this.#selfSandboxed, profile);
  }

  /** Whether `profile`'s warm workers run confined: a warm key per project (`warmConfined`). */
  #confined(profile: "worker" | "plugin"): boolean {
    return warmConfined(this.#e.d.host.caps(), this.#selfSandboxed, profile);
  }

  /** A job's warm tag: a `warm` kind at `interactive` priority (Decision 35), else `undefined`. */
  tag(row: JobView, kind: KindSpec): { family: string; key: string; fresh?: true } | undefined {
    if (kind.warm !== true || row.priority !== "interactive") return undefined;
    const f = this.families().get(kind.family);
    if (f === undefined || this.sandboxed(f.profile)) return undefined;
    // A job whose sources a warm worker could not read runs cold (`warmReach`, Decision 19).
    if (this.#coldOnly.has(row.id)) return undefined;
    let key = "";
    try {
      key = f.warmKey?.(row) ?? "";
    } catch (e) {
      this.#e.d.log("warning", `job ${row.id}: the warm key of ${f.family} failed: ${toFinError(e).message}`);
    }
    // The same field the family's read roots come from (N2).
    if (this.#confined(f.profile)) key = `${projectOfJob(row) ?? ""}/${key}`;
    return { family: f.family, key, ...(this.#lostOn.has(row.id) ? { fresh: true as const } : {}) };
  }

  /** The job ended: nothing more to remember of it. */
  forget(id: string): void {
    this.#lostOn.delete(id);
    this.#coldOnly.delete(id);
  }

  /** The cpu slots warm dispatches may take beyond the pool (Decision 35's `warmOverrun`). */
  overrun(): { cpu: number } {
    let cpu = 0;
    for (const f of this.families().values()) cpu += Math.min(f.warm?.slots ?? WARM_SLOTS, MAX_OVERRUN_SLOTS);
    return { cpu };
  }

  /** The warm pools as `schedule()` reads them. */
  schedState(): SchedState["warm"] {
    const out = new Map<string, { slots: number; workers: WarmWorkerView[] }>();
    this.#viewed = new Map();
    for (const f of this.families().values()) {
      const live = (this.#byFamily.get(f.family) ?? []).filter((w) => w.state !== "retiring");
      this.#viewed.set(f.family, live);
      const workers = live.map((w): WarmWorkerView => ({
        key: w.key,
        state: w.state === "retiring" ? "busy" : w.state,
        served: w.served,
        ...(w.idleSince === undefined ? {} : { idleSince: w.idleSince }),
      }));
      out.set(f.family, { slots: f.warm?.slots ?? WARM_SLOTS, workers });
    }
    return out;
  }

  #ready(family: string, key: string, fresh: boolean): Worker | undefined {
    return this.#byFamily.get(family)?.find((w) => w.state === "ready" && w.key === key && (!fresh || w.served === 0));
  }

  /**
   * The direct hand-off (Decision 35): a just queued warm job that heads its key's FIFO and has
   * a ready worker runs on it now, in the submit's own turn. False: it goes through `schedule()`.
   */
  handOff(id: string): boolean {
    const e = this.#e;
    if (e.closing || e.pausedAll) return false;
    const q = e.queue.get(id);
    if (q?.warm === undefined) return false;
    const w = this.#ready(q.warm.family, q.warm.key, q.warm.fresh === true);
    if (w === undefined || e.queue.warmHead(q.warm.family, q.warm.key, e.d.now())?.id !== id) return false;
    return e.dispatch(id, this.#lease(w));
  }

  /** `schedule()` gave queued warm job `id` a ready worker of its key. */
  dispatchQueued(id: string, family: string, key: string): void {
    const w = this.#ready(family, key, this.#e.queue.get(id)?.warm?.fresh === true);
    if (w === undefined) this.#e.d.log("error", `job ${id}: scheduled on a warm ${family} worker, but none is ready`);
    else this.#e.dispatch(id, this.#lease(w));
  }

  /** `schedule()`'s `spawnWarm`: retires `retire` (an index of the last state's workers) first. */
  spawnFor(family: string, key: string, retire: number | undefined): void {
    const e = this.#e;
    if (e.closing || e.crashed) return;
    if (retire !== undefined) {
      const victim = this.#viewed.get(family)?.[retire];
      if (victim !== undefined) this.#retire(victim, "recycled");
    }
    const f = e.kinds.family(family);
    if (f === undefined) return;
    const head = e.queue.warmHead(family, key, e.d.now());
    const row = head === undefined ? undefined : e.d.store.row(head.id);
    let program: ProgramSpec;
    try {
      program = row === undefined ? programFor(f.program as ProgramSpec, "warm") : e.kinds.program(family, row, "warm", key);
    } catch (err) {
      // A family's own refusal (a plugin that is disabled or gone, sp8b Task 4) is the job's error.
      const error = err instanceof FinError ? err : finError("WORKER_UNAVAILABLE", `the warm ${family} worker has no program: ${toFinError(err).message}`, { reason: "program" });
      if (head !== undefined) e.dispatch(head.id, { run: async () => noRun(error, "exit"), release: () => {} });
      return;
    }
    this.#spawn(f, key, program, [], exitPluginId(f, row?.via), this.#readsFor(f, row));
  }

  /** A confined worker's read roots, from the job it is spawned for (canonical; none unconfined), resolved off the loop. */
  async #readsFor(f: FamilySpec, row: JobRow | undefined): Promise<ReadonlyArray<string>> {
    if (row === undefined || f.warmReads === undefined || !this.#confined(f.profile)) return [];
    try {
      return await f.warmReads(row);
    } catch (e) {
      this.#e.d.log("warning", `job ${row.id}: the warm read roots of ${f.family} failed: ${toFinError(e).message}`);
      return [];
    }
  }

  /** `warm(family)`: one worker now when the pool has none (Decision 36's pre-warming). */
  prewarm(f: FamilySpec): void {
    // A confined worker belongs to one project, which only a job names.
    if (this.sandboxed(f.profile) || this.#confined(f.profile)) return;
    if ((this.#byFamily.get(f.family) ?? []).some((w) => w.state !== "retiring")) return;
    if (f.warmKey !== undefined) {
      // A `""`-key worker would serve no job of a keyed family (L5).
      this.#e.d.log("debug", `warm(${f.family}): its workers are keyed by job; the first job spawns its worker`);
      return;
    }
    if (typeof f.program === "function") {
      this.#e.d.log("debug", `warm(${f.family}): its program depends on the job; the first job spawns its worker`);
      return;
    }
    this.#spawn(f, "", programFor(f.program, "warm"), [], f.pluginId);
  }

  #lease(w: Worker): WarmLease {
    w.state = "busy";
    w.cancelIdle?.();
    let used = false;
    return {
      run: (row, kind, family, params, control) => {
        used = true;
        return this.#run(w, row, kind, family, params, control);
      },
      release: () => {
        if (!used && !w.gone && w.state === "busy") this.#idle(w, undefined, false);
      },
    };
  }

  async #run(w: Worker, row: JobRow, kind: KindSpec, family: FamilySpec, params: unknown, control: RunControl): Promise<AttemptOutcome> {
    const mismatch = w.hello === undefined ? undefined : helloMismatch(w.hello, family, kind, true);
    if (mismatch !== undefined || w.proc === undefined || w.gone) {
      this.#idle(w, undefined, false);
      return mismatch === undefined ? noRun(finError("WORKER_UNAVAILABLE", "the warm worker is gone", { reason: "warmExited" }), "exit") : noRun(mismatch, "mismatch");
    }
    // The family may refuse the job now (a plugin disabled or revoked while its process idled):
    // the worker goes, and the job never reaches it.
    const refused = asked(() => family.usable?.(row));
    if (refused !== undefined) {
      this.#retire(w, "done");
      return noRun(refused, "exit");
    }
    this.#lostOn.delete(row.id);
    let started = false;
    let out: Awaited<ReturnType<typeof runWarmAttempt>>;
    try {
      const running = runWarmAttempt(this.#e.env, row, kind, family, params, control, {
        proc: w.proc,
        key: w.key,
        pid: w.pid,
        memoryBytes: w.memoryBytes,
        reused: w.served > 0,
        dir: w.dir,
        reads: this.#confined(w.family.profile) ? w.reads : undefined,
        bind: (on) => (w.on = on),
        started: () => {
          started = true;
          w.served++;
        },
        lose: (reason) => this.#kill(w, reason),
      });
      // Its directory outlives a crash until the job has left it (Decision 19).
      w.visit = running.then(
        () => {},
        () => {},
      );
      out = await running;
    } catch (err) {
      // H1: the worker never stays `busy`; one that got the `start` may hold the job's state.
      w.on = undefined;
      if (started) {
        this.#lostOn.add(row.id);
        this.#kill(w, "jobEnded");
      } else this.#idle(w, undefined, false);
      throw err;
    }
    if (out.reach) {
      // Cold now, in this attempt (Task 12 review S2: no attempt spent on the warm miss), and
      // from now on for this job.
      this.#coldOnly.add(row.id);
      if (!(await emptyTmp(w, this.#e.d.log))) this.#kill(w, "jobEnded");
      else this.#idle(w, undefined, false);
      // The job's `warm` says how it runs: cold.
      if (!this.#e.crashed) this.#e.d.store.transition(row.id, "running", { warm: false });
      // `row` is the job as it was before `prepare`: the cold run gets the extra it made (its
      // plan samples, its reads and so its grants), or it starts without them.
      return runAttempt(this.#e.env, { ...row, extra: out.reach.extra }, kind, family, params, control);
    }
    if (!out.kept) {
      this.#lostOn.add(row.id);
      return out;
    }
    // Without per-job grants a confined worker is never handed another job (H3).
    if (this.sandboxed(w.family.profile)) {
      this.#retire(w, "done");
      return out;
    }
    // Nothing of this job reaches the next one (H2).
    if (!(await emptyTmp(w, this.#e.d.log))) this.#kill(w, "jobEnded");
    else this.#idle(w, out.memory, true);
    return out;
  }

  /** Back to `ready` (the engine dispatches next once the job's slots are back). */
  #idle(w: Worker, memory: number | undefined, afterJob: boolean): void {
    if (w.gone || w.state === "retiring") return;
    w.state = "ready";
    w.idleSince = this.#e.d.now();
    if (memory !== undefined) w.memory = memory;
    if (w.retireAfterJob === true) {
      this.#retire(w, "recycled");
      return;
    }
    if (afterJob && recycleDue(w, this.#e.d.now())) this.#recycle(w);
    this.#armIdle(w);
  }

  /** The replacement first; the worker serves until its `hello` (Decision 36). */
  #recycle(w: Worker): void {
    if (w.replacement !== undefined || w.retire !== undefined) return;
    const r = this.#spawn(w.family, w.key, w.program, w.reads, w.plugin, w.pendingReads);
    if (r === undefined) return;
    r.replaces = w;
    w.replacement = r;
  }

  #armIdle(w: Worker): void {
    w.cancelIdle?.();
    w.cancelIdle = this.#e.d.timers.after((w.family.warm?.idleS ?? WARM_IDLE_S) * 1000, () => {
      w.cancelIdle = undefined;
      if (w.state !== "ready") return;
      this.#retire(w, "idleExpired");
      this.#e.pump();
    });
  }

  /** `shutdown` to the worker; its group is killed if it has not exited after the grace. */
  #retire(w: Worker, reason: "idleExpired" | "recycled" | "done"): void {
    if (w.gone || w.state === "retiring") return;
    w.state = "retiring";
    w.retire = reason;
    w.cancelIdle?.();
    if (w.replacement !== undefined) w.replacement.replaces = undefined;
    w.replacement = undefined;
    if (w.proc !== undefined) this.#e.d.host.send(w.proc, { t: "shutdown" });
    const kill: JobHostKillReason = reason === "idleExpired" ? "idleExpired" : reason === "recycled" ? "recycle" : "shutdown";
    w.cancelKill = this.#e.d.timers.after(RETIRE_GRACE_MS, () => this.#kill(w, kill));
  }

  #kill(w: Worker, reason: JobHostKillReason): void {
    if (w.gone) return;
    w.state = "retiring";
    w.cancelIdle?.();
    void this.#e.d.host.killGroup(w.group, reason).catch(() => {});
  }

  /** A new worker (none while the engine closes, L1). */
  #spawn(f: FamilySpec, key: string, program: ProgramSpec, reads: ReadonlyArray<string>, plugin: string | undefined, pendingReads?: Promise<ReadonlyArray<string>>): Worker | undefined {
    const e = this.#e;
    if (e.closing || e.crashed || this.sandboxed(f.profile)) return undefined;
    const id = this.#nextId++;
    const rule = f.memory?.interactive;
    const memoryBytes = rule === undefined ? undefined : resolveMemoryRule(rule, e.d.totalMem);
    const group = e.d.host.openGroup({ label: `warm ${f.family} ${id}`, qos: "normal", ...(memoryBytes === undefined ? {} : { memoryBytes }) });
    const name = `${WARM_DIR_PREFIX}${this.#runId}-${id}`;
    const w: Worker = { id, family: f, key, program, group, memoryBytes, dir: join(e.d.root, name), reads, plugin, spawnedAt: e.d.now(), state: "spawning", served: 0, gone: false, cameUp: false, ...(pendingReads === undefined ? {} : { pendingReads }) };
    this.#list(f.family).push(w);
    void this.#start(w);
    return w;
  }

  async #start(w: Worker): Promise<void> {
    const e = this.#e;
    try {
      // A leftover of this name is removed first (H2): a worker starts with an empty directory.
      await removeJobDir(w.dir);
      await mkdirSafe(e.d.root, `${basename(w.dir)}/tmp`);
      await mkdirSafe(e.d.root, `${basename(w.dir)}/${VISIT_DIR}`);
      if (w.pendingReads !== undefined) w.reads = await w.pendingReads;
      // The engine began closing (L1), or the worker was retired (`retireWarm`), meanwhile: no process.
      if (this.#unwanted(w)) return this.#drop(w);
      // Or the family refused its key's job meanwhile (a plugin's hook stopped, 8I review): no process.
      const refused = this.#refusal(w);
      if (refused !== undefined) return void (this.#drop(w), e.dispatch(refused.id, { run: async () => noRun(refused.error, "exit"), release: () => {} }));
      const req = spawnRequest(w, e.kinds.familyEnv(w.family.family));
      w.proc = await e.d.host.spawn(w.group, req, (ev) => this.#onEvent(w, ev));
      // So too while the host spawned it (Windows: the ACL broker's grants come first, 6D review
      // S3): the kill then found an empty group. Its exit ends it as any killed worker's does.
      if (this.#unwanted(w)) void e.d.host.killGroup(w.group, "shutdown").catch(() => {});
    } catch (err) {
      this.#gone(w, { reason: "spawnFailed", what: toFinError(err).message, stderrTail: "", lifetimeMs: 0 });
    }
  }

  /** The family's refusal of its key's queued job, asked again right before the spawn (as at the program's resolution). */
  #refusal(w: Worker): { readonly id: string; readonly error: FinError } | undefined {
    const e = this.#e;
    const head = w.family.usable === undefined ? undefined : e.queue.warmHead(w.family.family, w.key, e.d.now());
    const row = head === undefined ? undefined : e.d.store.row(head.id);
    if (head === undefined || row === undefined) return undefined;
    const error = asked(() => w.family.usable?.(row));
    return error === undefined ? undefined : { id: head.id, error };
  }

  #unwanted(w: Worker): boolean {
    return this.#e.closing || this.#e.crashed || w.gone || w.state === "retiring";
  }

  /** A worker that never got a process goes quietly: no `worker.exit`, its directory removed. */
  #drop(w: Worker): void {
    if (w.gone) return;
    w.gone = true;
    w.state = "retiring";
    const list = this.#list(w.family.family);
    list.splice(list.indexOf(w), 1);
    if (w.replaces !== undefined) w.replaces.replacement = undefined;
    this.#e.d.host.closeGroup(w.group);
    const removal = removeJobDir(w.dir).catch((err) => this.#e.d.log("warning", `warm worker directory ${w.dir}: ${toFinError(err).message}`));
    this.#removals.add(removal);
    void removal.finally(() => this.#removals.delete(removal));
  }

  #onEvent(w: Worker, ev: ProcEvent): void {
    if (ev.type === "hello") return this.#onHello(w, ev.hello);
    if (ev.type === "exit") {
      w.on?.(ev);
      return this.#gone(w, ev.info);
    }
    if (w.on !== undefined) return w.on(ev);
    if (ev.type === "stderr") familyStderr(w.family, ev.line, { key: w.key }, this.#e.d.log, `[warm ${w.family.family}]`);
    else if (ev.msg.t !== "alive" && ev.msg.t !== "ready") this.#e.d.log("debug", `warm ${w.family.family} worker: ${ev.msg.t} while idle is ignored`);
  }

  #onHello(w: Worker, hello: Hello): void {
    w.pid = hello.pid;
    w.hello = hello;
    if (w.state !== "spawning") return;
    // `none`: a sandbox was asked for and nothing applied (F2, Landlock off): not confined.
    // A sandbox the spawner applied with per-job grants is the expected case (plan 7C Task 12).
    if (hello.selfSandbox !== undefined && hello.selfSandbox !== "" && hello.selfSandbox !== "none" && !warmSelfConfinementExpected(this.#e.d.host.caps(), w.family.profile)) {
      return this.#sandboxFound(w, hello.selfSandbox);
    }
    if (hello.role !== "worker" || hello.family !== w.family.family || hello.warm !== true) {
      w.mismatch = finError("WORKER_PROTOCOL_MISMATCH", `the worker is not a warm ${w.family.family} worker`, {
        expected: { role: "worker", family: w.family.family, warm: true },
        got: { role: hello.role, family: hello.family ?? null, warm: hello.warm ?? false },
      });
      this.#kill(w, "jobEnded");
      return;
    }
    w.state = "ready";
    w.cameUp = true;
    w.idleSince = this.#e.d.now();
    this.#armIdle(w);
    const old = w.replaces;
    w.replaces = undefined;
    if (old !== undefined) {
      old.replacement = undefined;
      if (old.state === "ready") this.#retire(old, "recycled");
      else if (old.state === "busy") old.retireAfterJob = true;
    }
    this.#e.pump();
  }

  /**
   * A warm worker applied a sandbox to itself (H3): warm kinds run cold from now on. Every warm
   * worker goes (a busy one after its job), and the queued warm jobs are queued again as cold.
   */
  #sandboxFound(w: Worker, profile: string): void {
    const e = this.#e;
    this.#selfSandboxed = true;
    e.d.log("warning", `warm ${w.family.family} worker applied the ${profile} sandbox: warm kinds run cold (the host has no per-job grants for it)`);
    // First the queue, so no exit below finds a warm job to spawn for.
    for (const id of e.queue.warmIds()) {
      const row = e.d.store.row(id);
      const kind = row === undefined ? undefined : e.kinds.kind(row.kind);
      if (row?.state === "queued" && kind !== undefined) e.enqueue(row, kind);
    }
    w.cameUp = true; // its key's job was queued again, not failed
    this.#kill(w, "shutdown");
    for (const other of [...this.#byFamily.values()].flat()) {
      if (other.state === "ready") this.#retire(other, "done");
      else if (other.state === "spawning") {
        other.cameUp = true;
        this.#kill(other, "shutdown");
      }
    }
    e.pump();
  }

  #gone(w: Worker, info: JobHostExitInfo): void {
    if (w.gone) return;
    const e = this.#e;
    const replacement = w.replaces !== undefined;
    w.gone = true;
    w.state = "retiring";
    w.cancelIdle?.();
    w.cancelKill?.();
    const list = this.#list(w.family.family);
    list.splice(list.indexOf(w), 1);
    this.#removing.add(basename(w.dir));
    if (w.replaces !== undefined) w.replaces.replacement = undefined;
    if (w.replacement !== undefined) w.replacement.replaces = undefined;
    const base = exitVerdict(info, true).reason;
    const reason = w.retire !== undefined && (base === "done" || info.reason === "killed") ? w.retire : base;
    sendWorkerExit(e.env, w.family, info, reason, w.served, `warm ${w.family.family} worker`, w.plugin);
    // An idle worker that would not die holds its slot like a job's process (L2); a busy one's attempt reports it.
    if (info.reason === "abandoned" && w.on === undefined && w.proc !== undefined) e.abandonment.abandoned(w.proc, `warm ${w.family.family} ${w.id}`, []);
    const removal = (async () => {
      await e.d.host.killGroup(w.group, "jobEnded").catch(() => {});
      e.d.host.closeGroup(w.group);
      // The job it held leaves the directory first (its attempt moves it back, Decision 19).
      await w.visit;
      await removeJobDir(w.dir).catch((err) => e.d.log("warning", `warm worker directory ${w.dir}: ${toFinError(err).message}`));
    })().finally(() => this.#removing.delete(basename(w.dir)));
    this.#removals.add(removal);
    void removal.finally(() => this.#removals.delete(removal));
    if (e.closing || e.crashed) return;
    // A worker that never came up (it died before its `hello`, or its `hello` was not a warm
    // worker of its family, B1) fails its key's oldest job's attempt, as a cold spawn would.
    if (!w.cameUp && !replacement) {
      const head = e.queue.warmHead(w.family.family, w.key, e.d.now());
      const error = w.mismatch ?? exitVerdict(info, false).error;
      if (head !== undefined) e.dispatch(head.id, { run: async () => noRun(error, w.mismatch === undefined ? "exit" : "mismatch", info), release: () => {} });
    }
    e.pump();
  }

  /** `JobEngine.retireWarm`: ready workers retire, busy ones after their job, spawning ones are killed. */
  retireMatching(family: string, match: (key: string) => boolean): number {
    let n = 0;
    for (const w of [...(this.#byFamily.get(family) ?? [])]) {
      if (w.gone || w.state === "retiring" || !match(w.key)) continue;
      n++;
      if (w.state === "ready") this.#retire(w, "done");
      else if (w.state === "busy") w.retireAfterJob = true;
      else {
        w.cameUp = true; // its key's queued job stays queued, and meets the family's refusal
        this.#kill(w, "shutdown");
      }
    }
    if (n > 0) this.#e.pump();
    return n;
  }

  /** Whether `name` under the jobs root is a live warm worker's directory (the hourly sweep keeps it). */
  owns(name: string): boolean {
    // A lost worker's directory stays until its job has left it (Task 12 review S5).
    if (this.#removing.has(name)) return true;
    for (const list of this.#byFamily.values()) if (list.some((w) => basename(w.dir) === name)) return true;
    return false;
  }

  /** `workers().warm`. */
  list(): WarmWorkerInfo[] {
    const now = this.#e.d.now();
    return [...this.#byFamily.values()].flat().map((w) => workerInfo(w, now));
  }

  /** Close (Decision 29): `shutdown` to every worker; resolves once they exited, at most after the grace. */
  async close(): Promise<void> {
    const all = [...this.#byFamily.values()].flat();
    for (const w of all) {
      if (w.state === "spawning") this.#kill(w, "shutdown");
      else this.#retire(w, "done");
    }
    // Real time: a test's TestClock may stand still. One that has not gone after the grace is killed.
    const waitGone = async (): Promise<void> => {
      const end = Date.now() + RETIRE_GRACE_MS;
      while (all.some((w) => !w.gone) && Date.now() < end) await new Promise((r) => setTimeout(r, 10));
    };
    await waitGone();
    for (const w of all) this.#kill(w, "shutdown");
    await waitGone();
    // Their directories are gone when `close` returns (H2).
    while (this.#removals.size > 0) await Promise.allSettled([...this.#removals]);
  }
}

/** A family's answer, its throw as the refusal. */
function asked(check: () => FinError | undefined): FinError | undefined {
  try {
    return check();
  } catch (err) {
    return toFinError(err);
  }
}
