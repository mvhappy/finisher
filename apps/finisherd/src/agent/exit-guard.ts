// The exit guard (#288; spec agent §8.6.4 trade-off 14): Node joins every thread it owns when the
// process exits (`process.exit` included): worker threads, and libuv's pool threads. One blocked in
// a syscall that never returns (a path on a mount that does not answer) never joins, and the
// process would hang at exit. Whether a running call is blocked cannot be told, so every one counts:
// the path worker (`path-worker.ts`: its in-flight jobs, its loading and stuck threads) and the
// rule folders' resolutions (`path-folders.ts`: every running one) each register a source
// (`stuckSource`), asked at exit.
// While any reports one, the process's `exit` event runs the `exit` listeners registered after its
// own (with the exit code), writes one line to stderr naming the intended code, and ends the
// process with `SIGKILL` (its own pid). The exit status is then the signal's, not that code (137 on
// Linux and macOS; Windows: `TerminateProcess`, status 1): only a native `_exit(code)` could keep
// it (not built). A thread in an uninterruptible kernel wait (Linux `TASK_UNINTERRUPTIBLE`, a hard
// NFS mount) can still delay the process's end until the kernel lets it go.
// A graceful exit (finisherd's teardown, `run-serve.ts`) first quiesces (`quiesce`, #615): each
// source that can close is closed (the path worker: nothing new starts, its live thread, loading
// or running, is told to stop), then it waits up to `CLOSE_MS` for every source to report none.
// A healthy thread stops in milliseconds, so a stop right after a start (the path worker's
// prewarm still loading) exits with its code; one blocked in a syscall never stops, and the
// guard ends the process by `SIGKILL` as before.
import { writeSync } from "node:fs";

/** How long a graceful exit waits for the running calls to stop (ms; `quiesce`). */
export const CLOSE_MS = 2_000;

const sources = new Set<() => number>();
const closers = new Set<() => void>();
let hooked = false;

/**
 * Registers `f`, asked at exit how many of its calls are running (module docs), and `close`, run
 * by `quiesce`: no call starts after it, and the running ones are told to stop.
 */
export function stuckSource(f: () => number, close?: () => void): void {
  sources.add(f);
  if (close !== undefined) closers.add(close);
  if (hooked) return;
  hooked = true;
  process.on("exit", onExit);
}

/**
 * A graceful exit's last step (module docs): closes every source that can close, then waits until
 * none reports a running call, for at most `ms`. True when none does. Never rejects.
 */
export async function quiesce(ms: number = CLOSE_MS): Promise<boolean> {
  for (const close of closers) {
    try {
      close();
    } catch {
      // A source that fails to close is still counted, and waited for.
    }
  }
  const end = performance.now() + ms;
  while (stuckThreads() > 0) {
    if (performance.now() >= end) return false;
    await new Promise((r) => setTimeout(r, 10));
  }
  return true;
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
