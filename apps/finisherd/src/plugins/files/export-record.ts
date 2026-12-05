// An export's record of its placements (`placed.json`, beside `out/`) and the refusals a
// placement answers (`export.ts`, 8L Task 6, Decision 6; module docs there, step 4 and Replay).
import { randomBytes } from "node:crypto";
import { open, readFile, rename } from "node:fs/promises";
import { dirname, isAbsolute } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { ExportFile } from "@finisher/core-types";
import { finError, toFinError } from "../../errors.ts";
import { syncDir } from "../../media/exports-record.ts";

/** The highest `-<n>` a taken name gains before the placement gives up. */
export const MAX_SUFFIX = 999;
/** The job directory's record of an export's placements (beside `out/`). */
export const PLACED = "placed.json";

export const destinationRefused = (reason: string, file: ExportFile, more: Record<string, unknown> = {}): FinError =>
  finError("EXPORT_DESTINATION", `the export's files cannot be placed there: ${reason}`, { reason, file, ...more }, "choose another --out (a folder of the project, outside .finisher/ and assets/)");

/** `name`, or `<stem>-<n>.<ext>` (a name with no extension: `<name>-<n>`). */
export function suffixed(name: string, n: number): string {
  if (n === 0) return name;
  const dot = name.lastIndexOf(".");
  return dot > 0 ? `${name.slice(0, dot)}-${n}${name.slice(dot)}` : `${name}-${n}`;
}

/** A file's evidence in `placed.json` (module docs, replay). */
export interface PlacedEntry {
  /** The stage (absolute) and its attempt `k`, with the checked size and hash: before the first move. */
  readonly stage: string;
  readonly k: number;
  /** The attempt's random nonce (a decimal `u64`): in the stage's name and its copy's temporary's (#942 review round 3). */
  readonly nonce: string;
  readonly bytes: number;
  readonly blake3: string;
  /** The stage's identity, from the handle written: after the first move; with its birth time where the file system keeps one (#942 review round 4). */
  readonly stagedId?: string;
  readonly stagedBirth?: string;
  /** The name the last second move tried (`attempted`: recorded before it), and the nonce of its copy's temporary. */
  readonly candidate?: string;
  readonly attempted?: boolean;
  readonly placeNonce?: string;
  /** The placed file and its identity, from the handle moved: after the second move. */
  readonly placed?: { readonly path: string; readonly id: string; readonly birth?: string };
}

export type PlacedRecord = Record<string, PlacedEntry>;

/**
 * The folder an export's moves are confined to and walked from (`Where`'s `walkRoot`, of identity
 * `walkRootId`): recorded with the first entry, before any move (#942 review round 5), so an undo
 * reaches every file of the record even when the destination cannot be resolved again.
 */
export interface PlacedAnchor {
  readonly walkRoot: string;
  readonly walkRootId: string;
}

/** `placed.json` read whole: its files and, once a move was recorded, their anchor. */
export interface PlacedFile {
  readonly files: PlacedRecord;
  readonly anchor?: PlacedAnchor;
}

/** The record's version: a record of another is never read as one of this. */
const VERSION = 4;

const ID = /^[0-9]+:[0-9]+$/u;
const NONCE = /^[0-9]{1,20}$/u;
/** A birth time: nanoseconds since the epoch, decimal. */
export const BIRTH = /^[1-9][0-9]{0,38}$/u;
const HASH = /^[0-9a-f]{64}$/u;
const count = (v: unknown): boolean => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;
const absolute = (v: unknown): boolean => typeof v === "string" && isAbsolute(v) && !v.includes("\0");
const optional = (v: unknown, ok: (v: unknown) => boolean): boolean => v === undefined || ok(v);

/** Whether `e` is a whole entry (every field of its type; nothing else is read as one). */
function entryOk(e: unknown): e is PlacedEntry {
  if (typeof e !== "object" || e === null || Array.isArray(e)) return false;
  const r = e as Record<string, unknown>;
  const placed = r.placed as Record<string, unknown> | undefined;
  return (
    absolute(r.stage) &&
    count(r.k) &&
    typeof r.nonce === "string" &&
    NONCE.test(r.nonce) &&
    count(r.bytes) &&
    typeof r.blake3 === "string" &&
    HASH.test(r.blake3) &&
    optional(r.stagedId, (v) => typeof v === "string" && ID.test(v)) &&
    optional(r.stagedBirth, (v) => typeof v === "string" && BIRTH.test(v)) &&
    optional(r.candidate, absolute) &&
    optional(r.attempted, (v) => typeof v === "boolean") &&
    optional(r.placeNonce, (v) => typeof v === "string" && NONCE.test(v)) &&
    optional(placed, (v) => typeof v === "object" && v !== null && absolute(placed!.path) && typeof placed!.id === "string" && ID.test(placed!.id) && optional(placed!.birth, (b) => typeof b === "string" && BIRTH.test(b)))
  );
}

/**
 * The record at `path`: none yet (no files), the record, or `undefined` when it cannot be read or
 * is not a whole record of this version (#942 review round 3): a corrupt record is never taken
 * for an empty one, which would forget what the export placed.
 */
export async function readPlaced(path: string): Promise<PlacedFile | undefined> {
  let text: string;
  try {
    text = await readFile(path, "utf8");
  } catch (e) {
    return (e as { code?: unknown }).code === "ENOENT" ? { files: {} } : undefined;
  }
  try {
    const raw = JSON.parse(text) as { version?: unknown; files?: unknown; root?: unknown; rootId?: unknown };
    if (raw.version !== VERSION || typeof raw.files !== "object" || raw.files === null || Array.isArray(raw.files)) return undefined;
    const files = raw.files as Record<string, unknown>;
    if (!Object.values(files).every(entryOk)) return undefined;
    if (raw.root === undefined && raw.rootId === undefined) return { files: files as PlacedRecord };
    if (!absolute(raw.root) || typeof raw.rootId !== "string" || !ID.test(raw.rootId)) return undefined;
    return { files: files as PlacedRecord, anchor: { walkRoot: raw.root as string, walkRootId: raw.rootId } };
  } catch {
    return undefined;
  }
}

/** Writes the record durably, with its anchor: a temporary written and synced, renamed over the record, the folder synced. */
export async function writePlaced(path: string, files: PlacedRecord, anchor?: PlacedAnchor): Promise<void> {
  const tmp = `${path}.${process.pid}.tmp`;
  const h = await open(tmp, "w", 0o600);
  try {
    await h.writeFile(`${JSON.stringify({ version: VERSION, ...(anchor === undefined ? {} : { root: anchor.walkRoot, rootId: anchor.walkRootId }), files })}\n`);
    await h.sync();
  } finally {
    await h.close();
  }
  await rename(tmp, path);
  await syncDir(dirname(path));
}

/** A random nonce, a decimal `u64`: unguessable before it is recorded. */
export const newNonce = (): string => randomBytes(8).readBigUInt64BE().toString();

/** A move's refusal as the export's: never a server path (`file` is the target's report). */
export function moveError(e: unknown, file: ExportFile, name: string): FinError {
  const f = toFinError(e);
  if (f.code !== "SHM_REFUSED") return f;
  const why = (f.details as { reason?: unknown } | undefined)?.reason;
  if (why === "escapes") return destinationRefused("protected", file);
  if (why === "noSpace") return destinationRefused("space", file);
  if (why === "changed") return finError("FILE_OUTPUT_INVALID", "an output of the export changed while it was placed", { file: name, reason: "changed" }, "run the file command again");
  return destinationRefused("notWritable", file, typeof why === "string" ? { cause: why } : {});
}

export const reasonOf = (e: unknown): unknown => {
  const f = toFinError(e);
  return f.code === "SHM_REFUSED" ? (f.details as { reason?: unknown } | undefined)?.reason : undefined;
};
