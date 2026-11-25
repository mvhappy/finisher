// The path worker's thread side (#288, #530; `path-worker.ts` module docs): runs each path job
// (`path-job.ts`) on the thread's own event loop and answers it, on a file system that
//
// - **publishes where it is** (`trace`): each call's path is written to a shared buffer while the
//   call runs, so a thread stuck in a call that never returns (a dead mount) tells the main
//   thread the place it is stuck on (`placeOf`), with no message (it cannot send one); a
//   sequence number around each write lets the reader refuse a torn read. The main thread takes
//   the place's mount (`mountOf`) as what the other threads avoid;
// - **avoids the stuck places** (`avoid`): a call on a path at or under a place where another
//   thread is stuck fails at once instead of joining it, and the job is answered `avoided` (late,
//   fail closed), so one dead mount costs at most the threads that reached it first.
//
// Protocol: `{ ready: true }` once loaded; then `{ id, job, avoid, trace }` in, `{ id, answer,
// avoided? }` out. A test's entry may serve on another file system (`envFor`).
import { posix, win32 } from "node:path";
import { foldFor, hostEnv, type PathEnv } from "./cli-kernel.ts";
import { type PathAnswer, type PathJob, runPathJob } from "./path-job.ts";

/** The trace buffer's size: an `Int32` sequence (odd while a write is under way), an `Int32` length (0: no call), then the path's UTF-8 bytes. */
export const TRACE_BYTES = 8 + 4 * 4096;

export interface JobMessage {
  readonly id: number;
  readonly job: PathJob;
  /** The places a thread is stuck on now (`path-worker.ts`). */
  readonly avoid?: readonly string[];
  readonly trace?: SharedArrayBuffer;
}
export interface Reply {
  readonly id: number;
  readonly answer: PathAnswer;
  /** The job reached a stuck place (module docs): late, whatever its answer. */
  readonly avoided?: true;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** The place the thread owning `trace` is in a call on, if any (module docs): undefined between calls, or while a write tears every read. */
export function placeOf(trace: SharedArrayBuffer): string | undefined {
  const head = new Int32Array(trace, 0, 2);
  for (let i = 0; i < 3; i++) {
    const seq = Atomics.load(head, 0);
    if (seq % 2 !== 0) continue;
    const n = Atomics.load(head, 1);
    const bytes = n > 0 && n <= TRACE_BYTES - 8 ? new Uint8Array(trace, 8, n).slice() : undefined;
    if (Atomics.load(head, 0) !== seq) continue;
    return bytes === undefined ? undefined : decoder.decode(bytes);
  }
  return undefined;
}

/**
 * The mount a stuck place lies on (#530 review), which the other threads then avoid, so one dead
 * mount costs one thread, not one per file on it: on Windows the place's root (a drive, or a UNC
 * share `\\server\share\`); elsewhere the longest mount point of `mounts` holding it (Linux's
 * `/proc/self/mountinfo`, darwin's table where finisherd has one), except the file system's root
 * `/`, where (as with no table) the place itself is kept: a call slow on the root file system
 * never makes every path late.
 */
export function mountOf(place: string, platform: NodeJS.Platform, mounts: readonly string[] | undefined): string {
  if (platform === "win32") return win32.parse(place).root || place;
  const env = { platform, path: posix };
  let best: string | undefined;
  for (const m of mounts ?? []) if (m !== "/" && under(place, m, env) && (best === undefined || m.length > best.length)) best = m;
  return best ?? place;
}

/** Whether `p` is `place` or under it, as `platform` folds names. */
export function under(p: string, place: string, env: Pick<PathEnv, "platform" | "path">): boolean {
  const fold = foldFor(env.platform);
  const a = fold(p);
  const b = fold(place);
  return a === b || a.startsWith(b.endsWith(env.path.sep) ? b : b + env.path.sep);
}

class AvoidedError extends Error {
  readonly code = "EAVOIDED";
}

/** `base`, traced and avoiding (module docs); `begin` sets a job's buffer and places, `end` says whether it avoided one. */
function traced(base: PathEnv) {
  let head: Int32Array | undefined;
  let bytes: Uint8Array | undefined;
  let avoid: readonly string[] = [];
  let avoided = false;
  const enter = (p: string) => {
    if (avoid.some((place) => under(p, place, base))) {
      avoided = true;
      throw new AvoidedError(`a path worker is stuck under ${p}`);
    }
    if (head === undefined || bytes === undefined) return;
    Atomics.add(head, 0, 1);
    const { read, written } = encoder.encodeInto(p, bytes);
    Atomics.store(head, 1, read === p.length ? written : 0);
    Atomics.add(head, 0, 1);
  };
  const leave = () => {
    if (head === undefined) return;
    Atomics.add(head, 0, 1);
    Atomics.store(head, 1, 0);
    Atomics.add(head, 0, 1);
  };
  const call =
    <T>(f: (p: string) => T) =>
    (p: string): T => {
      enter(p);
      try {
        return f(p);
      } finally {
        leave();
      }
    };
  const env: PathEnv = {
    platform: base.platform,
    path: base.path,
    get mounts() {
      return base.mounts;
    },
    realpath: call((p) => base.realpath(p)),
    lstat: call((p) => base.lstat(p)),
    readlink: call((p) => base.readlink(p)),
    fileId: call((p) => base.fileId(p)),
    readdir: (p) => {
      const entries = call((x) => base.readdir(x))(p);
      if (entries === null) return null;
      return (function* () {
        const it = entries[Symbol.iterator]();
        try {
          for (;;) {
            const next = call(() => it.next())(p);
            if (next.done === true) return;
            yield next.value;
          }
        } finally {
          it.return?.();
        }
      })();
    },
  };
  return {
    env,
    begin(trace: SharedArrayBuffer | undefined, places: readonly string[] | undefined) {
      head = trace === undefined ? undefined : new Int32Array(trace, 0, 2);
      bytes = trace === undefined ? undefined : new Uint8Array(trace, 8, TRACE_BYTES - 8);
      avoid = places ?? [];
      avoided = false;
    },
    end(): boolean {
      leave();
      return avoided;
    },
  };
}

/** The thread's port to the main thread (`worker_threads`' `parentPort`, imported only by the thread's entry). */
export interface Port {
  on(event: "message", listener: (m: JobMessage) => void): unknown;
  postMessage(m: unknown): void;
}

/** Serves path jobs on `port` (module docs), each on `envFor(platform)` (default this host's), one at a time. */
export function serve(port: Port, envFor: (platform: NodeJS.Platform) => PathEnv = hostEnv): void {
  // One traced env per platform for the thread's life, so what is keyed by env holds.
  const envs = new Map<NodeJS.Platform, ReturnType<typeof traced>>();
  port.on("message", (m: JobMessage) => {
    let t = envs.get(m.job.platform);
    if (t === undefined) envs.set(m.job.platform, (t = traced(envFor(m.job.platform))));
    t.begin(m.trace, m.avoid);
    const answer = runPathJob(m.job, t.env);
    const reply: Reply = t.end() ? { id: m.id, answer, avoided: true } : { id: m.id, answer };
    port.postMessage(reply);
  });
  port.postMessage({ ready: true });
}
