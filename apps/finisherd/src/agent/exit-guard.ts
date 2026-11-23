// The exit guard (#288; spec agent §8.6.4 trade-off 14): Node joins every thread it owns when the
// process exits (`process.exit` included): worker threads, and libuv's pool threads. One blocked in
// a syscall that never returns (a path on a mount that does not answer) never joins, and the
// process would hang at exit. The path worker (`path-worker.ts`) and the path probes
// (`path-probe.ts`) count such threads here (`stuckBegan`/`stuckEnded`, or `stuckSource` asked at
// exit); while any is stuck, the
// process's `exit` event runs the `exit` listeners registered after its own, writes one line to
// stderr naming the intended exit code, and ends the process with `SIGKILL` (its own pid). The exit
// status is then 137, not that code: only a native `_exit(code)` could keep it (not built).
import { writeSync } from "node:fs";

let counted = 0;
const sources = new Set<() => number>();
let hooked = false;
const hook = () => {
  if (hooked) return;
  hooked = true;
  process.on("exit", onExit);
};
/** Everything stuck now: the counted threads and what each source reports. */
const stuckNow = (): number => {
  let n = counted;
  for (const f of sources) {
    try {
      n += f();
    } catch {
      // A source that fails reports nothing.
    }
  }
  return n;
};

/** One thread that may never join is stuck (module docs). */
export function stuckBegan(): void {
  counted++;
  hook();
}

/** Asked at exit how many threads are stuck then (the probes: those running past their wait). */
export function stuckSource(f: () => number): void {
  sources.add(f);
  hook();
}

/** A thread counted by `stuckBegan` answered or exited. */
export function stuckEnded(): void {
  if (counted > 0) counted--;
}

/** The threads stuck now. */
export const stuckThreads = (): number => stuckNow();

function onExit(code: number): void {
  const stuck = stuckNow();
  if (stuck === 0) return;
  // The later listeners would never run past the signal: they run now, as Node would have run them.
  const all = process.listeners("exit");
  for (const l of all.slice(all.indexOf(onExit) + 1)) {
    try {
      l.call(process, code);
    } catch {
      // As at a normal exit, a throwing listener does not stop the others here.
    }
  }
  try {
    // Synchronously: a stderr pipe is asynchronous on Windows, and nothing runs after the signal.
    writeSync(2, `finisherd: ${stuck} thread(s) are stuck in the file system (a mount that does not answer?); exiting by SIGKILL instead of exit code ${code}\n`);
  } catch {
    // Nowhere to say it.
  }
  process.kill(process.pid, "SIGKILL");
}
