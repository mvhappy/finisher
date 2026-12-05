// A test's folder removed after the server in it stopped (#710, #228). On Windows a file a stopped
// server (or a scanner) just closed can stay open or delete-pending for a moment, and Node 26's
// `rmSync` (native since 23) neither retries the sharing violation it then meets ("EPERM,
// Permission denied") nor waits between the retries `maxRetries` does allow (its delay rounds to 0
// there), so `rmSync(…, { maxRetries, retryDelay })` gives up at once. This retries for real.
import { rmSync } from "node:fs";

const RETRYABLE = new Set(["EPERM", "EACCES", "EBUSY", "ENOTEMPTY"]);
const PAUSE_MS = 100;
/** 30 s in all: far past any handle that is only closing, under the default 60 s hook timeout (not
 * `FIN_STRICT_TIMING`'s 10 s, which runs on Linux, where this never retries). */
const ATTEMPTS = 300;

/** Removes `dir` (recursive, missing is fine), retried on Windows while a handle in it closes; else its error. */
export async function removeTree(dir: string, platform: NodeJS.Platform = process.platform, rm: (dir: string) => void = (d) => rmSync(d, { recursive: true, force: true })): Promise<void> {
  for (let attempt = 1; ; attempt++) {
    try {
      rm(dir);
      return;
    } catch (e) {
      const code = (e as { code?: unknown } | null)?.code;
      if (platform !== "win32" || typeof code !== "string" || !RETRYABLE.has(code) || attempt >= ATTEMPTS) throw e;
      // wall-clock: another process's (or the OS's) handle closes on its own time; nothing to await.
      await new Promise((r) => setTimeout(r, PAUSE_MS));
    }
  }
}
