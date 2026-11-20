// Path resolution off the event loop, for the user path rules and a file tool's lifts
// (`path-rules.ts`, module docs "Cost"). Every function here calls only `realpath` and `lstat`,
// asynchronously where the env has them (a virtual file system answers synchronously).
//
// - **`kernelPathAsync`** is `kernelPath` (`cli-kernel.ts`) off the loop: a rule folder's view.
// - **`answered`** asks whether paths resolve within `PROBE_WAIT_MS`, before the request's own
//   paths are walked synchronously (`spell`): a path on a mount that does not answer (an offline
//   NFS server) is never walked on the loop; the decision treats it as one that does not
//   normalise (never lifted, it meets every path rule of its family). A probe that has not
//   answered is never started again while it is pending, so a dead mount holds at most one
//   pool thread per path; past `PROBE_STUCK_MAX` such probes no new one starts and every probe
//   fails at once (the pool stays free for the rest of the server). A mount that dies between
//   the probe and the walk is the race that remains.
import type { PathEnv } from "./cli-kernel.ts";

/** How long a decision waits for a request path's probe, from when it started. */
export const PROBE_WAIT_MS = 100;
/** The probes past their wait (stuck) after which no new probe starts. */
export const PROBE_STUCK_MAX = 2;

/** `kernelPath` off the event loop: `realpath` of the longest existing prefix, the rest as written; null where it cannot be resolved. */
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

interface Probe {
  readonly at: number;
  readonly done: Promise<void>;
}
/** Per file system, the probes not yet answered. */
const pending = new WeakMap<PathEnv, Map<string, Probe>>();

/** Whether every one of `paths` (absolute) resolves, or fails, within its wait (module docs). */
export async function answered(paths: Iterable<string>, env: PathEnv): Promise<boolean> {
  let mine = pending.get(env);
  if (mine === undefined) pending.set(env, (mine = new Map()));
  const map = mine;
  const now = Date.now();
  const waits: Promise<void>[] = [];
  let deadline = now;
  for (const p of new Set(paths)) {
    let probe = map.get(p);
    if (probe === undefined) {
      let stuck = 0;
      for (const q of map.values()) if (q.at + PROBE_WAIT_MS <= now) stuck++;
      if (stuck >= PROBE_STUCK_MAX) return false;
      const done: Promise<void> = kernelPathAsync(p, env).then(
        () => undefined,
        () => undefined,
      );
      const own: Probe = { at: now, done };
      map.set(p, (probe = own));
      void done.then(() => {
        if (map.get(p) === own) map.delete(p);
      });
    }
    if (probe.at + PROBE_WAIT_MS <= now) return false;
    waits.push(probe.done);
    deadline = Math.max(deadline, probe.at + PROBE_WAIT_MS);
  }
  if (waits.length === 0) return true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const ok = await Promise.race([Promise.all(waits).then(() => true), new Promise<boolean>((done) => (timer = setTimeout(() => done(false), deadline - now)))]);
  clearTimeout(timer);
  return ok;
}
