// The exit guard (#288; spec agent §8.6.4 trade-off 14): Node joins every thread it owns when the
// process exits (`process.exit` included): worker threads, and libuv's pool threads. One blocked in
// a syscall that never returns (a path on a mount that does not answer) never joins, and the
// process would hang at exit. Whether a running call is blocked cannot be told, so every one counts:
// the path worker (`path-worker.ts`: its in-flight job, its stuck threads) and the path probes
// (`path-probe.ts`: every running probe) each register a source (`stuckSource`), asked at exit.
// While any reports one, the process's `exit` event runs the `exit` listeners registered after its
// own (with the exit code), writes one line to stderr naming the intended code, and ends the
// process with `SIGKILL` (its own pid). The exit status is then the signal's, not that code (137 on
// Linux and macOS; Windows: `TerminateProcess`, status 1): only a native `_exit(code)` could keep
// it (not built). A thread in an uninterruptible kernel wait (Linux `TASK_UNINTERRUPTIBLE`, a hard
// NFS mount) can still delay the process's end until the kernel lets it go.
import { writeSync } from "node:fs";

const sources = new Set<() => number>();
let hooked = false;

/** Registers `f`, asked at exit how many of its calls are running (module docs). */
export function stuckSource(f: () => number): void {
  sources.add(f);
  if (hooked) return;
  hooked = true;
  process.on("exit", onExit);
}

/** The running calls every source reports now. */
export function stuckThreads(): number {
  let n = 0;
  for (const f of sources) {
    try {
      n += f();
    } catch {
      // A source that fails reports nothing.
    }
  }
  return n;
}

function onExit(code: number): void {
  const stuck = stuckThreads();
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
    writeSync(2, `finisherd: ${stuck} file-system call(s) are still running (a mount that does not answer?); exiting by SIGKILL instead of exit code ${code}\n`);
  } catch {
    // Nowhere to say it.
  }
  process.kill(process.pid, "SIGKILL");
}
