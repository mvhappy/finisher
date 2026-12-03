/**
 * The start-up sweep of export commit temporaries (plan 6E Decision 16; #939, #1057): what this
 * host's recorded copies left behind when their process died.
 */

import { hostname } from "node:os";
import { dirname } from "node:path";
import { sweepExportTemps } from "@finisher/fin-node";
import { readExportRecord } from "./destination.ts";
import { ORIGINAL_FS } from "./original-fs.ts";

const errno = (e: unknown): unknown => (e as { code?: unknown }).code;

/** Whether process `pid` runs (`EPERM`: it does, as someone else). This process never counts: the sweep runs at start, before any commit. */
function pidAlive(pid: number): boolean {
  if (pid === process.pid) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return errno(e) === "EPERM";
  }
}

/** Test seams of the sweep: `removing` runs before the removals in a recorded folder. */
export interface SweepSeams {
  removing?(dir: string): void | Promise<void>;
}

/**
 * Removes the commit temporaries of this host's recorded copies whose process no longer runs:
 * beside each destination this host recorded, the regular files named
 * `.<name>.fin-shm-<recorded pid>-<n>.tmp` (`fin_shm`'s form), and answers the paths removed. A
 * temporary with another pid (another host copying into a shared folder, or another process) is
 * never touched. Run once at start, before any export commits; a folder that is gone is skipped.
 * Each folder is reached from the file system's (volume's) root one component at a time without
 * following a link, verifying `rootId` at `root` when recorded (#1057), and its temporaries are
 * listed and removed relative to the folder's handle (#939 review round 4): a link on the way
 * since (an agent's swap in its own workspace) or a changed root removes nothing, and no removal
 * is by path.
 */
export async function sweepExportTemporaries(serverData: string, alive: (pid: number) => boolean = pidAlive, seams: SweepSeams = {}): Promise<string[]> {
  const removed: string[] = [];
  const seen = new Set<string>();
  const here = hostname();
  for (const { path, host, pid, root, rootId } of await readExportRecord(serverData)) {
    const key = `${pid}:${path}:${root ?? ""}:${rootId ?? ""}`;
    if (host !== here || seen.has(key) || alive(pid)) continue;
    seen.add(key);
    const dir = dirname(path);
    try {
      await seams.removing?.(dir);
      const opts = root === undefined ? undefined : { confineRoot: root, ...(rootId === undefined ? {} : { confineRootId: rootId }) };
      // The destination's folder is the user's (a share, a NAS): under the shared limiter (#218).
      const swept = await ORIGINAL_FS.call(dir, () => sweepExportTemps(path, pid, opts));
      removed.push(...swept);
    } catch {
      // Gone, refused (a link on the way, a changed root), or not ours to remove: left, and listed by Task 23's residual.
    }
  }
  return removed;
}
