// Free space for an export (6E plan Decision 17): the destination's volume must hold the file's
// size cap and the server-data volume (the job's `out/`) twice it. Node's `fs.statfs` answers on
// every OS (`statfs` on Unix, `GetDiskFreeSpaceExW` on Windows).
import { statfs } from "node:fs/promises";
import { dirname } from "node:path";
import { ORIGINAL_FS } from "./original-fs.ts";

/**
 * The bytes this process may still write on the volume of `path`, or of its nearest existing
 * ancestor when `path` is not there yet (a destination folder is made at commit). Capped at
 * `Number.MAX_SAFE_INTEGER`. Throws what the file system throws for a path with no existing
 * ancestor it may read.
 */
export async function freeBytes(path: string): Promise<number> {
  for (let cur = path; ; cur = dirname(cur)) {
    try {
      // The destination is the user's volume (a share, a NAS): under the shared limiter (#218).
      const s = await ORIGINAL_FS.call(cur, () => statfs(cur, { bigint: true }));
      const free = s.bavail * s.bsize;
      return free > BigInt(Number.MAX_SAFE_INTEGER) ? Number.MAX_SAFE_INTEGER : Number(free);
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      if ((code !== "ENOENT" && code !== "ENOTDIR") || dirname(cur) === cur) throw e;
    }
  }
}
