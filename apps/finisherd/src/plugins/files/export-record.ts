// An export's record of its placements (`placed.json`, beside `out/`) and the refusals a
// placement answers (`export.ts`, 8L Task 6, Decision 6; module docs there, step 4 and Replay).
import { readFile, rename, writeFile } from "node:fs/promises";
import type { FinError } from "@finisher/contracts";
import type { ExportFile } from "@finisher/core-types";
import { finError, toFinError } from "../../errors.ts";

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
  readonly bytes: number;
  readonly blake3: string;
  /** The stage's identity, from the handle written: after the first move. */
  readonly stagedId?: string;
  /** The name the last second move tried (`attempted`: recorded before it). */
  readonly candidate?: string;
  readonly attempted?: boolean;
  /** The placed file and its identity, from the handle moved: after the second move. */
  readonly placed?: { readonly path: string; readonly id: string };
}

export type PlacedRecord = Record<string, PlacedEntry>;

export async function readPlaced(path: string): Promise<PlacedRecord> {
  try {
    const raw = JSON.parse(await readFile(path, "utf8")) as { version?: unknown; files?: unknown };
    return raw.version === 3 && typeof raw.files === "object" && raw.files !== null ? (raw.files as PlacedRecord) : {};
  } catch {
    return {};
  }
}

export async function writePlaced(path: string, files: PlacedRecord): Promise<void> {
  const tmp = `${path}.${process.pid}.tmp`;
  await writeFile(tmp, `${JSON.stringify({ version: 3, files })}\n`, { mode: 0o600 });
  await rename(tmp, path);
}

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

