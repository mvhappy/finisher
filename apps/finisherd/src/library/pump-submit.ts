// The probe and hash jobs of a library (plan 5D Decisions 14, 38), split out of `pump.ts`:
// `submitProbe` (the pump's built-in `probe` stage and `library.probe`) and `submitHash`.
import type { JobView, Priority } from "@finisher/contracts";
import { FinError } from "@finisher/contracts";
import { libraryProbeVersion } from "@finisher/fin-node";
import { Effect } from "effect";
import type { JobEngine } from "../jobs/api.ts";
import { hashParams, probeParams } from "./kind-params.ts";
import type { PumpDeps } from "./pump.ts";
import type { LibraryPoolBook } from "./pools.ts";
import type { LibraryRow, Registry } from "./registry.ts";
import { SYSTEM_OWNER, exec } from "./states.ts";

/**
 * A `library.probe` job of up to 256 catalogued files of `row`. A metadata-only library
 * (Decision 14) opens nothing: the files are recorded `skipped` with `METADATA_ONLY` (and
 * reported as `probed`), and no job is submitted.
 */
export async function submitProbe(
  d: Pick<PumpDeps, "catalogs" | "engine" | "book" | "files">,
  row: LibraryRow,
  fileIds: ReadonlyArray<number>,
  priority?: Priority,
): Promise<{ job?: JobView; skipped: number }> {
  const params = probeParams(row, fileIds, d.book.readSlots(row.id));
  if (params !== undefined) {
    const job = await exec(d.engine.submit(SYSTEM_OWNER, { kind: "library.probe", params, library: row.id, ...(priority === undefined ? {} : { priority }) }));
    return { job, skipped: 0 };
  }
  const { lines } = await exec(d.catalogs.reader.fileLines(row.id, { fileIds: [...fileIds], hydrate: true }));
  const version = libraryProbeVersion();
  const rows = lines.map((l) => ({ fileId: l.id, size: l.expect.size, mtimeNs: l.expect.mtimeNs, probeVersion: version, state: "skipped" as const, code: "METADATA_ONLY" }));
  if (rows.length === 0) return { skipped: 0 };
  const applied = await exec(d.catalogs.indexer.applyProbed(row.id, rows));
  for (const p of applied.probed ?? []) d.files.emit({ type: "probed", library: row.id, fileId: p.fileId, ...(p.fp === null ? {} : { fp: p.fp }) });
  return { skipped: applied.updated };
}

/** A `library.hash` job of up to 64 catalogued files (Decision 38); `LIBRARY_METADATA_ONLY` for a metadata-only library. */
export function submitHash(
  d: { readonly registry: Pick<Registry, "get">; readonly engine: Pick<JobEngine, "submit">; readonly book: LibraryPoolBook },
  library: string,
  fileIds: ReadonlyArray<number>,
): Effect.Effect<JobView, FinError> {
  return Effect.suspend(() => {
    const row = d.registry.get(library);
    if (row === undefined) return Effect.fail(new FinError({ code: "LIBRARY_NOT_FOUND", message: "there is no such library", details: { id: library } }));
    const params = Effect.try({ try: () => hashParams(row, fileIds, d.book.readSlots(library)), catch: (e) => new FinError({ code: "INVALID_REQUEST", message: String((e as Error).message), details: {} }) });
    return Effect.flatMap(params, (p) =>
      p === undefined
        ? Effect.fail(new FinError({ code: "LIBRARY_METADATA_ONLY", message: "the library is catalogued from metadata only", details: { id: library } }))
        : d.engine.submit(SYSTEM_OWNER, { kind: "library.hash", params: p, library }),
    );
  });
}
