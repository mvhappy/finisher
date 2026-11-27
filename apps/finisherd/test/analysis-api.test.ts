// The analysis cache in finisherd (plan 8C Task 14): `analysis.cacheMaxGiB`, fin-node's
// `AnalysisCache` over napi (the checked commit, reach through `serve`, pins, the adoption after
// a lost index, `CACHE_IO` when it cannot open) and the `Analyses` service over it. The Rust
// side's every refusal is in `crates/fin-node/tests/analysis_cache.rs`; this is the napi seam.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { Recipe } from "@finisher/core-types";
import { AnalysisCache, analysisArtifactRef, blake3Hex } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { analysesOver, analysisCapFromSettings, GIB, makeAnalyses, readAnalysisSettings } from "../src/analysis/api.ts";
import { finError } from "../src/errors.ts";

let tmp: string;
let serverData: string;
const opened: AnalysisCache[] = [];

const open = async (capBytes?: number): Promise<AnalysisCache> => {
  const c = await AnalysisCache.open(serverData, capBytes);
  opened.push(c);
  return c;
};

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-analysis-cache-")));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  // Windows cannot delete an open `index.db`.
  for (const c of opened.splice(0)) await c.close();
  rmSync(tmp, { recursive: true, force: true });
});

const SHA = "a".repeat(64);

function recipe(fingerprint: string, n: number): Recipe {
  return {
    spec: { analyzer: "transcribe", analyzerVersion: "1.0.0+s1", models: [SHA], params: { language: "en", n } },
    input: {
      fingerprint,
      stream: 0,
      feed: { recipe: "pcm16m", recipeVersion: 1, renderVersion: 1, audioVersion: 1, decoderClass: "ffmpeg-7" },
    },
    runtime: { ort: "1.22.0", provider: "cpu" },
  };
}

const TRANSCRIPT = JSON.stringify({
  language: "en",
  models: { asr: "parakeet", aligner: "wav2vec2", corrector: "boundary-start" },
  words: [
    { text: "hello", startMs: 0, endMs: 400, conf: 0.9, timing: "aligned", filler: false },
    { text: "world", startMs: 500, endMs: 900, conf: 0.8, timing: "aligned", filler: false },
  ],
  segments: [{ startMs: 0, endMs: 900, words: [0, 2] }],
  silences: [],
});

let jobs = 0;
/** A job's `out/` holding `artifact.json` with `text`, and the commit arguments declaring it. */
function job(r: Recipe, text = TRANSCRIPT, projects: string[] = []) {
  const outDir = join(tmp, "jobs", `j${++jobs}`, "out");
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, "artifact.json"), text);
  return {
    outDir,
    file: "artifact.json",
    bytes: Buffer.byteLength(text),
    contentBlake3: blake3Hex(Buffer.from(text)),
    artifact: analysisArtifactRef(r, "transcript"),
    recipe: r,
    durationMs: 10_000,
    projects,
  };
}

const failure = async <A>(e: Effect.Effect<A, FinError>): Promise<FinError> => {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) throw new Error(`expected a failure, got ${JSON.stringify(exit.value)}`);
  const reason = exit.cause.reasons.find((r) => r._tag === "Fail");
  if (reason === undefined || reason._tag !== "Fail") throw new Error("expected a FinError");
  return reason.error;
};

const settingsFile = (value: unknown) => writeFileSync(join(serverData, "settings.json"), JSON.stringify(value));

describe("analysis.cacheMaxGiB", () => {
  test("absent, set, unusable", () => {
    expect(readAnalysisSettings(serverData)).toEqual({});
    expect(analysisCapFromSettings(serverData)).toBeNull();
    settingsFile({ media: { cacheMaxGiB: 9 } });
    expect(analysisCapFromSettings(serverData)).toBeNull();
    settingsFile({ analysis: { cacheMaxGiB: 0.5 } });
    expect(analysisCapFromSettings(serverData)).toBe(0.5 * GIB);
    for (const bad of [0, -1, "2", null, 1e300]) {
      settingsFile({ analysis: { cacheMaxGiB: bad } });
      expect(analysisCapFromSettings(serverData), String(bad)).toBeUndefined();
    }
    writeFileSync(join(serverData, "settings.json"), "{ not json");
    expect(analysisCapFromSettings(serverData)).toBeUndefined();
  });
});

describe("AnalysisCache over napi", () => {
  test("the ref JS asks for is fin-core's; a recipe the canonical form refuses is INVALID_REQUEST", () => {
    const ref = analysisArtifactRef(recipe("fp1", 1), "transcript");
    expect(ref).toMatch(/^ar:transcript:[0-9a-f]{16}$/);
    expect(analysisArtifactRef(recipe("fp1", 1), "transcript")).toBe(ref);
    expect(analysisArtifactRef(recipe("fp1", 2), "transcript")).not.toBe(ref);
    const float = recipe("fp1", 1);
    (float.spec.params as Record<string, unknown>).threshold = 0.5;
    expect(() => analysisArtifactRef(float, "transcript")).toThrow(expect.objectContaining({ code: "INVALID_REQUEST" }));
  });

  test("a pack's publisher-qualified kind (#313): its ref, its directory, find and byKind", async () => {
    const r = recipe("fp1", 1);
    const kind = "@acme/vision:faces";
    const ref = analysisArtifactRef(r, kind);
    expect(ref).toBe(`ar:${kind}:${analysisArtifactRef(r, "transcript").slice("ar:transcript:".length)}`);
    for (const bad of ["@acme/vision", "faces", "@acme/vision:Faces"]) {
      expect(() => analysisArtifactRef(r, bad), bad).toThrow(expect.objectContaining({ code: "INVALID_REQUEST" }));
    }
    const cache = await open();
    const text = JSON.stringify({ faces: [] });
    // The producing analyzer's `artifactSchema` (#451), passed by the host with each commit.
    const schema = {
      type: "object",
      additionalProperties: false,
      properties: {
        faces: {
          type: "array",
          items: { type: "object", additionalProperties: false, required: ["atMs"], properties: { atMs: { type: "integer" } } },
        },
      },
    };
    const bare = { ...job(r, text), artifact: ref };
    const args = { ...bare, schema };
    // Without it a pack kind's commit is the host's mistake, refused before the file is read.
    await expect(cache.commit(bare)).rejects.toMatchObject({
      code: "INVALID_REQUEST",
      details: { reason: "artifactSchema", cache: "analysis" },
    });
    // A built-in's commit takes none.
    await expect(cache.commit({ ...job(recipe("fp1", 9)), schema })).rejects.toMatchObject({
      code: "INVALID_REQUEST",
      details: { reason: "artifactSchema" },
    });
    // A copy outside it: the problems by path and keyword, no value.
    const off = { ...job(r, JSON.stringify({ faces: [{ atMs: "x" }] })), artifact: ref, schema };
    await expect(cache.commit(off)).rejects.toMatchObject({
      code: "PLUGIN_OUTPUT_INVALID",
      details: { reason: "schema", rule: "artifactSchema", problems: [{ path: "/faces/0/atMs", reason: "type" }], truncated: false },
    });
    expect(await cache.commit(args)).toMatchObject({ existed: false, entry: { artifact: ref, kind } });
    const file = cache.fileOf(ref)!;
    // Compared by its tail: on Windows the binding answers the canonical `\\?\` form of the same path.
    expect(file.endsWith(join("cache", "analysis", "@acme", "vision", "faces", `${ref.slice(-16)}.json`))).toBe(true);
    expect(readFileSync(file, "utf8")).toBe(text);
    // #460: `<kind>`'s uppercase letters are `_` and the lowercase letter in its directory name.
    const mixed = analysisArtifactRef(r, "@acme/vision:fAces");
    expect(cache.fileOf(mixed)?.endsWith(join("cache", "analysis", "@acme", "vision", "f_aces", `${ref.slice(-16)}.json`))).toBe(true);
    expect(await cache.find("fp1", kind)).toMatchObject({ artifact: ref });
    await expect(cache.find("fp1", "nonsense")).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    expect(await cache.status()).toMatchObject({ entries: 1, byKind: { [kind]: 1 } });
    const array = { ...job(recipe("fp1", 2), "[1]"), artifact: analysisArtifactRef(recipe("fp1", 2), kind), schema };
    await expect(cache.commit(array)).rejects.toMatchObject({ code: "PLUGIN_OUTPUT_INVALID", details: { reason: "schema", rule: "object" } });
  });

  test("a commit is checked, copied and indexed; reach is by serve; the default cap is 2 GiB", async () => {
    const cache = await open();
    expect(cache.openReport()).toEqual({ adopted: 0, deleted: 0, dropped: 0, indexReplaced: false, warnings: [] });
    const args = job(recipe("fp1", 1), TRANSCRIPT, ["p1"]);
    const done = await cache.commit(args);
    expect(done).toMatchObject({ existed: false, entry: { artifact: args.artifact, kind: "transcript", fingerprint: "fp1", bytes: args.bytes } });
    expect(readFileSync(cache.fileOf(args.artifact)!, "utf8")).toBe(TRANSCRIPT);
    expect(cache.fileOf("../x")).toBeNull();
    expect(await cache.commit(job(recipe("fp1", 1)))).toMatchObject({ existed: true });
    expect(await cache.get(args.artifact, "p1")).toMatchObject({ artifact: args.artifact });
    expect(await cache.get(args.artifact, "p2")).toBeNull();
    expect(await cache.serve("p2", args.artifact)).toBe(true);
    expect(await cache.projectsOf(args.artifact)).toEqual(["p1", "p2"]);
    expect(await cache.find("fp1", "transcript", { runtime: { ort: "1.22.0", provider: "cpu" } })).toMatchObject({ artifact: args.artifact });
    expect(await cache.find("fp1", "transcript", { runtime: { ort: "1.23.0", provider: "cpu" } })).toBeNull();
    expect(await cache.status()).toMatchObject({ entries: 1, pinned: 0, capBytes: 2 * GIB, byKind: { transcript: 1 } });
    // Refusals are typed.
    const tampered = job(recipe("fp1", 3));
    writeFileSync(join(tampered.outDir, "artifact.json"), `${TRANSCRIPT} `);
    await expect(cache.commit(tampered)).rejects.toMatchObject({ code: "PLUGIN_OUTPUT_INVALID", details: { reason: "size" } });
    await expect(cache.commit({ ...job(recipe("fp1", 4)), file: "../artifact.json" })).rejects.toMatchObject({
      code: "PLUGIN_OUTPUT_INVALID",
      details: { reason: "schema" },
    });
    await expect(cache.pin(args.artifact, "nobody")).rejects.toMatchObject({ code: "INVALID_REQUEST" });
  });

  test("the index is rebuilt from the files after it is lost; a closed cache answers CACHE_IO", async () => {
    const first = await open();
    const args = job(recipe("fp1", 1), TRANSCRIPT, ["p1"]);
    await first.commit(args);
    await first.close();
    await expect(first.status()).rejects.toMatchObject({ code: "CACHE_IO", details: { reason: "io" } });
    for (const suffix of ["", "-wal", "-shm"]) rmSync(join(serverData, "cache", "analysis", `index.db${suffix}`), { force: true });
    const again = await open();
    expect(again.openReport()).toMatchObject({ adopted: 1, deleted: 0, dropped: 0 });
    // Adopted entries serve no project until a commit or `serve` names one.
    expect(await again.get(args.artifact)).toMatchObject({ artifact: args.artifact, contentBlake3: args.contentBlake3 });
    expect(await again.get(args.artifact, "p1")).toBeNull();
  });
});

describe("the Analyses service", () => {
  test("get, find, serve, pin holds against eviction, status", async () => {
    const cache = await open();
    const analyses = analysesOver(cache, serverData);
    const a = job(recipe("fp1", 1));
    const committed = await Effect.runPromise(analyses.commit(a));
    expect(committed.existed).toBe(false);
    expect(await Effect.runPromise(analyses.get(a.artifact, "p1"))).toBeUndefined();
    expect(await Effect.runPromise(analyses.serve("p1", a.artifact))).toBe(true);
    expect(await Effect.runPromise(analyses.get(a.artifact, "p1"))).toMatchObject({ artifact: a.artifact });
    expect(await Effect.runPromise(analyses.find("fp1", "transcript", { projectId: "p1" }))).toMatchObject({ artifact: a.artifact });
    expect(await Effect.runPromise(analyses.find("fp9", "transcript"))).toBeUndefined();
    const hold = await Effect.runPromise(analyses.pin("project:p1", [a.artifact, "ar:transcript:0000000000000000"]));
    expect(await cache.pinsOf(a.artifact)).toEqual(["project:p1"]);
    expect(await Effect.runPromise(analyses.gc(0))).toMatchObject({ evicted: 0 });
    hold.release();
    hold.release();
    expect(await Effect.runPromise(analyses.gc(0))).toMatchObject({ evicted: 1 });
    expect(await Effect.runPromise(analyses.status())).toMatchObject({ entries: 0 });
    expect((await failure(analyses.gc(-1))).code).toBe("INVALID_REQUEST");
  });

  test("a project's hold pins only the refs that serve that project (#728 O3)", async () => {
    const cache = await open();
    const analyses = analysesOver(cache, serverData);
    const a = job(recipe("fp1", 1));
    await Effect.runPromise(analyses.commit(a));
    await Effect.runPromise(analyses.serve("p1", a.artifact));
    // p2 cites an artifact it never reached: its hold takes nothing.
    const other = await Effect.runPromise(analyses.pin("project:p2", [a.artifact]));
    expect(await cache.pinsOf(a.artifact)).toEqual([]);
    const own = await Effect.runPromise(analyses.pin("project:p1", [a.artifact]));
    expect(await cache.pinsOf(a.artifact)).toEqual(["project:p1"]);
    other.release();
    own.release();
    // A job's hold is the host's own and is not limited by a project.
    const j = await Effect.runPromise(analyses.pin("job:j1", [a.artifact]));
    expect(await cache.pinsOf(a.artifact)).toEqual(["job:j1"]);
    j.release();
  });

  test("holds of one holder are counted: releasing one keeps what another still holds", async () => {
    const cache = await open();
    const analyses = analysesOver(cache, serverData);
    const x = job(recipe("fp1", 1));
    const y = job(recipe("fp1", 2));
    await Effect.runPromise(analyses.commit(x));
    await Effect.runPromise(analyses.commit(y));
    const h1 = await Effect.runPromise(analyses.pin("job:j2", [x.artifact]));
    const h2 = await Effect.runPromise(analyses.pin("job:j2", [x.artifact, y.artifact]));
    h1.release();
    h1.release();
    // `x` is still held by h2: nothing is evictable.
    expect(await Effect.runPromise(analyses.gc(0))).toMatchObject({ evicted: 0 });
    expect(await cache.pinsOf(x.artifact)).toEqual(["job:j2"]);
    h2.release();
    expect(await Effect.runPromise(analyses.gc(0))).toMatchObject({ evicted: 2 });
    // A ref pinned twice by one hold is counted once.
    const z = job(recipe("fp1", 3));
    await Effect.runPromise(analyses.commit(z));
    const h3 = await Effect.runPromise(analyses.pin("job:j1", [z.artifact, z.artifact]));
    h3.release();
    expect(await cache.pinsOf(z.artifact)).toEqual([]);
  });

  test("concurrent takes each pin: one whose pin finds nothing never leaves a count without a row", async () => {
    const cache = await open();
    const analyses = analysesOver(cache, serverData);
    const x = job(recipe("fp1", 1));
    // Not cached yet: both pins of the same (holder, ref), in flight together, find nothing.
    const [h1, h2] = await Promise.all([
      Effect.runPromise(analyses.pin("job:j2", [x.artifact])),
      Effect.runPromise(analyses.pin("job:j2", [x.artifact])),
    ]);
    await Effect.runPromise(analyses.commit(x));
    const h3 = await Effect.runPromise(analyses.pin("job:j2", [x.artifact]));
    expect(await cache.pinsOf(x.artifact)).toEqual(["job:j2"]);
    expect(await Effect.runPromise(analyses.gc(0))).toMatchObject({ evicted: 0 });
    h1.release();
    h2.release();
    expect(await cache.pinsOf(x.artifact)).toEqual(["job:j2"]);
    h3.release();
    expect(await cache.pinsOf(x.artifact)).toEqual([]);
  });

  test("a pin that throws counts nothing, and a concurrent take still pins", async () => {
    const cache = await open();
    const x = job(recipe("fp1", 1));
    await cache.commit(x);
    let failNext = true;
    const flaky = {
      pin: async (ref: string, holder: string) => {
        if (failNext) {
          failNext = false;
          await Promise.resolve();
          throw finError("CACHE_IO", "injected", { reason: "index" });
        }
        return cache.pin(ref, holder);
      },
      unpin: (ref: string, holder: string) => cache.unpin(ref, holder),
    } as unknown as AnalysisCache;
    const analyses = analysesOver(flaky, serverData);
    const [a, b] = await Promise.all([
      Effect.runPromiseExit(analyses.pin("job:j1", [x.artifact])),
      Effect.runPromiseExit(analyses.pin("job:j1", [x.artifact])),
    ]);
    expect(Exit.isFailure(a)).toBe(true);
    expect(Exit.isSuccess(b)).toBe(true);
    expect(await cache.pinsOf(x.artifact)).toEqual(["job:j1"]);
    if (Exit.isSuccess(b)) b.value.release();
    expect(await cache.pinsOf(x.artifact)).toEqual([]);
  });

  test("an entry dropped and committed again is pinned again by the next hold", async () => {
    const cache = await open();
    const analyses = analysesOver(cache, serverData);
    const x = job(recipe("fp1", 1));
    await Effect.runPromise(analyses.commit(x));
    const h1 = await Effect.runPromise(analyses.pin("job:j2", [x.artifact]));
    // The artifact's file goes; a read drops the row, and its pins with it.
    rmSync(cache.fileOf(x.artifact)!);
    expect(await cache.get(x.artifact)).toBeNull();
    await Effect.runPromise(analyses.commit(job(recipe("fp1", 1))));
    const h2 = await Effect.runPromise(analyses.pin("job:j2", [x.artifact]));
    expect(await cache.pinsOf(x.artifact)).toEqual(["job:j2"]);
    h1.release();
    // h2 still holds it.
    expect(await cache.pinsOf(x.artifact)).toEqual(["job:j2"]);
    h2.release();
    expect(await cache.pinsOf(x.artifact)).toEqual([]);
  });

  test("a cache that cannot open answers CACHE_IO and never fails the start", async () => {
    // `cache` is a file, so `cache/analysis/` cannot be made.
    writeFileSync(join(serverData, "cache"), "not a directory");
    const logs: string[] = [];
    const scope = await Effect.runPromise(Scope.make());
    const analyses = await Effect.runPromise(Scope.provide(scope)(makeAnalyses(serverData, { log: (m) => logs.push(m) })));
    expect(analyses.cache).toBeUndefined();
    expect((await failure(analyses.status())).code).toBe("CACHE_IO");
    expect((await failure(analyses.get("ar:transcript:0000000000000000"))).code).toBe("CACHE_IO");
    expect(logs.some((l) => l.includes("unavailable"))).toBe(true);
    await Effect.runPromise(Scope.close(scope, Exit.void));
  });

  test("the cap comes from settings.json and the timer's tick evicts down to it", async () => {
    const scope = await Effect.runPromise(Scope.make());
    const analyses = await Effect.runPromise(Scope.provide(scope)(makeAnalyses(serverData, { everyMs: 3_600_000 })));
    const a = job(recipe("fp1", 1));
    await Effect.runPromise(analyses.commit(a));
    settingsFile({ analysis: { cacheMaxGiB: 1e-9 } });
    await analyses.tick();
    expect(await Effect.runPromise(analyses.status())).toMatchObject({ entries: 0, capBytes: Math.floor(1e-9 * GIB) });
    await Effect.runPromise(Scope.close(scope, Exit.void));
    await expect(analyses.cache!.status()).rejects.toMatchObject({ code: "CACHE_IO" });
  });
});
