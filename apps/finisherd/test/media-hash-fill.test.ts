// Filling the whole-file hash (arch D40, plan arch-schema9 Task 11 test 11.1, Task 13 test 13.3)
// over a real project engine, with a fake job engine whose "worker" hashes the job's file the
// way `media.hash` does and hands the hash to the kind's `onSucceeded`.
import { mkdirSync, mkdtempSync, openSync, readFileSync, rmSync, utimesSync, writeFileSync, writeSync, closeSync } from "node:fs";
import { open } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SCHEMA_VERSION } from "@finisher/core-types";
import type { JobView } from "@finisher/contracts";
import { blake3Hex, Engine, probe, testHooks } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { toFinError } from "../src/errors.ts";
import { type MediaHashHost, fileLine, mediaHashKind } from "../src/jobs/kinds/media.hash.ts";
import { sampledFingerprintOf } from "../src/media/asset-url.ts";
import { HASH_AUTHOR, HashFill } from "../src/media/hash-fill.ts";
import { MemoryHashMarks } from "../src/media/hash-marks.ts";

let work: string;
const engines: Engine[] = [];

beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "fin-hash-fill-"));
});
afterEach(async () => {
  for (const e of engines.splice(0)) await e.close();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const MiB = 1024 * 1024;
const hashOf = (path: string): string => `blake3:${blake3Hex(readFileSync(path))}`;

async function fp2Of(path: string): Promise<string> {
  const fh = await open(path, "r");
  try {
    const s = await fh.stat({ bigint: true });
    return await sampledFingerprintOf(fh, s.size, s.mtimeNs, "fp2");
  } finally {
    await fh.close();
  }
}

/** `size` bytes of a seeded pattern. */
function bytes(size: number, seed: number): Buffer {
  const b = Buffer.alloc(size);
  let x = seed >>> 0 || 1;
  for (let i = 0; i < size; i++) {
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    b[i] = x & 0xff;
  }
  return b;
}

async function setup() {
  const serverData = mkdtempSync(join(work, "sd-"));
  const dir = join(mkdtempSync(join(work, "proj-")), "p");
  const engine = await Engine.create(serverData, dir, "P", "25");
  engines.push(engine);
  const submitted: Array<{ readonly kind: string; readonly params: unknown; readonly host: MediaHashHost }> = [];
  const registry = {
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshot(b)), catch: toFinError }),
    commit: (_: string, t: unknown) => Effect.tryPromise({ try: async () => JSON.parse(await engine.commit(JSON.stringify(t))), catch: toFinError }),
    dirOf: () => dir,
    rootsOf: () => ({ project: dir, libraries: {}, folders: {} }),
  } as never;
  const fill = new HashFill({
    registry,
    marks: new MemoryHashMarks(),
    volumeOf: async () => ({}) as never,
    engine: {
      submit: (_owner, spec) => {
        submitted.push(spec as never);
        return Effect.succeed({ id: `j${submitted.length}` } as JobView);
      },
    },
  });
  const kind = mediaHashKind({ settle: (h, x) => fill.settle(h, x) });
  /** Runs submitted job `n` as the worker would: the file its host names, hashed whole, refused when its stat moved. */
  const runJob = async (n: number): Promise<void> => {
    const { host } = submitted[n]!;
    const path = join(dir, ...host.rel);
    const st = (await open(path, "r").then(async (fh) => [await fh.stat({ bigint: true }), await fh.close()][0])) as { size: bigint; mtimeNs: bigint };
    const items = new Map<string, { value?: unknown; error?: unknown }>();
    if (Number(st.size) === host.file.size && String(st.mtimeNs) === host.file.mtimeNs) items.set("1", { value: hashOf(path) });
    else items.set("1", { error: { code: "FILE_CHANGED" } });
    await Effect.runPromise(kind.onSucceeded!({ host, items, job: { id: `j${n + 1}` } } as never) as Effect.Effect<unknown, never>);
    fill.jobDone({ id: `j${n + 1}`, kind: "media.hash" });
  };
  let txN = 0;
  const add = async (op: Record<string, unknown>): Promise<string> => {
    const rev = JSON.parse(await engine.snapshot("main")).rev as number;
    const tx = { txId: `t-add-${++txN}`, author: "test", branch: "main", baseRev: rev, schemaVersion: SCHEMA_VERSION, ops: [{ op: "asset.add", id: "$a", ...op }] };
    return (JSON.parse(await engine.commit(JSON.stringify(tx))) as { bindings: Record<string, string> }).bindings["$a"]!;
  };
  const asset = async (id: string) => (JSON.parse(await engine.snapshot("main")).project.assets as Record<string, Record<string, unknown>>)[id]!;
  const records = async (since: number) => JSON.parse(await engine.opsSince("main", since)) as Array<{ tx: { author: string; ops: Array<Record<string, unknown>> } }>;
  const rev = async () => JSON.parse(await engine.snapshot("main")).rev as number;
  /** A generated file of `size` bytes in the project folder, added as an image asset without a hash (as a file over 256 MiB is). */
  const addLarge = async (name: string, size: number, hashed = false) => {
    mkdirSync(dir, { recursive: true });
    const path = join(dir, name);
    writeFileSync(path, bytes(size, size));
    const id = await add({ kind: "image", location: { root: { kind: "project" }, path: name }, fingerprint: await fp2Of(path), ...(hashed ? { contentHash: hashOf(path) } : {}), image: { width: 16, height: 16 } });
    return { path, id };
  };
  return { engine, dir, fill, submitted, runJob, add, asset, records, rev, addLarge };
}

describe("hash fill (Task 11)", () => {
  test("a small file has its hash in the asset.add; nothing is submitted for it", async () => {
    const { dir, fill, submitted, add, asset } = await setup();
    mkdirSync(dir, { recursive: true });
    const png = join(dir, "still.png");
    testHooks!.writeFixture("png", png);
    const p = JSON.parse(await probe(png)) as { fingerprint: string; contentHash?: string; image: unknown };
    expect(p.contentHash).toBe(hashOf(png));
    const id = await add({ kind: "image", location: { root: { kind: "project" }, path: "still.png" }, fingerprint: p.fingerprint, contentHash: p.contentHash, image: p.image });
    expect((await asset(id)).contentHash).toBe(hashOf(png));
    await fill.used("p", "main");
    expect(submitted).toHaveLength(0);
  }, 60_000);

  test("a large file gets one asset.hash commit by the system author", async () => {
    const { fill, submitted, runJob, asset, records, rev, addLarge } = await setup();
    const { path, id } = await addLarge("big.bin", 3 * MiB);
    const r0 = await rev();
    await fill.used("p", "main");
    // Asked again before the job ends: the job in flight is the answer.
    await fill.used("p", "main", [id]);
    expect(submitted).toHaveLength(1);
    expect(submitted[0]!.kind).toBe("media.hash");
    expect(submitted[0]!.params).toMatchObject({ root: expect.any(String), hydrate: false, items: ["1"] });
    expect(fileLine(submitted[0]!.host)).toContain(`"components":["${Buffer.from("big.bin").toString("base64")}"]`);
    await runJob(0);
    expect((await asset(id)).contentHash).toBe(hashOf(path));
    const recs = await records(r0);
    expect(recs).toHaveLength(1);
    expect(recs[0]!.tx.author).toBe(HASH_AUTHOR);
    expect(recs[0]!.tx.ops).toEqual([{ op: "asset.hash", id, fingerprint: (await asset(id)).fingerprint, contentHash: hashOf(path) }]);
    // Settled again (at least once): nothing more is committed; and a hashed asset is left alone.
    await runJob(0);
    await fill.used("p", "main");
    expect(await records(r0)).toHaveLength(1);
    expect(submitted).toHaveLength(1);
  }, 60_000);

  test("a file changed meanwhile gets no hash", async () => {
    const { fill, submitted, runJob, asset, rev, addLarge } = await setup();
    // Changed in a sampled place before the fill: its fingerprint is not the record's, no job.
    const a = await addLarge("a.bin", MiB);
    const fd = openSync(a.path, "r+");
    writeSync(fd, Buffer.from("changed"), 0, 7, 10);
    closeSync(fd);
    await fill.used("p", "main", [a.id]);
    expect(submitted).toHaveLength(0);
    await expect(Effect.runPromise(Effect.flip(fill.hashNow("p", "main", a.id)))).resolves.toMatchObject({ code: "ASSET_CHANGED" });
    // Changed after the job was asked for (its stat moved): the worker refuses, nothing lands.
    const b = await addLarge("b.bin", MiB);
    const r0 = await rev();
    await fill.used("p", "main", [b.id]);
    expect(submitted).toHaveLength(1);
    utimesSync(b.path, new Date(), new Date(Date.now() + 60_000));
    await runJob(0);
    expect((await asset(b.id)).contentHash).toBeUndefined();
    expect(await rev()).toBe(r0);
  }, 60_000);

  test("hashNow answers the recorded hash, or the job", async () => {
    const { fill, addLarge } = await setup();
    const big = await addLarge("big.bin", MiB);
    const hashed = await addLarge("done.bin", MiB, true);
    expect(await Effect.runPromise(fill.hashNow("p", "main", big.id))).toEqual({ asset: big.id, job: "j1" });
    expect(await Effect.runPromise(fill.hashNow("p", "main", hashed.id))).toEqual({ asset: hashed.id, contentHash: hashOf(hashed.path), unchanged: true });
    await expect(Effect.runPromise(Effect.flip(fill.hashNow("p", "main", "a99")))).resolves.toMatchObject({ code: "ASSET_NOT_FOUND" });
  }, 60_000);
});

describe("a changed stat with an equal fp2 (Task 11 point 2, Task 13 test 13.3)", () => {
  test("an untouched file keeps its record; one changed where fp2 does not look becomes a blake3: fingerprint", async () => {
    const { fill, submitted, runJob, asset, records, rev, addLarge } = await setup();
    const { path, id } = await addLarge("clip.bin", MiB, true);
    const fp2 = (await asset(id)).fingerprint as string;
    // First seen at open: no mark yet, taken as unchanged and marked; nothing is read whole.
    await fill.used("p", "main");
    expect(submitted).toHaveLength(0);
    // Only the mtime moves: hashed again, the same hash, nothing committed.
    const r0 = await rev();
    utimesSync(path, new Date(), new Date(Date.now() + 10_000));
    await fill.used("p", "main");
    expect(submitted).toHaveLength(1);
    expect(submitted[0]!.host.prior).toBe(hashOf(path));
    await runJob(0);
    expect(await rev()).toBe(r0);
    await fill.used("p", "main");
    expect(submitted).toHaveLength(1);
    // 100 KiB in: between the head sample (64 KiB) and the middle one (at 480 KiB).
    const before = hashOf(path);
    const fd = openSync(path, "r+");
    writeSync(fd, Buffer.from("a collision the samples miss"), 0, 28, 100 * 1024);
    closeSync(fd);
    utimesSync(path, new Date(), new Date(Date.now() + 20_000));
    expect(await fp2Of(path)).toBe(fp2);
    const after = hashOf(path);
    expect(after).not.toBe(before);
    await fill.used("p", "main");
    expect(submitted).toHaveLength(2);
    await runJob(1);
    const a = await asset(id);
    // The fingerprint is the full hash now: every cache key and artifact id named by it moves.
    expect(a.fingerprint).toBe(after);
    expect(a.contentHash).toBe(after);
    expect(a.location).toEqual({ root: { kind: "project" }, path: "clip.bin" });
    const recs = await records(r0);
    expect(recs).toHaveLength(1);
    expect(recs[0]!.tx.author).toBe(HASH_AUTHOR);
    expect(recs[0]!.tx.ops[0]).toMatchObject({ op: "asset.update", id, fingerprint: after, contentHash: after });
    // Marked at the new fingerprint: the next open reads nothing.
    await fill.used("p", "main");
    expect(submitted).toHaveLength(2);
  }, 60_000);
});
