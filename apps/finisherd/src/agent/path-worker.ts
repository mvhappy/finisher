// The path worker (#288, #530; spec agent §8.6.4): the CLI-home guard, its `inventoryWritable`
// folder, the plan/Q3a write check (`path-job.ts`) and the path rules' resolution of a request's
// own paths (`path-spell.ts`) run in long-lived worker threads, never on the event loop, so a
// request path on a dead mount (an NFS server gone) cannot block finisherd.
//
// - **A small pool** (#530): at most `POOL_MAX` threads run jobs at once, each one job at a time,
//   on a monotonic clock, under two bounds (#576). A thread is started when a job waits and none
//   is free (one loading at a time); an extra one idle for `IDLE_MS` is let go. So a job stuck on
//   a dead mount holds one thread, never the jobs behind it (no head-of-line blocking).
//   A job's **run** (`GUARD_DEADLINE_MS`) counts from when it is sent to a thread, so a burst of
//   parallel checks (Claude Code runs Read/Glob/Grep side by side) is not denied for its wait
//   behind healthy ones. Its **wait in the queue** (`QUEUE_MS`) counts from when it was asked,
//   fixed: a replacement thread never restarts it, so a slow but alive home (each job cut at its
//   run bound, its thread replaced) cannot stretch a burst's tail (#576 review). Only on a cold
//   start (no thread has been ready yet) does the start bound (`START_MS`) hold while the job
//   waits for the load, and its queue bound then counts from the later of its ask and the ready.
//   A job past either bound is denied, and a reply that arrives past the run's is refused,
//   whatever the timer has done. `permissions.ts` prewarms a thread when it is built and
//   `sandbox.ts` when a session with a CLI home opens (`prewarm`).
// - **The queue holds at most `QUEUE_MAX` jobs**: a job asked when it is full is denied at once. A
//   job whose caller gives up (its `signal`: a decision interrupted with its turn) leaves the queue.
// - **Fail closed at either bound**: the job is answered `LATE` (the guard's `unresolvable`, the
//   write outside, a spelling with no answer; as `DENIED`, which a failure answers:
//   `permissions.ts` tells them apart, review I2). One that was running marks its thread stuck:
//   it is told to `terminate()` (not awaited: a thread in a syscall that never returns cannot
//   stop). A slow but alive home is denied rather than allowed slowly. A thread that fails or
//   exits denies its job; one that has not loaded within `START_MS` counts as stuck too, denies
//   what waits for it when no other thread is ready, and is terminated.
// - **Stuck places** (#530, #289 F3): a stuck thread is stuck on a place, the path of the call it
//   is in (`path-worker-serve.ts`: each thread publishes it in a shared buffer), taken as its
//   mount (`mountOf`: on Windows its drive or UNC share; elsewhere its mount point from the
//   host's table, except the root file system, where the path itself). Every job sent while it is
//   stuck avoids that place: a call at or under it fails at once and the job is
//   answered `LATE`, so a dead mount costs the threads that reached it first and every later
//   request on it is denied at once, while requests on other mounts are decided as before; a
//   request's spelling whose workspace or paths, as written, lie under one is answered so before
//   any thread takes it (`touchedBy`). A place is forgotten when its thread exits (the call returned).
// - **The stuck cap**: while `STUCK_MAX` stuck threads have not exited, no thread is started and
//   every job is denied at once (a bound on the threads a host can lose); once one exits, jobs
//   are run again.
// - **Shutdown**: a thread never holds the loop (`unref()`); a job does, by its deadline's timer.
//   Node's exit waits for every thread, so an in-flight job (it may be blocked in a syscall), a
//   thread still loading and every stuck thread are reported to the exit guard (`exit-guard.ts`),
//   which then ends the process by `SIGKILL` instead of hanging. A graceful exit closes the
//   worker first (`close`, through the guard's `quiesce`, #615): no thread starts again, what
//   waits and the running jobs are denied, and every live thread is told to `terminate()`; a
//   healthy one exits at once and counts no longer.
// - **A cold start can wait** up to `START_MS` (10 s) for a decision: the price of answering one
//   that arrives while the first thread loads rather than denying it; the prewarms make it rare.
//   A burst can wait up to `QUEUE_MS` (10 s) behind the jobs ahead, then run up to
//   `GUARD_DEADLINE_MS`: the price of answering it, not denying.
// - **What crosses** (`path-job.ts`): the request's paths only, never its content; each thread gets
//   an empty environment (`env: {}`): the job reads none.
// - **In-process**: a job on a test's virtual file system (a `PathEnv` object, which cannot be
//   cloned to a thread) runs synchronously on the caller's thread, exactly as before.
import { Worker } from "node:worker_threads";
import type { PathEnv } from "./cli-kernel.ts";
import { stuckSource } from "./exit-guard.ts";
import { DENIED, LATE, type PathAnswer, type PathJob, runPathJob, touchedBy } from "./path-job.ts";
import { type JobMessage, placeOf, type Reply, TRACE_BYTES } from "./path-worker-serve.ts";
import { mountOf, under } from "../mounts.ts";
import { hostEnv } from "./cli-kernel.ts";
import { pathForPlatform } from "./platform-path.ts";

/**
 * How long a path job may run in a thread (ms), from when it is sent; its wait is bounded apart
 * (`QUEUE_MS`). A healthy guard over a full inventory (`SCAN_BUDGET`, 50,000 entries) and a search
 * scan takes far longer than a single path's resolution, so the bound is wide; past it the home
 * or the mount is treated as dead.
 */
export const GUARD_DEADLINE_MS = 1000;
/**
 * How long a path job may wait in the queue for the jobs ahead of it (ms; #576). The start bound's
 * 10 s, the longest wait for a decision already accepted (a cold start, module docs): it covers a
 * burst of about ten checks that each take the full run bound, or thirty at the 300 ms a busy home
 * measured, and a dead home cannot stretch it, since each job ahead is cut at its own run bound and
 * at `STUCK_MAX` stuck threads every waiting job is denied at once.
 */
export const QUEUE_MS = 10_000;
/** The most jobs waiting in the queue; one more is denied at once (the observe hooks queue's figure, spec agent §9). */
export const QUEUE_MAX = 256;
/** How long a thread may take to load (ms); a job waiting for the load is bounded by it instead of its deadline. */
export const START_MS = 10_000;
/** The stuck threads (past their deadline, not yet exited) at which every job is denied at once. */
export const STUCK_MAX = 8;
/** The threads that run jobs at once (#530): a job stuck on a dead mount holds one, not the queue. */
export const POOL_MAX = 4;
/** How long a thread beyond the first may stay idle before it is let go (ms). */
export const IDLE_MS = 30_000;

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
  /** How long a thread may take to load before it counts as stuck (`START_MS`). */
  readonly startMs?: number;
  readonly stuckMax?: number;
  /** The threads that run jobs at once (`POOL_MAX`). */
  readonly poolMax?: number;
  /** The monotonic clock deadlines are read on (ms; tests); default `performance.now`. */
  readonly now?: () => number;
  /** The mount points a stuck place is taken under (tests); default this host's table (`mountsOf`). */
  readonly mounts?: (platform: NodeJS.Platform) => readonly string[] | undefined;
}

interface Asked {
  readonly job: PathJob;
  readonly resolve: (a: PathAnswer) => void;
  /** On `now`: when it was asked. */
  readonly asked: number;
  /** On `now`: past it the job is denied (queued: its queue bound, or the start bound while it waits for a load; sent: its run bound; module docs). */
  deadline: number;
  /** Its run bound (ms): the worker's `deadlineMs`, or the caller's own (`run`). */
  readonly runMs: number;
  /** Waiting for a thread to load. */
  loading: boolean;
  timer?: ReturnType<typeof setTimeout>;
  id?: number;
  /** The thread running it. */
  thread?: Thread;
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
  /** Where it publishes the path of the call it is in (`path-worker-serve.ts`). */
  readonly trace: SharedArrayBuffer;
  current?: Asked | undefined;
  idleTimer?: ReturnType<typeof setTimeout>;
}

/** A stuck thread (module docs, "Stuck places"): the job's platform, its trace, and the mount it is stuck on once known. */
interface Stuck {
  readonly platform: NodeJS.Platform;
  readonly trace?: SharedArrayBuffer;
  mount?: string;
}

/** This host's mount points as `platform` sees them (`cli-kernel.ts` `PathEnv.mounts`); undefined where there is no table. */
function mountsOf(platform: NodeJS.Platform): readonly string[] | undefined {
  try {
    return hostEnv(platform).mounts?.();
  } catch {
    return undefined;
  }
}

/** The client of the path worker's threads (module docs). */
export class PathWorker {
  readonly #entry: URL;
  readonly #workerData: unknown;
  readonly #deadlineMs: number;
  readonly #queueMs: number;
  readonly #queueMax: number;
  readonly #startMs: number;
  readonly #stuckMax: number;
  readonly #poolMax: number;
  readonly #now: () => number;
  readonly #mounts: (platform: NodeJS.Platform) => readonly string[] | undefined;
  /** The live threads (loading or ready), oldest first. */
  readonly #threads: Thread[] = [];
  readonly #queue: Asked[] = [];
  /** The stuck threads and the mount each is stuck on, once known (module docs). */
  readonly #stuck = new Map<Worker, Stuck>();
  #next = 1;
  #reported = false;
  /** A thread has been ready: no later load extends a queued job's bound (module docs). */
  #warm = false;
  /** Closed for a graceful exit (`close`): no thread is started again. */
  #closed = false;

  constructor(o: PathWorkerOptions = {}) {
    this.#entry = o.entry ?? ENTRY;
    this.#workerData = o.workerData;
    this.#deadlineMs = o.deadlineMs ?? GUARD_DEADLINE_MS;
    this.#queueMs = o.queueMs ?? QUEUE_MS;
    this.#queueMax = o.queueMax ?? QUEUE_MAX;
    this.#startMs = o.startMs ?? START_MS;
    this.#stuckMax = o.stuckMax ?? STUCK_MAX;
    this.#poolMax = Math.max(1, o.poolMax ?? POOL_MAX);
    this.#now = o.now ?? (() => performance.now());
    this.#mounts = o.mounts ?? mountsOf;
  }

  /** The threads past their deadline that have not exited yet. */
  get stuck(): number {
    return this.#stuck.size;
  }

  /** The places stuck threads are stuck on (module docs). */
  get places(): readonly string[] {
    const out = new Set<string>();
    for (const s of this.#stuck.values()) {
      // Read live until known: a thread caught between two calls may be blocked in the next.
      if (s.mount === undefined && s.trace !== undefined) {
        const place = placeOf(s.trace);
        if (place !== undefined) s.mount = mountOf(place, s.platform, this.#mounts(s.platform));
      }
      if (s.mount !== undefined) out.add(s.mount);
    }
    return [...out];
  }

  /**
   * Closes the worker for a graceful exit (module docs; #615), for good: no thread is started
   * again, what waits and the running jobs are denied, and every live thread (loading or
   * running) is told to terminate, counted stuck until it exits.
   */
  close(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#denyQueue(DENIED);
    for (const t of this.#threads.splice(0)) {
      this.#stuck.set(t.w, { platform: process.platform });
      this.#release(t);
      const c = t.current;
      t.current = undefined;
      if (c !== undefined) this.#answer(c, DENIED);
    }
  }

  /** Starts a thread now when none is live, so a job does not wait for it to load; true once one has loaded. */
  prewarm(): Promise<boolean> {
    if (this.#closed || this.#stuck.size >= this.#stuckMax) return Promise.resolve(false);
    try {
      return (this.#threads.find((t) => t.ready) ?? this.#threads[0] ?? this.#spawn()).loaded;
    } catch {
      return Promise.resolve(false);
    }
  }

  /**
   * Answers `job`: in a thread, or in-process on a test's `PathEnv` (module docs). Never rejects.
   * Denied at once when the queue is full; a `signal` aborted while it waits takes it out (denied).
   * `runMs` replaces the run bound for this job (a check that walks more than a decision's).
   */
  run(job: PathJob, platform?: NodeJS.Platform | PathEnv, signal?: AbortSignal, runMs?: number): Promise<PathAnswer> {
    if (typeof platform === "object") return Promise.resolve(runPathJob(job, platform));
    if (this.#closed || signal?.aborted === true) return Promise.resolve(DENIED);
    if (this.#queue.length >= this.#queueMax || this.#onStuck(job)) return Promise.resolve(LATE);
    return new Promise((resolve) => {
      const asked = this.#now();
      const a: Asked = { job, resolve, asked, deadline: asked + this.#queueMs, runMs: runMs ?? this.#deadlineMs, loading: false, done: false };
      this.#arm(a);
      this.#queue.push(a);
      signal?.addEventListener("abort", () => this.#withdraw(a), { once: true });
      this.#pump();
    });
  }

  /** Whether `job` reaches a stuck place first, as written (`touchedBy`; module docs, "Stuck places"). */
  #onStuck(job: PathJob): boolean {
    const places = this.places;
    if (places.length === 0) return false;
    const env = { platform: job.platform, path: pathForPlatform(job.platform) };
    return touchedBy(job).some((p) => places.some((place) => under(p, place, env)));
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

  /** The first thread is ready: each job that waited for it gets its queue bound, from the later of its ask and now. */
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

  /** `a`'s deadline timer: running, its thread is stuck; still waiting, it is denied. */
  #late(a: Asked): void {
    if (a.done) return;
    if (a.thread !== undefined && a.thread.current === a) return this.#abandon(a.thread, true);
    const i = this.#queue.indexOf(a);
    if (i >= 0) this.#queue.splice(i, 1);
    this.#answer(a, LATE);
  }

  #spawn(): Thread {
    if (!this.#reported) {
      this.#reported = true;
      // At exit: the stuck threads, the jobs in flight, and the threads still loading (they may be blocked too).
      stuckSource(() => this.#stuck.size + this.#threads.filter((t) => t.current !== undefined || !t.ready).length, () => this.close());
    }
    const w = new Worker(this.#entry, { name: "path-worker", workerData: this.#workerData, env: {} });
    let settle!: (ok: boolean) => void;
    const loaded = new Promise<boolean>((r) => (settle = r));
    const startTimer = setTimeout(() => {
      if (this.#threads.includes(t) && !t.ready) this.#abandon(t, false);
    }, this.#startMs);
    startTimer.unref();
    const t: Thread = { w, ready: false, loaded, settle, startTimer, spawned: this.#now(), trace: new SharedArrayBuffer(TRACE_BYTES) };
    this.#threads.push(t);
    w.on("message", (m: { readonly ready?: true } & Partial<Reply>) => {
      if (!this.#threads.includes(t)) return;
      if (m.ready === true) {
        // A ready past the start bound is a stuck load, whatever its timer has done.
        if (this.#now() > t.spawned + this.#startMs) return this.#abandon(t, false);
        t.ready = true;
        clearTimeout(startTimer);
        settle(true);
        if (!this.#warm) {
          this.#warm = true;
          this.#loaded();
        }
        return this.#pump();
      }
      const c = t.current;
      if (c === undefined || m.id !== c.id) return;
      t.current = undefined;
      // Past its deadline the answer is refused, whether or not the timer has run yet; one that
      // reached a stuck place is late (module docs).
      this.#answer(c, this.#now() > c.deadline || m.avoided === true ? LATE : (m.answer ?? DENIED));
      this.#pump();
    });
    w.on("error", (e) => {
      if (this.#threads.includes(t)) process.stderr.write(`finisherd: warning: the path worker failed: ${String(e)}\n`);
      this.#gone(t);
    });
    w.once("exit", () => this.#gone(t));
    // After the listeners (a `message` listener refs the worker again): a job's timer holds the loop, never the thread.
    w.unref();
    return t;
  }

  /** Takes `t` out of the pool, told to terminate. */
  #release(t: Thread): void {
    const i = this.#threads.indexOf(t);
    if (i >= 0) this.#threads.splice(i, 1);
    clearTimeout(t.startTimer);
    clearTimeout(t.idleTimer);
    t.settle(false);
    void t.w.terminate().catch(() => undefined);
    // `terminate()` holds the loop while the thread has not stopped: let go of it again.
    t.w.unref();
  }

  /** `t` failed or exited: a stuck one frees its slot and its place; a live one denies its job (and, unloaded with none other ready, what waits). */
  #gone(t: Thread): void {
    this.#stuck.delete(t.w);
    clearTimeout(t.startTimer);
    clearTimeout(t.idleTimer);
    t.settle(false);
    const i = this.#threads.indexOf(t);
    if (i >= 0) {
      this.#threads.splice(i, 1);
      const c = t.current;
      t.current = undefined;
      if (c !== undefined) this.#answer(c, DENIED);
      // One that never loaded denies what waits for it (no restart loop); the next job tries again.
      if (!t.ready && !this.#threads.some((x) => x.ready)) this.#denyQueue(DENIED);
    }
    this.#pump();
  }

  /** `t` is stuck (a job past its deadline, or a load that did not finish in time): denied, terminated, replaced (module docs). */
  #abandon(t: Thread, running: boolean): void {
    if (!this.#threads.includes(t)) return;
    // The call it is in, read now and (until known) at each later look (module docs, "Stuck places").
    this.#stuck.set(t.w, running ? { platform: t.current?.job.platform ?? process.platform, trace: t.trace } : { platform: process.platform });
    void this.places;
    this.#release(t);
    const c = t.current;
    t.current = undefined;
    if (c !== undefined) this.#answer(c, LATE);
    if (!running && !this.#threads.some((x) => x.ready)) this.#denyQueue(LATE);
    // After a stuck job a replacement loads now when none is left; after a stuck load, only when a job asks.
    if (running && this.#threads.length === 0 && this.#stuck.size < this.#stuckMax) void this.prewarm();
    this.#pump();
  }

  /** An idle thread beyond the first is let go after `IDLE_MS` (module docs). */
  #idle(t: Thread): void {
    clearTimeout(t.idleTimer);
    if (this.#threads[0] === t) return;
    t.idleTimer = setTimeout(() => {
      if (t.current === undefined && this.#threads.includes(t) && this.#threads[0] !== t) this.#release(t);
    }, IDLE_MS);
    t.idleTimer.unref();
  }

  #pump(): void {
    if (this.#stuck.size >= this.#stuckMax) return this.#denyQueue(LATE);
    while (this.#queue.length > 0) {
      const t = this.#threads.find((x) => x.ready && x.current === undefined);
      if (t === undefined) return this.#grow();
      const a = this.#queue.shift()!;
      const now = this.#now();
      if (now >= a.deadline) {
        this.#answer(a, LATE);
        continue;
      }
      this.#send(t, a, now);
    }
    for (const t of this.#threads) if (t.ready && t.current === undefined) this.#idle(t);
  }

  /** No thread is free for the queue: one more loads when the pool has room (one at a time). */
  #grow(): void {
    let t = this.#threads.find((x) => !x.ready);
    if (t === undefined && this.#threads.length < this.#poolMax) {
      try {
        t = this.#spawn();
      } catch {
        if (!this.#threads.some((x) => x.ready)) this.#denyQueue(DENIED);
        return;
      }
    }
    if (t !== undefined) this.#loading(t);
  }

  #send(t: Thread, a: Asked, now: number): void {
    clearTimeout(t.idleTimer);
    // Sent: its run bound counts from now (module docs).
    a.deadline = now + a.runMs;
    this.#arm(a);
    a.id = this.#next++;
    const m: JobMessage = { id: a.id, job: a.job, avoid: this.places, trace: t.trace };
    try {
      t.w.postMessage(m);
    } catch {
      // Not plain data (a function in an input): never judged, denied.
      this.#answer(a, DENIED);
      return;
    }
    a.thread = t;
    t.current = a;
  }
}

let shared: PathWorker | undefined;
/** This finisherd's path worker (module docs), made on first use. */
export function pathWorker(): PathWorker {
  return (shared ??= new PathWorker());
}

/**
 * Closes this process's path worker (`close`), and the next use makes a new one: for a server run
 * in a test's own process, stopped as a spawned one would exit (test/support/agent-server.ts).
 */
export function resetPathWorker(): void {
  shared?.close();
  shared = undefined;
}
