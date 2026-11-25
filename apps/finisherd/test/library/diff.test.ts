// The catalog diff, case by case (plan 5D Task 7b, Decisions 11, 18, 22, 25). The property
// test (`diff.property.test.ts`) covers the combinations; these pin each rule's meaning.
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { ScanBatch, ScanEntry } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { Catalogs } from "../../src/library/catalog/client.ts";
import { catalogPath } from "../../src/library/catalog/open.ts";
import { type Scratch, dirEntry, done, entry, failCode, newLib, rel, run, scratch, stopAll, threads, writeBatch } from "./support/catalog.ts";

let s: Scratch;
let c: Catalogs;
let now: number;
let lib: string;
/** Each job's attempt start, taken at its first file. */
let starts: Map<string, number>;
beforeEach(async () => {
  starts = new Map();
  s = scratch();
  now = 1_800_000_000_000;
  c = await threads(s, { clock: () => now });
  lib = newLib();
  await run(c.indexer.open(lib));
});
afterEach(async () => {
  await stopAll();
  s.cleanup();
});

const id = (n: number): string => Buffer.from(n.toString(16).padStart(16, "0"), "hex").toString("base64");
const withDev = (e: ScanEntry): ScanEntry => ({ ...e, dev: "64769" });

/** Applies `batches` as one file of `job` (its own `out/`), `now` advanced first. */
async function apply(job: string, batches: ScanBatch[], gen = 1) {
  now += 1000;
  const out = join(s.jobsRoot, job, "out");
  mkdirSync(out, { recursive: true });
  return run(c.indexer.applyBatchFile(lib, writeBatch(out, batches), { gen, startedAt: await startOf(job) }));
}

async function startOf(job: string): Promise<number> {
  let t = starts.get(job);
  if (t === undefined) {
    t = await run(c.indexer.attemptStart(lib));
    starts.set(job, t);
  }
  return t;
}

const batch = (entries: ScanEntry[], dirsDone: ScanBatch["dirsDone"]): ScanBatch[] => [{ seq: 1, entries, dirsDone }];

/** One batch file of `job` (its own `out/`), `now` advanced first. */
function writeBatchOf(job: string, entries: ScanEntry[], dirsDone: ScanBatch["dirsDone"]): string {
  now += 1000;
  const out = join(s.jobsRoot, job, "out");
  mkdirSync(out, { recursive: true });
  return writeBatch(out, batch(entries, dirsDone));
}

/** The catalog's file rows by display path (`dir/name`). */
function rows(): Record<string, Record<string, unknown>> {
  const db = new DatabaseSync(catalogPath(s.serverData, lib), { readOnly: true });
  try {
    const all = db
      .prepare(
        "SELECT f.id, d.relKey AS dir, f.nameNfc, f.state, f.fp, f.collision, f.hardlink, f.renameOf, f.firstSeen, f.missingSince " +
          "FROM files f JOIN dirs d ON d.id = f.dirId ORDER BY f.id",
      )
      .all() as Array<Record<string, unknown>>;
    return Object.fromEntries(all.map((r) => [`${r.dir === "" ? "" : `${r.dir}/`}${r.nameNfc}`, r]));
  } finally {
    db.close();
  }
}

/** The catalog's file rows in id order (twins share a display path). */
function list(): Array<Record<string, unknown>> {
  const db = new DatabaseSync(catalogPath(s.serverData, lib), { readOnly: true });
  try {
    return db.prepare("SELECT id, nameNfc, state, collision FROM files ORDER BY id").all() as Array<Record<string, unknown>>;
  } finally {
    db.close();
  }
}

const dirRow = (relKey: string) => {
  const db = new DatabaseSync(catalogPath(s.serverData, lib), { readOnly: true });
  try {
    return db.prepare("SELECT state, code, emptySince, emptyJob, CAST(mtimeNs AS TEXT) AS mtimeNs, listedGen FROM dirs WHERE relKey = ?").get(relKey) as Record<string, unknown>;
  } finally {
    db.close();
  }
};

const probe = (fileId: number, fp: string, size = 100) =>
  c.indexer.applyProbed(lib, [{ fileId, size, mtimeNs: "1700000000000000000", fp, probeVersion: 1, state: "present" }]);

/** Real `fp2:` fingerprints, which the catalog stores as 33-byte BLOBs (#643, `core/fp-store.ts`). */
const FP_A = `fp2:${"0123456789abcdef".repeat(4)}`;
const FP_B = `fp2:${"fedcba9876543210".repeat(4)}`;
const FP_C = `fp2:${"00112233445566778899aabbccddeeff".repeat(2)}`;
/** The stored form of `fp`: a BLOB of tag 0x02 and the digest. */
const blobOf = (fp: string) => ({ t: "blob", h: `02${fp.slice(4).toUpperCase()}` });

/** How `table` stores its fingerprints: the files' by display path, the stage rows sorted. */
function storedFps(table: "files" | "stages"): unknown {
  const db = new DatabaseSync(catalogPath(s.serverData, lib), { readOnly: true });
  try {
    if (table === "stages") return db.prepare("SELECT typeof(fp) AS t, hex(fp) AS h FROM stages ORDER BY hex(fp)").all().map((r) => ({ ...r }));
    const all = db
      .prepare("SELECT d.relKey AS dir, f.nameNfc, typeof(f.fp) AS t, hex(f.fp) AS h FROM files f JOIN dirs d ON d.id = f.dirId ORDER BY f.id")
      .all() as Array<Record<string, unknown>>;
    return Object.fromEntries(all.map((r) => [`${r.dir === "" ? "" : `${r.dir}/`}${r.nameNfc}`, { t: r.t, h: r.h }]));
  } finally {
    db.close();
  }
}

/** A root with `A/` holding `a.mov` and `b.mov`, listed completely by job `s1`. */
async function seed(): Promise<void> {
  await apply("s1", batch([dirEntry([], "A"), entry(["A"], "a.mov"), entry(["A"], "b.mov")], [done([], 1), done(["A"], 2)]));
}

describe("listings", () => {
  test("incomplete_dir_marks_nothing_missing", async () => {
    await seed();
    // An error listing, an offline library, and a listing whose first entries were lost.
    expect(await apply("s2", batch([entry(["A"], "a.mov")], [done(["A"], 1, { complete: false, code: "TIMEOUT" })]))).toMatchObject({ missing: 0 });
    expect(dirRow("A")).toMatchObject({ state: "unreadable", code: "TIMEOUT" });
    await run(c.indexer.setOffline(lib, true));
    expect(await apply("s3", batch([entry(["A"], "a.mov")], [done(["A"], 1)]))).toMatchObject({ missing: 0, incomplete: 1 });
    await run(c.indexer.setOffline(lib, false));
    expect(await apply("s4", batch([entry(["A"], "a.mov")], [done(["A"], 2)]))).toMatchObject({ missing: 0, incomplete: 1 });
    expect(Object.values(rows()).map((r) => r.state)).toEqual(["present", "present"]);
    // A complete one marks the absent row and makes the directory present again.
    expect(await apply("s5", batch([entry(["A"], "a.mov")], [done(["A"], 1)]))).toMatchObject({ missing: 1 });
    expect(rows()["A/b.mov"]).toMatchObject({ state: "missing", missingSince: now });
    expect(dirRow("A")).toMatchObject({ state: "present", code: null, listedGen: 1 });
  });

  test("the offline flag survives a restart", async () => {
    await seed();
    await run(c.indexer.setOffline(lib, true));
    await c.shutdown();
    c = await threads(s, { clock: () => now });
    await run(c.indexer.open(lib));
    expect(await apply("s2", batch([], [done(["A"], 0)]))).toMatchObject({ missing: 0, incomplete: 1 });
  });

  test("dir_drop_to_zero_needs_confirmation", async () => {
    await seed();
    const t0 = now + 1000;
    expect(await apply("p1", batch([], [done(["A"], 0, { mtimeNs: "1700000000000000009" })]))).toMatchObject({ suspect: 1, missing: 0 });
    expect(dirRow("A")).toMatchObject({ code: "DIR_EMPTY_SUSPECT", emptySince: t0, emptyJob: "p1", mtimeNs: "1700000000000000001" });
    now = t0 + 29_000; // another job, too soon
    expect(await apply("p2", batch([], [done(["A"], 0)]))).toMatchObject({ suspect: 1, missing: 0 });
    now = t0 + 70_000; // the first job again: no confirmation
    expect(await apply("p1", batch([], [done(["A"], 0)]))).toMatchObject({ suspect: 1, missing: 0 });
    expect(dirRow("A")).toMatchObject({ emptySince: t0, emptyJob: "p1" });
    // Another job, at least 60 s after the first empty listing.
    expect(await apply("p3", batch([], [done(["A"], 0)]))).toMatchObject({ suspect: 0, missing: 2 });
    expect(dirRow("A")).toMatchObject({ code: null, emptySince: null, emptyJob: null });
  });

  test("a listing with entries clears the suspicion", async () => {
    await seed();
    await apply("p1", batch([], [done(["A"], 0)]));
    await apply("p2", batch([entry(["A"], "a.mov"), entry(["A"], "b.mov")], [done(["A"], 2)]));
    expect(dirRow("A")).toMatchObject({ emptySince: null, code: null });
    now += 120_000;
    expect(await apply("p3", batch([], [done(["A"], 0)]))).toMatchObject({ suspect: 1, missing: 0 });
  });

  test("root_empty_suspect_aborts_before_marks", async () => {
    await seed();
    const before = rows();
    const out = join(s.jobsRoot, "s2", "out");
    mkdirSync(out, { recursive: true });
    const file = writeBatch(out, [{ seq: 1, entries: [], dirsDone: [done([], 0), done(["A"], 0)] }]);
    expect(await failCode(c.indexer.applyBatchFile(lib, file, { gen: 2, startedAt: await startOf("s2") }))).toBe("ROOT_EMPTY_SUSPECT");
    expect(rows()).toEqual(before);
    expect(dirRow("")).toMatchObject({ listedGen: 1 });
  });

  test("root_drop_suspect_after_an_accept_marks_nothing", async () => {
    // Four top-level directories, each with a file.
    const top = ["A", "B", "C", "D"];
    await apply("s1", batch([...top.map((d) => dirEntry([], d)), ...top.map((d) => entry([d], "x.mov"))], [done([], 4), ...top.map((d) => done([d], 1))]));
    await run(c.indexer.setDropGuard(lib, true));
    const before = rows();
    // A root listing that keeps only A (three of four gone): refused, nothing marked.
    expect(await failCode(c.indexer.applyBatchFile(lib, writeBatchOf("s2", [dirEntry([], "A")], [done([], 1)]), { gen: 2, startedAt: await startOf("s2") }))).toBe(
      "ROOT_DROP_SUSPECT",
    );
    expect(rows()).toEqual(before);
    // The guard survives a restart.
    await c.shutdown();
    c = await threads(s, { clock: () => now });
    await run(c.indexer.open(lib));
    expect(await failCode(c.indexer.applyBatchFile(lib, writeBatchOf("s3", [dirEntry([], "A")], [done([], 1)]), { gen: 2, startedAt: await startOf("s3") }))).toBe(
      "ROOT_DROP_SUSPECT",
    );
    // Half gone is not more than half: it lands.
    expect(await apply("s4", batch([dirEntry([], "A"), dirEntry([], "B")], [done([], 2)]))).toMatchObject({ missing: 2 });
    // Without the guard (confirmed, or a full scan succeeded), a mass drop marks as usual.
    await run(c.indexer.setDropGuard(lib, false));
    await apply("s5", batch([dirEntry([], "Z")], [done([], 1)]));
    expect(["A", "B", "C", "D"].map((d) => rows()[`${d}/x.mov`]?.state)).toEqual(["missing", "missing", "missing", "missing"]);
  });

  test("a poll and a full scan listing one directory never undo each other", async () => {
    await seed();
    // The full scan's listing of A starts (a.mov only, b.mov deleted since), then a poll lists
    // A with a new c.mov and closes, then the full scan closes its older listing.
    await apply("full", batch([entry(["A"], "a.mov")], []));
    await apply("poll", batch([entry(["A"], "a.mov"), entry(["A"], "c.mov")], [done(["A"], 2)]));
    await apply("full", batch([], [done(["A"], 1)]));
    expect(Object.fromEntries(Object.entries(rows()).map(([k, r]) => [k, r.state]))).toEqual({
      "A/a.mov": "present",
      "A/b.mov": "missing",
      "A/c.mov": "present",
    });
  });

  test("a subdirectory absent from a listing goes missing with its subtree", async () => {
    await apply("s1", batch([dirEntry([], "A"), dirEntry(["A"], "B"), entry(["A", "B"], "x.mov")], [done([], 1), done(["A"], 1), done(["A", "B"], 1)]));
    expect(await apply("s2", batch([], [done(["A"], 0)]))).toMatchObject({ suspect: 1 });
    await apply("s3", batch([entry(["A"], "y.mov")], [done(["A"], 1)]));
    expect(dirRow("A/B")).toMatchObject({ state: "missing" });
    expect(rows()["A/B/x.mov"]).toMatchObject({ state: "missing" });
  });

  test("a placeholder directory's rows become cloudOnly, never missing", async () => {
    await seed();
    await apply("s2", batch([dirEntry([], "A", { placeholder: "dataless" })], [done([], 1), done(["A"], 0, { complete: false, code: "PLACEHOLDER" })]));
    expect(Object.values(rows()).map((r) => r.state)).toEqual(["cloudOnly", "cloudOnly"]);
  });
});

describe("renames, hard links and moves", () => {
  const tree = (where: "A" | "B", name: string) => [withDev(entry([where], name, { fileId: id(7) }))];

  test("rename_keeps_id_and_fp", async () => {
    await apply("s1", batch([dirEntry([], "A"), dirEntry([], "B"), ...tree("A", "a.mov")], [done([], 2), done(["A"], 1), done(["B"], 0)]));
    const old = rows()["A/a.mov"]!;
    await run(probe(old.id as number, "fp2:a"));
    // B listed before A: the new row waits on `renameOf`, then A's listing resolves it.
    await apply("s2", batch(tree("B", "z.mov"), [done(["B"], 1)]));
    expect(rows()["B/z.mov"]).toMatchObject({ renameOf: old.id, hardlink: 1 });
    expect(await apply("s2", batch([], [done(["A"], 0)]))).toMatchObject({ suspect: 1 });
    now += 61_000;
    expect(await apply("s3", batch([entry(["A"], "other.mov")], [done(["A"], 1)]))).toMatchObject({ renamed: 1 });
    expect(rows()["B/z.mov"]).toMatchObject({ id: old.id, fp: "fp2:a", firstSeen: old.firstSeen, state: "present", hardlink: 0, renameOf: null });
    expect(rows()["A/a.mov"]).toBeUndefined();
    // Back to A, with B closed first this time: the missing row is taken over at once.
    await apply("s4", batch([], [done(["B"], 0)]));
    now += 61_000;
    expect(await apply("s5", batch([], [done(["B"], 0)]))).toMatchObject({ missing: 1 });
    expect(await apply("s6", batch([entry(["A"], "other.mov"), ...tree("A", "a.mov")], [done(["A"], 2)]))).toMatchObject({ renamed: 1, added: 0 });
    expect(rows()["A/a.mov"]).toMatchObject({ id: old.id, fp: "fp2:a", state: "present" });
    const hits = await run(c.reader.search(lib, { query: "a.mov", limit: 10 }));
    expect(hits.hits.map((h) => h.id)).toContain(old.id);
    expect((await run(c.reader.search(lib, { query: "z", limit: 10 }))).hits).toEqual([]);
  });

  test("rename_and_move_copy_a_real_fp2_blob_byte_for_byte", async () => {
    // Rename: the missing row keeps its own stored fingerprint through the merge.
    await apply("s1", batch([dirEntry([], "A"), dirEntry([], "B"), ...tree("A", "a.mov"), entry(["A"], "m.mov"), entry(["A"], "k.mov")], [done([], 2), done(["A"], 3), done(["B"], 0)]));
    const old = rows()["A/a.mov"]!;
    await run(probe(old.id as number, FP_A));
    expect(storedFps("files")).toMatchObject({ "A/a.mov": blobOf(FP_A) });
    await apply("s2", batch([entry(["A"], "m.mov"), entry(["A"], "k.mov"), ...tree("B", "z.mov")], [done(["A"], 2), done(["B"], 1)]));
    expect(rows()["B/z.mov"]).toMatchObject({ id: old.id, state: "present" });
    expect(storedFps("files")).toMatchObject({ "B/z.mov": blobOf(FP_A) });
    expect((await run(c.reader.file(lib, { fileId: old.id as number }))).matches[0]).toMatchObject({ fp: FP_A });
    // Move by fingerprint: the new row's stored fingerprint lands on the missing row.
    const m = rows()["A/m.mov"]!;
    await run(probe(m.id as number, FP_B));
    await apply("s3", batch([entry(["A"], "k.mov"), entry(["B"], "copy.mov"), ...tree("B", "z.mov")], [done(["A"], 1), done(["B"], 2)]));
    expect(rows()["A/m.mov"]).toMatchObject({ state: "missing" });
    const fresh = rows()["B/copy.mov"]!;
    expect(await run(probe(fresh.id as number, FP_B))).toMatchObject({ moved: [{ from: fresh.id, to: m.id }], probed: [{ fileId: m.id, fp: FP_B }] });
    expect(storedFps("files")).toEqual({ "B/z.mov": blobOf(FP_A), "B/copy.mov": blobOf(FP_B), "A/k.mov": { t: "null", h: "" } });
    expect((await run(c.reader.file(lib, { fileId: m.id as number }))).matches[0]).toMatchObject({ fp: FP_B });
  });

  test("hard_links_stay_two_rows", async () => {
    await apply("s1", batch([dirEntry([], "A"), ...tree("A", "a.mov"), ...tree("A", "link.mov")], [done([], 1), done(["A"], 2)]));
    const r = rows();
    expect(r["A/a.mov"]).toMatchObject({ hardlink: 1, renameOf: null, state: "present" });
    expect(r["A/link.mov"]).toMatchObject({ hardlink: 1, renameOf: null, state: "present" });
    // Across directories: the old directory lists its name too.
    await apply("s2", batch([dirEntry([], "B"), ...tree("B", "b.mov")], [done(["B"], 1)]));
    expect(rows()["B/b.mov"]).toMatchObject({ renameOf: r["A/a.mov"]!.id, hardlink: 1 });
    await apply("s2", batch([...tree("A", "a.mov"), ...tree("A", "link.mov")], [done(["A"], 2)]));
    expect(Object.values(rows()).map((x) => [x.hardlink, x.renameOf])).toEqual([[1, null], [1, null], [1, null]]);
    // One name removed: the other two stay linked; a second removed: the last is alone.
    await apply("s3", batch([...tree("A", "a.mov")], [done(["A"], 1)]));
    expect(Object.values(rows()).map((x) => x.hardlink)).toEqual([1, 0, 1]);
    await apply("s4", batch([], [done(["B"], 0)]));
    now += 61_000;
    await apply("s5", batch([], [done(["B"], 0)]));
    expect(rows()["A/a.mov"]).toMatchObject({ hardlink: 0 });
  });

  test("zero and absent file ids are no hints", async () => {
    await apply("s1", batch([dirEntry([], "A"), withDev(entry(["A"], "a.mov", { fileId: Buffer.alloc(8).toString("base64") }))], [done([], 1), done(["A"], 1)]));
    await apply("s1", batch([withDev(entry(["A"], "b.mov", { fileId: Buffer.alloc(8).toString("base64") }))], [done(["A"], 1)]));
    expect(rows()["A/b.mov"]).toMatchObject({ renameOf: null, hardlink: 0 });
  });

  test("move_by_fingerprint_merges", async () => {
    await apply("s1", batch([dirEntry([], "A"), dirEntry([], "B"), entry(["A"], "a.mov")], [done([], 2), done(["A"], 1), done(["B"], 0)]));
    const old = rows()["A/a.mov"]!;
    await run(probe(old.id as number, "fp2:same"));
    await apply("s2", batch([entry(["A"], "x.mov"), entry(["B"], "copy.mov")], [done(["A"], 1), done(["B"], 1)]));
    const fresh = rows()["B/copy.mov"]!;
    expect(rows()["A/a.mov"]).toMatchObject({ state: "missing" });
    expect(await run(probe(fresh.id as number, "fp2:same"))).toEqual({ updated: 1, stale: 0, moved: [{ from: fresh.id, to: old.id }], probed: [{ fileId: old.id, fp: "fp2:same" }] });
    expect(rows()["B/copy.mov"]).toMatchObject({ id: old.id, firstSeen: old.firstSeen, state: "present", fp: "fp2:same" });
    expect(rows()["A/a.mov"]).toBeUndefined();
    // A second fingerprint of a row is no move.
    const x = rows()["A/x.mov"]!;
    await run(probe(x.id as number, "fp2:x"));
    await apply("s3", batch([entry(["A"], "x2.mov")], [done(["A"], 1)]));
    expect(await run(probe(rows()["A/x2.mov"]!.id as number, "fp2:other"))).toMatchObject({ moved: [] });
  });

  test("missing_reappears_present", async () => {
    await seed();
    const b = rows()["A/b.mov"]!;
    await run(probe(b.id as number, "fp2:b"));
    await apply("s2", batch([entry(["A"], "a.mov")], [done(["A"], 1)]));
    expect(rows()["A/b.mov"]).toMatchObject({ state: "missing" });
    expect(await apply("s3", batch([entry(["A"], "a.mov"), entry(["A"], "b.mov")], [done(["A"], 2)]))).toMatchObject({ reappeared: 1 });
    expect(rows()["A/b.mov"]).toMatchObject({ id: b.id, state: "present", fp: "fp2:b", missingSince: null });
    // Back with another size: a change, the fingerprint is gone.
    await apply("s4", batch([entry(["A"], "a.mov")], [done(["A"], 1)]));
    expect(await apply("s5", batch([entry(["A"], "a.mov"), entry(["A"], "b.mov", { size: 5 })], [done(["A"], 2)]))).toMatchObject({ changed: 1 });
    expect(rows()["A/b.mov"]).toMatchObject({ id: b.id, state: "present", fp: null });
  });
});

describe("collisions", () => {
  const ci = (dir: string[], name: string, o: Parameters<typeof entry>[2] = {}): ScanEntry => {
    const e = entry(dir, name, o);
    return { ...e, relKey: e.relKey.toLowerCase().normalize("NFC") };
  };

  test("twins_keep_both_rows", async () => {
    const lossyA = Uint8Array.from([0xff, 0x2e, 0x6d]);
    const lossyB = Uint8Array.from([0xfe, 0x2e, 0x6d]);
    const lossy = (raw: Uint8Array) => ({ ...ci([], "�.m", { raw }), nameLossy: true });
    const entries = [
      ci([], "Caf\u00e9.mov"), ci([], "Cafe\u0301.mov"), ci([], "CAF\u00c9.MOV"), lossy(lossyA), lossy(lossyB), ci([], "plain.mov"),
    ];
    const counts = await apply("s1", batch(entries, [done([], entries.length)]));
    expect(counts).toMatchObject({ added: 6, collisions: 5 });
    const r = list();
    expect(r).toHaveLength(6);
    // The NFC name meets its NFD twin (nfc) and the upper-case one (case); and so on.
    expect(r.map((x) => x.collision)).toEqual([1 | 2, 1 | 2, 2, 4, 4, 0]);
    expect((await run(c.reader.counts(lib))).collisions).toBe(5);
    // A twin gone: the bits are recomputed when the listing closes.
    await apply("s2", batch([ci([], "Caf\u00e9.mov"), ci([], "plain.mov")], [done([], 2)]));
    expect(list().filter((x) => x.state === "present").map((x) => x.collision)).toEqual([0, 0]);
  });

  test("ambiguous_lookup_is_path_ambiguous", async () => {
    await apply("s1", batch([entry([], "Caf\u00e9.mov"), entry([], "Cafe\u0301.mov")], [done([], 2)]));
    const ids = list().map((r) => r.id);
    expect(ids).toHaveLength(2);
    const err = await Effect.runPromise(Effect.flip(c.reader.resolve(lib, "Caf\u00e9.mov")));
    expect(err).toMatchObject({ code: "PATH_AMBIGUOUS", details: { fileIds: ids } });
    // One twin missing: the live one answers alone.
    await apply("s2", batch([entry([], "Caf\u00e9.mov")], [done([], 1)]));
    expect(await run(c.reader.resolve(lib, "Caf\u00e9.mov"))).toMatchObject({ id: ids[0], rel: rel("Caf\u00e9.mov") });
    expect(await failCode(c.reader.resolve(lib, "nothing.mov"))).toBe("FILE_NOT_FOUND");
  });

  test("collision_never_fails_a_batch", async () => {
    // 300 raw names, one key: case variants of `dup` times an invalid byte (each decodes to
    // U+FFFD) on a case-insensitive root. Every row kept, all flagged, nothing refused.
    const entries = Array.from({ length: 300 }, (_, i) => {
      const stem = [..."dup"].map((ch, k) => ((i >> k) & 1 ? ch.toUpperCase() : ch)).join("");
      const raw = Buffer.concat([Buffer.from(stem), Buffer.from([0x80 + (i >> 3)]), Buffer.from(".mov")]);
      return { ...ci([], `${stem}\uFFFD.mov`, { raw }), nameLossy: true };
    });
    const counts = await apply("s1", batch(entries, [done([], entries.length)]));
    expect(counts).toMatchObject({ added: 300, collisions: 300 });
    expect((await run(c.reader.counts(lib))).collisions).toBe(300);
  });
});

test("missing_purged_after_90_days_in_batches", async () => {
  const n = 1201;
  const entries = [dirEntry([], "A"), dirEntry(["A"], "B"), ...Array.from({ length: n }, (_, i) => entry(["A", "B"], `f${i}.mov`))];
  await apply("s1", batch(entries, [done([], 1), done(["A"], 1), done(["A", "B"], n)]));
  await apply("s2", batch([], [done([], 0)])).catch(() => undefined);
  now += 1000;
  await apply("s3", batch([dirEntry([], "keep")], [done([], 1)]));
  expect((await run(c.reader.counts(lib))).files).toEqual({ missing: n });
  const before = (await run(c.indexer.stats())).transactions;
  expect(await run(c.indexer.purgeMissing(lib, { before: now - 1, beforeGen: 2 }))).toEqual({ deleted: 0, dirs: 0 });
  // Days alone (a forward clock jump) purge nothing: a full scan generation must have passed.
  expect(await run(c.indexer.purgeMissing(lib, { before: now + 90 * 86_400_000, beforeGen: 1 }))).toEqual({ deleted: 0, dirs: 0 });
  const purged = await run(c.indexer.purgeMissing(lib, { before: now + 90 * 86_400_000, beforeGen: 2 }));
  expect(purged).toEqual({ deleted: n, dirs: 2 });
  const stats = await run(c.indexer.stats());
  expect(stats.transactions - before).toBeGreaterThanOrEqual(Math.ceil(n / 500) + 1);
  expect((await run(c.reader.counts(lib))).dirs).toEqual({ present: 1 });
});

test("purge_drops_the_stage_rows_of_a_purged_fp2_blob_and_keeps_the_rest", async () => {
  // a (FP_A) goes and takes its stage rows; c (FP_C) goes but d shares FP_C; b (FP_B) stays.
  const names = ["a.mov", "b.mov", "c.mov", "d.mov"];
  await apply("s1", batch([dirEntry([], "A"), ...names.map((n) => entry(["A"], n))], [done([], 1), done(["A"], 4)]));
  const r = rows();
  for (const [n, fp] of [["a.mov", FP_A], ["b.mov", FP_B], ["c.mov", FP_C], ["d.mov", FP_C]] as const) await run(probe(r[`A/${n}`]!.id as number, fp));
  const st = (fp: string, stage: string) => ({ fp, stage, version: "v1", state: "done" as const, at: 1 });
  await run(c.indexer.stagesSet(lib, [st(FP_A, "proxy540"), st(FP_A, "thumbs"), st(FP_B, "proxy540"), st(FP_C, "proxy540")]));
  const sorted = (fps: string[]) => fps.map(blobOf).sort((x, y) => (x.h < y.h ? -1 : x.h > y.h ? 1 : 0));
  expect(storedFps("stages")).toEqual(sorted([FP_A, FP_A, FP_B, FP_C]));
  await apply("s2", batch([entry(["A"], "b.mov"), entry(["A"], "d.mov")], [done(["A"], 2)]));
  expect(Object.values(rows()).map((x) => x.state)).toEqual(["missing", "present", "missing", "present"]);
  expect(await run(c.indexer.purgeMissing(lib, { before: now + 1, beforeGen: 2 }))).toEqual({ deleted: 2, dirs: 0 });
  expect(storedFps("stages")).toEqual(sorted([FP_B, FP_C]));
  expect((await run(c.reader.stageRows(lib, {}))).rows.map((x) => [x.fp, x.stage])).toEqual(
    [[FP_B, "proxy540"], [FP_C, "proxy540"]].sort(),
  );
});

describe("review fixes (7a/7b)", () => {
  const dirAt = (relKey: string) => {
    const db = new DatabaseSync(catalogPath(s.serverData, lib), { readOnly: true });
    try {
      return db.prepare("SELECT CAST(mtimeNs AS TEXT) AS mtimeNs, listedGen, listedAt FROM dirs WHERE relKey = ?").get(relKey) as Record<string, unknown>;
    } finally {
      db.close();
    }
  };
  const code = (path: string) => {
    const db = new DatabaseSync(catalogPath(s.serverData, lib), { readOnly: true });
    try {
      return (db.prepare("SELECT code FROM files WHERE relKey = ?").get(path) as { code: string | null }).code;
    } finally {
      db.close();
    }
  };

  test("a full scan's batch applied after a poll keeps the poll's new file", async () => {
    await seed();
    // The scan's attempt starts and reads A = {a, b}; then c is created, a poll lists A = {a, b, c}
    // and is applied first; the scan's older batch comes last.
    await startOf("full");
    await apply("poll", batch([entry(["A"], "a.mov"), entry(["A"], "b.mov"), entry(["A"], "c.mov")], [done(["A"], 3, { mtimeNs: "1700000000000000030" })]));
    const pollListed = dirAt("A");
    now += 5;
    expect(await apply("full", batch([entry(["A"], "a.mov"), entry(["A"], "b.mov")], [done(["A"], 2, { mtimeNs: "1700000000000000020" })]), 2)).toMatchObject({ missing: 0 });
    expect(rows()["A/c.mov"]).toMatchObject({ state: "present" });
    // The older listing records neither its mtime nor its generation.
    expect(dirAt("A")).toEqual(pollListed);
    expect(pollListed).toMatchObject({ mtimeNs: "1700000000000000030", listedGen: 1 });
  });

  test("the empty confirmation counts from the confirming attempt's start", async () => {
    await seed();
    const t0 = now + 1000;
    await apply("p1", batch([], [done(["A"], 0)]));
    now = t0 + 10_000;
    await startOf("p2"); // started 10 s after the suspicion, applied much later
    now = t0 + 120_000;
    expect(await apply("p2", batch([], [done(["A"], 0)]))).toMatchObject({ suspect: 1, missing: 0 });
    expect(await apply("p3", batch([], [done(["A"], 0)]))).toMatchObject({ suspect: 0, missing: 2 });
  });

  test("an entry under a suspect directory clears the suspicion before its listing closes", async () => {
    await seed();
    await apply("p1", batch([], [done(["A"], 0)]));
    expect(dirRow("A")).toMatchObject({ code: "DIR_EMPTY_SUSPECT" });
    await apply("s2", batch([entry(["A"], "a.mov")], []));
    expect(dirRow("A")).toMatchObject({ code: null, emptySince: null, emptyJob: null });
  });

  test("an excluded directory goes missing EXCLUDED once its parent's listing closes, and is no rename's old row", async () => {
    await apply("s1", batch([dirEntry([], "A"), withDev(entry(["A"], "a.mov", { fileId: id(7) }))], [done([], 1), done(["A"], 1)]));
    await apply("s2", batch([dirEntry([], "A", { excluded: "GLOB" })], []));
    expect(rows()["A/a.mov"]).toMatchObject({ state: "present" });
    expect(await apply("s2", batch([], [done([], 1)]))).toMatchObject({ missing: 1, excluded: 1 });
    expect(rows()["A/a.mov"]).toMatchObject({ state: "missing" });
    expect(code("A/a.mov")).toBe("EXCLUDED");
    // The same file id elsewhere is a new row, not the excluded one taken over.
    expect(await apply("s3", batch([dirEntry([], "B"), withDev(entry(["B"], "a.mov", { fileId: id(7) }))], []))).toMatchObject({ added: 1, renamed: 0 });
    // An excluded file the same way.
    await apply("s4", batch([entry(["B"], "a.mov", { excluded: "GLOB" })], [done(["B"], 1)]));
    expect(code("B/a.mov")).toBe("EXCLUDED");
  });

  test("an excluded directory reported by an incomplete listing stays", async () => {
    await apply("s1", batch([dirEntry([], "A"), entry(["A"], "a.mov")], [done([], 1), done(["A"], 1)]));
    await apply("s2", batch([dirEntry([], "A", { excluded: "GLOB" })], [done([], 1, { complete: false, code: "TIMEOUT" })]));
    expect(rows()["A/a.mov"]).toMatchObject({ state: "present" });
  });

  test("names and keys that do not match their raw name or parent are refused", async () => {
    await seed();
    const bad: Array<[string, ScanEntry]> = [
      ["rawName", entry(["A"], "x.mov", { raw: Buffer.from("..") })],
      ["rawName", entry(["A"], "x.mov", { raw: Buffer.from("x/y.mov") })],
      ["rawName", entry(["A"], "x.mov", { raw: Buffer.from("x\0.mov") })],
      ["nameNfc", { ...entry(["A"], "x.mov"), nameNfc: "other.mov" }],
      ["nameLossy", { ...entry(["A"], "x.mov"), nameLossy: true }],
      ["relKey", { ...entry(["A"], "x.mov"), relKey: "B/x.mov" }],
      ["relKey", { ...entry(["A"], "x.mov"), relKey: "A/x.mov/../../y" }],
      ["rawName", { ...entry(["A"], "x.mov"), dir: { components: [Buffer.from("..").toString("base64")] } }],
    ];
    for (const [reason, e] of bad) {
      const got = (await apply("s2", batch([e], [])).then(
        () => ({ code: "accepted", details: {} }),
        (x: { code: string; details: unknown }) => x,
      ));
      expect(got.code, reason).toBe("LIBRARY_BATCH_INVALID");
      expect(got.details, reason).toMatchObject({ reason });
    }
    // A folded key on a case-insensitive root, and a decomposed display name, are accepted.
    expect(await apply("s3", batch([{ ...entry(["A"], "X.mov"), relKey: "A/x.mov" }, { ...entry(["A"], "e\u0301.mov"), nameNfc: "e\u0301.mov" }], []))).toMatchObject({ added: 2 });
  });

  test("a failed op does not drop the open listings; a failed batch does", async () => {
    await seed();
    await apply("s2", batch([entry(["A"], "a.mov")], []));
    expect(await failCode(c.indexer.exec(lib, "core", "applyProbed", { results: "nope" }))).toBe("CATALOG_ARGS_INVALID");
    expect(await apply("s2", batch([], [done(["A"], 1)]))).toMatchObject({ missing: 1, incomplete: 0 });
    await apply("s3", batch([entry(["A"], "a.mov")], []));
    await run(c.indexer.testFault(lib, 1));
    expect(await apply("s4", batch([entry(["A"], "zz.mov")], [])).then(() => "ok", (e: { code: string }) => e.code)).toBe("CATALOG_TEST_FAULT");
    expect(await apply("s3", batch([], [done(["A"], 1)]))).toMatchObject({ missing: 0, incomplete: 1 });
  });

  test("attemptStart is strictly after every write, even when the clock went back", async () => {
    await seed();
    const t1 = await run(c.indexer.attemptStart(lib));
    now -= 3_600_000;
    const t2 = await run(c.indexer.attemptStart(lib));
    expect(t2).toBe(t1 + 1);
    // And it survives a restart.
    await c.shutdown();
    c = await threads(s, { clock: () => now });
    await run(c.indexer.open(lib));
    expect(await run(c.indexer.attemptStart(lib))).toBe(t2 + 1);
  });
});

test("a pending rename between two vanished siblings resolves the same whichever is marked first", async () => {
  const f = (dir: string) => withDev(entry([dir], "a.mov", { fileId: id(9) }));
  await apply("s1", batch([dirEntry([], "A"), dirEntry([], "B"), f("A")], [done([], 2), done(["A"], 1)]));
  // A hard link (or copy keeping the id) appears in B: a pending rename of A/a.mov.
  await apply("s2", batch([f("B")], [done(["B"], 1)]));
  expect(rows()["B/a.mov"]).toMatchObject({ renameOf: rows()["A/a.mov"]!.id });
  // Both directories vanish: two missing rows, nothing merged (the new row was gone as well).
  expect(await apply("s3", batch([dirEntry([], "keep")], [done([], 1)]))).toMatchObject({ missing: 2, renamed: 0 });
  expect(Object.values(rows()).map((r) => r.state)).toEqual(["missing", "missing"]);
});

describe("nested mounts (Decision 17)", () => {
  const volume = {
    key: "0123456789abcdef0123456789abcdef", kind: "nfs4", devId: "99", mountRoot: true, caseSensitive: true, enumeration: "getdents64",
    remote: true, sample: [{ size: 1, mtimeNs: "5" }],
  };
  const mountEntry = { ...dirEntry([], "M"), mountRoot: true, dev: "99" };
  const state = (path: string) => rows()[path]?.state;
  const known = async (gen: number) => {
    const path = join(s.jobsRoot, "k", "in", `dirs-${gen}-${now}.ndjson`);
    mkdirSync(join(s.jobsRoot, "k", "in"), { recursive: true });
    await run(c.indexer.writeKnownDirs(lib, gen, path));
    return readFileSync(path, "utf8").trim().split("\n").map((l) => JSON.parse(l) as Record<string, unknown>);
  };

  test("a mount point's volume, entries and mountRoot reach dirs.ndjson", async () => {
    await apply("s1", batch([mountEntry, entry(["M"], "a.mov")], [done([], 1), done(["M"], 1, { volume })]));
    const lines = await known(1);
    expect(lines.find((l) => (l.dir as { components: string[] }).components.length === 0)).toMatchObject({ entries: 1, mountRoot: false, listed: true });
    expect(lines.find((l) => (l.dir as { components: string[] }).components.length === 1)).toEqual({
      dir: rel("M"), mtimeNs: "1700000000000000001", listed: true, entries: 1, mountRoot: true, volume,
    });
  });

  test("a DirDone volume is validated field for field", async () => {
    const reason = (v: unknown) =>
      apply("s1", batch([mountEntry], [done([], 1), done(["M"], 0, { volume: v as typeof volume })])).then(
        () => "accepted",
        (e: { details: { reason: string } }) => e.details.reason,
      );
    expect(await reason({ ...volume, extra: 1 })).toBe("schema");
    expect(await reason({ ...volume, sample: [{ size: -1, mtimeNs: "5" }] })).toBe("schema");
    expect(await reason({ ...volume, sample: Array.from({ length: 65 }, () => ({ size: 1, mtimeNs: "5" })) })).toBe("schema");
    expect(await reason(volume)).toBe("accepted");
  });

  test("an unmounted mount point makes its subtree offline, never missing, until it lists again", async () => {
    await apply("s1", batch([mountEntry, dirEntry(["M"], "sub"), entry(["M", "sub"], "a.mov"), entry(["M"], "b.mov")], [
      done([], 1), done(["M"], 2, { volume }), done(["M", "sub"], 1),
    ]));
    // Unmounted: the parent lists an empty plain directory; the walker closes it `ROOT_UNMOUNTED`.
    expect(await apply("s2", batch([dirEntry([], "M")], [done([], 1), done(["M"], 0, { complete: false, code: "ROOT_UNMOUNTED" })]))).toMatchObject({ missing: 0 });
    expect(dirRow("M")).toMatchObject({ state: "offline", code: "ROOT_UNMOUNTED" });
    expect([state("M/sub/a.mov"), state("M/b.mov"), dirRow("M/sub").state]).toEqual(["offline", "offline", "offline"]);
    // Nothing under it marks anything, the parent's next listing keeps it offline, and it
    // stays a mount root for the walker.
    expect(await apply("s3", batch([], [done(["M", "sub"], 0)]))).toMatchObject({ missing: 0, incomplete: 1, suspect: 0 });
    await apply("s4", batch([dirEntry([], "M")], [done([], 1)]));
    expect(dirRow("M")).toMatchObject({ state: "offline" });
    expect((await known(1)).find((l) => (l.dir as { components: string[] }).components.length === 1)).toMatchObject({ mountRoot: true, volume });
    // A replaced volume is offline the same way.
    expect(await apply("s5", batch([], [done(["M"], 0, { complete: false, code: "ROOT_VOLUME_CHANGED" })]))).toMatchObject({ missing: 0 });
    expect(dirRow("M")).toMatchObject({ state: "offline", code: "ROOT_VOLUME_CHANGED" });
    // Mounted again: its own complete listing brings it back, and what is gone goes missing.
    await apply("s6", batch([mountEntry, entry(["M"], "b.mov"), dirEntry(["M"], "sub")], [done([], 1), done(["M"], 2, { volume }), done(["M", "sub"], 0)]));
    expect(dirRow("M")).toMatchObject({ state: "present", code: null });
    expect(state("M/b.mov")).toBe("present");
    expect(await apply("s7", batch([], [done(["M", "sub"], 0)]))).toMatchObject({ suspect: 1 });
  });

  test("accepting a removed mount (Task 10) clears it; its own listings then mark what is gone", async () => {
    await apply("s1", batch([mountEntry, entry(["M"], "b.mov")], [done([], 1), done(["M"], 1, { volume })]));
    await apply("s2", batch([dirEntry([], "M")], [done([], 1), done(["M"], 0, { complete: false, code: "ROOT_UNMOUNTED" })]));
    expect(dirRow("M")).toMatchObject({ state: "offline", code: "ROOT_UNMOUNTED" });
    // Naming another directory accepts nothing.
    expect((await run(c.indexer.acceptUnmounted(lib, [rel("X")]))).dirs).toEqual([]);
    expect((await run(c.indexer.acceptUnmounted(lib))).dirs).toEqual([rel("M")]);
    // The walker now knows a plain directory: no mount root, no volume to compare.
    const m = (await known(1)).find((l) => (l.dir as { components: string[] }).components.length === 1)!;
    expect(m.mountRoot).toBe(false);
    expect(m.volume).toBeUndefined();
    // The bare mount point lists empty: first a suspect, then another job's listing ≥ 60 s later confirms.
    expect(await apply("s3", batch([], [done(["M"], 0)]))).toMatchObject({ missing: 0 });
    now += 61_000;
    await apply("s4", batch([], [done(["M"], 0)]));
    expect(state("M/b.mov")).toBe("missing");
    expect((await run(c.indexer.acceptUnmounted(lib))).dirs).toEqual([]);
  });
});
