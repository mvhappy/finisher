// A file renamed over another on Windows (#228): `MoveFileEx` replaces a file another process holds
// open (`fin` reading `finisherd.json`, a virus scanner or indexer opening a new file) only once
// that handle closes, and refuses until then (EPERM, EACCES or EBUSY). POSIX renames never wait.
import { renameSync } from "node:fs";

const RETRYABLE = new Set(["EPERM", "EBUSY", "EACCES"]);

function sleepSync(ms: number): void {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

/** `rename(from, to)`, retried on Windows for up to 20 × 25 ms while `to` is held; else its error. */
export function renameOverSync(from: string, to: string, platform: NodeJS.Platform = process.platform, rename: (from: string, to: string) => void = renameSync): void {
  for (let attempt = 0; ; attempt++) {
    try {
      rename(from, to);
      return;
    } catch (e) {
      const code = (e as { code?: unknown } | null)?.code;
      if (platform !== "win32" || typeof code !== "string" || !RETRYABLE.has(code) || attempt >= 20) throw e;
      sleepSync(25);
    }
  }
}
