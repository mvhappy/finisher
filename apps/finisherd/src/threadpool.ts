// fin-node's libuv pool (readiness audit NODE-3, owner decision D4): its short engine calls,
// probes, render facts and job-output copies are napi AsyncTasks on libuv's thread pool, which
// Node's own file I/O shares; the default 4 threads let a few slow calls stall the rest. The
// size comes from the timeout budget table (`finNodeThreadpoolSize`). libuv reads
// `UV_THREADPOOL_SIZE` once, when the pool first runs work, so this module is the first import of
// `main.ts` (the entry) and of `server.ts` (which tests import without the entry): nothing has
// used the pool yet while ES modules are being evaluated. A value the environment already sets is kept.
import { BUDGETS } from "@finisher/contracts/budgets";

/** Sets `UV_THREADPOOL_SIZE` in `env` unless it is set; the size in force. */
export function sizeThreadpool(env: Record<string, string | undefined> = process.env): number {
  const set = Number(env.UV_THREADPOOL_SIZE);
  if (env.UV_THREADPOOL_SIZE !== undefined && env.UV_THREADPOOL_SIZE.trim() !== "" && Number.isInteger(set) && set > 0) return set;
  env.UV_THREADPOOL_SIZE = String(BUDGETS.finNodeThreadpoolSize);
  return BUDGETS.finNodeThreadpoolSize;
}

sizeThreadpool();
