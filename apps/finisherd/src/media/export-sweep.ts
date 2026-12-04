/**
 * The start-up sweep of export commit temporaries (plan 6E Decision 16; #939, #1057): what this
 * host's recorded copies left behind when their process died.
 */

import { readFile, rm } from "node:fs/promises";
import { hostname } from "node:os";
import { basename, dirname, join } from "node:path";
import { pluginFileRemove, sweepExportTemps } from "@finisher/fin-node";
import { dropExports, type ExportRecordEntry, readExportRecord, tempRecordOf } from "./exports-record.ts";
import { ORIGINAL_FS, type OriginalFs, readDeadlineFor } from "./original-fs.ts";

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
  /** Told each file a recorded removal left because another file is there (`pluginFileRemove`'s `other`). */
  left?(path: string): void;
  /** The limiter its calls run under (default `ORIGINAL_FS`): a test's next server, whose process has a fresh one. */
  readonly fs?: Pick<OriginalFs, "call">;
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
 *
 * A file export's entries (#942 review rounds 3-5) never remove by a name: one with a `nonce`
 * removes the copy temporary of that nonce only while it is the file whose identity (and birth
 * time, where the file system keeps one) the native move recorded right after making it
 * (`tempRecordOf`; no record, nothing removed: the copy never made one, or a crash came between
 * the making and the record), and, when that temporary is gone and the entry carries the size and
 * hash written, `path` itself only while it is that same file with that content (the copy renamed,
 * or linked, into place by a move that stopped before its caller recorded it); one with an `id` removes `path` itself only while it is a regular
 * file of that identity, birth time and recorded size and hash (`pluginFileRemove`), and is
 * dropped once that settles (removed, gone, or another file's: left, and told to `seams.left`).
 * Each runs under the originals' limiter with a read's deadline; an I/O error or a timeout keeps
 * the entry (and the temporary's record) for the next start.
 */
export async function sweepExportTemporaries(serverData: string, alive: (pid: number) => boolean = pidAlive, seams: SweepSeams = {}): Promise<string[]> {
  const removed: string[] = [];
  const seen = new Set<string>();
  const here = hostname();
  const settled = new Set<ExportRecordEntry>();
  const fs = seams.fs ?? ORIGINAL_FS;
  for (const entry of await readExportRecord(serverData)) {
    const { path, host, pid, root, rootId, nonce, id } = entry;
    const key = `${pid}:${path}:${root ?? ""}:${rootId ?? ""}:${nonce ?? ""}:${id ?? ""}`;
    if (host !== here || seen.has(key) || alive(pid)) continue;
    seen.add(key);
    const dir = dirname(path);
    try {
      await seams.removing?.(dir);
      if (nonce !== undefined && id === undefined) {
        if (root === undefined || rootId === undefined) continue;
        const at = tempRecordOf(serverData, nonce);
        const recorded = await readFile(at, "utf8").catch(() => undefined);
        const m = recorded === undefined ? null : /^([0-9]+:[0-9]+)(?::([1-9][0-9]*))?\n?$/u.exec(recorded);
        if (m === null) continue;
        const temp = join(dir, `.${basename(path)}.fin-shm-${pid}-${nonce}.tmp`);
        const birth = m[2] === undefined ? {} : { birth: m[2] };
        const r = await fs.call(dir, () => pluginFileRemove(root, rootId, temp, m[1]!, birth), { kind: "read" });
        if (r === "removed") removed.push(temp);
        if (r === "other") seams.left?.(temp);
        // Gone, as renamed to `path` by a move that stopped before its caller recorded it (#942
        // review round 5), or removed while `path` may hold it too (a stop between the link
        // fallback's link and its unlink, round 6): `path` is removed only while it is that same
        // file with this content.
        if (r !== "other" && entry.bytes !== undefined && entry.blake3 !== undefined) {
          const evidence = { bytes: entry.bytes, blake3: entry.blake3, ...birth };
          const landed = await fs.call(dir, () => pluginFileRemove(root, rootId, path, m[1]!, evidence), { kind: "read", deadlineMs: readDeadlineFor(entry.bytes) });
          if (landed === "removed") removed.push(path);
        }
        await rm(at, { force: true });
        continue;
      }
      if (id !== undefined) {
        // Only beneath a recorded root: a removal is always confined.
        if (root === undefined || rootId === undefined) continue;
        // A whole-file read (the hash), under a read's deadline for its size (#942 review round 4).
        // Never by identity alone (an identity is reused once its file is gone): no content recorded, nothing removed.
        const evidence = { bytes: entry.bytes!, blake3: entry.blake3!, ...(entry.birth === undefined ? {} : { birth: entry.birth }) };
        const r = entry.bytes === undefined || entry.blake3 === undefined ? "other" : await fs.call(dir, () => pluginFileRemove(root, rootId, path, id, evidence), { kind: "read", deadlineMs: readDeadlineFor(entry.bytes) });
        if (r === "removed") removed.push(path);
        if (r === "other") seams.left?.(path);
        settled.add(entry);
        continue;
      }
      const opts = root === undefined ? undefined : { confineRoot: root, ...(rootId === undefined ? {} : { confineRootId: rootId }) };
      // The destination's folder is the user's (a share, a NAS): under the shared limiter (#218).
      const swept = await fs.call(dir, () => sweepExportTemps(path, pid, opts));
      removed.push(...swept);
    } catch {
      // Gone, refused (a link on the way, a changed root), or not ours to remove: left, and listed by Task 23's residual.
    }
  }
  if (settled.size > 0) await dropExports(serverData, (e) => [...settled].some((s) => s.job === e.job && s.path === e.path && s.id === e.id)).catch(() => undefined);
  return removed;
}
