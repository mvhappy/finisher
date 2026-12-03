// Remote ingest's limits (plan 2026-11-28-remote-ingest Task 5; Owner decision 3, 2026-11-28:
// "free-disk headroom only"). There is **no byte cap** per file, per device or per server: the
// one byte check is the headroom, max(`reserveBytes`, `reservePercent` of the volume), kept free
// after the session's bytes still to come. On the staging volume those are Σ (`bytes` − `offset`)
// of the open and placing sessions (`IngestStore.unwritten`: written bytes already took their
// space, and the free space reported has dropped by them) plus the new file. When the project
// folder is on another volume, its free space must also take the new file with that volume's own
// headroom; on the same volume the file is moved there, not copied, so it is counted once. The
// destination is checked again when the file is placed (Task 7, `destinationRefusal`). Apart from bytes, open sessions
// are capped in number (an abuse limit, not a quota): 8 per device and 64 per server
// (`INGEST_TOO_MANY`).
import { stat, statfs } from "node:fs/promises";
import { dirname } from "node:path";
import { type FinError, INGEST_DEFAULTS, type IngestSettings } from "@finisher/contracts";
import { finError } from "../errors.ts";

/** Open (and placing) sessions one device may hold at once. */
export const MAX_OPEN_PER_DEVICE = 8;
/** Open (and placing) sessions the server holds at once, of every device. */
export const MAX_OPEN_PER_SERVER = 64;

/** A volume as the headroom reads it: the bytes this process may still write, its size, its device id. */
export interface Volume {
  readonly free: number;
  readonly total: number;
  /** `stat().dev` of the path, decimal: two paths on one volume have the same. */
  readonly dev: string;
}

/** `server.ingest` with every field filled (`readServerSettings`, `INGEST_DEFAULTS`). */
export type IngestLimits = { readonly [K in keyof IngestSettings]-?: Exclude<IngestSettings[K], undefined> };

/** The setting as read, each absent field its default. */
export function limitsOf(s: IngestSettings): IngestLimits {
  const d = INGEST_DEFAULTS;
  return { reserveBytes: s.reserveBytes ?? d.reserveBytes, reservePercent: s.reservePercent ?? d.reservePercent, idleHours: s.idleHours ?? d.idleHours, maxAgeDays: s.maxAgeDays ?? d.maxAgeDays, chunkBytes: s.chunkBytes ?? d.chunkBytes };
}

const capped = (n: bigint): number => (n > BigInt(Number.MAX_SAFE_INTEGER) ? Number.MAX_SAFE_INTEGER : Number(n));

/**
 * The volume of `path`, or of its nearest existing ancestor (`media/space.ts`'s `freeBytes`
 * rule). Node's `fs.statfs` answers on every OS (`statfs`, `GetDiskFreeSpaceExW`).
 */
export async function volumeOf(path: string): Promise<Volume> {
  for (let cur = path; ; cur = dirname(cur)) {
    try {
      const [s, st] = await Promise.all([statfs(cur, { bigint: true }), stat(cur, { bigint: true })]);
      return { free: capped(s.bavail * s.bsize), total: capped(s.blocks * s.bsize), dev: String(st.dev) };
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      if ((code !== "ENOENT" && code !== "ENOTDIR") || dirname(cur) === cur) throw e;
    }
  }
}

/** The headroom kept free on a volume of `total` bytes: max(`reserveBytes`, `reservePercent` %). */
export function reserveOf(s: IngestLimits, total: number): number {
  return Math.max(s.reserveBytes, Math.ceil((total * s.reservePercent) / 100));
}

/** `INGEST_TOO_MANY` when a device or the server holds its open sessions' cap. */
export function countRefusal(use: { readonly device: number; readonly server: number }): FinError | undefined {
  const limit = use.device >= MAX_OPEN_PER_DEVICE ? MAX_OPEN_PER_DEVICE : use.server >= MAX_OPEN_PER_SERVER ? MAX_OPEN_PER_SERVER : undefined;
  if (limit === undefined) return undefined;
  const whose = limit === MAX_OPEN_PER_DEVICE ? "this device" : "this server";
  return finError("INGEST_TOO_MANY", `${whose} already has ${limit} uploads open`, { limit }, "Finish or cancel an upload (`ingest.list` shows them), then begin this one.");
}

/** What the headroom check reads: both volumes, the bytes still to come of open sessions, the new file. */
export interface Headroom {
  readonly settings: IngestLimits;
  readonly staging: Volume;
  readonly destination: Volume;
  /** Σ (`bytes` − `offset`) of the open and placing sessions. */
  readonly unwritten: number;
  /** The new session's declared size. */
  readonly bytes: number;
}

const quota = (limit: number, needed: number): FinError =>
  finError(
    "INGEST_QUOTA",
    "the server's disk has no room for this file and its free-space reserve",
    { reason: "disk", limit: Math.max(0, limit), needed },
    "Free space on the server, or wait for uploads in progress to finish, then begin again.",
  );

/**
 * `INGEST_QUOTA {reason: disk, limit, needed}` when the staging volume, after the bytes still to
 * come and the new file, would keep less than its headroom free, or when a project folder on
 * another volume could not take the file and keep its own (`limit`: the bytes that volume could
 * take; `needed`: the file's).
 */
export function headroomRefusal(h: Headroom): FinError | undefined {
  const stagingRoom = h.staging.free - h.unwritten - reserveOf(h.settings, h.staging.total);
  if (stagingRoom < h.bytes) return quota(stagingRoom, h.bytes);
  if (h.destination.dev === h.staging.dev) return undefined;
  const destinationRoom = h.destination.free - reserveOf(h.settings, h.destination.total);
  return destinationRoom < h.bytes ? quota(destinationRoom, h.bytes) : undefined;
}

/**
 * The finish's check (Task 7): `INGEST_QUOTA {reason: disk}` when the project folder lies on
 * another volume than the staging and could not take the file and keep its headroom. On the
 * same volume the staged file is moved, so it needs no room of its own.
 */
export function destinationRefusal(settings: IngestLimits, staging: Volume, destination: Volume, bytes: number): FinError | undefined {
  if (destination.dev === staging.dev) return undefined;
  const room = destination.free - reserveOf(settings, destination.total);
  return room < bytes ? quota(room, bytes) : undefined;
}
