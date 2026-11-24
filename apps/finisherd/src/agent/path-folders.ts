// The folders of user path rules, resolved off the event loop (`path-rules.ts` module docs,
// "Cost"): each folder's kernel view through `kernelPathAsync`, cached for `RESOLVE_TTL_MS` per
// file system and folder text, waited for at most `RESOLVE_WAIT_MS` from when its resolution
// started; one that has never answered by then is `undefined` (the rule's match is uncertain),
// and a folder is never asked again while its first ask is pending.
import type { PathEnv } from "./cli-kernel.ts";
import { kernelPathAsync } from "./path-probe.ts";

/** How long a rule folder's resolution is reused (module docs). */
export const RESOLVE_TTL_MS = 5_000;
/** How long a decision waits for a rule folder's resolution, from when it started. */
export const RESOLVE_WAIT_MS = 100;
/** The folders remembered per file system; the oldest settled one goes first past it. */
const RESOLVE_MAX = 4_096;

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
  const now = Date.now();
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
      entry.pending = kernelPathAsync(f, env).then(
        (v) => {
          entry.value = v;
          entry.at = Date.now();
          entry.pending = undefined;
        },
        () => {
          entry.value = null;
          entry.at = Date.now();
          entry.pending = undefined;
        },
      );
    }
    if (entry.pending !== undefined && entry.startedAt + RESOLVE_WAIT_MS > now) {
      waits.push(entry.pending);
      deadline = Math.max(deadline, entry.startedAt + RESOLVE_WAIT_MS);
    }
  }
  if (waits.length > 0) {
    let timer: ReturnType<typeof setTimeout> | undefined;
    await Promise.race([Promise.all(waits), new Promise<void>((done) => (timer = setTimeout(done, deadline - now)))]);
    clearTimeout(timer);
  }
  return new Map([...folders].map((f) => [f, cache.get(f)?.value]));
}

