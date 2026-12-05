// The commit temporaries' record (Decision 16; moved from `destination.ts`, which re-exports it):
// `<server-data>/media/exports.json`, what an export commit copied (or will copy) to, read by the
// start-up sweep (`export-sweep.ts`) and kept true to the jobs (`exportRecordSettler`).
import { mkdir, open, readFile, rename } from "node:fs/promises";
import { dirname, isAbsolute, join } from "node:path";
import { type FinError, type JobView, TERMINAL_JOB_STATES } from "@finisher/contracts";
import { Effect } from "effect";

/** `<server-data>/media/exports.json`: the destinations an export commit copied (or will copy) to. */
export const EXPORTS_RECORD = ["media", "exports.json"] as const;

/**
 * One export commit: its job and absolute destination, and the host and process that copy into
 * it (`os.hostname()`, `process.pid`: fin-shm names its temporary after the process, napi runs
 * in finisherd's); `postRender` once its hook fired (Decision 19); `settled` once its job ended
 * (terminal, or gone from the store), so its hook can never run again (Task 13 delayed review).
 */
export interface ExportRecordEntry {
  readonly job: string;
  readonly path: string;
  readonly host: string;
  readonly pid: number;
  readonly root?: string;
  readonly rootId?: string;
  readonly postRender?: boolean;
  readonly settled?: boolean;
  /**
   * A file export's (8L Task 6, #942 review round 3): with `nonce`, the sweep removes exactly the
   * commit temporary of that nonce beside `path`; with `id` (and `bytes`, `blake3`), `path` itself
   * while it is that file with that content, its entry dropped once that is settled (removed,
   * gone, or another file's: left).
   */
  readonly nonce?: string;
  readonly id?: string;
  readonly bytes?: number;
  readonly blake3?: string;
  /** With `id`: its birth time (nanoseconds since the epoch, decimal) where the file system keeps one (#942 review round 4). */
  readonly birth?: string;
}

/**
 * Where a file export's copy temporary of `nonce` has its identity recorded (`pluginFileMove`'s
 * `tempRecord`, #942 review round 4): written by the native move right after it makes the
 * temporary, removed once the move answered; what the start-up sweep removes the temporary by.
 */
export const tempRecordOf = (serverData: string, nonce: string): string => join(serverData, "media", "export-temps", nonce);

/** The recorded entries, in the order recorded; none when the record is missing or unusable (an entry without its host and pid is left out). */
export async function readExportRecord(serverData: string): Promise<ExportRecordEntry[]> {
  let raw: unknown;
  try {
    raw = JSON.parse(await readFile(join(serverData, ...EXPORTS_RECORD), "utf8"));
  } catch {
    return [];
  }
  const list = typeof raw === "object" && raw !== null ? (raw as { exports?: unknown }).exports : undefined;
  if (!Array.isArray(list)) return [];
  return list.flatMap((e: unknown) => {
    const { job, path, host, pid, root, rootId, postRender, settled, nonce, id, bytes, blake3, birth } = (typeof e === "object" && e !== null ? e : {}) as Record<string, unknown>;
    if (typeof job !== "string" || typeof path !== "string" || !isAbsolute(path)) return [];
    if (typeof host !== "string" || typeof pid !== "number" || !Number.isSafeInteger(pid) || pid <= 0) return [];
    return [
      {
        job,
        path,
        host,
        pid,
        ...(typeof root === "string" && isAbsolute(root) ? { root } : {}),
        ...(typeof rootId === "string" ? { rootId } : {}),
        ...(postRender === true ? { postRender: true } : {}),
        ...(settled === true ? { settled: true } : {}),
        ...(typeof nonce === "string" && /^[0-9]{1,20}$/u.test(nonce) ? { nonce } : {}),
        ...(typeof id === "string" && /^[0-9]+:[0-9]+$/u.test(id) ? { id } : {}),
        ...(typeof bytes === "number" && Number.isSafeInteger(bytes) && bytes >= 0 && typeof blake3 === "string" && /^[0-9a-f]{64}$/u.test(blake3) ? { bytes, blake3 } : {}),
        ...(typeof birth === "string" && /^[1-9][0-9]{0,38}$/u.test(birth) ? { birth } : {}),
      },
    ];
  });
}

/**
 * The entries the record keeps once it is pruned, newest last. Only **settled** entries are
 * dropped, the oldest first (Task 13 delayed review): an unsettled one is a job that may still
 * commit or rerun its hook (its `postRender` marker must hold, after a restart too) or a copy whose
 * temporary the start-up sweep may still have to remove, so it stays whatever its age. The record
 * then holds at most this many settled entries beside every unfinished export.
 */
export const MAX_EXPORT_RECORDS = 256;

/** Syncs a folder's entries (a rename in it), where the OS lets a folder be opened (not Windows). */
export async function syncDir(dir: string): Promise<void> {
  if (process.platform === "win32") return;
  const h = await open(dir, "r");
  try {
    await h.sync();
  } finally {
    await h.close();
  }
}

/** Writes are one at a time per server data (read, change, write a temporary, rename). */
const writing = new Map<string, Promise<unknown>>();

/** Changes the record through `change`, written temp-then-rename, one change at a time per server data. */
function updateRecord(serverData: string, change: (entries: ExportRecordEntry[]) => ExportRecordEntry[]): Promise<void> {
  const prev = writing.get(serverData) ?? Promise.resolve();
  const next = prev.then(async () => {
    const entries = change(await readExportRecord(serverData));
    const target = join(serverData, ...EXPORTS_RECORD);
    await mkdir(dirname(target), { recursive: true });
    const tmp = `${target}.${process.pid}.tmp`;
    // Synced, the folder too (#942 review round 4): a removal's record must survive a power loss.
    const h = await open(tmp, "w", 0o600);
    try {
      await h.writeFile(`${JSON.stringify({ version: 1, exports: entries })}\n`);
      await h.sync();
    } finally {
      await h.close();
    }
    await rename(tmp, target);
    await syncDir(dirname(target));
  });
  const settled = next.catch(() => undefined);
  writing.set(serverData, settled);
  void settled.then(() => {
    if (writing.get(serverData) === settled) writing.delete(serverData);
  });
  return next;
}

/** Records (or replaces) `entry` for its job; settled entries beyond [`MAX_EXPORT_RECORDS`] are dropped, the oldest first. */
export function recordExport(serverData: string, entry: ExportRecordEntry): Promise<void> {
  return updateRecord(serverData, (all) => {
    const entries = [...all.filter((e) => e.job !== entry.job), entry];
    for (let i = 0; entries.length > MAX_EXPORT_RECORDS && i < entries.length - 1; ) {
      if (entries[i]!.settled === true) entries.splice(i, 1);
      else i++;
    }
    return entries;
  });
}

/** Drops the entries `gone` names (a removal the sweep settled). */
export function dropExports(serverData: string, gone: (e: ExportRecordEntry) => boolean): Promise<void> {
  return updateRecord(serverData, (entries) => entries.filter((e) => !gone(e)));
}

/**
 * A file export's pending removal (`<job>:remove:<key>`, #942 review rounds 3-4 and 6, the key a digest of what it removes; a move
 * that landed after its call was refused, `<job>:late:<stage|place>:<i>:<nonce>`, round 5; an
 * earlier build's `<job>:remove:<i>`): never settled (so never pruned), whatever its job's state;
 * only dropped once the removal settles (removed, gone, or another file's), by the export's undo or
 * the start-up sweep, or once a re-run answers that very file as placed.
 */
export const isPendingRemoval = (job: string): boolean => /:(?:remove|late:(?:stage|place))(?::[0-9]+)+$/u.test(job);

/** Marks the entries whose job `ended` says has ended (it can run no hook again): prunable from then on. A pending removal is never marked. */
export function settleExports(serverData: string, ended: (job: string) => boolean): Promise<void> {
  return updateRecord(serverData, (entries) => entries.map((e) => (e.settled !== true && !isPendingRemoval(e.job) && ended(e.job) ? { ...e, settled: true } : e)));
}

/**
 * Keeps the record's `settled` marks true to the jobs (`wiring.ts`, once the engine runs): at
 * start, every unsettled entry whose job is terminal or no longer in the store (`JOB_NOT_FOUND`;
 * any other failure leaves it unsettled) is settled; then each `kind` job settles as it ends. An
 * entry of a file export's step (`<job>:<role>:<i>`) is looked up by its job; a pending removal
 * (`isPendingRemoval`) is never settled here.
 */
export async function exportRecordSettler(
  serverData: string,
  engine: { readonly onDone: (listener: (job: JobView) => void) => unknown; readonly get: (id: string) => Effect.Effect<JobView, FinError> },
  kind = "media.render",
): Promise<void> {
  engine.onDone((job) => {
    if (job.kind === kind) void settleExports(serverData, (id) => id === job.id).catch(() => undefined);
  });
  const ended = new Set<string>();
  for (const e of await readExportRecord(serverData)) {
    if (e.settled === true || isPendingRemoval(e.job)) continue;
    const colon = e.job.indexOf(":");
    const got = await Effect.runPromise(Effect.result(engine.get(colon < 0 ? e.job : e.job.slice(0, colon))));
    if (got._tag === "Success" ? TERMINAL_JOB_STATES.includes(got.success.state) : got.failure.code === "JOB_NOT_FOUND") ended.add(e.job);
  }
  if (ended.size > 0) await settleExports(serverData, (id) => ended.has(id));
}
