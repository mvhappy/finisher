// The folders of user path rules, resolved off the event loop (`path-rules.ts` module docs,
// "Cost"): each folder's kernel view through `kernelPathAsync`, cached for `RESOLVE_TTL_MS` per
// file system and folder text, waited for at most `RESOLVE_WAIT_MS` from when its resolution
// started; one that has never answered by then is `undefined` (the rule's match is uncertain),
// and a folder is never asked again while its first ask is pending. A resolution still running
// holds one of libuv's pool threads, which Node joins at exit: it is reported to the exit guard
// (`exit-guard.ts`), so finisherd then exits by `SIGKILL` rather than hang on a dead mount.
// The wait and the reuse are timed on `FolderClock` (the system's by default): a test that decides
// on live paths holds it (`useFolderClock`, #983), so a resolution that answers late under load
// is waited for, never cut by time; a test of the wait itself keeps the system's.
import type { PathEnv } from "./cli-kernel.ts";
import { stuckSource } from "./exit-guard.ts";

/** How long a rule folder's resolution is reused (module docs). */
export const RESOLVE_TTL_MS = 5_000;
/** How long a decision waits for a rule folder's resolution, from when it started. */
export const RESOLVE_WAIT_MS = 100;
/** The folders remembered per file system; the oldest settled one goes first past it. */
const RESOLVE_MAX = 4_096;

/** The clock the wait and the reuse are timed on (module docs): milliseconds and a timer. */
export interface FolderClock {
  now(): number;
  /** Calls `fire` after `ms`; the function returned cancels it. */
  after(ms: number, fire: () => void): () => void;
}
const SYSTEM: FolderClock = {
  now: () => Date.now(),
  after: (ms, fire) => {
    const timer = setTimeout(fire, ms);
    return () => clearTimeout(timer);
  },
};
let clock: FolderClock = SYSTEM;

/** Replaces the clock (a test's, module docs); the function returned restores the one before. */
export function useFolderClock(c: FolderClock): () => void {
  const before = clock;
  clock = c;
  return () => {
    clock = before;
  };
}

/** `kernelPath` (`cli-kernel.ts`) off the event loop: `realpath` of the longest existing prefix, the rest as written; null where it cannot be resolved. */
export async function kernelPathAsync(p: string, env: PathEnv): Promise<string | null> {
  const realpath = env.realpathAsync ?? (async (x: string) => env.realpath(x));
  const lstat = env.lstatAsync ?? (async (x: string) => env.lstat(x));
  const { path } = env;
  const rest: string[] = [];
  let cur = p;
  for (;;) {
    try {
      const real = await realpath(cur);
      return rest.length === 0 ? real : path.join(real, ...rest.reverse());
    } catch (e) {
      if ((e as { code?: unknown }).code !== "ENOENT") return null;
      try {
        await lstat(cur);
        return null;
      } catch {
        // Missing: its parent decides.
      }
      const up = path.dirname(cur);
      if (up === cur) return null;
      rest.push(path.basename(cur));
      cur = up;
    }
  }
}

/** The resolutions running now, on every file system: the exit guard asks how many (module docs). */
let running = 0;
let reported = false;

/** One rule folder's resolution (module docs, "Cost"). */
interface Resolution {
  /** The last answer (null: it does not resolve), undefined before the first. */
  value: string | null | undefined;
  /** When `value` was answered. */
  at: number;
  /** The resolution in flight, and when it started. */
  pending: Promise<void> | undefined;
  startedAt: number;
}
const resolutions = new WeakMap<PathEnv, Map<string, Resolution>>();

/** Each folder's kernel view, as far as it is known within its wait (module docs, "Cost"). */
export async function resolveFolders(folders: ReadonlySet<string>, env: PathEnv): Promise<ReadonlyMap<string, string | null | undefined>> {
  let cache = resolutions.get(env);
  if (cache === undefined) resolutions.set(env, (cache = new Map()));
  const now = clock.now();
  const waits: Promise<void>[] = [];
  let deadline = now;
  for (const f of folders) {
    let r = cache.get(f);
    if (r === undefined) {
      if (cache.size >= RESOLVE_MAX) {
        for (const [k, v] of cache) {
          if (v.pending === undefined) {
            cache.delete(k);
            break;
          }
        }
      }
      cache.set(f, (r = { value: undefined, at: 0, pending: undefined, startedAt: 0 }));
    }
    const entry = r;
    // Never a second ask while one is pending (a dead mount would pile them up in the pool).
    if (entry.pending === undefined && (entry.value === undefined || now - entry.at >= RESOLVE_TTL_MS)) {
      entry.startedAt = now;
      if (!reported) {
        reported = true;
        stuckSource(() => running);
      }
      running++;
      entry.pending = kernelPathAsync(f, env)
        .then(
          (v) => {
            entry.value = v;
          },
          () => {
            entry.value = null;
          },
        )
        .finally(() => {
          running--;
          entry.at = clock.now();
          entry.pending = undefined;
        });
    }
    if (entry.pending !== undefined && entry.startedAt + RESOLVE_WAIT_MS > now) {
      waits.push(entry.pending);
      deadline = Math.max(deadline, entry.startedAt + RESOLVE_WAIT_MS);
    }
  }
  if (waits.length > 0) {
    let cancel: (() => void) | undefined;
    await Promise.race([Promise.all(waits), new Promise<void>((done) => (cancel = clock.after(deadline - now, done)))]);
    cancel?.();
  }
  return new Map([...folders].map((f) => [f, cache.get(f)?.value]));
}

