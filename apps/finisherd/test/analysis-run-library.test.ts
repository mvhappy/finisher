// `analysis.runLibrary` (plan 8C Task 17-run, Decisions 16, 20, 21; owner decision 2026-11-27):
// a library file in reach by its catalogue row, its `pcm16m` made first by the library's stage,
// a cache hit on catalogue evidence, and a job whose rights reach that library alone (no project,
// no branch: `libraryOnlyRights`, which Task 18's stage jobs reuse).
import type { EntryMeta, JobRights } from "@finisher/core-types";
import { mediaVersions } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import type { Located } from "../src/library/api.ts";
import { libraryOnlyRights } from "../src/plugins/host/rights.ts";
import { FP, closeRunRigs, runRig, slow } from "./support/analysis-run-rig.ts";
import { ID } from "./support/plugin-cold-rig.ts";

afterEach(closeRunRigs);

const LOCATED = { library: "lib1", fileId: 1, root: "/lib", rel: { components: ["a.wav"] }, display: "a.wav", expect: { size: 1, mtimeNs: "1" }, hydrate: false, state: "live", match: "fingerprint", offline: false } as unknown as Located;

/** A current `pcm16m` entry of `FP`: 10 s of 16 kHz mono (`decoderClass`, `createdAt` as given). */
function entry(decoderClass = "symphonia-1", createdAt = 1): EntryMeta {
  const v = mediaVersions();
  return {
    key: "k",
    fingerprint: FP,
    recipe: "pcm16m",
    recipeVersion: v.recipes["pcm16m"],
    renderVersion: v.renderVersion,
    params: { audioVersion: v.audioVersion, rate: 16_000, layout: "mono" },
    decoderClass,
    files: [{ name: "chunk-000000.f32", bytes: 160_000 * 4, blake3: "0".repeat(64) }],
    createdAt,
  } as unknown as EntryMeta;
}

/** A library whose file's feed appears once its stage was prioritized. */
function library(o: { located?: boolean; feed?: "present" | "afterPrioritize" | "never"; stage?: "failed"; delayMs?: number; entries?: () => EntryMeta[] } = {}) {
  const log: string[] = [];
  let made = o.feed === "present";
  return {
    log,
    sources: {
      libraries: {
        locate: () => Effect.succeed(o.located === false ? undefined : LOCATED),
        prioritize: (fp: string, stage: string) => Effect.sync(() => {
          log.push(`prioritize:${stage}`);
          if (o.feed === "never") return;
          if (o.delayMs === undefined) made = true;
          else setTimeout(() => (made = true), o.delayMs);
        }),
        stageStates: () => Effect.succeed(o.stage === undefined ? [] : [{ library: "lib1", stage: "pcm16m", version: "1", state: o.stage, code: "CODEC_UNAVAILABLE" }]),
      },
      entriesFor: () => Effect.succeed(made ? (o.entries?.() ?? [entry()]) : []),
    },
  };
}

describe("analysis.runLibrary", () => {
  test("a library file outside reach is refused", async () => {
    const lib = library({ feed: "present" });
    const r = await runRig({ library: lib.sources, evidence: () => false });
    // A library the caller does not reach (or that does not exist).
    const other = await r.library({ library: "lib2" });
    expect(other._tag === "Failure" && other.failure.code).toBe("LIBRARY_NOT_FOUND");
    // No catalogue evidence for the fingerprint in that library.
    const unreached = await r.library({});
    expect(unreached._tag === "Failure" && unreached.failure).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { fingerprint: FP } });
    // The evidence was asked for that library alone, without a project and without reading a file.
    expect(r.asked.at(-1)).toMatchObject({ projectId: "", libraries: ["lib1"], live: false });
    const missing = await runRig({ library: library({ located: false }).sources });
    const notThere = await missing.library({});
    expect(notThere._tag === "Failure" && notThere.failure).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { fingerprint: FP } });
    expect([...r.calls, ...missing.calls]).not.toContain("submit");
    expect(lib.log).toEqual([]);
  });

  test("a missing pcm16m is made first, then the run is submitted; its rights carry no project", async () => {
    const lib = library({ feed: "afterPrioritize" });
    const r = await runRig({ library: lib.sources });
    const got = await r.library({});
    if (got._tag === "Failure") throw new Error(JSON.stringify(got.failure));
    expect(got.success).toMatchObject({ state: "ready", cached: false, library: "lib1", analyzer: `${ID}:transcribe`, fingerprint: FP });
    expect(lib.log).toEqual(["prioritize:pcm16m"]);
    expect(r.calls).toEqual(["submit"]);
    const job = await r.job(got.success.job!);
    expect(job.state).toBe("succeeded");
    expect(job.project).toBeUndefined();
    const rights = job.rights as JobRights;
    expect(rights.projects).toEqual([]);
    expect(rights.branch ?? undefined).toBeUndefined();
    expect(rights.libraries).toEqual(["lib1"]);
    expect(rights.scopes).not.toContain("project.read");
    expect(rights.scopes).toContain("library.read");
    // The recipe names the entry's decoder class; the input lasts as long as the entry.
    const params = job.params as { recipe: { input: { feed: { decoderClass: string } } }; input: { durationMs: number } };
    expect(params.recipe.input.feed.decoderClass).toBe("symphonia-1");
    expect(params.input.durationMs).toBe(10_000);
  });

  test("a feed the stage cannot make is its refusal", async () => {
    const r = await runRig({ library: library({ feed: "never", stage: "failed" }).sources });
    const got = await r.library({});
    // The stage row's code is the reason of the analysis's failure at its feed (review B2: a
    // relayed code keeps its catalogue row's details; the rig checks every error's shape).
    expect(got._tag === "Failure" && got.failure).toMatchObject({ code: "ANALYSIS_FAILED", details: { stage: "feed", reason: "CODEC_UNAVAILABLE" } });
    expect(r.calls).not.toContain("submit");
  });

  test("a cache hit is served through catalogue evidence", async () => {
    let evidence = true;
    const r = await runRig({ library: library({ feed: "present" }).sources, evidence: () => evidence });
    const first = await r.library({});
    if (first._tag === "Failure") throw new Error(JSON.stringify(first.failure));
    r.calls.length = 0;
    const again = await r.library({});
    expect(again._tag === "Success" && again.success).toMatchObject({ artifact: first.success.artifact, state: "ready", cached: true, job: null });
    expect(r.calls).toEqual([]);
    // Without the catalogue row nothing answers, cached or not.
    evidence = false;
    const gone = await r.library({});
    expect(gone._tag === "Failure" && gone.failure.code).toBe("ARTIFACT_NOT_FOUND");
  });

  test("wait false while the stage makes the feed: the run goes on in the background", async () => {
    const lib = library({ feed: "afterPrioritize" });
    const r = await runRig({ library: lib.sources });
    const got = await r.library({ wait: false, params: slow(50) });
    expect(got._tag === "Success" && got.success).toMatchObject({ state: "making", job: null });
    expect(got._tag === "Success" && got.success.artifact).toBeUndefined();
    for (let i = 0; i < 100 && !r.calls.includes("submit"); i++) await new Promise((res) => setTimeout(res, 20));
    expect(r.calls).toEqual(["submit"]);
    expect((await r.rig.wait([...r.admitted.keys()][0]!)).state).toBe("succeeded");
  });

  test("a failed job's error is relayed in its catalogue shape (review B2)", async () => {
    const r = await runRig({ library: library({ feed: "present" }).sources });
    const got = await r.library({ params: { probe: { text: '{"not":"a transcript"}', blake3: "0".repeat(64) } } });
    expect(got._tag).toBe("Failure");
  });

  test("repeated wait false calls make one pipeline (review O2)", async () => {
    const r = await runRig({ library: library({ feed: "afterPrioritize", delayMs: 300 }).sources });
    for (let i = 0; i < 5; i++) expect((await r.library({ wait: false, params: slow(50) }))._tag).toBe("Success");
    for (let i = 0; i < 150 && !r.calls.includes("submit"); i++) await new Promise((res) => setTimeout(res, 20));
    await new Promise((res) => setTimeout(res, 200));
    expect(r.calls.filter((c) => c === "submit")).toEqual(["submit"]);
  });

  test("the recipe names the entry media.pcm will read: the newest current one (review O4)", async () => {
    const r = await runRig({ library: library({ feed: "present", entries: () => [entry("symphonia-1", 1), entry("ffmpeg-7", 2)] }).sources });
    const got = await r.library({});
    if (got._tag === "Failure") throw new Error(JSON.stringify(got.failure));
    const params = (await r.job(got.success.job!)).params as { recipe: { input: { feed: { decoderClass: string } } } };
    expect(params.recipe.input.feed.decoderClass).toBe("ffmpeg-7");
  });

  test("a run whose rights cannot be made leaves no making row (re-check 3)", async () => {
    const r = await runRig({ library: library({ feed: "present" }).sources, rightsThrow: true });
    await expect(r.library({})).rejects.toThrow();
    expect(r.making.size()).toBe(0);
  });

  test("libraryOnlyRights keeps no project, no branch, the libraries named", () => {
    const rights: JobRights = {
      principal: { kind: "local", id: "local" },
      class: "person",
      scopes: ["project.read", "project.write", "library.read", "jobs.submit"],
      projects: "all",
      branch: { root: "main", subtree: true },
      libraries: "all",
      grants: [{ perm: "media:read" }],
      rightsHash: "x",
      generation: 3,
    };
    const only = libraryOnlyRights(rights, ["lib1"]);
    expect(only).toMatchObject({ projects: [], libraries: ["lib1"], scopes: ["library.read", "jobs.submit"], generation: 3 });
    expect(only.branch).toBeUndefined();
    expect(only.rightsHash).not.toBe("x");
    expect(libraryOnlyRights({ ...rights, libraries: ["lib1", "lib2"] }, ["lib2", "lib3"]).libraries).toEqual(["lib2"]);
    expect(libraryOnlyRights(rights).libraries).toBe("all");
  });
});
