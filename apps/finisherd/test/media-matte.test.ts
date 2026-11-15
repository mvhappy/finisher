// `media.matteEncode`, its test-hooks producer and the `media.matte.encode` RPC (6D Task 17,
// Decision 22): the kinds' shape (cold, the chunk grants, identity by `txId`), then whole runs over
// a real project engine and real `fin-workers media` processes: the producer's chunks staged,
// copied into the matte job's `in/` beside the source's table, encoded, copied into the project's
// `assets/` and committed as an `asset.add` of kind `matte` (with `video`); the same `txId` again
// answers its record; a truncated staged chunk is refused before any worker runs.
import { existsSync, mkdtempSync, readdirSync, renameSync, rmSync, statSync, truncateSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { MatteEncodeParams } from "@finisher/core-types";
import { Engine, probe, validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { exitCodeOf } from "../src/console/exit-codes.ts";
import { toFinError } from "../src/errors.ts";
import { makeKindRegistry } from "../src/jobs/kinds.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.look.ts";
import {
  MEDIA_MATTE_ENCODE,
  MEDIA_TEST_MATTE_PRODUCER,
  type MatteKindDeps,
  chunkFiles,
  chunkFrames,
  matteStaging,
  mediaMatteEncodeKind,
} from "../src/jobs/kinds/media.matteEncode.ts";
import { matteEncode, matteSize } from "../src/media/matte.ts";
import { closeTestEngines, testEngine } from "./support/jobs.ts";
import { makeAv1Fixture } from "./support/media.ts";

let work: string;
let media: string;
const engines: Engine[] = [];
const OWNER = { kind: "person", id: "p1" } as const;
const FRAMES = 70;

beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "fin-matte-"));
  media = join(work, "clip.mp4");
  makeAv1Fixture(media, FRAMES);
}, 600_000);

afterEach(async () => {
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

const params = (over: Partial<MatteEncodeParams> = {}): MatteEncodeParams => ({ projectId: "p1", source: "a1", frames: 70, width: 160, height: 96, txId: "tx1", producer: "j0", ...over });

describe("the kinds", () => {
  test("media.matteEncode is cold, normal, grants its table and chunks, and is one job per txId", () => {
    const k = mediaMatteEncodeKind({ serverData: "/sd", projects: {} as MatteKindDeps["projects"] });
    expect(k).toMatchObject({ kind: MEDIA_MATTE_ENCODE, version: 1, family: "media", warm: false, defaultPriority: "normal", requiresProject: true, scopes: ["project.write"] });
    const files = k.files as (p: MatteEncodeParams) => ReadonlyArray<{ name: string; mode: string }>;
    expect(files(params()).map((f) => f.name)).toEqual(["in/table.bin", "in/alpha-000000.bin", "in/alpha-000001.bin", "out/"]);
    expect(k.dedupe!(params())).toBe(JSON.stringify([MEDIA_MATTE_ENCODE, "p1", "tx1"]));
    const { txId: _, ...noTx } = params();
    expect(k.dedupe!(noTx)).toBeUndefined();
  });

  test("the chunk layout is fin-media's (64 frames a chunk, at most 256 MiB)", () => {
    expect(chunkFrames(160, 96)).toBe(64);
    expect(chunkFrames(4096, 4096)).toBe(15);
    expect(chunkFiles(130, 160, 96)).toEqual(["alpha-000000.bin", "alpha-000001.bin", "alpha-000002.bin"]);
    expect(matteSize(1920, 1080)).toEqual({ width: 256, height: 144 });
    expect(matteSize(160, 90)).toEqual({ width: 160, height: 90 });
    expect(matteSize(90, 40)).toEqual({ width: 90, height: 64 });
  });

  test("params are fin-media's MatteEncodeParams; both kinds register in a test-hooks build", () => {
    expect(validateJobParams(MEDIA_MATTE_ENCODE, 1, params())).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_MATTE_ENCODE, 1, { ...params(), path: "/etc/passwd" })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_TEST_MATTE_PRODUCER, 1, { frames: 2, width: 64, height: 64 })).toMatchObject({ ok: true });
    const r = makeKindRegistry();
    const no = () => Effect.die(0);
    registerMediaKinds(r, { serverData: "/sd", projects: { prepareMediaJob: no, dirOf: () => undefined, onBranch: no, snapshot: no, commit: no, txGet: no } });
    expect(r.kind(MEDIA_MATTE_ENCODE)?.warm).toBe(false);
    expect(r.kind(MEDIA_TEST_MATTE_PRODUCER)?.warm).toBe(false);
  });
});

/** A project in `dir` whose a1 is the clip, added with its real fingerprint. */
async function project(serverData: string) {
  const dir = `${mkdtempSync(join(work, "proj-"))}/p`;
  const engine = await Engine.create(serverData, dir, "Matte", "30");
  engines.push(engine);
  const p = JSON.parse(await probe(media)) as { fingerprint: string; duration: string; video: unknown };
  const op = { op: "asset.add", id: "$a1", path: media, kind: "media", fingerprint: p.fingerprint, duration: p.duration, video: p.video };
  await engine.commit(JSON.stringify({ txId: "t0", author: "test", branch: "main", baseRev: 0, schemaVersion: 7, ops: [op] }));
  const on = <A>(f: () => Promise<string | null>) => Effect.tryPromise({ try: async () => JSON.parse((await f()) ?? "null") as A, catch: toFinError });
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    onBranch: <A>(_: string, branch: string, f: (e: Engine, b: string) => Promise<string>) => on<A>(() => f(engine, branch)),
    dirOf: () => dir,
    snapshot: (_: string, branch: string) => on<{ rev: number; project: unknown }>(() => engine.snapshot(branch)),
    commit: (_: string, tx: unknown) => on<never>(() => engine.commit(JSON.stringify(tx))),
    txGet: (_: string, txId: string) => on<never>(() => engine.txGet(txId)),
  };
  return { engine, dir, registry, projectId: engine.projectId };
}

async function setup() {
  const serverData = mkdtempSync(join(work, "sd-"));
  const p = await project(serverData);
  const t = await testEngine({ serverData, register: (r) => registerMediaKinds(r, { serverData, projects: { ...p.registry, prepareMediaJob: () => Effect.die(0) } }) });
  const deps = { registry: p.registry, engine: t.engine };
  const encode = (txId: string, hasProducer = true) => Effect.runPromise(matteEncode(deps as never, OWNER, { projectId: p.projectId, source: "a1", branch: "main", txId, author: "test" }, hasProducer));
  return { p, t, serverData, encode };
}

interface Snapshot {
  readonly rev: number;
  readonly project: { readonly assets: Record<string, { kind: string; path: string; video?: { width: number; height: number }; duration?: string }> };
}

describe("the job", () => {
  test("matte_encode_commits_asset", async () => {
    const { p, serverData, encode } = await setup();
    const r = (await encode("txm1")) as Record<string, unknown>;
    expect(r).toMatchObject({ path: "assets/matte-txm1.mp4", txId: "txm1", frames: FRAMES, width: 160, height: 90, codec: "av1", backend: "svt-av1" });
    const file = join(p.dir, "assets", "matte-txm1.mp4");
    expect(statSync(file).size).toBeGreaterThan(0);
    const snap = JSON.parse(await p.engine.snapshot("main")) as Snapshot;
    expect(snap.rev).toBe(r.rev);
    const a = snap.project.assets[r.asset as string]!;
    expect(a).toMatchObject({ kind: "matte", path: "assets/matte-txm1.mp4", video: { width: 160, height: 90 } });
    expect(a.duration).toBeDefined();
    // The staging is gone once copied; only the asset's own file is in assets/.
    expect(readdirSync(join(serverData, "media", "mattes"))).toEqual([]);
    expect(readdirSync(join(p.dir, "assets"))).toEqual(["matte-txm1.mp4"]);
  }, 300_000);

  test("matte_encode_idempotent_tx", async () => {
    const { p, t, encode } = await setup();
    const first = (await encode("txm2")) as Record<string, unknown>;
    const jobs = t.engine.list({}).jobs.length;
    const again = (await encode("txm2")) as Record<string, unknown>;
    expect(again).toEqual({ asset: first.asset, path: first.path, rev: first.rev, txId: "txm2" });
    expect(t.engine.list({}).jobs.length).toBe(jobs);
    // A txId another command committed is refused, never answered as a matte.
    const e = (await Effect.runPromise(Effect.flip(Effect.tryPromise({ try: () => encode("t0"), catch: (x) => x as FinError })))) as FinError;
    expect(e.code).toBe("IDEM_KEY_REUSED");
    const snap = JSON.parse(await p.engine.snapshot("main")) as Snapshot;
    expect(Object.values(snap.project.assets).filter((a) => a.kind === "matte")).toHaveLength(1);
  }, 300_000);

  test("without a producer the RPC is MATTE_PRODUCER_UNAVAILABLE, before any job", async () => {
    const { t, encode } = await setup();
    const e = (await encode("txm3", false).catch((x: unknown) => x)) as FinError;
    expect(e.code).toBe("MATTE_PRODUCER_UNAVAILABLE");
    expect(exitCodeOf(e.code), "unavailable, as fin's output_codes_media.rs").toBe(5);
    expect(t.engine.list({}).jobs).toHaveLength(0);
  }, 120_000);

  test("a truncated staged chunk is refused by prepare: no worker, nothing committed", async () => {
    const { p, t, serverData } = await setup();
    const produced = await t.runJob(MEDIA_TEST_MATTE_PRODUCER, { frames: FRAMES, width: 160, height: 90 }, { project: p.projectId });
    expect(produced.state, JSON.stringify(produced.error)).toBe("succeeded");
    const staged = matteStaging(serverData, produced.id);
    expect(readdirSync(staged)).toEqual(["alpha-000000.bin", "alpha-000001.bin"]);
    const last = join(staged, "alpha-000001.bin");
    truncateSync(last, statSync(last).size - 5);
    const v = await t.runJob(MEDIA_MATTE_ENCODE, params({ projectId: p.projectId, width: 160, height: 90, producer: produced.id, txId: "txm4", branch: "main" }), { project: p.projectId });
    expect(v.state).toBe("failed");
    expect(v.error).toMatchObject({ code: "SHM_REFUSED", details: { reason: "truncated", file: "in/alpha-000001.bin" } });
    expect(existsSync(join(p.dir, "assets"))).toBe(false);
  }, 300_000);

  test("a producer that is not a plain job id is refused by prepare: no path outside the staging is read or removed", async () => {
    const { p, t, serverData } = await setup();
    const produced = await t.runJob(MEDIA_TEST_MATTE_PRODUCER, { frames: FRAMES, width: 160, height: 90 }, { project: p.projectId });
    expect(produced.state, JSON.stringify(produced.error)).toBe("succeeded");
    // A valid staging beside the mattes' folder, named through `..`.
    const outside = join(serverData, "media", "outside");
    renameSync(matteStaging(serverData, produced.id), outside);
    const v = await t.runJob(MEDIA_MATTE_ENCODE, params({ projectId: p.projectId, width: 160, height: 90, producer: "../outside", txId: "txm5", branch: "main" }), { project: p.projectId });
    expect(v.state).toBe("failed");
    expect(v.error).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "producer" } });
    expect(readdirSync(outside)).toEqual(["alpha-000000.bin", "alpha-000001.bin"]);
  }, 300_000);
});
