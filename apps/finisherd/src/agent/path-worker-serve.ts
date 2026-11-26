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
 * mount costs one thread, not one per file on it. Where that mount is the system's own root, the
 * place itself is kept instead, so a call stuck there (a slow root disk, a link from it to a dead
 * share) never makes every path late:
 *
 * - **Windows:** a UNC share (`\\server\share\`, verbatim `\\?\UNC\…` too) or a drive other
 *   than the system drive (`systemDrive`, `%SystemDrive%`): its root; on the system drive, the place.
 * - **Elsewhere:** the longest mount point of `mounts` holding it (Linux's `/proc/self/mountinfo`,
 *   darwin's table where finisherd has one), compared and chosen as the platform folds names, never
 *   one that folds to `/` (the root, and on darwin `/System/Volumes/Data`, the root's data volume):
 *   with none, or no table, the place.
 */
export function mountOf(place: string, platform: NodeJS.Platform, mounts: readonly string[] | undefined, systemDrive = process.env.SystemDrive ?? "C:"): string {
  if (platform === "win32") {
    const p = winForm(place);
    const root = win32.parse(p).root;
    if (root === "") return p;
    // A UNC share (`\\server\share\`): its root.
    if (root.startsWith("\\\\")) return root;
    if (!/^[A-Za-z]:/.test(root)) return p;
    return root.slice(0, 2).toLowerCase() === systemDrive.slice(0, 2).toLowerCase() ? p : root;
  }
  const env = { platform, path: posix };
  const fold = foldFor(platform);
  let best: { readonly m: string; readonly len: number } | undefined;
  for (const m of mounts ?? []) {
    const f = fold(m);
    if (f === "/" || !under(place, m, env)) continue;
    if (best === undefined || f.length > best.len) best = { m, len: f.length };
  }
  return best?.m ?? place;
}

/** A Windows path in its plain form: `\` separators, `\\?\UNC\server\share` as `\\server\share`, `\\?\C:\` as `C:\`. */
export function winForm(p: string): string {
  const b = p.replaceAll("/", "\\");
  if (/^\\\\[?.]\\UNC\\/i.test(b)) return `\\\\${b.slice(8)}`;
  if (/^\\\\[?.]\\[A-Za-z]:/.test(b)) return b.slice(4);
  return b;
}

/** Whether `p` is `place` or under it, as `platform` folds names (on Windows in their plain forms, `winForm`). */
export function under(p: string, place: string, env: Pick<PathEnv, "platform" | "path">): boolean {
  const fold = foldFor(env.platform);
  const win = env.platform === "win32";
  const a = fold(win ? winForm(p) : p);
  const b = fold(win ? winForm(place) : place);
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
    around: <T>(p: string, f: () => T): T => call((x: string) => (base.around === undefined ? f() : base.around(x, f)))(p),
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
