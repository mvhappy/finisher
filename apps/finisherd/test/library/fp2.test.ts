// The library catalog at `fp2` (plan arch-schema9 Task 12, arch D40): catalog `core` step 3
// clears schema 8's `fp1` fingerprints and queues their rows for the probe stage, which refills
// them with `fp2` at its normal pace; a touch (mtime only) leaves a file's `fp2` as it was; a
// lookup by `fp2` finds a copy in another library, and one by `fp1` finds nothing.
import { utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { libraryProbeVersion } from "@finisher/fin-node";
import { afterEach, describe, expect, test } from "vitest";
import { addLibrary, scanLibrary } from "../../src/library/admin.ts";
import type { FileRow } from "../../src/library/catalog/core/queries.ts";
import { migrations, versions } from "../../src/library/catalog/core/index.ts";
import { coreOps } from "../../src/library/catalog/core/ops.ts";
import { catalogPath } from "../../src/library/catalog/open.ts";
import { lookupLibraries } from "../../src/library/lookup.ts";
import { exec } from "../../src/library/service.ts";
import { run } from "../support/jobs.ts";
import { distinctPng, tree } from "./support/kinds.ts";
import { type LiveRig, closeLiveRigs, liveRig, liveRoots } from "./support/live.ts";

afterEach(closeLiveRigs, 60_000);

const ACTOR = { kind: "local", id: "test" } as const;
const WAIT = 60_000;
const BASE_S = 1_700_000_000;
const FP2 = /^fp2:[0-9a-f]{64}$/;

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function eventually<A>(f: () => Promise<A | undefined | false>, ms = WAIT): Promise<A> {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v !== undefined && v !== false) return v;
    if (Date.now() > end) throw new Error("condition not met in time");
    await sleep(50);
  }
}

describe("catalog core step 3", () => {
  /** A catalog at step 2 with one row per case the step must tell apart. */
  function atStep2(): DatabaseSync {
    const db = new DatabaseSync(":memory:");
    for (const m of migrations.slice(0, 2)) m.up(db);
    const add = db.prepare(
      "INSERT INTO files (dirId, name, nameNfc, relKey, ext, size, mtimeNs, fp, fullHash, probeVersion, state, code, firstSeen, lastSeen, lastChange) " +
        "VALUES (1, ?, ?, ?, 'png', 10, 5, ?, ?, ?, ?, ?, 0, 0, ?)",
    );
    const rows: Array<[string, string | null, string | null, number | null, string, string | null]> = [
      ["present.png", "fp1:aa", `blake3:${"a".repeat(64)}`, 9, "present", null],
      ["failed.png", "fp1:bb", null, 9, "probeFailed", "UNSUPPORTED_CONTAINER"],
      ["skipped.png", null, null, 9, "skipped", "METADATA_ONLY"],
      ["missing.png", "fp1:cc", null, 9, "missing", "FILE_NOT_FOUND"],
      ["fresh.png", `fp2:${"d".repeat(64)}`, null, 9, "present", null],
      ["never.png", null, null, null, "present", null],
    ];
    rows.forEach(([name, fp, hash, pv, state, code], i) => add.run(Buffer.from(name), name, name, fp, hash, pv, state, code, i));
    const stage = db.prepare("INSERT INTO stages (fp, stage, version, state, at) VALUES (?, 'proxy540', 'v1', 'done', 1)");
    stage.run("fp1:aa");
    stage.run(`fp2:${"d".repeat(64)}`);
    return db;
  }

  test("step_3_clears_fp1_and_queues_its_rows_for_the_probe", () => {
    const db = atStep2();
    expect(migrations.map((m) => m.n)).toEqual([1, 2, 3]);
    expect(versions).toEqual({ formatVersion: 3, minReaderVersion: 3 });
    migrations[2]!.up(db);
    const rows = Object.fromEntries(
      (db.prepare("SELECT nameNfc, fp, fullHash, probeVersion, state, code FROM files ORDER BY id").all() as Array<Record<string, unknown>>).map((r) => [r.nameNfc, r]),
    );
    expect(rows["present.png"]).toMatchObject({ fp: null, fullHash: `blake3:${"a".repeat(64)}`, probeVersion: null, state: "present" });
    expect(rows["failed.png"]).toMatchObject({ fp: null, probeVersion: 0, state: "probeFailed", code: "UNSUPPORTED_CONTAINER" });
    expect(rows["skipped.png"]).toMatchObject({ fp: null, probeVersion: 9, state: "skipped" });
    expect(rows["missing.png"]).toMatchObject({ fp: null, probeVersion: null, state: "missing" });
    expect(rows["fresh.png"]).toMatchObject({ fp: `fp2:${"d".repeat(64)}`, probeVersion: 9 });
    // The probe stage takes every row that had an `fp1` and is there to read, and the never-probed one.
    const pending = coreOps.pending(db, { stage: "probe", probeVersion: 9, exts: null, limit: 100 }).files.map((f) => f.fileId);
    const id = (n: string) => (db.prepare("SELECT id FROM files WHERE nameNfc = ?").get(n) as { id: number }).id;
    expect(pending.sort()).toEqual([id("present.png"), id("failed.png"), id("never.png")].sort());
    // Stage rows keyed by an `fp1` name no file any more; `fp2` ones stay.
    expect(db.prepare("SELECT fp FROM stages ORDER BY fp").all()).toEqual([{ fp: `fp2:${"d".repeat(64)}` }]);
  });
});

/** The files of `lib` by name, once each of `names` has an `fp2`. */
async function withFp2(rig: LiveRig, lib: string, names: ReadonlyArray<string>): Promise<Record<string, FileRow>> {
  return eventually(async () => {
    const rows = (await exec(rig.catalogs.reader.files(lib, { limit: 500 }))).files;
    const by = Object.fromEntries(rows.map((r) => [r.nameNfc, r]));
    return names.every((n) => FP2.test(by[n]?.fp ?? "")) ? by : undefined;
  });
}

async function add(rig: LiveRig, root: string): Promise<string> {
  const { library, job } = await addLibrary(rig.svc, { root }, ACTOR);
  expect((await rig.t.wait(job!.id, WAIT)).state).toBe("succeeded");
  return library.id;
}

/** Turns a step-3 catalog back into what schema 8 left: `fp1` values, step 3 not applied. */
function backToStep2(path: string): void {
  const db = new DatabaseSync(path);
  try {
    db.exec(`
      UPDATE files SET fp = 'fp1:' || substr(fp, 5) WHERE fp IS NOT NULL;
      INSERT INTO stages (fp, stage, version, state, at) SELECT fp, 'proxy540', 'v1', 'done', 1 FROM files WHERE fp IS NOT NULL;
      DELETE FROM migrations WHERE chain = 'core' AND n = 3;
      UPDATE meta SET value = '2' WHERE key = 'formatVersion.core';
      UPDATE meta SET value = '1' WHERE key = 'minReaderVersion.core';
    `);
  } finally {
    db.close();
  }
}

describe("fp2 in the live catalog", () => {
  test("rows_reprobed_once_to_fp2_touch_keeps_it_and_lookup_finds_a_copy_elsewhere", { timeout: 180_000 }, async () => {
    const roots = liveRoots();
    const rootA = join(roots, "a");
    const rootB = join(roots, "b");
    tree(rootA, { "": ["x.png", "y.png"] });
    tree(rootB, { "": ["copy of x.png"] });
    writeFileSync(join(rootA, "x.png"), distinctPng("x"));
    writeFileSync(join(rootA, "y.png"), distinctPng("y"));
    writeFileSync(join(rootB, "copy of x.png"), distinctPng("x"));
    // The copy has its own mtime: `fp2` reads none.
    utimesSync(join(rootA, "x.png"), BASE_S, BASE_S);
    utimesSync(join(rootB, "copy of x.png"), BASE_S + 500, BASE_S + 500);
    let rig = await liveRig();
    const a = await add(rig, rootA);
    const b = await add(rig, rootB);
    const first = await withFp2(rig, a, ["x.png", "y.png"]);
    const fpX = first["x.png"]!.fp!;
    expect((await withFp2(rig, b, ["copy of x.png"]))["copy of x.png"]!.fp).toBe(fpX);

    // A server data folder from before the step: every row holds `fp1`.
    await rig.close();
    for (const lib of [a, b]) backToStep2(catalogPath(rig.serverData, lib));
    rig = await liveRig({ serverData: rig.serverData });
    const after = await withFp2(rig, a, ["x.png", "y.png"]);
    expect(after["x.png"]!.fp).toBe(fpX);
    expect(after["y.png"]!.fp).toBe(first["y.png"]!.fp);
    expect((await withFp2(rig, b, ["copy of x.png"]))["copy of x.png"]!.fp).toBe(fpX);
    // Probed once: at this version, with nothing left for the probe stage, and the `fp1` stage rows gone.
    for (const lib of [a, b]) {
      const rows = (await exec(rig.catalogs.reader.files(lib, { limit: 500 }))).files;
      expect(rows.every((r) => r.probeVersion === libraryProbeVersion())).toBe(true);
      expect((await exec(rig.catalogs.indexer.pending(lib, { stage: "probe", probeVersion: libraryProbeVersion(), exts: null, limit: 100 }))).files).toEqual([]);
      const stages = (await exec(rig.catalogs.reader.stageRows(lib, {}))).rows;
      expect(stages.filter((r) => r.fp.startsWith("fp1:"))).toEqual([]);
    }

    // Touched (mtime only): the row is re-read as changed and keeps its `fp2`.
    utimesSync(join(rootA, "x.png"), BASE_S + 1000, BASE_S + 1000);
    expect((await rig.t.wait((await scanLibrary(rig.svc, a, { full: true })).id, WAIT)).state).toBe("succeeded");
    const touched = await eventually(async () => {
      const r = (await withFp2(rig, a, ["x.png"]))["x.png"]!;
      return r.mtimeNs !== after["x.png"]!.mtimeNs ? r : undefined;
    });
    expect(touched.fp).toBe(fpX);

    // Lookup by `fp2` finds the copy in the other library; by `fp1` nothing.
    const found = await run(lookupLibraries(rig.catalogs.reader, { libraries: [a, b], fingerprints: [fpX] }));
    expect(found.matches.map((m) => [m.library, m.display])).toEqual([
      [a, "x.png"],
      [b, "copy of x.png"],
    ]);
    const fp1 = `fp1:${fpX.slice(4)}`;
    expect((await run(lookupLibraries(rig.catalogs.reader, { libraries: [a, b], fingerprints: [fp1] }))).matches).toEqual([]);
  });
});
