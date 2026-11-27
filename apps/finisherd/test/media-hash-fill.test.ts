// Filling the whole-file hash (arch D40, plan arch-schema9 Task 11 test 11.1, Task 13 test 13.3)
// over a real project engine, with a fake job engine whose "worker" hashes the job's file the
// way `media.hash` does and hands the hash to the kind's `onSucceeded`.
import { mkdirSync, mkdtempSync, openSync, readFileSync, rmSync, utimesSync, writeFileSync, writeSync, closeSync } from "node:fs";
import { open } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { type FinError, type JobView, type Principal } from "@finisher/contracts";
import { blake3Hex, Engine, probe, testHooks } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { finError, finErrorRaw, toFinError } from "../src/errors.ts";
import { type MediaHashHost, fileLine, mediaHashKind } from "../src/jobs/kinds/media.hash.ts";
import { sampledFingerprintOf } from "../src/media/asset-url.ts";
import { HASH_AUTHOR, HashFill } from "../src/media/hash-fill.ts";
import { HashMarks, MemoryHashMarks } from "../src/media/hash-marks.ts";
import { openControlStore } from "../src/control/db.ts";
import { MODE_SCOPES } from "../src/agent/credentials.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { assetFileHandlers } from "../src/media/asset-file-rpc.ts";
import { chainHarness, codeOf, errorOf } from "./support/chain-harness.ts";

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
  /** The project's status, and a commit refusal to answer instead of committing. */
  const state: { readOnly: boolean; refuse?: FinError | undefined; catchingUp?: string[] | undefined; rebuildFailed?: string | undefined; branchState?: Record<string, string> | undefined; branchReadOnly?: Record<string, string> | undefined } = { readOnly: false };
  const logged: string[] = [];
  const registry = {
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshot(b)), catch: toFinError }),
    commit: (_: string, t: unknown, _g?: unknown, meta?: unknown) =>
      state.refuse !== undefined
        ? Effect.fail(state.refuse)
        : Effect.tryPromise({ try: async () => JSON.parse(await engine.commit(JSON.stringify(t), undefined, meta === undefined ? undefined : JSON.stringify(meta))), catch: toFinError }),
    dirOf: () => dir,
    rootsOf: () => ({ project: dir, libraries: {}, folders: {} }),
    // The store's branches, a state set by the test standing in for a merge or an archive.
    branches: (_: string, all: boolean) =>
      Effect.tryPromise({
        try: async () => ({ branches: (JSON.parse(await engine.branches(all)) as Array<{ id: string; state: string }>).map((b) => ({ ...b, state: state.branchState?.[b.id] ?? b.state })) }),
        catch: toFinError,
      }),
    status: () =>
      Effect.succeed({
        ...(state.readOnly ? { readOnly: { reason: "oldLayout", fix: "open a copy" } } : {}),
        // A branch's own reason (its lease held elsewhere, U2 stage 3): `branches[].readOnly`.
        branches: Object.entries(state.branchReadOnly ?? {}).map(([branch, reason]) => ({ branch, readOnly: { reason, scope: branch, fix: `fix of ${reason}` } })),
        // The store's warning while a seed rebuild is due: those branches answer CATCHING_UP (#578).
        warnings:
          state.catchingUp === undefined
            ? []
            : [{ code: "SEED_DIFFERS", message: "", details: { readOnly: state.catchingUp, ...(state.rebuildFailed === undefined ? {} : { rebuildFailed: state.rebuildFailed }) } }],
      }),
  } as never;
  const views = new Map<string, JobView>();
  const fill = new HashFill({
    registry,
    marks: new MemoryHashMarks(),
    volumeOf: async () => ({}) as never,
    log: (m) => logged.push(m),
    engine: {
      submit: (_owner, spec) => {
        submitted.push(spec as never);
        return Effect.succeed({ id: `j${submitted.length}` } as JobView);
      },
      // The job runs when it is waited for, unless a test ran it already.
      wait: (ids) =>
        Effect.promise(async () => {
          for (const id of ids) if (!views.has(id)) await runJob(Number(id.slice(1)) - 1);
          return ids.map((id) => views.get(id)!);
        }),
    },
  });
  const kind = mediaHashKind({ settle: (h, x, job) => fill.settle(h, x, job) });
  /** Runs submitted job `n` as the worker would: the file its host names, hashed whole, refused when its stat moved. */
  const runJob = async (n: number): Promise<JobView> => {
    const { host } = submitted[n]!;
    const id = `j${n + 1}`;
    const path = join(dir, ...host.rel);
    const st = (await open(path, "r").then(async (fh) => [await fh.stat({ bigint: true }), await fh.close()][0])) as { size: bigint; mtimeNs: bigint };
    const items = new Map<string, { value?: unknown; error?: unknown }>();
    const changed = !(Number(st.size) === host.file.size && String(st.mtimeNs) === host.file.mtimeNs);
    items.set("1", changed ? { error: { code: "FILE_CHANGED" } } : { value: hashOf(path) });
    const result = await Effect.runPromise(kind.onSucceeded!({ host, items, job: { id } } as never) as Effect.Effect<unknown, never>);
    const view = { id, kind: "media.hash", state: "succeeded", ...(result === undefined ? {} : { result }), ...(changed ? { itemErrors: [{ item: "1", error: { code: "FILE_CHANGED", message: "the file changed", details: {} } }] } : {}) } as unknown as JobView;
    views.set(id, view);
    fill.jobDone({ id, kind: "media.hash" });
    return view;
  };
  let txN = 0;
  const add = async (op: Record<string, unknown>, branch = "main"): Promise<string> => {
    const rev = JSON.parse(await engine.snapshot(branch)).rev as number;
    const tx = { txId: `t-add-${++txN}`, author: "test", branch, baseRev: rev, schemaVersion: SCHEMA_VERSION, ops: [{ op: "asset.add", id: "$a", ...op }] };
    return (JSON.parse(await engine.commit(JSON.stringify(tx))) as { bindings: Record<string, string> }).bindings["$a"]!;
  };
  const asset = async (id: string, branch = "main") => (JSON.parse(await engine.snapshot(branch)).project.assets as Record<string, Record<string, unknown>>)[id]!;
  const records = async (since: number, branch = "main") => JSON.parse(await engine.opsSince(branch, since)) as Array<{ tx: { author: string; ops: Array<Record<string, unknown>> } }>;
  const rev = async (branch = "main") => JSON.parse(await engine.snapshot(branch)).rev as number;
  const branch = async (name: string): Promise<string> =>
    (JSON.parse(await engine.branchCreate(JSON.stringify({ txId: `b-${name}`, author: "test", name, from: "main" }))) as { branchInfo: { id: string } }).branchInfo.id;
  /** A generated file of `size` bytes in the project folder, added as an image asset without a hash (as a file over 256 MiB is). */
  const addLarge = async (name: string, size: number, hashed = false, fingerprint?: string) => {
    mkdirSync(dir, { recursive: true });
    const path = join(dir, name);
    writeFileSync(path, bytes(size, size));
    const id = await add({ kind: "image", location: { root: { kind: "project" }, path: name }, fingerprint: fingerprint ?? (await fp2Of(path)), ...(hashed ? { contentHash: hashOf(path) } : {}), image: { width: 16, height: 16 } });
    return { path, id };
  };
  return { engine, dir, fill, submitted, runJob, add, asset, records, rev, branch, addLarge, state, logged, views };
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

describe("review of Tasks 11 and 15", () => {
  test("hashNow with wait answers the recorded hash once its job ends (B2)", async () => {
    const { fill, submitted, asset, addLarge } = await setup();
    const { path, id } = await addLarge("big.bin", 2 * MiB);
    expect(await Effect.runPromise(fill.hashNow("p", "main", id, { wait: true }))).toEqual({ asset: id, contentHash: hashOf(path), job: "j1" });
    expect((await asset(id)).contentHash).toBe(hashOf(path));
    expect(submitted).toHaveLength(1);
    // Asked again: the record answers.
    expect(await Effect.runPromise(fill.hashNow("p", "main", id, { wait: true }))).toEqual({ asset: id, contentHash: hashOf(path), unchanged: true });
    await expect(Effect.runPromise(Effect.flip(fill.hashNow("p", "main", id, { wait: true, timeoutMs: 0 })))).resolves.toMatchObject({ code: "INVALID_REQUEST" });
  }, 60_000);

  test("a hash that could not be recorded is logged and fails the waiting call (B2)", async () => {
    const { fill, asset, addLarge, state, logged } = await setup();
    const { id } = await addLarge("big.bin", MiB);
    state.refuse = finErrorRaw("STORE_BUSY", "the store is busy", {});
    await expect(Effect.runPromise(Effect.flip(fill.hashNow("p", "main", id, { wait: true })))).resolves.toMatchObject({ code: "STORE_BUSY" });
    expect(logged.join("\n")).toMatch(/hash of asset .* was not recorded on main: STORE_BUSY/);
    expect((await asset(id)).contentHash).toBeUndefined();
    // A file that changed under the job: the job's item error.
    state.refuse = undefined;
    const b = await addLarge("b.bin", MiB);
    const r = await Effect.runPromise(fill.hashNow("p", "main", b.id));
    expect(r).toMatchObject({ job: expect.any(String) });
    utimesSync(b.path, new Date(), new Date(Date.now() + 60_000));
    await expect(Effect.runPromise(Effect.flip(fill.hashNow("p", "main", b.id, { wait: true })))).resolves.toMatchObject({ code: "FILE_CHANGED" });
  }, 60_000);

  test("re-exporting over a blake3: asset commits nothing (B3)", async () => {
    const { fill, submitted, runJob, asset, rev, addLarge } = await setup();
    // An asset whose fingerprint is its file's full hash (a sampled collision found earlier).
    const h = `blake3:${blake3Hex(bytes(MiB, MiB))}`;
    const { path, id } = await addLarge("clip.bin", MiB, true, h);
    expect(await asset(id)).toMatchObject({ fingerprint: h, contentHash: h });
    const r0 = await rev();
    // First seen: no mark, taken as unchanged and marked.
    await fill.used("p", "main");
    expect(submitted).toHaveLength(0);
    // Re-exported in place: other bytes, the same size, a new mtime. Read again, it is another
    // file: nothing is committed (6E's refresh owns it), not an update to the new hash.
    writeFileSync(path, bytes(MiB, 99));
    utimesSync(path, new Date(), new Date(Date.now() + 30_000));
    await fill.used("p", "main");
    expect(submitted).toHaveLength(1);
    await runJob(0);
    expect(await rev()).toBe(r0);
    expect(await asset(id)).toMatchObject({ fingerprint: h, contentHash: h });
    // Known now at this stat: the next open reads nothing and commits nothing.
    await fill.used("p", "main");
    expect(submitted).toHaveLength(1);
    expect(await rev()).toBe(r0);
    // Without a recorded hash, asked to wait: the file is not the one the record names.
    const h2 = `blake3:${blake3Hex(bytes(MiB + 1, MiB + 1))}`;
    const other = await addLarge("other.bin", MiB + 1, false, h2);
    writeFileSync(other.path, bytes(MiB + 1, 7));
    await expect(Effect.runPromise(Effect.flip(fill.hashNow("p", "main", other.id, { wait: true })))).resolves.toMatchObject({ code: "ASSET_CHANGED" });
    expect((await asset(other.id)).contentHash).toBeUndefined();
  }, 60_000);

  test("a read-only project is neither hashed nor asked to hash (N2)", async () => {
    const { fill, submitted, addLarge, state } = await setup();
    const { id } = await addLarge("big.bin", MiB);
    state.readOnly = true;
    await fill.used("p", "main");
    expect(submitted).toHaveLength(0);
    await expect(Effect.runPromise(Effect.flip(fill.hashNow("p", "main", id)))).resolves.toMatchObject({ code: "PROJECT_READ_ONLY" });
  }, 60_000);

  test("a branch whose lease is held elsewhere is neither hashed nor asked to hash", async () => {
    const { fill, submitted, addLarge, state } = await setup();
    const { id } = await addLarge("big.bin", MiB);
    // `status.readOnly` is the project's alone; `main`'s lease reason is `branches[].readOnly` (U2 stage 3 Task 12).
    state.branchReadOnly = { main: "LEASE_HELD" };
    await fill.used("p", "main");
    expect(submitted).toHaveLength(0);
    // The branch's reason, its fix and the branch it is (as the store's own refusal names it).
    await expect(Effect.runPromise(Effect.flip(fill.hashNow("p", "main", id)))).resolves.toMatchObject({ code: "PROJECT_READ_ONLY", details: { reason: "LEASE_HELD", branch: "main", projectId: "p" }, fix: "fix of LEASE_HELD" });
    state.branchReadOnly = { other: "LEASE_HELD" };
    await fill.used("p", "main");
    expect(submitted).toHaveLength(1);
  }, 60_000);

  test("a commit that leaves an asset without a hash starts one; a hashed one is not read (N4)", async () => {
    const { fill, submitted, addLarge } = await setup();
    const bare = await addLarge("bare.bin", MiB);
    const hashed = await addLarge("hashed.bin", MiB, true);
    await fill.used("p", "main", [hashed.id], true);
    expect(submitted).toHaveLength(0);
    await fill.used("p", "main", [bare.id, hashed.id], true);
    expect(submitted.map((j) => j.host.asset)).toEqual([bare.id]);
  }, 60_000);

  test("one read per file: branches that ask share the job, and later ones its result (B1)", async () => {
    const { fill, submitted, runJob, asset, rev, branch, addLarge } = await setup();
    const { path, id } = await addLarge("big.bin", 2 * MiB);
    const feature = await branch("feature");
    const other = await branch("other");
    await fill.used("p", "main");
    await fill.used("p", feature);
    expect(submitted).toHaveLength(1);
    const r = { feature: await rev(feature), other: await rev(other) };
    const view = await runJob(0);
    // Each branch that asked got its commit; the result names each.
    expect((await asset(id)).contentHash).toBe(hashOf(path));
    expect((await asset(id, feature)).contentHash).toBe(hashOf(path));
    expect(await rev(feature)).toBe(r.feature + 1);
    expect(Object.keys((view.result as { settled: object }).settled).sort()).toEqual([feature, "main"].sort());
    // A branch that asks after the job ended: the file is known at its stat, nothing is read.
    await fill.used("p", other);
    expect(submitted).toHaveLength(1);
    expect((await asset(id, other)).contentHash).toBe(hashOf(path));
    expect(await rev(other)).toBe(r.other + 1);
  }, 60_000);
});

describe("a branch catching up (#762)", () => {
  test("is skipped up front, and filled when the fill runs again after the swap", async () => {
    const { fill, submitted, runJob, asset, addLarge, branch, state } = await setup();
    const { path, id } = await addLarge("big.bin", MiB);
    const feature = await branch("feature");
    state.catchingUp = ["main"];
    await fill.used("p", "main");
    expect(submitted).toHaveLength(0);
    // Another branch is not held back.
    await fill.used("p", feature);
    expect(submitted).toHaveLength(1);
    // The job ends while main still catches up: nothing is committed there, the file is marked.
    const view = await runJob(0);
    const settled = (view.result as { settled: Record<string, unknown> }).settled;
    expect(settled.main).toBeUndefined();
    expect((await asset(id, feature)).contentHash).toBe(hashOf(path));
    // The swap (the store's `rebuilt` event runs the open's fill again, media/wiring.ts).
    state.catchingUp = undefined;
    await fill.used("p", "main");
    expect(submitted).toHaveLength(1);
    expect((await asset(id)).contentHash).toBe(hashOf(path));
  }, 60_000);

  test("a job's hash is not committed on a branch that catches up when it ends", async () => {
    const { fill, submitted, runJob, asset, addLarge, state, logged } = await setup();
    const { path, id } = await addLarge("big.bin", MiB);
    await fill.used("p", "main");
    state.catchingUp = ["main"];
    const view = await runJob(0);
    expect((view.result as { settled: Record<string, unknown> }).settled.main).toEqual({ skipped: "readOnly" });
    expect((await asset(id)).contentHash).toBeUndefined();
    expect(logged).toEqual([]);
    state.catchingUp = undefined;
    await fill.used("p", "main");
    expect(submitted).toHaveLength(1);
    expect((await asset(id)).contentHash).toBe(hashOf(path));
  }, 60_000);

  test("hashNow on it is refused up front, as the store refuses a write there", async () => {
    const { fill, submitted, addLarge, branch, state } = await setup();
    const { id } = await addLarge("big.bin", MiB);
    const feature = await branch("feature");
    state.catchingUp = ["main"];
    const e = await Effect.runPromise(Effect.flip(fill.hashNow("p", "main", id, { wait: true })));
    expect(e).toMatchObject({ code: "PROJECT_READ_ONLY", details: { reason: "CATCHING_UP", projectId: "p", branch: "main" } });
    expect(e.fix).toMatch(/rebuilt/);
    expect(submitted).toHaveLength(0);
    // A failed rebuild: only `fin project rebuild` lifts it, and the refusal says so.
    state.rebuildFailed = "IO_ERROR";
    const failed = await Effect.runPromise(Effect.flip(fill.hashNow("p", "main", id)));
    expect(failed).toMatchObject({ code: "PROJECT_READ_ONLY", details: { reason: "CATCHING_UP", seedRebuildFailed: "IO_ERROR" } });
    expect(failed.fix).toMatch(/fin project rebuild/);
    // Another branch is hashed.
    expect(await Effect.runPromise(fill.hashNow("p", feature, id))).toEqual({ asset: id, job: "j1" });
  }, 60_000);
});

describe("a merged or archived branch (#639)", () => {
  test("is not filled: its record would make it active again", async () => {
    const { fill, submitted, asset, addLarge, branch, state, rev, runJob } = await setup();
    const { id } = await addLarge("big.bin", MiB);
    for (const s of ["merged", "archived"]) {
      const feature = await branch(`f-${s}`);
      state.branchState = { [feature]: s };
      const before = await rev(feature);
      await fill.used("p", feature);
      expect(submitted).toHaveLength(0);
      expect(await rev(feature)).toBe(before);
      expect((await asset(id, feature)).contentHash).toBeUndefined();
    }
    await fill.used("p", "main");
    expect(submitted).toHaveLength(1);
    await runJob(0);
  }, 60_000);

  test("a job's hash is not committed on a branch merged while it ran; the active one gets it", async () => {
    const { engine, fill, submitted, runJob, asset, addLarge, branch, rev, logged, add } = await setup();
    const { path, id } = await addLarge("big.bin", MiB);
    const feature = await branch("feature");
    await fill.used("p", "main");
    await fill.used("p", feature);
    expect(submitted).toHaveLength(1);
    // The merge lands while the job reads: the store's guard, not a read before it, refuses.
    await add({ kind: "image", location: { root: { kind: "project" }, path: "other.png" }, fingerprint: `fp2:${"1".repeat(64)}`, image: { width: 16, height: 16 } }, feature);
    await engine.merge(JSON.stringify({ txId: "m-feature", author: "test", from: feature, into: "main" }));
    const states = JSON.parse(await engine.branches(true)) as Array<{ id: string; state: string }>;
    expect(states.find((b) => b.id === feature)?.state).toBe("merged");
    const before = await rev(feature);
    const view = await runJob(0);
    const settled = (view.result as { settled: Record<string, unknown> }).settled;
    expect(settled[feature]).toEqual({ skipped: "inactive" });
    expect(await rev(feature)).toBe(before);
    expect((await asset(id, feature)).contentHash).toBeUndefined();
    expect((await asset(id)).contentHash).toBe(hashOf(path));
    expect(logged).toEqual([]);
  }, 60_000);

  test("hashNow on a merged branch records it: an explicit edit, as any other", async () => {
    const { engine, fill, asset, addLarge, branch, add } = await setup();
    const { path, id } = await addLarge("big.bin", MiB);
    const feature = await branch("feature");
    await add({ kind: "image", location: { root: { kind: "project" }, path: "other.png" }, fingerprint: `fp2:${"1".repeat(64)}`, image: { width: 16, height: 16 } }, feature);
    await engine.merge(JSON.stringify({ txId: "m-feature", author: "test", from: feature, into: "main" }));
    const r = await Effect.runPromise(fill.hashNow("p", feature, id, { wait: true }));
    expect(r).toMatchObject({ asset: id, contentHash: hashOf(path) });
    expect((await asset(id, feature)).contentHash).toBe(hashOf(path));
  }, 60_000);
});

describe("marks per fingerprint (N3)", () => {
  test("two branches naming different files for one asset keep a mark each", async () => {
    const sd = mkdtempSync(join(work, "control-"));
    const control = openControlStore(sd, { serverId: "sid", checkpoint: false });
    try {
      for (const marks of [new HashMarks(control.db), new MemoryHashMarks()]) {
        const at = { size: 1, mtimeNs: "1", dev: "1", ino: "1" };
        marks.put("p", "a1", { ...at, fingerprint: "fp2:a", contentHash: "blake3:a" });
        marks.put("p", "a1", { ...at, ino: "2", fingerprint: "fp2:b", contentHash: "blake3:b" });
        expect(marks.get("p", "a1", "fp2:a")).toEqual({ ...at, fingerprint: "fp2:a", contentHash: "blake3:a" });
        expect(marks.get("p", "a1", "fp2:b")).toEqual({ ...at, ino: "2", fingerprint: "fp2:b", contentHash: "blake3:b" });
        marks.put("p", "a1", { ...at, fingerprint: "fp2:a", contentHash: "blake3:c" });
        expect(marks.get("p", "a1", "fp2:a")?.contentHash).toBe("blake3:c");
        expect(marks.get("p", "a1", "fp2:b")?.contentHash).toBe("blake3:b");
        marks.drop("p", "a1");
        expect(marks.get("p", "a1", "fp2:a")).toBeUndefined();
        expect(marks.get("p", "a1", "fp2:b")).toBeUndefined();
      }
    } finally {
      await control.close();
    }
  });
});

describe("asset.hash through the chain (B2, N1)", () => {
  const A = "01aaaaaaaaaaaaaaaaaaaaaaaa";
  const AGENT = "01agent000000000000000000a";

  test("an agent session's principal gets the hash with wait; another branch than its own is refused", async () => {
    const { engine, fill, addLarge } = await setup();
    const { path, id } = await addLarge("big.bin", MiB);
    const mine = (JSON.parse(await engine.branchCreate(JSON.stringify({ txId: "b-mine", author: `agent:${AGENT}`, name: "mine", from: "main" }))) as { branchInfo: { id: string } }).branchInfo.id;
    const ids: Record<string, string> = { main: "main", mine, [mine]: mine };
    const resolveBranch = (_p: string, ref: string) => (ids[ref] === undefined ? Effect.fail(finError("BRANCH_NOT_FOUND", ref, { branch: ref })) : Effect.succeed(ids[ref]!));
    const projects: ChainProjects = {
      isOpen: () => true,
      dirOf: () => "/p",
      resolveBranch,
      branches: () => Effect.succeed([{ id: "main", author: "user" }, { id: mine, author: `agent:${AGENT}` }]),
    };
    // A `draft` session's scopes: no `jobs.control`, so the server's own job is not one it may
    // wait for with `jobs.wait`; the call waits for it instead.
    const scopes = MODE_SCOPES.draft;
    expect(scopes).not.toContain("jobs.control");
    const agent: Principal = { kind: "agent", id: AGENT, scopes, projects: [A], branches: ["own"], human: false };
    const handlers = assetFileHandlers({ guard: (_t, e) => e, media: { hashFill: fill }, registry: { ensure: () => Effect.void, resolveBranch }, ownerOf: () => ({ kind: "agent", id: AGENT }) });
    const h = chainHarness({ 1: agent }, { projects }, () => ({ "asset.hash": handlers["asset.hash"] }));
    const exit = await h.call(1, "asset.hash", { projectId: A, branch: "mine", asset: id, wait: true });
    expect(errorOf(exit)).toBeUndefined();
    expect(Exit.isSuccess(exit) && exit.value).toEqual({ asset: id, contentHash: hashOf(path), job: "j1" });
    // `targets: ["branch"]` (N1): the agent's branch limit applies to the branch it names.
    expect(codeOf(await h.call(1, "asset.hash", { projectId: A, branch: "main", asset: id, wait: true }))).toBe("BRANCH_NOT_ALLOWED");
  }, 60_000);
});
