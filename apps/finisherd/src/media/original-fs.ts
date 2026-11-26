// The shared limiter for file-system calls on users' originals (#218, readiness audit NODE-10).
// An original lies wherever the user keeps media: a NAS, an SMB share, a FUSE mount. A call on one
// that stops answering holds a libuv pool thread until the mount answers, and Node's file I/O,
// crypto, zlib and `dns.lookup` share that pool; NODE-3's larger pool only raises the ceiling.
// Every such call in finisherd (a `realpath`, `lstat`, `open`, a native probe, hash or staging of
// the file) runs through `ORIGINAL_FS`:
//
// - **A budget**: at most `budget` calls at once (default half the pool, `budgetFor`), counting a
//   stuck one until it returns, so originals never take more than that share of the pool and
//   crypto, zlib, `dns.lookup` and the server's own files keep the rest. A call asked while the
//   budget is spent waits in a queue, at most its deadline, then fails `MEDIA_BUSY {reason: "busy"}`.
// - **A deadline per call**, from when it starts (`META_DEADLINE_MS` a metadata call,
//   `READ_DEADLINE_MS` a whole-file read, `PROBE_DEADLINE_MS` a probe): past it the caller fails
//   `MEDIA_BUSY {reason: "stalled", path, mount}` at once. The native call cannot be cancelled, so
//   it keeps its place in the budget (its thread is taken) until it returns.
// - **Stuck mounts**: a call past its deadline marks its mount stuck (`mounts.ts` `mountOf`, the
//   agent path worker's rule, #530: a UNC share or a drive other than the system drive, its root;
//   elsewhere the longest mount point of the host's table, never one folding to `/`; else the path
//   itself). Every later call at or under a stuck mount,
//   and every queued one, fails `MEDIA_BUSY {reason: "stalled"}` at once, so a dead mount costs
//   the calls that reached it first, not one per file on it, while other mounts run as before.
//   When every stuck call under it has returned, the mount is forgotten (it answers again).
//
// - **Scrubbed for clients**: `path` and `mount` are host paths (#212). The server log gets both
//   (`setLog`: a mount stuck and answering again); a caller that hides an original's path from
//   its client hides `mount` the same way (`proxy.ts` `scrubPath`).
//
// fin-probe's parse permits (`gate.rs`) let go of a holder stalled past `PERMIT_HOLD`; a probe's
// deadline here is that plus the permit wait, so a probe that waited for a permit is never taken
// for a stuck one.
import type { FinError } from "@finisher/contracts";
import { lstat, realpath, stat } from "node:fs/promises";
import { finError } from "../errors.ts";
import { hostMountPoints, mountOf, type PlatformSep, under } from "../mounts.ts";

/** A metadata call's deadline (`realpath`, `lstat`, `stat`, `open`): a healthy share answers in ms. */
export const META_DEADLINE_MS = 10_000;
/** A whole-file read's deadline (a hash or a staging, at most a check's 16 MiB): a slow share's pace. */
export const READ_DEADLINE_MS = 30_000;
/** A native probe's deadline: fin-probe's `PERMIT_WAIT` (30 s) plus `PERMIT_HOLD` (15 s). */
export const PROBE_DEADLINE_MS = 45_000;

/** The calls on originals at once: half of libuv's pool (`UV_THREADPOOL_SIZE`, default 4), at least 1. */
export function budgetFor(env: Record<string, string | undefined> = process.env): number {
  const size = Number(env.UV_THREADPOOL_SIZE);
  return Math.max(1, Math.floor((Number.isInteger(size) && size > 0 ? size : 4) / 2));
}

/** What a call does, which sets its deadline: a metadata call, a whole-file read, a native probe. */
export type CallKind = "meta" | "read" | "probe";

const DEADLINES: Readonly<Record<CallKind, number>> = { meta: META_DEADLINE_MS, read: READ_DEADLINE_MS, probe: PROBE_DEADLINE_MS };

export interface OriginalFsOptions {
  readonly budget?: number;
  /** Each kind's deadline (tests); default `META_DEADLINE_MS`, `READ_DEADLINE_MS`, `PROBE_DEADLINE_MS`. */
  readonly deadlines?: Partial<Record<CallKind, number>>;
  readonly platform?: NodeJS.Platform;
  /** The host's mount points (tests); default its table (`mounts.ts` `hostMountPoints`). */
  readonly mounts?: () => readonly string[] | undefined;
  /** The system drive on Windows (tests); default `%SystemDrive%`. */
  readonly systemDrive?: string;
  /** The server log (also `setLog`). */
  readonly log?: (message: string) => void;
}

export interface CallOptions<T = unknown> {
  /** Sets the deadline (default `meta`). */
  readonly kind?: CallKind;
  /** Past it the call is stuck (default its kind's); also the longest wait for a place in the budget. */
  readonly deadlineMs?: number;
  /** What to do with an answer that comes after the deadline (an opened handle: close it). */
  readonly discard?: (v: T) => unknown;
}

/** A stuck mount: the calls past their deadline under it that have not returned. */
export interface StuckMount {
  readonly mount: string;
  readonly calls: number;
}

interface Queued {
  readonly path: string;
  readonly start: () => void;
  readonly fail: (e: FinError) => void;
}

export class OriginalFs {
  readonly budget: number;
  readonly #platform: NodeJS.Platform;
  readonly #deadlines: Readonly<Record<CallKind, number>>;
  readonly #mounts: () => readonly string[] | undefined;
  readonly #sep: PlatformSep;
  readonly #systemDrive: string | undefined;
  #log: (message: string) => void;
  #running = 0;
  readonly #queue: Queued[] = [];
  readonly #stuck = new Map<string, number>();

  constructor(o: OriginalFsOptions = {}) {
    this.budget = o.budget ?? budgetFor();
    this.#platform = o.platform ?? process.platform;
    this.#deadlines = { ...DEADLINES, ...o.deadlines };
    this.#mounts = o.mounts ?? (() => hostMountPoints(this.#platform));
    this.#sep = { platform: this.#platform, path: { sep: this.#platform === "win32" ? "\\" : "/" } };
    this.#systemDrive = o.systemDrive;
    this.#log = o.log ?? (() => undefined);
  }

  /** Where a mount stuck, and answering again, are logged (the server log: `media/wiring.ts`). */
  setLog(log: (message: string) => void): void {
    this.#log = log;
  }

  /** `f`, a call on the original at `path`, under the budget, its deadline and the stuck mounts (module docs). */
  call<T>(path: string, f: () => Promise<T>, o: CallOptions<T> = {}): Promise<T> {
    const deadlineMs = o.deadlineMs ?? this.#deadlines[o.kind ?? "meta"];
    const stuckAt = this.#stuckUnder(path);
    if (stuckAt !== undefined) return Promise.reject(stalled(path, stuckAt, "a call under it is stuck"));
    return new Promise<T>((resolve, reject) => {
      const start = () => this.#run(path, f, deadlineMs, o.discard, resolve, reject);
      if (this.#running < this.budget) return start();
      let timer: NodeJS.Timeout | undefined;
      const q: Queued = {
        path,
        start: () => (clearTimeout(timer), start()),
        fail: (e) => (clearTimeout(timer), reject(e)),
      };
      timer = setTimeout(() => {
        const i = this.#queue.indexOf(q);
        if (i >= 0) this.#queue.splice(i, 1);
        reject(busy(path, deadlineMs, this.budget));
      }, deadlineMs);
      timer.unref?.();
      this.#queue.push(q);
    });
  }

  realpath(path: string, o?: Pick<CallOptions, "kind" | "deadlineMs">): Promise<string> {
    return this.call(path, () => realpath(path), o);
  }
  lstat(path: string, o?: Pick<CallOptions, "kind" | "deadlineMs">): ReturnType<typeof lstat> {
    return this.call(path, () => lstat(path), o);
  }
  stat(path: string, o?: Pick<CallOptions, "kind" | "deadlineMs">): ReturnType<typeof stat> {
    return this.call(path, () => stat(path), o);
  }

  /** The stuck mounts now (diagnostics, tests). */
  stuck(): StuckMount[] {
    return [...this.#stuck].map(([mount, calls]) => ({ mount, calls }));
  }
  /** The calls holding a place in the budget now, stuck ones included. */
  get running(): number {
    return this.#running;
  }

  #run<T>(path: string, f: () => Promise<T>, deadlineMs: number, discard: ((v: T) => unknown) | undefined, resolve: (v: T) => void, reject: (e: unknown) => void): void {
    this.#running++;
    let late: string | undefined;
    const timer = setTimeout(() => {
      late = this.mountOf(path);
      const n = (this.#stuck.get(late) ?? 0) + 1;
      this.#stuck.set(late, n);
      this.#say(`originals: ${JSON.stringify(path)} did not answer in ${deadlineMs} ms; its mount ${JSON.stringify(late)} is stuck (${n} call${n === 1 ? "" : "s"})`);
      reject(stalled(path, late, `no answer in ${deadlineMs} ms`));
      this.#failQueuedUnder(late);
    }, deadlineMs);
    timer.unref?.();
    const done = () => {
      clearTimeout(timer);
      this.#running--;
      if (late !== undefined) {
        const n = (this.#stuck.get(late) ?? 1) - 1;
        if (n > 0) this.#stuck.set(late, n);
        else {
          this.#stuck.delete(late);
          this.#say(`originals: the mount ${JSON.stringify(late)} answers again`);
        }
      }
      this.#next();
    };
    let p: Promise<T>;
    try {
      p = f();
    } catch (e) {
      p = Promise.reject(e);
    }
    p.then(
      (v) => {
        done();
        if (late === undefined) resolve(v);
        else void Promise.resolve().then(() => discard?.(v)).catch(() => undefined);
      },
      (e: unknown) => (done(), late === undefined && reject(e)),
    );
  }

  #next(): void {
    while (this.#running < this.budget && this.#queue.length > 0) {
      const q = this.#queue.shift()!;
      const at = this.#stuckUnder(q.path);
      if (at === undefined) q.start();
      else q.fail(stalled(q.path, at, "a call under it is stuck"));
    }
  }

  #failQueuedUnder(mount: string): void {
    for (let i = this.#queue.length - 1; i >= 0; i--) {
      const q = this.#queue[i]!;
      if (!this.#under(q.path, mount)) continue;
      this.#queue.splice(i, 1);
      q.fail(stalled(q.path, mount, "a call under it is stuck"));
    }
  }

  #stuckUnder(path: string): string | undefined {
    for (const m of this.#stuck.keys()) if (this.#under(path, m)) return m;
    return undefined;
  }

  #under(p: string, place: string): boolean {
    return under(p, place, this.#sep);
  }

  #say(message: string): void {
    try {
      this.#log(message);
    } catch {
      // The answer never depends on the log.
    }
  }

  /** The mount `path` lies on (module docs; `mounts.ts` `mountOf`); never throws. */
  mountOf(path: string): string {
    let mounts: readonly string[] | undefined;
    try {
      mounts = this.#platform === "win32" ? undefined : this.#mounts();
    } catch {
      mounts = undefined;
    }
    return this.#systemDrive === undefined ? mountOf(path, this.#platform, mounts) : mountOf(path, this.#platform, mounts, this.#systemDrive);
  }
}

const FIX = "try again in a moment; if it keeps happening, a media volume may be stalled (check network shares and removable drives)";

function stalled(path: string, mount: string, why: string): FinError {
  return finError("MEDIA_BUSY", `the volume holding the file is not answering: ${why}`, { reason: "stalled", path, mount }, FIX);
}

function busy(path: string, waitedMs: number, budget: number): FinError {
  return finError("MEDIA_BUSY", `the server is reading other media files: no place freed in ${waitedMs / 1000} s`, { reason: "busy", path, waitedMs, budget }, FIX);
}

/** Whether `e` is the limiter's (or fin-probe's permit) refusal: a stalled or busy volume, retryable, never "missing". */
export function isBusy(e: unknown): boolean {
  return (e as { code?: unknown } | null)?.code === "MEDIA_BUSY";
}

/** The process's one limiter (module docs). */
export const ORIGINAL_FS = new OriginalFs();
