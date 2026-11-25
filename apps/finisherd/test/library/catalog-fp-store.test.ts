// How the catalog stores fingerprints (#643): catalog `core` step 4 turns each `fp2:` and 64
// lowercase hex value in `files.fp` and `stages.fp` into a 33-byte BLOB (kind tag 0x02, then
// the digest), which keeps a real catalog within 1 KiB per file. Any other value stays text.
// Every reader still answers the text form, before the step and after it, and every writer
// takes the text form.
import { DatabaseSync } from "node:sqlite";
import { describe, expect, test } from "vitest";
import { migrations, versions } from "../../src/library/catalog/core/index.ts";
import { FP_PARAM } from "../../src/library/catalog/core/fp-store.ts";
import { coreOps } from "../../src/library/catalog/core/ops.ts";
import { coreQueries } from "../../src/library/catalog/core/queries.ts";

const FP_A = `fp2:${"0123456789abcdef".repeat(4)}`;
const FP_B = `fp2:${"fedcba9876543210".repeat(4)}`;
/** Not `fp2:` and 64 lowercase hex: kept as text, so each reads back as written. */
const ODD = ["fp2:a", `fp2:${"AB".repeat(32)}`, `fp1:${"c".repeat(64)}`, `fp2:${"g".repeat(64)}`] as const;

function atStep(n: number): DatabaseSync {
  const db = new DatabaseSync(":memory:");
  for (const m of migrations.slice(0, n)) m.up(db);
  return db;
}

/** Adds a file row in the root (with its FTS row), `fp` as step 3 stored it or (`stored`) as step 4 does; answers its id. */
function addFile(
  db: DatabaseSync,
  name: string,
  fp: string | null,
  o: { state?: string; probeVersion?: number | null; at?: number; stored?: boolean } = {},
): number {
  const r = db
    .prepare(
      "INSERT INTO files (dirId, name, nameNfc, relKey, ext, size, mtimeNs, fp, probeVersion, state, missingSince, firstSeen, lastSeen, lastChange) " +
        `VALUES (1, ?, ?, ?, 'mov', 10, 5, ${o.stored === true ? FP_PARAM : "?"}, ?, ?, ?, 0, 0, ?) RETURNING id`,
    )
    .get(Buffer.from(name), name, name.toLowerCase(), fp, o.probeVersion === undefined ? 1 : o.probeVersion, o.state ?? "present", o.state === "missing" ? 1 : null, o.at ?? 0) as {
    id: number;
  };
  db.prepare("INSERT INTO names (rowid, name, dir) VALUES (?, ?, '')").run(r.id, name);
  return r.id;
}

const stage = (fp: string) => ({ fp, stage: "proxy540", version: "v1", state: "done" as const, at: 1 });

/** What every fingerprint reader answers. */
function readAll(db: DatabaseSync, ids: ReadonlyArray<number>) {
  const fps = [FP_A, FP_B, ...ODD];
  return {
    files: coreQueries.files(db, { limit: 500 }).files,
    file: ids.map((fileId) => coreQueries.file(db, { fileId })),
    lookup: coreQueries.lookup(db, { fingerprints: fps }).matches,
    search: coreQueries.search(db, { query: "take", limit: 50 }).hits.map((h) => [h.id, h.fp]),
    stageRows: coreQueries.stageRows(db, {}).rows,
    stageRowsByFp: coreQueries.stageRows(db, { fps }).rows,
    pendingStage: coreOps.pending(db, { stage: "proxy540", version: "v2", limit: 100 }).files,
    pendingFps: coreOps.pending(db, { stage: "proxy540", version: "v2", limit: 100, fps: [FP_A, ODD[1]] }).files.map((f) => f.fp),
  };
}

const storage = (db: DatabaseSync, table: "files" | "stages") =>
  db.prepare(`SELECT typeof(fp) AS t, length(fp) AS n, hex(fp) AS h FROM ${table} WHERE fp IS NOT NULL ORDER BY hex(fp)`).all();

const FILES: ReadonlyArray<[string, string | null, { state?: string; probeVersion?: null }?]> = [
  ["take A.mov", FP_A],
  ["take A copy.mov", FP_A],
  ["take A gone.mov", FP_A, { state: "missing" }],
  ["take B.mov", FP_B],
  ...ODD.map((fp, i): [string, string] => [`take odd ${i}.mov`, fp]),
  ["take never.mov", null, { probeVersion: null }],
];
const IDS = FILES.map((_, i) => i + 1);

/** `FILES` and their stage rows (stage v1, so `pending` at v2 takes each fingerprint once), as step 3 or step 4 stores them. */
function populate(db: DatabaseSync, stored: boolean): DatabaseSync {
  FILES.forEach(([name, fp, o], i) => addFile(db, name, fp, { ...o, at: i + 1, stored }));
  const add = db.prepare(`INSERT INTO stages (fp, stage, version, state, at) VALUES (${stored ? FP_PARAM : "?"}, ?, 'v1', 'done', 1)`);
  for (const [fp, st] of [[FP_A, "proxy540"], [FP_A, "thumbs"], [FP_B, "proxy540"], ...ODD.map((fp) => [fp, "proxy540"])]) add.run(fp!, st!);
  return db;
}

describe("catalog core step 4", () => {
  test("step_4_stores_fp2_as_a_tagged_blob_and_every_reader_answers_the_same_text", () => {
    expect(migrations.map((m) => m.n)).toEqual([1, 2, 3, 4]);
    expect(versions).toEqual({ formatVersion: 4, minReaderVersion: 4 });
    // The same rows written at step 3 (text, then migrated) and at step 4 (by today's writers).
    const db = populate(atStep(3), false);
    const fresh = populate(atStep(4), true);
    migrations[3]!.up(db);

    const after = readAll(db, IDS);
    expect(after).toEqual(readAll(fresh, IDS));
    expect(Object.fromEntries(after.files.map((f) => [f.id, f.fp]))).toEqual(Object.fromEntries(FILES.map(([, fp], i) => [i + 1, fp])));
    expect(after.lookup.map((m) => [m.key, m.file.id])).toEqual([[FP_A, 1], [FP_A, 2], [FP_A, 3], [FP_B, 4], ...ODD.map((fp, i) => [fp, 5 + i])]);
    expect(after.search).toHaveLength(FILES.length);
    expect(after.stageRows.map((r) => [r.stage, r.fp])).toEqual([
      ...[FP_A, FP_B, ...ODD].sort().map((fp) => ["proxy540", fp]),
      ["thumbs", FP_A],
    ]);
    expect(after.stageRowsByFp).toEqual(after.stageRows);
    expect(after.file.map((f) => [f.matches[0]!.fp, f.stages.length])).toEqual(FILES.map(([, fp]) => [fp, fp === FP_A ? 2 : fp === null ? 0 : 1]));
    expect(after.pendingStage.map((f) => [f.fileId, f.fp])).toEqual([[1, FP_A], [4, FP_B], ...ODD.map((fp, i) => [5 + i, fp])]);
    expect(after.pendingFps).toEqual([FP_A, ODD[1]]);
    const blob = (fp: string) => ({ t: "blob", n: 33, h: `02${fp.slice(4).toUpperCase()}` });
    const text = (fp: string) => ({ t: "text", n: fp.length, h: Buffer.from(fp).toString("hex").toUpperCase() });
    const sorted = (rows: Array<{ h: string }>) => [...rows].sort((a, b) => (a.h < b.h ? -1 : a.h > b.h ? 1 : 0));
    expect(storage(db, "files")).toEqual(sorted([blob(FP_A), blob(FP_A), blob(FP_A), blob(FP_B), ...ODD.map(text)]));
    expect(storage(db, "stages")).toEqual(sorted([blob(FP_A), blob(FP_A), blob(FP_B), ...ODD.map(text)]));
    expect(db.prepare("PRAGMA integrity_check").get()).toEqual({ integrity_check: "ok" });
  });

  test("writers_take_the_text_form_and_store_it_compactly", () => {
    const db = atStep(4);
    const gone = addFile(db, "take B gone.mov", FP_B, { state: "missing", stored: true });
    const fresh = addFile(db, "take fresh.mov", null, { probeVersion: null });
    const probe = { kind: "media", fingerprint: FP_A, size: 10 };
    const probed = (fileId: number, fp: string) => ({ fileId, size: 10, mtimeNs: "5", fp, probe: { ...probe, fingerprint: fp }, probeVersion: 1, state: "present", kind: "media" });
    expect(coreOps.applyProbed(db, { results: [probed(fresh, FP_A)] })).toMatchObject({ updated: 1, probed: [{ fileId: fresh, fp: FP_A }] });
    expect(coreQueries.file(db, { fileId: fresh }).matches[0]).toMatchObject({ fp: FP_A, probe: { fingerprint: FP_A } });
    // A first fingerprint equal to a missing row's is a move: the lookup by fingerprint matches the stored form.
    const moved = addFile(db, "take B moved.mov", null, { probeVersion: null });
    expect(coreOps.applyProbed(db, { results: [probed(moved, FP_B)] }).moved).toEqual([{ from: moved, to: gone }]);
    coreOps.stagesSet(db, { rows: [stage(FP_A)] });
    coreOps.stagesSet(db, { rows: [{ ...stage(FP_A), state: "failed", code: "X", attempts: 2 }] });
    expect(coreQueries.stageRows(db, { fps: [FP_A] }).rows).toMatchObject([{ fp: FP_A, state: "failed", attempts: 2 }]);
    expect(coreQueries.file(db, { fileId: fresh }).stages).toMatchObject([{ stage: "proxy540", state: "failed" }]);
    expect(coreQueries.lookup(db, { fingerprints: [FP_A, FP_B] }).matches.map((m) => [m.key, m.file.id])).toEqual([
      [FP_B, gone],
      [FP_A, fresh],
    ]);
    expect(storage(db, "files").map((r) => [(r as { t: string }).t, (r as { n: number }).n])).toEqual([["blob", 33], ["blob", 33]]);
    expect(storage(db, "stages").map((r) => [(r as { t: string }).t, (r as { n: number }).n])).toEqual([["blob", 33]]);
  });
});
