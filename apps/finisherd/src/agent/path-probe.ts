// Path resolution off the event loop, for the user path rules and a file tool's lifts
// (`path-rules.ts`, module docs "Cost"). Every function here calls only `realpath` and `lstat`,
// asynchronously where the env has them (a virtual file system answers synchronously).
//
// - **`kernelPathAsync`** is `kernelPath` (`cli-kernel.ts`) off the loop: a rule folder's view.
// - **`answered`** asks whether paths resolve within `PROBE_WAIT_MS`, before the request's own
//   paths are walked synchronously (`spell`): a path on a mount that does not answer (an offline
//   NFS server) is never walked on the loop; the decision treats it as one that does not
//   normalise (never lifted, it meets every path rule of its family). A probe that has not
//   answered is never started again while it is pending. At most `PROBE_STUCK_MAX` probes run at
//   once per file system, a call's own included (#289 F2): the rest wait for a slot in order, and
//   one still waiting at its deadline (`PROBE_WAIT_MS` from when it was asked) answers false and
//   never starts. So a request naming many paths on a hung mount holds at most `PROBE_STUCK_MAX`
//   pool threads (libuv's pool has 4), and past `PROBE_STUCK_MAX` running probes stuck past their
//   wait no new one is asked and every probe fails at once (the pool stays free for the rest of
//   the server). A probe joined by a later request counts only if it answered by its own
//   deadline (`PROBE_WAIT_MS` from when it was first asked): a late answer is a slow mount, false
//   for every request waiting on it, and each request waits only for the time it has left.
//   **Interim** (until the path worker, #288, replaces these probes): the queue is one FIFO per
//   file system, so a small request behind a big healthy batch can spend its wait in the queue
//   and fail closed. A mount that dies between the probe and the walk is the race that remains.
// - **Exit**: a probe running past its wait is counted by the exit guard (`exit-guard.ts`): Node
//   joins libuv's pool threads at exit, so finisherd then exits by `SIGKILL` rather than hang.
import type { PathEnv } from "./cli-kernel.ts";
import { stuckBegan, stuckEnded } from "./exit-guard.ts";

/** How long a decision waits for a request path's probe, from when it started. */
export const PROBE_WAIT_MS = 100;
/** The probes that run at once per file system, and the running ones past their wait (stuck) after which no new probe is asked. */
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
  readonly path: string;
  /** When it was asked: its deadline is `PROBE_WAIT_MS` later. */
  readonly at: number;
  /** True once it answered (resolved or failed); false when it left the queue unstarted past its deadline. */
  readonly done: Promise<boolean>;
  readonly settle: (answered: boolean) => void;
  started: boolean;
  /** When it answered (module docs: an answer past `at + PROBE_WAIT_MS` counts for no request). */
  answeredAt?: number;
}
/** Per file system: the probes not yet answered (running or waiting), those waiting for a slot in order, and how many run. */
interface Pool {
  readonly probes: Map<string, Probe>;
  queue: Probe[];
  running: number;
}
const pools = new WeakMap<PathEnv, Pool>();

const expired = (p: Probe, now: number): boolean => p.at + PROBE_WAIT_MS <= now;

function settle(pool: Pool, p: Probe, ok: boolean): void {
  if (pool.probes.get(p.path) === p) pool.probes.delete(p.path);
  if (ok) p.answeredAt = Date.now();
  p.settle(ok);
}

/** Starts waiting probes while a slot is free (module docs); one past its deadline answers false unstarted. */
function pump(pool: Pool, env: PathEnv): void {
  while (pool.running < PROBE_STUCK_MAX && pool.queue.length > 0) {
    const p = pool.queue.shift()!;
    if (expired(p, Date.now())) {
      settle(pool, p, false);
      continue;
    }
    p.started = true;
    pool.running++;
    // Running past its wait, it holds a pool thread that may never join at exit (`exit-guard.ts`).
    let counted = false;
    const late = setTimeout(() => {
      counted = true;
      stuckBegan();
    }, PROBE_WAIT_MS);
    late.unref();
    void kernelPathAsync(p.path, env)
      .then(
        () => undefined,
        () => undefined,
      )
      .then(() => {
        clearTimeout(late);
        if (counted) stuckEnded();
        pool.running--;
        settle(pool, p, true);
        pump(pool, env);
      });
  }
}

/** Whether every one of `paths` (absolute) resolves, or fails, within its wait (module docs). */
export async function answered(paths: Iterable<string>, env: PathEnv): Promise<boolean> {
  let pool = pools.get(env);
  if (pool === undefined) pools.set(env, (pool = { probes: new Map(), queue: [], running: 0 }));
  const now = Date.now();
  // A probe still waiting past its deadline never starts: a later ask queues it afresh.
  const live: Probe[] = [];
  for (const p of pool.queue) {
    if (expired(p, now)) settle(pool, p, false);
    else live.push(p);
  }
  pool.queue = live;
  const asked = [...new Set(paths)];
  // F3 (a per-mount stuck set, #289) is deferred to the path worker: until then one hung mount
  // stops every new probe, on every mount, while its probes are stuck.
  let stuck = 0;
  for (const q of pool.probes.values()) if (q.started && expired(q, now)) stuck++;
  for (const p of asked) {
    const probe = pool.probes.get(p);
    if (probe === undefined ? stuck >= PROBE_STUCK_MAX : expired(probe, now)) return false;
  }
  const waits: Promise<boolean>[] = [];
  let deadline = now;
  for (const p of asked) {
    let probe = pool.probes.get(p);
    if (probe === undefined) {
      let done!: (ok: boolean) => void;
      probe = { path: p, at: now, done: new Promise<boolean>((r) => (done = r)), settle: done, started: false };
      pool.probes.set(p, probe);
      pool.queue.push(probe);
    }
    // Only an answer within this probe's own deadline counts (module docs), however late this request joined.
    const own = probe;
    waits.push(own.done.then((ok) => ok && own.answeredAt! <= own.at + PROBE_WAIT_MS));
    deadline = Math.max(deadline, own.at + PROBE_WAIT_MS);
  }
  pump(pool, env);
  if (waits.length === 0) return true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  // The time this request has left.
  const left = Math.max(0, deadline - Date.now());
  const ok = await Promise.race([Promise.all(waits).then((rs) => rs.every(Boolean)), new Promise<boolean>((done) => (timer = setTimeout(() => done(false), left)))]);
  clearTimeout(timer);
  return ok;
}
