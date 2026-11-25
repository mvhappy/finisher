// The path worker (#288; spec agent §8.6.4): the CLI-home guard, its `inventoryWritable` folder and
// the plan/Q3a write check (`path-job.ts`) run in one long-lived worker thread per finisherd, never
// on the event loop, so a request path on a dead mount (an NFS server gone) cannot block finisherd.
//
// - **One job at a time**, in order, on a monotonic clock, under two bounds (#576). Its **run**
//   (`GUARD_DEADLINE_MS`) counts from when it is sent to the worker, so a burst of parallel checks
//   (Claude Code runs Read/Glob/Grep side by side) is not denied for its wait behind healthy ones.
//   Its **wait in the queue** (`QUEUE_MS`) counts from when it was asked, fixed: a replacement
//   worker never restarts it, so a slow but alive home (each job cut at its run bound, its worker
//   replaced) cannot stretch a burst's tail (#576 review). Only on a cold start (no worker has been
//   ready yet) does the start bound (`START_MS`) hold while the job waits for the load, and its
//   queue bound then counts from the later of its ask and the ready. A job past either bound is
//   denied, and a reply that arrives past the run's is refused, whatever the timer has done.
//   `permissions.ts` prewarms the worker when it is built and `sandbox.ts` when a session with a
//   CLI home opens (`prewarm`).
// - **The queue holds at most `QUEUE_MAX` jobs**: a job asked when it is full is denied at once. A
//   job whose caller gives up (its `signal`: a decision interrupted with its turn) leaves the queue.
// - **Fail closed at either bound**: the job is answered `LATE` (the guard's `unresolvable`, the
//   write outside, as `DENIED`, which a failure answers: `permissions.ts` tells them apart, review
//   I2). One that was running marks its worker stuck: it is told to `terminate()` (not awaited: a
//   thread in a syscall that never returns cannot stop) and a fresh one loads at once.
//   A slow but alive home is denied rather than allowed slowly. A worker that fails or exits
//   denies its job; one that has not loaded within `START_MS` counts as stuck too, denies what
//   waits for it, and is terminated (the next job starts another, bounded the same way).
// - **The stuck cap**: while `STUCK_MAX` stuck workers have not exited, no worker is started and
//   every job is denied at once; once one exits, jobs are run again.
// - **Shutdown**: a worker never holds the loop (`unref()`); a job does, by its deadline's timer.
//   Node's exit waits for every thread, so an in-flight job (it may be blocked in a syscall), a
//   worker still loading and every stuck worker are reported to the exit guard (`exit-guard.ts`),
//   which then ends the process by `SIGKILL` instead of hanging. A graceful exit closes the
//   worker first (`close`, through the guard's `quiesce`, #615): no worker starts again, what
//   waits and the current job are denied, and the live thread (loading or running) is told to
//   `terminate()`; a healthy one exits at once and counts no longer.
// - **A cold start can wait** up to `START_MS` (10 s) for a decision: the price of answering one
//   that arrives while the worker loads rather than denying it; the prewarms make it rare. A burst
//   can wait up to `QUEUE_MS` (10 s) behind the jobs ahead, then run up to `GUARD_DEADLINE_MS`:
//   the price of answering it, not denying.
// - **What crosses** (`path-job.ts`): the request's paths only, never its content; each thread gets
//   an empty environment (`env: {}`): the job reads none.
// - **In-process**: a job on a test's virtual file system (a `PathEnv` object, which cannot be
//   cloned to a thread) runs synchronously on the caller's thread, exactly as before.
import { Worker } from "node:worker_threads";
import type { PathEnv } from "./cli-kernel.ts";
import { stuckSource } from "./exit-guard.ts";
import { DENIED, LATE, type PathAnswer, type PathJob, runPathJob } from "./path-job.ts";

/**
 * How long a path job may run in the worker (ms), from when it is sent; its wait is bounded apart
 * (`QUEUE_MS`). A healthy guard over a full inventory (`SCAN_BUDGET`, 50,000 entries) and a search
 * scan takes far longer than a single probe's 100 ms (`path-probe.ts`), so the bound is wide; past
 * it the home is treated as dead.
 */
export const GUARD_DEADLINE_MS = 1000;
/**
 * How long a path job may wait in the queue for the jobs ahead of it (ms; #576). The start bound's
 * 10 s, the longest wait for a decision already accepted (a cold start, module docs): it covers a
 * burst of about ten checks that each take the full run bound, or thirty at the 300 ms a busy home
 * measured, and a dead home cannot stretch it, since each job ahead is cut at its own run bound and
 * at `STUCK_MAX` stuck workers every waiting job is denied at once.
 */
export const QUEUE_MS = 10_000;
/** The most jobs waiting in the queue; one more is denied at once (the observe hooks queue's figure, spec agent §9). */
export const QUEUE_MAX = 256;
/** How long a worker may take to load (ms); a job waiting for the load is bounded by it instead of its deadline. */
export const START_MS = 10_000;
/** The stuck workers (past their deadline, not yet exited) at which every job is denied at once. */
export const STUCK_MAX = 3;

const ENTRY = new URL("./path-worker-thread.ts", import.meta.url);

export interface PathWorkerOptions {
  /** The thread's entry (tests); default `path-worker-thread.ts`. */
  readonly entry?: URL;
  /** Passed to each thread (tests). */
  readonly workerData?: unknown;
  readonly deadlineMs?: number;
  /** How long a job may wait in the queue (`QUEUE_MS`). */
  readonly queueMs?: number;
  /** The most jobs waiting in the queue (`QUEUE_MAX`). */
  readonly queueMax?: number;
  /** How long a worker may take to load before it counts as stuck (`START_MS`). */
  readonly startMs?: number;
  readonly stuckMax?: number;
  /** The monotonic clock deadlines are read on (ms; tests); default `performance.now`. */
  readonly now?: () => number;
}

interface Asked {
  readonly job: PathJob;
  readonly resolve: (a: PathAnswer) => void;
  /** On `now`: when it was asked. */
  readonly asked: number;
  /** On `now`: past it the job is denied (queued: its queue bound, or the start bound while it waits for a load; sent: its run bound; module docs). */
  deadline: number;
  /** Waiting for a worker to load. */
  loading: boolean;
  timer?: ReturnType<typeof setTimeout>;
  id?: number;
  done: boolean;
}

interface Thread {
  readonly w: Worker;
  ready: boolean;
  readonly loaded: Promise<boolean>;
  readonly settle: (ok: boolean) => void;
  readonly startTimer: ReturnType<typeof setTimeout>;
  /** On `now`: when it was started. */
  readonly spawned: number;
}

/** The client of the path worker (module docs). */
export class PathWorker {
  readonly #entry: URL;
  readonly #workerData: unknown;
  readonly #deadlineMs: number;
  readonly #queueMs: number;
  readonly #queueMax: number;
  readonly #startMs: number;
  readonly #stuckMax: number;
  readonly #now: () => number;
  #thread: Thread | undefined;
  readonly #queue: Asked[] = [];
  #current: Asked | undefined;
  readonly #stuck = new Set<Worker>();
  #next = 1;
  #reported = false;
  /** A worker has been ready: no later load extends a queued job's bound (module docs). */
  #warm = false;
  /** Closed for a graceful exit (`close`): no worker is started again. */
  #closed = false;

  constructor(o: PathWorkerOptions = {}) {
    this.#entry = o.entry ?? ENTRY;
    this.#workerData = o.workerData;
    this.#deadlineMs = o.deadlineMs ?? GUARD_DEADLINE_MS;
    this.#queueMs = o.queueMs ?? QUEUE_MS;
    this.#queueMax = o.queueMax ?? QUEUE_MAX;
    this.#startMs = o.startMs ?? START_MS;
    this.#stuckMax = o.stuckMax ?? STUCK_MAX;
    this.#now = o.now ?? (() => performance.now());
  }

  /** The workers past their deadline that have not exited yet. */
  get stuck(): number {
    return this.#stuck.size;
  }

  /**
   * Closes the worker for a graceful exit (module docs; #615), for good: no worker is started
   * again, what waits and the current job are denied, and the live thread (loading or running)
   * is told to terminate, counted stuck until it exits.
   */
  close(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#denyQueue(DENIED);
    const t = this.#thread;
    if (t === undefined) return;
    this.#thread = undefined;
    this.#stuck.add(t.w);
    clearTimeout(t.startTimer);
    t.settle(false);
    const c = this.#current;
    this.#current = undefined;
    if (c !== undefined) this.#answer(c, DENIED);
    void t.w.terminate().catch(() => undefined);
    t.w.unref();
  }

  /** Starts the worker now, so a job does not wait for it to load; true once it has loaded. */
  prewarm(): Promise<boolean> {
    if (this.#closed || this.#stuck.size >= this.#stuckMax) return Promise.resolve(false);
    try {
      return this.#spawn().loaded;
    } catch {
      return Promise.resolve(false);
    }
  }

  /**
   * Answers `job`: in the worker, or in-process on a test's `PathEnv` (module docs). Never rejects.
   * Denied at once when the queue is full; a `signal` aborted while it waits takes it out (denied).
   */
  run(job: PathJob, platform?: NodeJS.Platform | PathEnv, signal?: AbortSignal): Promise<PathAnswer> {
    if (typeof platform === "object") return Promise.resolve(runPathJob(job, platform));
    if (this.#closed || signal?.aborted === true) return Promise.resolve(DENIED);
    if (this.#queue.length >= this.#queueMax) return Promise.resolve(LATE);
    return new Promise((resolve) => {
      const asked = this.#now();
      const a: Asked = { job, resolve, asked, deadline: asked + this.#queueMs, loading: false, done: false };
      this.#arm(a);
      this.#queue.push(a);
      signal?.addEventListener("abort", () => this.#withdraw(a), { once: true });
      this.#pump();
    });
  }

  /** `a`'s caller gave up: still waiting, it leaves the queue (denied); sent, it runs out. */
  #withdraw(a: Asked): void {
    const i = this.#queue.indexOf(a);
    if (i < 0) return;
    this.#queue.splice(i, 1);
    this.#answer(a, DENIED);
  }

  /** (Re)starts `a`'s timer at its deadline. */
  #arm(a: Asked): void {
    clearTimeout(a.timer);
    a.timer = setTimeout(() => this.#late(a), Math.max(0, a.deadline - this.#now()));
  }

  /** The queued jobs wait for `t` to load: on a cold start the start bound holds for them; else their queue bound stands (module docs). */
  #loading(t: Thread): void {
    // A job already past its own deadline is denied, never revived by a replacement's start.
    const now = this.#now();
    for (const a of this.#queue.filter((x) => !x.loading && now >= x.deadline)) {
      this.#queue.splice(this.#queue.indexOf(a), 1);
      this.#answer(a, LATE);
    }
    if (this.#warm) return;
    for (const a of this.#queue) {
      if (a.loading) continue;
      a.loading = true;
      a.deadline = Math.max(a.deadline, t.spawned + this.#startMs);
      this.#arm(a);
    }
  }

  /** The first worker is ready: each job that waited for it gets its queue bound, from the later of its ask and now. */
  #loaded(): void {
    const now = this.#now();
    for (const a of this.#queue) {
      if (!a.loading) continue;
      a.loading = false;
      a.deadline = Math.max(a.asked, now) + this.#queueMs;
      this.#arm(a);
    }
  }

  #answer(a: Asked, answer: PathAnswer): void {
    if (a.done) return;
    a.done = true;
    clearTimeout(a.timer);
    a.resolve(answer);
  }

  #denyQueue(answer: PathAnswer): void {
    for (const a of this.#queue.splice(0)) this.#answer(a, answer);
  }

  /** `a`'s deadline timer: running, its worker is stuck; still waiting, it is denied. */
  #late(a: Asked): void {
    if (a.done) return;
    if (a === this.#current) return this.#abandon(this.#thread!, true);
    const i = this.#queue.indexOf(a);
    if (i >= 0) this.#queue.splice(i, 1);
    this.#answer(a, LATE);
  }

  #spawn(): Thread {
    if (this.#thread !== undefined) return this.#thread;
    if (!this.#reported) {
      this.#reported = true;
      // At exit: the stuck workers, an in-flight job, and a worker still loading (it may be blocked too).
      stuckSource(
        () => this.#stuck.size + (this.#current === undefined ? 0 : 1) + (this.#thread !== undefined && !this.#thread.ready ? 1 : 0),
        () => this.close(),
      );
    }
    const w = new Worker(this.#entry, { name: "path-worker", workerData: this.#workerData, env: {} });
    let settle!: (ok: boolean) => void;
    const loaded = new Promise<boolean>((r) => (settle = r));
    const startTimer = setTimeout(() => {
      if (this.#thread === t && !t.ready) this.#abandon(t, false);
    }, this.#startMs);
    startTimer.unref();
    const t: Thread = { w, ready: false, loaded, settle, startTimer, spawned: this.#now() };
    this.#thread = t;
    w.on("message", (m: { readonly ready?: true; readonly id?: number; readonly answer?: PathAnswer }) => {
      if (this.#thread !== t) return;
      if (m.ready === true) {
        // A ready past the start bound is a stuck load, whatever its timer has done.
        if (this.#now() > t.spawned + this.#startMs) return this.#abandon(t, false);
        t.ready = true;
        clearTimeout(startTimer);
        this.#warm = true;
        settle(true);
        this.#loaded();
        return this.#pump();
      }
      const c = this.#current;
      if (c === undefined || m.id !== c.id) return;
      this.#current = undefined;
      // Past its deadline the answer is refused, whether or not the timer has run yet.
      this.#answer(c, this.#now() > c.deadline ? LATE : (m.answer ?? DENIED));
      this.#pump();
    });
    w.on("error", (e) => {
      if (this.#thread === t) process.stderr.write(`finisherd: warning: the path worker failed: ${String(e)}\n`);
      this.#gone(t);
    });
    w.once("exit", () => this.#gone(t));
    // After the listeners (a `message` listener refs the worker again): a job's timer holds the loop, never the worker.
    w.unref();
    return t;
  }

  /** `t` failed or exited: a stuck one frees its slot; the live one denies its job (and, unloaded, what waits). */
  #gone(t: Thread): void {
    this.#stuck.delete(t.w);
    clearTimeout(t.startTimer);
    t.settle(false);
    if (t === this.#thread) {
      this.#thread = undefined;
      const c = this.#current;
      this.#current = undefined;
      if (c !== undefined) this.#answer(c, DENIED);
      // One that never loaded denies what waits for it (no restart loop); the next job tries again.
      if (!t.ready) this.#denyQueue(DENIED);
    }
    this.#pump();
  }

  /** `t` is stuck (a job past its deadline, or a load that did not finish in time): denied, terminated, replaced (module docs). */
  #abandon(t: Thread, running: boolean): void {
    if (t !== this.#thread) return;
    this.#thread = undefined;
    this.#stuck.add(t.w);
    clearTimeout(t.startTimer);
    t.settle(false);
    const c = this.#current;
    this.#current = undefined;
    if (c !== undefined) this.#answer(c, LATE);
    if (!running) this.#denyQueue(LATE);
    void t.w.terminate().catch(() => undefined);
    // `terminate()` holds the loop while the thread has not stopped: let go of it again.
    t.w.unref();
    // After a stuck job the replacement loads now; after a stuck load, only when a job asks.
    if (running && this.#stuck.size < this.#stuckMax) void this.prewarm();
    this.#pump();
  }

  #pump(): void {
    if (this.#current !== undefined) return;
    if (this.#stuck.size >= this.#stuckMax) return this.#denyQueue(LATE);
    if (this.#queue.length === 0) return;
    let t: Thread;
    try {
      t = this.#spawn();
    } catch {
      return this.#denyQueue(DENIED);
    }
    if (!t.ready) return this.#loading(t);
    const a = this.#queue.shift()!;
    const now = this.#now();
    if (now >= a.deadline) {
      this.#answer(a, LATE);
      return this.#pump();
    }
    // Sent: its run bound counts from now (module docs).
    a.deadline = now + this.#deadlineMs;
    this.#arm(a);
    a.id = this.#next++;
    try {
      t.w.postMessage({ id: a.id, job: a.job });
    } catch {
      // Not plain data (a function in an input): never judged, denied.
      this.#answer(a, DENIED);
      return this.#pump();
    }
    this.#current = a;
  }
}

let shared: PathWorker | undefined;
/** This finisherd's path worker (module docs), made on first use. */
export function pathWorker(): PathWorker {
  return (shared ??= new PathWorker());
}
