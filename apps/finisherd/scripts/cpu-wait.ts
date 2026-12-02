// This thread's time spent runnable but waiting for a CPU, for the load-sensitive budgets: Linux's
// `/proc/thread-self/schedstat`, its second field, in ns. It counts a CPU-quota scope's
// throttled time too, so a timed span less it is what the code took, not what a loaded host's
// scheduler made it wait (#991, #1008). Elsewhere (no such file) there is none: wall time only.
import { closeSync, openSync, readSync } from "node:fs";

export interface CpuWait {
  /** The thread's wait so far, in ns. */
  ns(): bigint;
  close(): void;
}

const BUF = Buffer.alloc(128);

function read(fd: number): bigint | undefined {
  const n = readSync(fd, BUF, 0, BUF.length, 0);
  const field = BUF.toString("latin1", 0, n).split(" ")[1];
  return field === undefined || !/^\d+$/.test(field) ? undefined : BigInt(field);
}

/** The calling thread's wait (read it on that thread only), or `undefined` where the kernel has none. */
export function openCpuWait(): CpuWait | undefined {
  let fd: number;
  try {
    fd = openSync("/proc/thread-self/schedstat", "r");
  } catch {
    return undefined;
  }
  if (read(fd) === undefined) {
    closeSync(fd);
    return undefined;
  }
  return { ns: () => read(fd) ?? 0n, close: () => closeSync(fd) };
}

/**
 * `f`'s wall time in ms, less the time this thread waited for a CPU within it (`w`; without one,
 * wall time). The wait is read inside the timed span, so it never takes off more than the span
 * waited.
 */
export async function timedLessWait(w: CpuWait | undefined, f: () => unknown): Promise<number> {
  const t = process.hrtime.bigint();
  const w0 = w?.ns() ?? 0n;
  await f();
  const w1 = w?.ns() ?? 0n;
  return Number(process.hrtime.bigint() - t - (w1 - w0)) / 1e6;
}

/** [`timedLessWait`] for a synchronous `f`. */
export function timedLessWaitSync(w: CpuWait | undefined, f: () => unknown): number {
  const t = process.hrtime.bigint();
  const w0 = w?.ns() ?? 0n;
  f();
  const w1 = w?.ns() ?? 0n;
  return Number(process.hrtime.bigint() - t - (w1 - w0)) / 1e6;
}
