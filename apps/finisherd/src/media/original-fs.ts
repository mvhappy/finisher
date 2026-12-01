// The shared limiter for file-system calls on users' paths (#218, readiness audit NODE-10). An
// original lies wherever the user keeps media: a NAS, an SMB share, a FUSE mount. A call on one
// that stops answering holds a libuv pool thread until the mount answers, and Node's file I/O,
// crypto, zlib and `dns.lookup` share that pool; NODE-3's larger pool only raises the ceiling.
// Every such call in finisherd (a `realpath`, `lstat`, `open` and its reads, a native probe, hash
// or staging of the file, a destination's checks) runs through `ORIGINAL_FS`:
//
// - **A budget**: at most `budget` calls at once (default half the pool, `budgetFor`), counting a
//   stuck one until it returns, so originals never take more than that share of the pool and
//   crypto, zlib, `dns.lookup` and the server's own files keep the rest.
// - **Lanes**: a call's lane is the mount it is at or under (`mounts.ts` `mountOf`, the agent path
//   worker's rule, #530: a UNC share or a drive other than the system drive, its root; elsewhere
//   the longest mount point of the host's table, never one folding to `/`; a call on a mount point
//   itself is that mount's), else the root file system (or the system drive). One lane holds at most `perMount` places (default half the budget), so one dead
//   mount never takes every place; calls over several originals whose paths only the callee knows
//   (`mark: false`: a native engine call) share one lane of `anonymous` places (default a quarter).
//   A call whose lane, or the budget, is full waits in a queue (no head-of-line blocking across
//   lanes); while every place of its lane, or of the budget, is held by a stuck call it fails
//   `MEDIA_BUSY {reason: "busy"}` at once, as do the calls waiting then.
// - **One deadline per call, from when it is asked** (`META_DEADLINE_MS` a metadata call,
//   `READ_DEADLINE_MS` a whole-file read, `readDeadlineFor` a long one, `PROBE_DEADLINE_MS` a
//   probe, `BATCH_DEADLINE_MS` a native call over many originals): its wait for a place and its
//   run share it. Past it the caller fails `MEDIA_BUSY` at once (`busy` while it waited, `stalled`
//   while it ran). The native call cannot be cancelled, so it keeps its place until it returns.
//   Each caller's bound against its own client's timeout: a request held by `fin` (`asset.probe`'s
//   45 s probe, within its held wait) answers before `fin` gives up; `asset.relink` keeps its
//   stat and read within 25 s (`legacy-relink.ts`, `fin`'s 30 s call); asset and font URLs copy
//   within 25 s (the preview client's 30 s call); a metadata call is 10 s. Not so: the 120 s of a
//   native call over many originals (render facts in an export's preflight, a render's or a
//   matte's inputs, a job's input binding): a preflight on a dead share can outlast a 30 s `fin`
//   call, which then reports its own `SERVER_TIMEOUT` (jobs' prepares have no client waiting).
// - **Stuck places**: a call still running a whole deadline after it *started* (so a long wait for
//   a place never marks a live mount) marks its place stuck (`placeOf`): a call on a mount point
//   marks that mount; any other marks the folder holding it (on every mount: a link may lead
//   anywhere, a project folder linked onto a share, a junction on a data drive), or the file itself
//   where that folder is too broad (a root, a top-level folder, a mount point, the user's home or
//   above it). A wholly dead mount is bounded by its lane: once its `perMount` places are stuck,
//   its calls fail at once. A root is never marked.
//   Every later call at or under a stuck place, and every queued one, fails
//   `MEDIA_BUSY {reason: "stalled"}` at once, so a dead mount costs the calls that reached it first,
//   not one per file on it, while other mounts run as before. When every stuck call under it has
//   returned, the place is forgotten (it answers again). An anonymous call marks nothing.
// - **Scrubbed for clients**: `path` and `mount` are host paths (#212). The server log gets both
//   (`setLog`: a place stuck and answering again); a caller hides them from its client
//   (`forClient`, `proxy.ts` `scrubPath`).
//
// fin-probe's parse permits (`gate.rs`) let go of a holder stalled past `PERMIT_HOLD`; a probe's
// deadline here is that plus the permit wait, so a probe that waited for a permit is never taken
// for a stuck one.
import type { FinError } from "@finisher/contracts";
import { lstat, realpath, stat } from "node:fs/promises";
import { homedir } from "node:os";
import { posix, win32 } from "node:path";
import { finError, finErrorRaw } from "../errors.ts";
import { foldFor, hostMountPoints, mountOf, type PlatformSep, under, winForm } from "../mounts.ts";

/** A metadata call's deadline (`realpath`, `lstat`, `stat`, `open`): a healthy share answers in ms. */
export const META_DEADLINE_MS = 10_000;
/** A whole-file read's deadline (a hash or a staging, at most a check's 16 MiB): a slow share's pace. */
export const READ_DEADLINE_MS = 30_000;
/** A native probe's deadline: fin-probe's `PERMIT_WAIT` (30 s) plus `PERMIT_HOLD` (15 s). */
export const PROBE_DEADLINE_MS = 45_000;
/** A native call over many originals' headers (render facts, a job's inputs bound): a long timeline's, on a slow share. */
export const BATCH_DEADLINE_MS = 120_000;
/** The slowest read a live share is granted (bytes a second): `readDeadlineFor`. */
export const MIN_READ_RATE = 1024 * 1024;

/** A read of `bytes` bytes: `READ_DEADLINE_MS`, plus a second per `MIN_READ_RATE` (64 MiB: 94 s). */
export const readDeadlineFor = (bytes: number | bigint): number => READ_DEADLINE_MS + Math.ceil((Number(bytes) / MIN_READ_RATE) * 1000);

/** The calls on originals at once: half of libuv's pool (`UV_THREADPOOL_SIZE`, default 4), at least 1. */
export function budgetFor(env: Record<string, string | undefined> = process.env): number {
  const size = Number(env.UV_THREADPOOL_SIZE);
  return Math.max(1, Math.floor((Number.isInteger(size) && size > 0 ? size : 4) / 2));
}

/**
 * What a call does, which sets its deadline: `meta` a metadata call, `read` a whole-file read,
 * `probe` a native probe, `batch` a native call over many originals (render facts, a job's inputs).
 */
export type CallKind = "meta" | "read" | "probe" | "batch";

const DEADLINES: Readonly<Record<CallKind, number>> = { meta: META_DEADLINE_MS, read: READ_DEADLINE_MS, probe: PROBE_DEADLINE_MS, batch: BATCH_DEADLINE_MS };

export interface OriginalFsOptions {
  readonly budget?: number;
  /** The places one lane (a mount, the root file system) may hold (default half the budget, at least 1). */
  readonly perMount?: number;
  /** The places the anonymous lane (`mark: false`) may hold (default a quarter of the budget, at least 1). */
  readonly anonymous?: number;
  /** Each kind's deadline (tests); default `META_DEADLINE_MS`, `READ_DEADLINE_MS`, `PROBE_DEADLINE_MS`, `BATCH_DEADLINE_MS`. */
  readonly deadlines?: Partial<Record<CallKind, number>>;
  readonly platform?: NodeJS.Platform;
  /** The host's mount points (tests); default its table (`mounts.ts` `hostMountPoints`, read at most once a second). */
  readonly mounts?: () => readonly string[] | undefined;
  /** The system drive on Windows (tests); default `%SystemDrive%`. */
  readonly systemDrive?: string;
  /** The user's home (tests); default `os.homedir()`: no folder at or above it is marked. */
  readonly home?: string;
  /** The server log (also `setLog`). */
  readonly log?: (message: string) => void;
  /** The deadlines' clock and timers (tests move them by hand); default the wall clock and `setTimeout`. */
  readonly timers?: DeadlineTimers;
}

/** The clock and timers the deadlines run on. */
export interface DeadlineTimers {
  now(): number;
  /** Runs `f` once `ms` have passed (never keeping the process alive); the result cancels it. */
  after(ms: number, f: () => void): () => void;
}

const realTimers: DeadlineTimers = {
  now: () => Date.now(),
  after: (ms, f) => {
    const t = setTimeout(f, ms);
    t.unref?.();
    return () => clearTimeout(t);
  },
};

export interface CallOptions<T = unknown> {
  /** Sets the deadline (default `meta`): `meta`, `read`, `probe` or `batch` (`CallKind`). */
  readonly kind?: CallKind;
  /** The deadline from asking (default its kind's): the wait for a place and the run share it. */
  readonly deadlineMs?: number;
  /** What to do with an answer that comes after the caller was refused (an opened handle: close it). */
  readonly discard?: (v: T) => unknown;
  /**
   * `false`: a call over several originals whose paths only the callee knows (a native engine
   * call: render facts, a job's inputs). It takes a place in the anonymous lane and has a
   * deadline, but marks nothing (no place is known) and its refusals name no path: its `path` is
   * a label for the log.
   */
  readonly mark?: false;
}

/** A stuck place: the calls past their deadline under it that have not returned. */
export interface StuckMount {
  readonly mount: string;
  readonly calls: number;
}

/** The anonymous lane's key (no path is this). */
const ANON = "\0anonymous";
/** How long a read of the mount table serves (ms). */
const TABLE_MS = 1000;

interface Lane {
  running: number;
  stuck: number;
}

interface Queued {
  readonly path: string;
  readonly anon: boolean;
  readonly lane: string;
  readonly start: () => void;
  readonly fail: (e: FinError) => void;
}

export class OriginalFs {
  readonly budget: number;
  readonly perMount: number;
  readonly anonymous: number;
  readonly #platform: NodeJS.Platform;
  readonly #deadlines: Readonly<Record<CallKind, number>>;
  #mounts: () => readonly string[] | undefined;
  readonly #defaultMounts: () => readonly string[] | undefined;
  #table: { readonly at: number; readonly v: readonly string[] | undefined } | undefined;
  readonly #sep: PlatformSep;
  readonly #systemDrive: string | undefined;
  readonly #home: string;
  #log: (message: string) => void;
  readonly #timers: DeadlineTimers;
  #running = 0;
  /** The calls past a whole deadline that have not returned (each holds its place). */
  #stuckCalls = 0;
  readonly #lanes = new Map<string, Lane>();
  readonly #queue: Queued[] = [];
  readonly #stuck = new Map<string, number>();

  constructor(o: OriginalFsOptions = {}) {
    this.budget = o.budget ?? budgetFor();
    this.perMount = Math.min(this.budget, o.perMount ?? Math.max(1, Math.floor(this.budget / 2)));
    this.anonymous = Math.min(this.budget, o.anonymous ?? Math.max(1, Math.floor(this.budget / 4)));
    this.#platform = o.platform ?? process.platform;
    this.#deadlines = { ...DEADLINES, ...o.deadlines };
    this.#defaultMounts = o.mounts ?? (() => hostMountPoints(this.#platform));
    this.#mounts = this.#defaultMounts;
    this.#sep = { platform: this.#platform, path: { sep: this.#platform === "win32" ? "\\" : "/" } };
    this.#systemDrive = o.systemDrive;
    this.#home = o.home ?? homeOrNone();
    this.#log = o.log ?? (() => undefined);
    this.#timers = o.timers ?? realTimers;
  }

  /** Where a place stuck, and answering again, are logged (the server log: `media/wiring.ts`). */
  setLog(log: (message: string) => void): void {
    this.#log = log;
  }

  /** The mount table lanes and stuck places are taken under (tests: one of their own); `undefined`: back to the default. */
  setMounts(mounts: (() => readonly string[] | undefined) | undefined): void {
    this.#mounts = mounts ?? this.#defaultMounts;
    this.#table = undefined;
  }

  /** `f`, a call on the original at `path`, under the budget, its lane, its deadline and the stuck places (module docs). */
  call<T>(path: string, f: () => Promise<T>, o: CallOptions<T> = {}): Promise<T> {
    const deadlineMs = o.deadlineMs ?? this.#deadlines[o.kind ?? "meta"];
    const anon = o.mark === false;
    const named = anon ? undefined : path;
    const stuckAt = anon ? undefined : this.#stuckUnder(path);
    if (stuckAt !== undefined) return Promise.reject(stalled(path, stuckAt, "a call under it is stuck", 0));
    const lane = anon ? ANON : this.#laneOf(path);
    const asked = this.#timers.now();
    return new Promise<T>((resolve, reject) => {
      const start = () => this.#run(path, anon, lane, f, deadlineMs, asked, o.discard, resolve, reject);
      if (this.#free(lane)) return start();
      if (this.#allStuck(lane)) return reject(busy(named, 0, this.budget));
      let cancel = () => undefined as void;
      const q: Queued = {
        path,
        anon,
        lane,
        start: () => (cancel(), start()),
        fail: (e) => (cancel(), reject(withWait(e, this.#timers.now() - asked))),
      };
      cancel = this.#timers.after(deadlineMs, () => {
        const i = this.#queue.indexOf(q);
        if (i >= 0) this.#queue.splice(i, 1);
        reject(busy(named, deadlineMs, this.budget));
      });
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

  /** The stuck places now (diagnostics, tests). */
  stuck(): StuckMount[] {
    return [...this.#stuck].map(([mount, calls]) => ({ mount, calls }));
  }
  /** The calls holding a place in the budget now, stuck ones included. */
  get running(): number {
    return this.#running;
  }
  /** The places `path`'s lane holds now (the anonymous lane's with `mark: false`; tests). */
  lane(path: string, o: Pick<CallOptions, "mark"> = {}): { readonly key: string; readonly running: number; readonly stuck: number } {
    const key = o.mark === false ? ANON : this.#laneOf(path);
    const l = this.#lanes.get(key);
    return { key, running: l?.running ?? 0, stuck: l?.stuck ?? 0 };
  }

  #capOf(lane: string): number {
    return lane === ANON ? this.anonymous : this.perMount;
  }
  #free(lane: string): boolean {
    return this.#running < this.budget && (this.#lanes.get(lane)?.running ?? 0) < this.#capOf(lane);
  }
  /** Every place of `lane`, or of the budget, is held by a stuck call: waiting is no use. */
  #allStuck(lane: string): boolean {
    return this.#stuckCalls >= this.budget || (this.#lanes.get(lane)?.stuck ?? 0) >= this.#capOf(lane);
  }

  #run<T>(path: string, anon: boolean, laneKey: string, f: () => Promise<T>, deadlineMs: number, asked: number, discard: ((v: T) => unknown) | undefined, resolve: (v: T) => void, reject: (e: unknown) => void): void {
    this.#running++;
    let lane = this.#lanes.get(laneKey);
    if (lane === undefined) this.#lanes.set(laneKey, (lane = { running: 0, stuck: 0 }));
    lane.running++;
    const held = lane;
    let refused = false;
    /** Held a whole deadline after its start (stuck), and the place that marked (none for an anonymous call). */
    let stuck = false;
    let marked: string | undefined;
    const started = this.#timers.now();
    /** Taken as stuck: a whole deadline after the start (module docs). */
    const markStuck = () => {
      if (stuck) return;
      cancelStuck();
      held.stuck++;
      this.#stuckCalls++;
      stuck = true;
      let failed: (q: Queued) => boolean;
      let place = "";
      if (anon) {
        this.#say(`originals: ${path} did not answer in ${deadlineMs} ms; its place stays taken until it does`);
        failed = () => false;
      } else if (this.#isRoot(this.placeOf(path))) {
        // A root is never marked (every path is under it): the lane's cap bounds what waits there.
        this.#say(`originals: ${JSON.stringify(path)} did not answer in ${deadlineMs} ms; its place stays taken until it does`);
        failed = () => false;
      } else {
        place = this.placeOf(path);
        marked = place;
        const n = (this.#stuck.get(place) ?? 0) + 1;
        this.#stuck.set(place, n);
        this.#say(`originals: ${JSON.stringify(path)} did not answer in ${deadlineMs} ms; ${JSON.stringify(place)} is stuck (${n} call${n === 1 ? "" : "s"})`);
        failed = (q) => !q.anon && this.#under(q.path, place);
      }
      for (const q of [...this.#queue]) {
        if (failed(q)) this.#drop(q, stalled(q.path, place, "a call under it is stuck", 0));
        else if (this.#allStuck(q.lane)) this.#drop(q, busy(q.anon ? undefined : q.path, 0, this.budget));
      }
    };
    // The caller's deadline counts from its ask: a call that ran it whole is stuck now, one that
    // waited for its place first is taken as stuck only a whole deadline after its start.
    const cancelCaller = this.#timers.after(Math.max(0, deadlineMs - (started - asked)), () => {
      refused = true;
      if (this.#timers.now() - started >= deadlineMs - 1) markStuck();
      reject(anon ? stalledAnon(deadlineMs) : stalled(path, this.placeOf(path), `no answer in ${deadlineMs} ms`, deadlineMs));
    });
    const cancelStuck = this.#timers.after(deadlineMs, markStuck);
    const done = () => {
      cancelCaller();
      cancelStuck();
      this.#running--;
      held.running--;
      if (stuck) {
        held.stuck--;
        this.#stuckCalls--;
        if (marked === undefined) this.#say(`originals: ${path} answered after its deadline`);
        else {
          const n = (this.#stuck.get(marked) ?? 1) - 1;
          if (n > 0) this.#stuck.set(marked, n);
          else {
            this.#stuck.delete(marked);
            this.#say(`originals: ${JSON.stringify(marked)} answers again`);
          }
        }
      }
      if (held.running === 0) this.#lanes.delete(laneKey);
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
        if (!refused) resolve(v);
        else void Promise.resolve().then(() => discard?.(v)).catch(() => undefined);
      },
      (e: unknown) => {
        done();
        if (!refused) reject(e);
      },
    );
  }

  #drop(q: Queued, e: FinError): void {
    const i = this.#queue.indexOf(q);
    if (i >= 0) this.#queue.splice(i, 1);
    q.fail(e);
  }

  /** Starts what waits, in order, where its lane and the budget have room (no head-of-line blocking across lanes). */
  #next(): void {
    for (const q of [...this.#queue]) {
      if (this.#running >= this.budget) return;
      const at = q.anon ? undefined : this.#stuckUnder(q.path);
      if (at !== undefined) this.#drop(q, stalled(q.path, at, "a call under it is stuck", 0));
      else if (this.#free(q.lane)) {
        this.#queue.splice(this.#queue.indexOf(q), 1);
        q.start();
      }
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

  #table_(): readonly string[] | undefined {
    if (this.#platform === "win32") return undefined;
    const now = Date.now();
    if (this.#table !== undefined && now - this.#table.at < TABLE_MS) return this.#table.v;
    let v: readonly string[] | undefined;
    try {
      v = this.#mounts();
    } catch {
      v = undefined;
    }
    this.#table = { at: now, v };
    return v;
  }

  /** The mount `path` lies on by the shared rule (`mounts.ts` `mountOf`; the path itself when none); never throws. */
  mountOf(path: string): string {
    const mounts = this.#table_();
    return this.#systemDrive === undefined ? mountOf(path, this.#platform, mounts) : mountOf(path, this.#platform, mounts, this.#systemDrive);
  }

  /** The mount `path` is at or under (a table's mount point, a UNC share or a drive other than the system drive), or none: the root file system or the system drive. */
  #mountAt(path: string): string | undefined {
    if (this.#platform === "win32") {
      const root = win32.parse(winForm(path)).root;
      // A share's root in one spelling (`\\server\share\`), whether the path ends at it or goes on.
      // Case-folded, as `under()` compares: `\\SRV\Share\` and `\\srv\share\` are one lane.
      if (root.startsWith("\\\\")) return (root.endsWith("\\") ? root : `${root}\\`).toLowerCase();
      const system = (this.#systemDrive ?? process.env.SystemDrive ?? "C:").slice(0, 2).toLowerCase();
      return /^[A-Za-z]:/.test(root) && root.slice(0, 2).toLowerCase() !== system ? root.toLowerCase() : undefined;
    }
    const m = this.mountOf(path);
    if (m !== path) return m;
    // `mountOf` keeps the place itself when no mount holds it, and when it is a mount point.
    const fold = foldFor(this.#platform);
    const f = fold(path);
    return f !== "/" && (this.#table_() ?? []).some((t) => fold(t) === f) ? m : undefined;
  }

  /** The root `path` lies under (`/`, or its drive's or share's root). */
  #rootOf(path: string): string {
    return this.#platform === "win32" ? win32.parse(winForm(path)).root || "\\" : "/";
  }

  #isRoot(place: string): boolean {
    const p = this.#platform === "win32" ? win32 : posix;
    const plain = this.#platform === "win32" ? winForm(place) : place;
    return p.parse(plain).root === plain;
  }

  /** `path`'s lane: the mount it is at or under, else the root file system (or the system drive's root). */
  #laneOf(path: string): string {
    return this.#mountAt(path) ?? this.#rootOf(path);
  }

  /** What a stuck call on `path` marks (module docs, "Stuck places"). */
  placeOf(path: string): string {
    const p = this.#platform === "win32" ? win32 : posix;
    const fold = foldFor(this.#platform);
    const plain = this.#platform === "win32" ? winForm(path) : path;
    const mount = this.#mountAt(path);
    // A call on a mount point marks that mount, never its parent (which holds every other mount).
    if (mount !== undefined && fold(winFormIf(this.#platform, mount)).replace(/[\\/]+$/, "") === fold(plain).replace(/[\\/]+$/, "")) return mount;
    const dir = p.dirname(plain);
    if (dir === plain || this.#tooBroad(dir, mount)) return plain;
    return dir;
  }

  /** A folder too broad to mark for one file: a root, a top-level folder, a mount point, the user's home or above it. */
  #tooBroad(dir: string, mount: string | undefined): boolean {
    const p = this.#platform === "win32" ? win32 : posix;
    const fold = foldFor(this.#platform);
    const f = fold(dir).replace(/[\\/]+$/, "");
    const root = p.parse(dir).root;
    if (dir === root || p.dirname(dir) === root) return true;
    // Folded too: darwin's `/System/Volumes/Data/opt` is the top-level `/opt`.
    const froot = p.parse(f).root;
    if (f === froot || f === "" || p.dirname(f) === froot) return true;
    if (mount !== undefined && fold(winFormIf(this.#platform, mount)).replace(/[\\/]+$/, "") === f) return true;
    if ((this.#table_() ?? []).some((t) => fold(t).replace(/[\\/]+$/, "") === f)) return true;
    return this.#home !== "" && this.#under(this.#home, dir);
  }
}

/** The server's home, or none: `os.homedir()` throws when HOME is unset and the uid has no passwd entry (a bare container). */
function homeOrNone(): string {
  try {
    return homedir();
  } catch {
    return "";
  }
}

/** `p` in its plain Windows form on Windows (`mounts.ts` `winForm`), as it is elsewhere. */
const winFormIf = (platform: NodeJS.Platform, p: string): string => (platform === "win32" ? winForm(p) : p);

const FIX = "try again in a moment; if it keeps happening, a media volume may be stalled (check network shares and removable drives)";

function stalled(path: string, mount: string, why: string, waitedMs: number): FinError {
  return finError("MEDIA_BUSY", `the volume holding the file is not answering: ${why}`, { reason: "stalled", path, mount, waitedMs }, FIX);
}

/** A queued call's refusal, with the time it waited. */
function withWait(e: FinError, waitedMs: number): FinError {
  return finError("MEDIA_BUSY", e.message, { ...(e.details as Record<string, unknown>), waitedMs }, e.fix);
}

/** An anonymous call's refusal at its deadline (`mark: false`): no path, no mount. */
function stalledAnon(waitedMs: number): FinError {
  return finError("MEDIA_BUSY", `a volume holding the originals is not answering: no answer in ${waitedMs} ms`, { reason: "stalled", waitedMs }, FIX);
}

function busy(path: string | undefined, waitedMs: number, budget: number): FinError {
  const why = waitedMs === 0 ? "every place is held by a call on a stalled volume" : `no place freed in ${waitedMs / 1000} s`;
  return finError("MEDIA_BUSY", `the server is reading other media files: ${why}`, { reason: "busy", ...(path === undefined ? {} : { path }), waitedMs, budget }, FIX);
}

/** Whether `e` is the limiter's (or fin-probe's permit) refusal: a stalled or busy volume, retryable, never "missing". */
export function isBusy(e: unknown): boolean {
  return (e as { code?: unknown } | null)?.code === "MEDIA_BUSY";
}

/** The limiter's refusal `e` for a client (#212): its `path` and `mount` left out, everything else kept; any other error as it is. */
export function forClient(e: unknown): unknown {
  if (!isBusy(e)) return e;
  const f = e as FinError;
  const d = (typeof f.details === "object" && f.details !== null ? f.details : {}) as Record<string, unknown>;
  const { path: _path, mount: _mount, ...rest } = d;
  const hide = (v: string) => [d.path, d.mount].reduce<string>((out, x) => (typeof x === "string" && x !== "" ? out.split(x).join("<path>") : out), v);
  return finErrorRaw("MEDIA_BUSY", hide(f.message), rest, f.fix === undefined ? undefined : hide(f.fix));
}

/** The process's one limiter (module docs). */
export const ORIGINAL_FS = new OriginalFs();
