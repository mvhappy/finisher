// The path worker (#288; spec agent §8.6.4): the CLI-home guard, its `inventoryWritable` folder and
// the plan/Q3a write check (`path-job.ts`) run in one long-lived worker thread per finisherd, never
// on the event loop, so a request path on a dead mount (an NFS server gone) cannot block finisherd.
//
// - **One job at a time**, in order; its deadline (`GUARD_DEADLINE_MS`) runs from when it is
//   posted to a loaded worker (a worker's start, its module loading, is not counted). `sandbox.ts`
//   prewarms it when a session with a CLI home opens, and a replacement loads at once.
// - **Fail closed at the deadline**: the job is answered `DENIED` (the guard's `unresolvable`, the
//   write outside), the worker is told to `terminate()` (not awaited: a thread in a syscall that
//   never returns cannot stop) and counted stuck, and the next job gets a fresh worker. A slow but
//   alive home is denied rather than allowed slowly. A worker that fails or exits denies its job.
// - **The stuck cap**: while `STUCK_MAX` stuck workers have not exited, no worker is started and
//   every job is denied at once; once one exits, jobs are run again.
// - **Shutdown**: a worker is `unref()`ed once loaded (only a job waiting for it to load holds the
//   loop, as a running job's deadline timer does), so an idle or stuck one never keeps finisherd's
//   loop alive. That is not enough for a stuck one: Node joins every worker thread when the process
//   exits (`process.exit` included), and a thread blocked in a syscall never joins. So while any
//   worker is stuck, the process's `exit` event ends it with `SIGKILL` (its own pid), after a line
//   on stderr: the exit status is then the signal's, not the code finisherd chose, and the `exit`
//   listeners registered after this one do not run.
// - **In-process**: a job on a test's virtual file system (a `PathEnv` object, which cannot be
//   cloned to a thread) runs synchronously on the caller's thread, exactly as before.
import { Worker } from "node:worker_threads";
import type { PathEnv } from "./cli-kernel.ts";
import { DENIED, type PathAnswer, type PathJob, runPathJob } from "./path-job.ts";

/**
 * How long a path job may run (ms). A healthy guard over a full inventory (`SCAN_BUDGET`, 50,000
 * entries) and a search scan takes far longer than a single probe's 100 ms (`path-probe.ts`), so
 * the bound is wide; past it the home is treated as dead (module docs).
 */
export const GUARD_DEADLINE_MS = 1000;
/** The stuck workers (past their deadline, not yet exited) at which every job is denied at once. */
export const STUCK_MAX = 3;

const ENTRY = new URL("./path-worker-thread.ts", import.meta.url);

export interface PathWorkerOptions {
  /** The thread's entry (tests); default `path-worker-thread.ts`. */
  readonly entry?: URL;
  /** Passed to each thread (tests). */
  readonly workerData?: unknown;
  readonly deadlineMs?: number;
  readonly stuckMax?: number;
}

interface Queued {
  readonly job: PathJob;
  readonly resolve: (a: PathAnswer) => void;
}

/** Stuck workers in this process, for the exit handler (module docs). */
let stuckInProcess = 0;
let exitHooked = false;
function hookExit(): void {
  if (exitHooked) return;
  exitHooked = true;
  process.on("exit", () => {
    if (stuckInProcess === 0) return;
    process.stderr.write(`finisherd: ${stuckInProcess} path worker(s) are stuck in the file system (a mount that does not answer?); exiting by SIGKILL\n`);
    process.kill(process.pid, "SIGKILL");
  });
}

/** The client of the path worker (module docs). */
export class PathWorker {
  readonly #entry: URL;
  readonly #workerData: unknown;
  readonly #deadlineMs: number;
  readonly #stuckMax: number;
  #worker: Worker | undefined;
  #ready = false;
  readonly #queue: Queued[] = [];
  #current: { readonly q: Queued; readonly id: number; readonly timer: ReturnType<typeof setTimeout> } | undefined;
  readonly #stuck = new Set<Worker>();
  #next = 1;

  constructor(o: PathWorkerOptions = {}) {
    this.#entry = o.entry ?? ENTRY;
    this.#workerData = o.workerData;
    this.#deadlineMs = o.deadlineMs ?? GUARD_DEADLINE_MS;
    this.#stuckMax = o.stuckMax ?? STUCK_MAX;
  }

  /** The workers past their deadline that have not exited yet. */
  get stuck(): number {
    return this.#stuck.size;
  }

  /** Starts the worker now, so the first job does not wait for it to load. */
  prewarm(): void {
    if (this.#stuck.size < this.#stuckMax) this.#spawn();
  }

  /** Answers `job`: in the worker, or in-process on a test's `PathEnv` (module docs). Never rejects. */
  run(job: PathJob, platform?: NodeJS.Platform | PathEnv): Promise<PathAnswer> {
    if (typeof platform === "object") return Promise.resolve(runPathJob(job, platform));
    return new Promise((resolve) => {
      this.#queue.push({ job, resolve });
      this.#pump();
    });
  }

  #spawn(): Worker {
    if (this.#worker !== undefined) return this.#worker;
    const w = new Worker(this.#entry, { name: "path-worker", workerData: this.#workerData });
    this.#worker = w;
    this.#ready = false;
    w.on("message", (m: { readonly ready?: true; readonly id?: number; readonly answer?: PathAnswer }) => {
      if (w !== this.#worker) return;
      if (m.ready === true) {
        this.#ready = true;
        w.unref();
        return this.#pump();
      }
      const c = this.#current;
      if (c === undefined || m.id !== c.id) return;
      clearTimeout(c.timer);
      this.#current = undefined;
      c.q.resolve(m.answer ?? DENIED);
      this.#pump();
    });
    w.on("error", (e) => {
      if (w === this.#worker) process.stderr.write(`finisherd: warning: the path worker failed: ${String(e)}\n`);
      this.#gone(w);
    });
    w.once("exit", () => this.#gone(w));
    // After the listeners: a `message` listener refs the worker again.
    w.unref();
    return w;
  }

  /** `w` failed or exited: a stuck one frees its slot; the live one denies its job and is replaced on the next. */
  #gone(w: Worker): void {
    if (this.#stuck.delete(w)) stuckInProcess--;
    if (w === this.#worker) {
      const loaded = this.#ready;
      this.#worker = undefined;
      this.#ready = false;
      const c = this.#current;
      this.#current = undefined;
      if (c !== undefined) {
        clearTimeout(c.timer);
        c.q.resolve(DENIED);
      }
      // One that never loaded denies what waits for it (no restart loop); the next job tries again.
      if (!loaded) for (const q of this.#queue.splice(0)) q.resolve(DENIED);
    }
    this.#pump();
  }

  #expire(id: number): void {
    const c = this.#current;
    const w = this.#worker;
    if (c === undefined || c.id !== id || w === undefined) return;
    this.#current = undefined;
    this.#worker = undefined;
    this.#ready = false;
    this.#stuck.add(w);
    stuckInProcess++;
    hookExit();
    c.q.resolve(DENIED);
    void w.terminate().catch(() => undefined);
    // `terminate()` holds the loop while the thread has not stopped: let go of it again.
    w.unref();
    // The replacement loads now, so the next job does not wait for it.
    if (this.#stuck.size < this.#stuckMax) this.#spawn();
    this.#pump();
  }

  #pump(): void {
    if (this.#current !== undefined) return;
    if (this.#stuck.size >= this.#stuckMax) {
      for (const q of this.#queue.splice(0)) q.resolve(DENIED);
      return;
    }
    if (this.#queue.length === 0) return;
    let w: Worker;
    try {
      w = this.#spawn();
    } catch {
      for (const q of this.#queue.splice(0)) q.resolve(DENIED);
      return;
    }
    // A job waiting for the worker to load holds the loop, as its deadline's timer does after.
    if (!this.#ready) return void w.ref();
    const q = this.#queue.shift()!;
    const id = this.#next++;
    try {
      w.postMessage({ id, job: q.job });
    } catch {
      // Not plain data (a function in an input): never judged, denied.
      q.resolve(DENIED);
      return this.#pump();
    }
    this.#current = { q, id, timer: setTimeout(() => this.#expire(id), this.#deadlineMs) };
  }
}

let shared: PathWorker | undefined;
/** This finisherd's path worker (module docs), made on first use. */
export function pathWorker(): PathWorker {
  return (shared ??= new PathWorker());
}
