// The 8C host calls (plan 8C Task 16, Decisions 15-17 and the design decisions of 2026-11-27):
// `media.pcm` copies a range of an input's cached `pcm16m` feed into a cold job's `in/`;
// `analysis.get` delivers an artifact as an `in/` copy or inline pages pinned to its content
// hash; `analysis.find` answers the newest artifact of this host's runtime class; `job.submit`
// queues the plugin's own analyses, owned by the invoker with the caller's narrowed rights. Every
// lookup is reach-checked (permission, then project and branch, then `ARTIFACT_NOT_FOUND`), no
// read writes a serve link, and every call runs under its own job's authority. Direct calls
// through the real host's `onCall`; submitted jobs run the 8B probe on the real engine.
import { chmodSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { SCOPES } from "@finisher/contracts";
import type { EntryMeta } from "@finisher/core-types";
import { analysisArtifactRef, mediaVersions } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { ANALYZE_KIND } from "../src/jobs/kinds/analyze.ts";
import { pcm16mEntryFor } from "../src/plugins/host/calls-analysis.ts";
import { AGENT, analysisRig, LIBRARY, bigTranscript, CHUNK_FRAMES, closeAnalysisRigs, P1, P2, TEXT, tone, unavailable } from "./support/plugin-analysis-rig.ts";
import { ANALYZER, ID, MODEL, PERSON, TRANSCRIPT, VERSION, writes } from "./support/plugin-cold-rig.ts";

afterEach(closeAnalysisRigs);

const FP1 = `fp2:${"1".repeat(64)}`;
const FP2 = `fp2:${"2".repeat(64)}`;
const FP_LIB = `fp2:${"3".repeat(64)}`;
const FP_NONE = `fp2:${"4".repeat(64)}`;
const PCM = { rate: 16_000, channels: 1 };
const NO_LIBRARY = SCOPES.filter((s) => s !== "library.read");
const PAGE = 768_000;

/** The rig's world: P1 `main` holds a1 (FP1) and a3 (FP_NONE), P2 `main` holds a2 (FP2); FP_LIB is a library file. */
async function world() {
  const r = await analysisRig();
  r.world.assets[P1] = { main: { a1: { kind: "media", fingerprint: FP1 }, a3: { kind: "media", fingerprint: FP_NONE } }, other: { a1: { kind: "media", fingerprint: FP1 } } };
  r.world.assets[P2] = { main: { a2: { kind: "media", fingerprint: FP2 } } };
  r.world.catalogue.add(FP_LIB);
  // The server's own evidence that P1 holds a1's, a3's and a6's files (a vetted probe of each);
  // a6 is the cold rig's default analysis input `fp1`, a project file (no catalogue holds it).
  r.world.assets[P1]!.main!.a6 = { kind: "media", fingerprint: "fp1" };
  r.world.vetted.set(`${P1}\u0000a1`, FP1);
  r.world.vetted.set(`${P1}\u0000a3`, FP_NONE);
  r.world.vetted.set(`${P1}\u0000a6`, "fp1");
  return r;
}

const codeOf = (a: { ok: boolean; error?: { code: string } }) => (a.ok ? "ok" : a.error?.code);

describe("media.pcm", () => {
  test("media_pcm_exact_copy: a range across a chunk boundary, sample-exact, as a plain name in in/", async () => {
    const r = await world();
    const samples = tone(2 * CHUNK_FRAMES + 16_000);
    await r.pcm(FP1, samples);
    const job = r.job({ branch: "main" });
    const inDir = r.inDir(job);
    // 131,000 ms is frame 2,096,000: the copy crosses the first chunk's end (frame 2,097,152).
    const a = await r.call(job, "media.pcm", { asset: "a1", range: { fromMs: 131_000, toMs: 131_200 }, ...PCM });
    expect(a).toEqual({ ok: true, value: { file: "pcm-0.f32", rate: 16_000, channels: 1, frames: 3200, startSample: 2_096_000 } });
    const got = readFileSync(join(inDir, "pcm-0.f32"));
    expect(got.equals(Buffer.from(samples.buffer, 2_096_000 * 4, 3200 * 4))).toBe(true);
    // The whole input by its fingerprint (a server-side probe of the project's asset reaches it), and a range past its end clipped.
    r.world.vetted.set(`${P1}\u0000a1`, FP1);
    const whole = await r.call(job, "media.pcm", { fingerprint: FP1, ...PCM });
    expect(whole.ok && whole.value).toMatchObject({ file: "pcm-1.f32", frames: samples.length, startSample: 0 });
    expect(readFileSync(join(inDir, "pcm-1.f32")).equals(Buffer.from(samples.buffer))).toBe(true);
    const tail = await r.call(job, "media.pcm", { asset: "a1", range: { fromMs: 263_000, toMs: 270_000 }, ...PCM });
    expect(tail.ok && tail.value).toMatchObject({ frames: samples.length - 263_000 * 16, startSample: 263_000 * 16 });
    expect(r.cold.host.calls.analysis.usedBytes(job.id)).toBe((3200 + samples.length + (samples.length - 263_000 * 16)) * 4);
    // The entry is not pinned for the job after the copy, and never named to the plugin.
    expect(JSON.stringify(a)).not.toContain(r.cold.serverData);
  });

  test("media_pcm_by_asset_needs_a_branch, and a file reply needs a cold job", async () => {
    const r = await world();
    await r.pcm(FP1, tone(1600));
    // `AnalyzeRun` carries no branch: an asset is refused, never read on a guessed branch.
    const noBranch = await r.call(r.job(), "media.pcm", { asset: "a1", ...PCM });
    expect(noBranch.ok || noBranch.error).toMatchObject({ code: "INVALID_REQUEST", details: { reason: "noProject" } });
    const warm = r.job({ kind: "plugin.command", branch: "main" });
    const w = await r.call(warm, "media.pcm", { asset: "a1", ...PCM });
    expect(w.ok || w.error).toMatchObject({ code: "INVALID_REQUEST", details: { reason: "notCold" } });
  });

  test("media_pcm_reach_matrix", async () => {
    const r = await world();
    for (const fp of [FP1, FP2, FP_LIB]) await r.pcm(fp, tone(1600));
    const job = r.job({ branch: "main" });
    r.inDir(job);
    // Its own project's asset, and a library file the rights reach.
    expect(codeOf(await r.call(job, "media.pcm", { asset: "a1", ...PCM }))).toBe("ok");
    expect(codeOf(await r.call(job, "media.pcm", { fingerprint: FP_LIB, ...PCM }))).toBe("ok");
    // Another project's asset and its fingerprint (no evidence this project holds it).
    const other = await r.call(job, "media.pcm", { asset: "a2", ...PCM });
    expect(other.ok || other.error).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { asset: "a2" } });
    const otherFp = await r.call(job, "media.pcm", { fingerprint: FP2, ...PCM });
    expect(otherFp.ok || otherFp.error).toEqual({ code: "ARTIFACT_NOT_FOUND", message: expect.any(String), details: { fingerprint: FP2 } });
    // A library file no catalogue holds, and one in a library these rights do not reach.
    expect(codeOf(await r.call(job, "media.pcm", { fingerprint: FP_NONE.replace("4", "5"), ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    const unreached = { ...(job.rights as object), libraries: [] } as never;
    const noLib = r.job({ branch: "main", rights: unreached });
    r.inDir(noLib);
    expect(codeOf(await r.call(noLib, "media.pcm", { fingerprint: FP_LIB, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    // Rights that reach only some libraries ask the catalogue of those alone (none holds FP_LIB here).
    const listed = r.job({ branch: "main", rights: { ...(job.rights as object), libraries: ["01libraryzzzzzzzzzzzzzzzzz"] } as never });
    r.inDir(listed);
    expect(codeOf(await r.call(listed, "media.pcm", { fingerprint: FP_LIB, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    expect(r.world.asked.at(-1)).toEqual(["01libraryzzzzzzzzzzzzzzzzz"]);
    // Rights that list the library holding the file reach it.
    const holding = r.job({ branch: "main", rights: { ...(job.rights as object), libraries: [LIBRARY] } as never });
    r.inDir(holding);
    expect(codeOf(await r.call(holding, "media.pcm", { fingerprint: FP_LIB, ...PCM }))).toBe("ok");
    // A job without a project or branch reaches a library file only (not even under `system`).
    const system = r.job({ owner: { kind: "system", id: "analysis" }, project: null });
    r.inDir(system);
    expect(codeOf(await r.call(system, "media.pcm", { fingerprint: FP_LIB, ...PCM }))).toBe("ok");
    expect(codeOf(await r.call(system, "media.pcm", { fingerprint: FP1, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    // A vetted probe of the project's asset is evidence for its fingerprint too.
    r.world.assets[P1]!.main!.a4 = { kind: "media", fingerprint: FP2 };
    expect(codeOf(await r.call(job, "media.pcm", { fingerprint: FP2, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    r.world.vetted.set(`${P1}\u0000a4`, FP2);
    expect(codeOf(await r.call(job, "media.pcm", { fingerprint: FP2, ...PCM }))).toBe("ok");
    // An agent whose job's branch is outside its subtree: refused before anything is looked up.
    const agent = r.job({ owner: AGENT, branch: "other" });
    r.inDir(agent);
    const b = await r.call(agent, "media.pcm", { asset: "a1", ...PCM });
    expect(b.ok || b.error).toMatchObject({ code: "BRANCH_NOT_ALLOWED", details: { branch: "other" } });
    // Out of the project's reach: the project, not the input.
    const outside = r.job({ branch: "main", rights: { ...(job.rights as object), projects: [P2] } as never });
    expect(codeOf(await r.call(outside, "media.pcm", { asset: "a1", ...PCM }))).toBe("PROJECT_NOT_FOUND");
  });

  test("media_pcm_needs_media_read_grant", async () => {
    const r = await world();
    const noGrant = await r.call(r.job({ branch: "main", grants: [{ perm: "project:read" }] }), "media.pcm", { asset: "a1", ...PCM });
    expect(noGrant.ok || noGrant.error).toMatchObject({ code: "PLUGIN_PERMISSION_DENIED", details: { perm: "media:read", missing: "grant" } });
    const noScope = await r.call(r.job({ branch: "main", scopes: NO_LIBRARY }), "media.pcm", { asset: "a1", ...PCM });
    expect(noScope.ok || noScope.error).toMatchObject({ code: "PLUGIN_PERMISSION_DENIED", details: { perm: "media:read", missing: "invoker" } });
  });

  test("media_pcm_caps: 30 minutes a call, a whole input over it refused, 4 GiB a job", async () => {
    const r = await world();
    await r.pcm(FP1, tone(64_000));
    const job = r.job({ branch: "main" });
    r.inDir(job);
    const long = await r.call(job, "media.pcm", { asset: "a1", range: { fromMs: 0, toMs: 30 * 60_000 + 1 }, ...PCM });
    expect(long.ok || long.error).toMatchObject({ code: "MEDIA_LIMIT", details: { limit: "rangeMs", max: 1_800_000 } });
    expect(codeOf(await r.call(job, "media.pcm", { asset: "a1", range: { fromMs: 0, toMs: 30 * 60_000 }, ...PCM }))).toBe("ok");
    // An input of 31 minutes without a range (its entry as listed): refused, never cut.
    const meta = (await r.media.entriesFor({ fingerprint: FP1 }))[0]!;
    const longMeta = { ...meta, files: Array.from({ length: 15 }, (_, i) => ({ ...meta.files[0]!, name: `chunk-${String(i).padStart(6, "0")}.f32`, bytes: 8 << 20 })) };
    r.serve({ media: () => ({ ...r.media, entriesFor: async () => [longMeta], entryDir: (k: string) => r.media.entryDir(k), pin: (k: string, h: string) => r.media.pin(k, h), unpin: (k: string, h: string) => r.media.unpin(k, h) }) as never });
    const whole = await r.call(job, "media.pcm", { asset: "a1", ...PCM });
    expect(whole.ok || whole.error).toMatchObject({ code: "MEDIA_LIMIT", details: { limit: "rangeMs" } });
    // The job's `in/` budget (lowered here from 4 GiB): reserved before the copy, refunded when it fails.
    r.serve({ inputBytes: 100_000 });
    const small = r.job({ branch: "main" });
    r.inDir(small);
    expect(codeOf(await r.call(small, "media.pcm", { asset: "a1", range: { fromMs: 0, toMs: 1000 }, ...PCM }))).toBe("ok");
    expect(r.cold.host.calls.analysis.usedBytes(small.id)).toBe(64_000);
    const over = await r.call(small, "media.pcm", { asset: "a1", range: { fromMs: 0, toMs: 1000 }, ...PCM });
    expect(over.ok || over.error).toMatchObject({ code: "MEDIA_LIMIT", details: { limit: "inputBytes", maxBytes: 100_000 } });
    // A copy that fails (a chunk that is not its digest) gives its bytes back and leaves nothing.
    const dir = r.media.entryDir(meta.key)!;
    const chunk = join(dir, "chunk-000000.f32");
    chmodSync(chunk, 0o600);
    const bytes = readFileSync(chunk);
    bytes[0] = bytes[0]! ^ 1;
    writeFileSync(chunk, bytes);
    const bad = await r.call(small, "media.pcm", { asset: "a1", range: { fromMs: 0, toMs: 500 }, ...PCM });
    expect(codeOf(bad)).toBe("PLAN_MISMATCH");
    expect(JSON.stringify(bad)).not.toContain(r.cold.serverData);
    expect(r.cold.host.calls.analysis.usedBytes(small.id)).toBe(64_000);
    expect(readdirSync(r.inDir(small))).toEqual(["pcm-0.f32"]);
    // Released with the job.
    r.cold.host.calls.release(small.id);
    expect(r.cold.host.calls.analysis.usedBytes(small.id)).toBe(0);
  });

  test("media_pcm_only_existing_recipe", async () => {
    const r = await world();
    await r.pcm(FP1, tone(1600));
    const job = r.job({ branch: "main" });
    r.inDir(job);
    for (const feed of [{ rate: 48_000, channels: 1 }, { rate: 16_000, channels: 2 }]) {
      const a = await r.call(job, "media.pcm", { asset: "a1", ...feed });
      expect(a.ok || a.error).toMatchObject({ code: "INVALID_REQUEST", details: { reason: "feed" } });
    }
  });

  test("media_pcm_feed_missing_retryable", async () => {
    const r = await world();
    const job = r.job({ branch: "main" });
    r.inDir(job);
    const a = await r.call(job, "media.pcm", { asset: "a3", ...PCM });
    expect(a.ok || a.error).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { asset: "a3", reason: "feedMissing", retryable: true } });
  });
});

test("media_pcm_by_asset_needs_evidence", async () => {
  // Review of a0f614d4a (#684): an asset's fingerprint is what a client stated. A project whose
  // asset names another project's fingerprint gets that audio only on the server's evidence.
  const r = await world();
  await r.pcm(FP2, tone(1600));
  r.world.assets[P1]!.main!.a5 = { kind: "media", fingerprint: FP2 };
  const job = r.job({ branch: "main" });
  r.inDir(job);
  const a = await r.call(job, "media.pcm", { asset: "a5", ...PCM });
  expect(a.ok || a.error).toEqual({ code: "ARTIFACT_NOT_FOUND", message: expect.any(String), details: { asset: "a5" } });
  expect(readdirSync(r.inDir(job))).toEqual([]);
  // With a probe this server ran of that asset, it is P1's file too.
  r.world.vetted.set(`${P1}\u0000a5`, FP2);
  expect(codeOf(await r.call(job, "media.pcm", { asset: "a5", ...PCM }))).toBe("ok");
});

test("media_pcm_pins_per_call: overlapping copies of one entry hold their own pins", async () => {
  const r = await world();
  const key = await r.pcm(FP1, tone(64_000));
  const job = r.job({ branch: "main" });
  r.inDir(job);
  const media = r.media;
  // The first copy holds its pin until the second has pinned: both are in flight at once.
  let second: () => void = () => {};
  const secondPinned = new Promise<void>((res) => (second = res));
  let pins = 0;
  let during: string[] = [];
  const pin = async (k: string, h: string) => {
    const ok = await media.pin(k, h);
    if (++pins === 1) await secondPinned;
    else {
      during = (await media.pinsOf(k)).filter((x) => x.startsWith(`job:${job.id}`));
      second();
    }
    return ok;
  };
  r.serve({ media: () => ({ entriesFor: (q: { fingerprint: string }) => media.entriesFor(q), entryDir: (k: string) => media.entryDir(k), unpin: (k: string, h: string) => media.unpin(k, h), pin }) as never });
  const both = await Promise.all([1, 2].map(() => r.call(job, "media.pcm", { asset: "a1", range: { fromMs: 0, toMs: 2000 }, ...PCM })));
  expect(both.map(codeOf)).toEqual(["ok", "ok"]);
  expect(new Set(during).size).toBe(2);
  expect((await media.pinsOf(key)).filter((h) => h.startsWith(`job:${job.id}`))).toEqual([]);
});

test("media_pcm_by_asset_on_the_live_check", async () => {
  // Evidence 3: the asset's file matches its fingerprint now (no probe recorded, no catalogue).
  const r = await world();
  await r.pcm(FP2, tone(1600));
  r.world.assets[P1]!.main!.a8 = { kind: "media", fingerprint: FP2 };
  const job = r.job({ branch: "main" });
  r.inDir(job);
  expect(codeOf(await r.call(job, "media.pcm", { asset: "a8", ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
  r.world.files.add(`${P1}\u0000${FP2}`);
  expect(codeOf(await r.call(job, "media.pcm", { asset: "a8", ...PCM }))).toBe("ok");
});

describe("analysis.get and analysis.find", () => {
  test("analysis_get_reach", async () => {
    const r = await world();
    const served = await r.artifact(FP2, { projects: [P1] });
    const library = await r.artifact(FP_LIB);
    const others = await r.artifact(FP2, { params: { n: 2 }, projects: [P2] });
    const job = r.job({ branch: "main" });
    const get = (j: typeof job, ref: string) => r.call(j, "analysis.get", { ref, delivery: "inline" });
    // An artifact that serves the job's project, and one of a library file it reaches.
    expect(codeOf(await get(job, served))).toBe("ok");
    expect(codeOf(await get(job, library))).toBe("ok");
    // Another project's artifact of a fingerprint this project shows no evidence of holding.
    const miss = await get(job, others);
    expect(miss.ok || miss.error).toEqual({ code: "ARTIFACT_NOT_FOUND", message: expect.any(String), details: { artifact: others } });
    // Without `library.read` reach the library's artifact is a miss too.
    expect(codeOf(await get(r.job({ branch: "main", grants: [{ perm: "project:read" }] }), library))).toBe("ARTIFACT_NOT_FOUND");
  });

  test("analysis_reads_write_no_serve_link", async () => {
    const r = await world();
    const library = await r.artifact(FP_LIB);
    const job = r.job({ branch: "main" });
    r.inDir(job);
    expect(await r.call(job, "analysis.find", { fingerprint: FP_LIB, kind: "transcript" })).toEqual({ ok: true, value: { ref: library } });
    expect(codeOf(await r.call(job, "analysis.get", { ref: library, delivery: "inline" }))).toBe("ok");
    expect(codeOf(await r.call(job, "analysis.get", { ref: library }))).toBe("ok");
    // A plugin's read is not a project's adoption.
    expect(await r.cold.cache.projectsOf(library)).toEqual([]);
  });

  test("analysis_find_newest_matching_runtime", async () => {
    const r = await world();
    const older = await r.artifact(FP1, { params: { n: 1 } });
    await new Promise((res) => setTimeout(res, 5));
    const newer = await r.artifact(FP1, { params: { n: 2 } });
    await new Promise((res) => setTimeout(res, 5));
    const otherRuntime = await r.artifact(FP1, { params: { n: 3 }, ort: "1.99.0" });
    expect(older).not.toBe(newer);
    // The project's asset a1 holds FP1 on the server's own evidence (a vetted probe).
    r.world.vetted.set(`${P1}\u0000a1`, FP1);
    const job = r.job({ branch: "main" });
    // This host's runtime class (ONNX Runtime 1.31.0): the newest of it, not the newest at all.
    expect(await r.call(job, "analysis.find", { fingerprint: FP1, kind: "transcript" })).toEqual({ ok: true, value: { ref: newer } });
    // No runtime on this host: any runtime's newest.
    r.serve({ ort: unavailable });
    expect(await r.call(job, "analysis.find", { fingerprint: FP1, kind: "transcript" })).toEqual({ ok: true, value: { ref: otherRuntime } });
    // A fingerprint out of reach answers no ref, as one with nothing cached.
    expect(await r.call(job, "analysis.find", { fingerprint: FP2, kind: "transcript" })).toEqual({ ok: true, value: {} });
    expect(await r.call(job, "analysis.find", { fingerprint: FP_NONE, kind: "transcript" })).toEqual({ ok: true, value: {} });
  });

  test("analysis_either_permission: project:read or media:read, and the denial's words", async () => {
    const r = await world();
    const find = (o: Parameters<typeof r.job>[0]) => r.call(r.job({ branch: "main", ...o }), "analysis.find", { fingerprint: FP1, kind: "transcript" });
    expect(codeOf(await find({ grants: [{ perm: "project:read" }] }))).toBe("ok");
    expect(codeOf(await find({ grants: [{ perm: "media:read" }] }))).toBe("ok");
    const none = await find({ grants: [] });
    expect(none.ok || none.error).toMatchObject({ code: "PLUGIN_PERMISSION_DENIED", details: { perm: "project:read", missing: "grant" } });
    const media = await find({ grants: [{ perm: "media:read" }], scopes: NO_LIBRARY });
    expect(media.ok || media.error).toMatchObject({ code: "PLUGIN_PERMISSION_DENIED", details: { perm: "media:read", missing: "invoker" } });
    const both = await find({ grants: [{ perm: "project:read" }, { perm: "media:read" }], scopes: SCOPES.filter((s) => s !== "library.read" && s !== "project.read") });
    expect(both.ok || both.error).toMatchObject({ code: "PLUGIN_PERMISSION_DENIED", details: { missing: "invoker" } });
  });

  test("analysis_get_file_delivery_into_in", async () => {
    const r = await world();
    const ref = await r.artifact(FP1, { projects: [P1] });
    const job = r.job({ branch: "main" });
    const inDir = r.inDir(job);
    const a = await r.call(job, "analysis.get", { ref });
    const bytes = Buffer.from(TEXT);
    expect(a).toEqual({ ok: true, value: { file: "artifact-0.json", bytes: bytes.length, contentBlake3: expect.stringMatching(/^[0-9a-f]{64}$/) } });
    expect(readFileSync(join(inDir, "artifact-0.json"), "utf8")).toBe(TEXT);
    expect(r.cold.host.calls.analysis.usedBytes(job.id)).toBe(bytes.length);
    // The next copy is the next name; the artifact is pinned for the job until it ends.
    expect(await r.call(job, "analysis.get", { ref, delivery: "file" })).toMatchObject({ ok: true, value: { file: "artifact-1.json" } });
    expect(await r.cold.cache.pinsOf(ref)).toContain(`job:${job.id}`);
    r.cold.host.calls.release(job.id);
    await new Promise((res) => setTimeout(res, 50));
    expect(await r.cold.cache.pinsOf(ref)).not.toContain(`job:${job.id}`);
  });

  test("analysis_get_inline_pages_fit_the_line", async () => {
    const r = await world();
    const text = bigTranscript(3 * 2 ** 20);
    const stored = Buffer.from(text);
    expect(stored.length).toBeGreaterThan(3 * 2 ** 20);
    const ref = await r.artifact(FP1, { text, projects: [P1] });
    const job = r.job({ branch: "main" });
    const first = await r.call(job, "analysis.get", { ref, delivery: "inline" });
    if (!first.ok) throw new Error(JSON.stringify(first.error));
    const pages = Math.ceil(stored.length / PAGE);
    expect(first.value).toMatchObject({ page: 0, pages, bytes: stored.length });
    const expect_ = first.value.contentBlake3 as string;
    const parts = [Buffer.from(first.value.data as string, "base64")];
    for (let page = 1; page < pages; page++) {
      const p = await r.call(job, "analysis.get", { ref, delivery: "inline", page, expect: expect_ });
      if (!p.ok) throw new Error(JSON.stringify(p.error));
      // Each reply's JSON line fits 5C's 1 MiB with the envelope.
      expect(Buffer.byteLength(JSON.stringify(p.value))).toBeLessThan(1024 * 1024 - 256);
      parts.push(Buffer.from(p.value.data as string, "base64"));
    }
    for (const part of parts.slice(0, -1)) expect(part.length).toBe(PAGE);
    expect(Buffer.concat(parts).equals(stored)).toBe(true);
    const past = await r.call(job, "analysis.get", { ref, delivery: "inline", page: pages, expect: expect_ });
    expect(codeOf(past)).toBe("INVALID_REQUEST");
    // Inline pages count toward no `in/` budget.
    expect(r.cold.host.calls.analysis.usedBytes(job.id)).toBe(0);
  });

  test("analysis_get_pages_pinned_to_content_hash", async () => {
    const r = await world();
    // Two pages; the artifact is replaced between page 0 and page 1 (evicted and committed again
    // under the same ref with other bytes): page 1 with page 0's hash is stale.
    const text = bigTranscript(1_000_000);
    const replaced = await r.artifact(FP1, { text, projects: [P1], params: { n: 9 } });
    const reader = r.job({ branch: "main" });
    const p0 = await r.call(reader, "analysis.get", { ref: replaced, delivery: "inline" });
    if (!p0.ok) throw new Error(JSON.stringify(p0.error));
    expect(p0.value.pages).toBe(2);
    r.cold.host.calls.release(reader.id);
    await new Promise((res) => setTimeout(res, 50));
    await r.cold.cache.gc(0);
    expect(await r.cold.cache.get(replaced)).toBeNull();
    expect(await r.artifact(FP1, { text: text.replace('"w0"', '"x0"'), projects: [P1], params: { n: 9 } })).toBe(replaced);
    const p1 = await r.call(reader, "analysis.get", { ref: replaced, delivery: "inline", page: 1, expect: p0.value.contentBlake3 });
    expect(p1.ok || p1.error).toMatchObject({ code: "ARTIFACT_STALE", details: { artifact: replaced, reason: "content", expected: p0.value.contentBlake3 } });
    const ref = await r.artifact(FP1, { projects: [P1] });
    const job = r.job({ branch: "main" });
    const first = await r.call(job, "analysis.get", { ref, delivery: "inline" });
    expect(first.ok).toBe(true);
    // Pinned once for the job, however many pages it reads.
    await r.call(job, "analysis.get", { ref, delivery: "inline", page: 0, expect: (first as unknown as { value: { contentBlake3: string } }).value.contentBlake3 });
    expect((await r.cold.cache.pinsOf(ref)).filter((h) => h === `job:${job.id}`)).toHaveLength(1);
    expect(r.cold.host.calls.analysis.holdsOf(job.id)).toBe(1);
    // And released with the job: no hold of an earlier page is left behind.
    r.cold.host.calls.release(job.id);
    await new Promise((res) => setTimeout(res, 50));
    expect(await r.cold.cache.pinsOf(ref)).not.toContain(`job:${job.id}`);
    // A later page without page 0's hash, or with another one.
    const noExpect = await r.call(job, "analysis.get", { ref, delivery: "inline", page: 1 });
    expect(noExpect.ok || noExpect.error).toMatchObject({ code: "INVALID_REQUEST", details: { field: "expect", reason: "pinned" } });
    const stale = await r.call(job, "analysis.get", { ref, delivery: "inline", page: 0, expect: "0".repeat(64) });
    expect(stale.ok || stale.error).toMatchObject({ code: "ARTIFACT_STALE", details: { artifact: ref, reason: "content", expected: "0".repeat(64) } });
    // Stored bytes that are not the entry's (changed behind the cache): read failure, for a job that had not checked them.
    const file = r.cold.cache.fileOf(ref)!;
    chmodSync(file, 0o600);
    writeFileSync(file, TEXT.replace("hello", "jello"));
    const fresh = r.job({ branch: "main" });
    const bad = await r.call(fresh, "analysis.get", { ref, delivery: "inline" });
    expect(bad.ok || bad.error).toMatchObject({ code: "ANALYSIS_FAILED", details: { stage: "read", artifact: ref } });
  });
});

describe("admitted inputs (8C Task 17-run, owner decision 2026-11-27)", () => {
  // `analysis.run` admits the input of every job it starts after its own evidence check passed,
  // the live check included, which a job cannot repeat: a project-wide branchless job reads it.
  const FP_LIVE = `fp2:${"5".repeat(64)}`;

  test("a project-wide run whose only evidence was the live check reads its pcm", async () => {
    const r = await world();
    await r.pcm(FP_LIVE, tone(1600));
    const job = r.job({ id: "run-live" });
    r.inDir(job);
    r.cold.host.calls.analysis.admit(job.id, FP_LIVE);
    expect(codeOf(await r.call(job, "media.pcm", { fingerprint: FP_LIVE, ...PCM }))).toBe("ok");
  });

  test("a job not admitted, with no vetted row, still misses", async () => {
    const r = await world();
    await r.pcm(FP_LIVE, tone(1600));
    const job = r.job({ id: "run-unadmitted" });
    r.inDir(job);
    expect(codeOf(await r.call(job, "media.pcm", { fingerprint: FP_LIVE, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
  });

  test("an input admitted for job A does not reach job B, and goes at release", async () => {
    const r = await world();
    await r.pcm(FP_LIVE, tone(1600));
    const a = r.job({ id: "run-a" });
    const b = r.job({ id: "run-b" });
    r.inDir(a);
    r.inDir(b);
    r.cold.host.calls.analysis.admit(a.id, FP_LIVE);
    expect(codeOf(await r.call(b, "media.pcm", { fingerprint: FP_LIVE, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    expect(codeOf(await r.call(a, "media.pcm", { fingerprint: FP_LIVE, ...PCM }))).toBe("ok");
    // Another input is not reached by the admission of this one.
    expect(codeOf(await r.call(a, "media.pcm", { fingerprint: FP2, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    r.cold.host.calls.release(a.id);
    expect(codeOf(await r.call(a, "media.pcm", { fingerprint: FP_LIVE, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
  });
});

describe("media.pcm reads the entry its recipe names (review O4)", () => {
  /** A current `pcm16m` entry's meta of `decoderClass`, made at `createdAt`. */
  const meta = (key: string, decoderClass: string, createdAt: number, current = true) => {
    const v = mediaVersions();
    return { key, fingerprint: FP1, recipe: "pcm16m", recipeVersion: current ? v.recipes["pcm16m"] : 0, renderVersion: v.renderVersion, params: { audioVersion: v.audioVersion, rate: 16_000, layout: "mono" }, decoderClass, files: [{ name: "chunk-000000.f32", bytes: 4, blake3: "0".repeat(64) }], createdAt } as unknown as EntryMeta;
  };

  test("pcm16mEntryFor: the newest current entry, of the recipe's decoder class when one is named", () => {
    const all = [meta("a", "software", 1), meta("b", "os", 2), meta("c", "os", 3, false)];
    expect(pcm16mEntryFor(all)?.key).toBe("b");
    expect(pcm16mEntryFor(all, "software")?.key).toBe("a");
    expect(pcm16mEntryFor(all, "gpu")).toBeUndefined();
    expect(pcm16mEntryFor([...all].reverse())?.key).toBe("b");
  });

  test("an analyze job reads the entry of its recipe's decoder class; another class is a miss", async () => {
    const r = await world();
    await r.pcm(FP1, tone(1600));
    const made = r.lastDecoderClass()!;
    const feed = (decoderClass: string) => ({ recipe: { input: { fingerprint: FP1, stream: 0, feed: { recipe: "pcm16m", recipeVersion: 1, renderVersion: 1, audioVersion: 1, decoderClass } } } });
    const frames = async (id: string, params?: Record<string, unknown>) => {
      const job = r.job({ id, branch: "main", ...(params === undefined ? {} : { params }) });
      r.inDir(job);
      const a = await r.call(job, "media.pcm", { fingerprint: FP1, ...PCM });
      return a.ok ? a.value.frames : a.error;
    };
    expect(await frames("o4-same", feed(made))).toBe(1600);
    expect(await frames("o4-other", feed(made === "os" ? "gpu" : "os"))).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { reason: "feedMissing" } });
    // A job whose params name no recipe reads the newest, as before.
    expect(await frames("o4-plain")).toBe(1600);
    // Another input the job reads is not its recipe's: no decoder class is asked of it (re-check 2).
    await r.pcm(FP_NONE, tone(800));
    const second = r.job({ id: "o4-second", branch: "main", params: feed(made === "os" ? "gpu" : "os") });
    r.inDir(second);
    const got = await r.call(second, "media.pcm", { fingerprint: FP_NONE, ...PCM });
    expect(got.ok && got.value.frames).toBe(800);
  });
});

describe("job.submit", () => {
  const submit = (r: Awaited<ReturnType<typeof world>>, job: ReturnType<Awaited<ReturnType<typeof world>>["job"]>, params: unknown, kind = ANALYZE_KIND) => r.call(job, "job.submit", { kind, params });

  test("job_submit_only_own_analyzers", async () => {
    const r = await world();
    const job = r.job({ branch: "main" });
    const run = r.cold.run(writes());
    const otherKind = await submit(r, job, { value: 1 }, "test.echo");
    expect(otherKind.ok || otherKind.error).toMatchObject({ code: "PLUGIN_PERMISSION_DENIED", details: { perm: "jobs:submit", reason: "kind" } });
    // Another plugin's analyzer (this one's manifest names only `transcribe`).
    const foreign = await submit(r, job, { ...run, analyzer: "speech" });
    expect(foreign.ok || foreign.error).toMatchObject({ code: "PLUGIN_PERMISSION_DENIED", details: { reason: "analyzer", analyzer: "speech" } });
    const noGrant = await submit(r, r.job({ branch: "main", grants: [{ perm: "project:read" }] }), run);
    expect(noGrant.ok || noGrant.error).toMatchObject({ code: "PLUGIN_PERMISSION_DENIED", details: { perm: "jobs:submit", missing: "grant" } });
  });

  test("job_submit_unreached_fingerprint", async () => {
    // Review B1 (#684): a plugin's run names its input; one the calling job does not reach would
    // commit an artifact under another project's fingerprint, which `find` then serves to it.
    const r = await world();
    const job = r.job({ branch: "main" });
    const forged = await submit(r, job, r.cold.run(writes(), { fingerprint: FP2 }));
    expect(forged.ok || forged.error).toEqual({ code: "ARTIFACT_NOT_FOUND", message: expect.any(String), details: { fingerprint: FP2 } });
    // Its own project's input (a vetted probe) is reached.
    const own = await submit(r, job, r.cold.run(writes(), { fingerprint: FP1 }));
    expect(codeOf(own)).toBe("ok");
    expect(r.cold.host.calls.submits.chains()).toBe(1);
  });

  test("submitted_job_reads_own_project_input", async () => {
    // Re-review of b529611d5 (#684): a `plugin.analyze` job has a project and no branch. Its
    // input, a vetted (uncatalogued) file of its project, is reached by that project's vetted row.
    const r = await world();
    const FP7 = `fp2:${"7".repeat(64)}`;
    r.world.assets[P1]!.main!.a7 = { kind: "media", fingerprint: FP7 };
    r.world.vetted.set(`${P1}\u0000a7`, FP7);
    await r.pcm(FP7, tone(1600));
    const ref = await r.artifact(FP7);
    const a = await submit(r, r.job({ branch: "main" }), r.cold.run({ sleepMs: 2000, ...writes() }, { fingerprint: FP7, n: 70 }));
    if (!a.ok) throw new Error(JSON.stringify(a.error));
    const view = await Effect.runPromise(r.cold.engine.get(a.value.job as string));
    expect(view.project).toBe(P1);
    r.inDir(view);
    expect(codeOf(await r.call(view, "media.pcm", { fingerprint: FP7, ...PCM }))).toBe("ok");
    expect(await r.call(view, "analysis.find", { fingerprint: FP7, kind: "transcript" })).toEqual({ ok: true, value: { ref } });
    // Without a vetted row of the project: refused at submit, and a missed read for a branchless job.
    const FP8 = `fp2:${"8".repeat(64)}`;
    r.world.assets[P1]!.main!.a9 = { kind: "media", fingerprint: FP8 };
    await r.pcm(FP8, tone(1600));
    const refused = await submit(r, r.job({ branch: "main" }), r.cold.run(writes(), { fingerprint: FP8, n: 71 }));
    expect(refused.ok || refused.error).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { fingerprint: FP8 } });
    const branchless = r.job({ id: "branchless" });
    r.inDir(branchless);
    expect(codeOf(await r.call(branchless, "media.pcm", { fingerprint: FP8, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    // Another project's vetted row is no evidence for this one.
    r.world.vetted.set(`${P2}\u0000a2`, FP8);
    expect(codeOf(await r.call(branchless, "media.pcm", { fingerprint: FP8, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    await r.cold.wait(a.value.job as string);
  });

  test("branch_limited_submitted_job_reads_only_its_input", async () => {
    // Re-check of 7212696e7 (#684): an agent limited to `main` submits on its input; the
    // branchless child reads that input alone, never a file vetted only on another branch of P1.
    const r = await world();
    const FP9 = `fp2:${"9".repeat(64)}`;
    r.world.assets[P1]!.other!.b1 = { kind: "media", fingerprint: FP9 };
    r.world.vetted.set(`${P1}\u0000b1`, FP9);
    await r.pcm("fp1", tone(1600));
    await r.pcm(FP9, tone(1600));
    await r.artifact(FP9);
    const agentJob = r.job({ owner: AGENT, branch: "main" });
    // The agent's own job may not read the other branch's file.
    r.inDir(agentJob);
    expect(codeOf(await r.call(agentJob, "media.pcm", { fingerprint: FP9, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    const a = await submit(r, agentJob, r.cold.run({ sleepMs: 2000, ...writes() }, { n: 80 }));
    if (!a.ok) throw new Error(JSON.stringify(a.error));
    const child = await Effect.runPromise(r.cold.engine.get(a.value.job as string));
    expect((child.rights as { branch?: unknown }).branch).toEqual({ root: "main", subtree: true });
    r.inDir(child);
    expect(codeOf(await r.call(child, "media.pcm", { fingerprint: "fp1", ...PCM }))).toBe("ok");
    expect(codeOf(await r.call(child, "media.pcm", { fingerprint: FP9, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    expect(await r.call(child, "analysis.find", { fingerprint: FP9, kind: "transcript" })).toEqual({ ok: true, value: {} });
    // Its own submits re-use only that input.
    expect(codeOf(await submit(r, child, r.cold.run(writes(), { fingerprint: FP9, n: 81 })))).toBe("ARTIFACT_NOT_FOUND");
    const g = await submit(r, child, r.cold.run({ sleepMs: 2000, ...writes() }, { n: 82 }));
    if (!g.ok) throw new Error(JSON.stringify(g.error));
    // The grandchild inherits the same input, and only it.
    const grandchild = await Effect.runPromise(r.cold.engine.get(g.value.job as string));
    r.inDir(grandchild);
    expect(codeOf(await r.call(grandchild, "media.pcm", { fingerprint: "fp1", ...PCM }))).toBe("ok");
    expect(codeOf(await r.call(grandchild, "media.pcm", { fingerprint: FP9, ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    r.cold.host.calls.release(grandchild.id);
    await r.cold.wait(grandchild.id);
    // Dropped at release (and so after a restart): a miss, fail closed.
    r.cold.host.calls.release(child.id);
    expect(codeOf(await r.call(child, "media.pcm", { fingerprint: "fp1", ...PCM }))).toBe("ARTIFACT_NOT_FOUND");
    await r.cold.wait(child.id);
  });

  test("job_submit_mismatched_artifact_refused", async () => {
    // A run whose artifact is not its recipe's id (or whose recipe is of another input) is refused
    // before it is submitted: a dedupe on it could join another project's live job.
    const r = await world();
    const job = r.job({ branch: "main" });
    const run = r.cold.run(writes(), { n: 72 });
    const other = r.cold.run(writes(), { n: 73 });
    const wrongRef = await submit(r, job, { ...run, artifact: other.artifact });
    expect(wrongRef.ok || wrongRef.error).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "artifact" } });
    const wrongInput = await submit(r, job, { ...run, input: { ...run.input, fingerprint: FP1 } });
    expect(wrongInput.ok || wrongInput.error).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "recipe" } });
    // A recipe of another plugin's analyzer (its qualified id), with the id that recipe makes:
    // refused before a dedupe could join that plugin's live job (17-run, owner decision 2026-11-27).
    for (const analyzer of ["@finisher/speech:transcribe", "transcribe"]) {
      const recipe = { ...run.recipe, spec: { ...run.recipe.spec, analyzer } };
      const forged = await submit(r, job, { ...run, recipe, artifact: analysisArtifactRef(recipe, "transcript") });
      expect(forged.ok || forged.error, analyzer).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "recipe" } });
    }
    // The forced language is the recipe's too.
    const lang = await submit(r, job, { ...run, input: { ...run.input, language: "de" } });
    expect(lang.ok || lang.error).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "recipe" } });
    expect(r.cold.host.calls.submits.chains()).toBe(0);
  });

  test("job_submit_refuses_models_outside_the_chosen_subset before a dedupe joins a live job (8C Task 29 review optional 3)", async () => {
    const ref = (id: string, c: string, languages?: string[]) => ({ ...MODEL, id, url: `https://models.example.org/${id}.onnx`, sha256: c.repeat(64), ...(languages === undefined ? {} : { languages }) });
    const [vad, en, de] = [ref("vad", "a"), ref("asr-en", "b", ["en"]), ref("asr-de", "c", ["de"])];
    const chosen = new Set([vad.sha256, en.sha256, de.sha256]);
    const manifest = { models: [vad, en, de], contributes: { analyzers: [{ ...ANALYZER, appliesTo: { ...ANALYZER.appliesTo, languages: ["en", "de"] }, models: ["vad", "asr-en", "asr-de"] }] } };
    const r = await analysisRig({ manifest, chosen: (_p, sha) => chosen.has(sha) });
    r.world.assets[P1] = { main: { a6: { kind: "media", fingerprint: "fp1" } } };
    r.world.vetted.set(`${P1}\u0000a6`, "fp1");
    const caller = r.job({ branch: "main" });
    const path = (m: { id: string; sha256: string }) => ({ id: m.id, sha256: m.sha256, files: [`${m.id}.onnx`] });
    // A live job of en's subset, held running.
    const live = r.cold.run(writes(TRANSCRIPT, { sleepMs: 4000 }), { models: [vad, en].map(path), language: "en" });
    const first = await submit(r, caller, live);
    if (!first.ok) throw new Error(JSON.stringify(first.error));
    const jobs = () => r.cold.engine.list({ kind: ANALYZE_KIND, limit: 50 }).jobs.length;
    const before = jobs();
    // The same artifact and recipe naming a model outside en's subset: refused, never joined.
    const wider = await submit(r, caller, { ...live, models: [vad, en, de].map(path) });
    expect(wider.ok || wider.error).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "models" } });
    // Unchosen since: refused too, the picker named.
    chosen.delete(en.sha256);
    const unchosen = await submit(r, caller, live);
    expect(unchosen.ok || unchosen.error).toMatchObject({ code: "MODEL_MISSING", details: { models: ["asr-en"] } });
    expect(jobs()).toBe(before);
  });

  test("job_submit of an analyzer offering no language yet is ANALYSIS_LANGUAGE_UNSUPPORTED (8C Task 29 re-check O4)", async () => {
    const vad = { ...MODEL, purpose: "m" };
    const manifest = { models: [vad], contributes: { analyzers: [{ ...ANALYZER, appliesTo: { ...ANALYZER.appliesTo, languages: [] }, models: ["vad"] }] } };
    const r = await analysisRig({ manifest, chosen: () => true });
    r.world.assets[P1] = { main: { a6: { kind: "media", fingerprint: "fp1" } } };
    r.world.vetted.set(`${P1}\u0000a6`, "fp1");
    const caller = r.job({ branch: "main" });
    const run = r.cold.run(writes(), { models: [{ id: "vad", sha256: vad.sha256, files: ["vad.onnx"] }], language: "en" });
    const got = await submit(r, caller, run);
    expect(got.ok || got.error).toMatchObject({ code: "ANALYSIS_LANGUAGE_UNSUPPORTED", details: { language: "en", supported: [] } });
    // The selection's own wording, as at the job's prepare (review of the re-check); a plugin
    // call's error carries no fix.
    expect(got.ok || got.error).toMatchObject({ message: "no language passes this analyzer's quality gate yet" });
    expect(r.cold.host.calls.submits.chains()).toBe(0);
  });

  test("job_submit_owned_by_invoker_with_narrowed_rights", async () => {
    const r = await world();
    const caller = r.job({ branch: "main", priority: "background" });
    // The invoker lost `library.read` since the caller was submitted: the new job never has it.
    r.world.live = (owner) => ({ ...owner, scopes: NO_LIBRARY as never, projects: "*" });
    const a = await submit(r, caller, r.cold.run(writes(), { fingerprint: FP1 }));
    if (!a.ok) throw new Error(JSON.stringify(a.error));
    const made = await r.cold.wait(a.value.job as string);
    expect(made.state, JSON.stringify(made.error)).toBe("succeeded");
    expect(made.owner).toEqual(PERSON);
    expect(made.via).toEqual({ plugin: `${ID}@${VERSION}` });
    expect(made.project).toBe(P1);
    expect(made.priority).toBe("background");
    const rights = made.rights as { scopes: string[]; libraries: unknown; grants: unknown; rightsHash: string; principal: unknown };
    expect(rights.principal).toEqual({ kind: PERSON.kind, id: PERSON.id });
    expect(rights.scopes).not.toContain("library.read");
    expect(rights.libraries).toEqual([]);
    expect(rights.grants).toEqual((caller.rights as { grants: unknown }).grants);
    expect(rights.rightsHash).not.toBe((caller.rights as { rightsHash: string }).rightsHash);
  });

  test("job_submit_priority_at_most_callers", async () => {
    const r = await world();
    const a = await submit(r, r.job({ branch: "main", priority: "interactive" }), r.cold.run(writes(), { n: 3 }));
    if (!a.ok) throw new Error(JSON.stringify(a.error));
    const made = await r.cold.wait(a.value.job as string);
    expect(made.priority).toBe("normal");
  });

  test("job_submit_cap_16 per root job", async () => {
    const r = await world();
    const root = r.job({ branch: "main" });
    // One run each time: the submits dedupe into one job, and each still counts.
    const run = r.cold.run(writes(TEXT.replace("hello", "x"), { sleepMs: 300 }), { n: 4 });
    let child = "";
    for (let i = 0; i < 10; i++) {
      const a = await submit(r, root, run);
      if (!a.ok) throw new Error(JSON.stringify(a.error));
      child = a.value.job as string;
    }
    // The submitted job's own submits count against the root.
    const childJob = r.job({ id: child, branch: "main" });
    for (let i = 0; i < 6; i++) expect(codeOf(await submit(r, childJob, run))).toBe("ok");
    const over = await submit(r, childJob, run);
    expect(over.ok || over.error).toMatchObject({ code: "CALL_LIMIT", details: { limit: 16 } });
    expect(codeOf(await submit(r, root, run))).toBe("CALL_LIMIT");
    await r.cold.wait(child);
    // Dropped once every job of the chain ended (the engine's end hook releases the child).
    r.cold.host.calls.release(root.id);
    expect(r.cold.host.calls.submits.chains()).toBe(0);
  });

  test("job_submit_from_command_plugin_with_jobs_submit", async () => {
    const r = await world();
    // A warm command run may queue an analysis of its project.
    const command = r.job({ kind: "plugin.command", branch: "main", priority: "interactive" });
    const a = await submit(r, command, r.cold.run(writes(), { n: 5 }));
    if (!a.ok) throw new Error(JSON.stringify(a.error));
    const made = await r.cold.wait(a.value.job as string);
    expect(made.state, JSON.stringify(made.error)).toBe("succeeded");
    expect(made.kind).toBe(ANALYZE_KIND);
  });
});

describe("authority and unserved methods", () => {
  test("retired_key_fails_closed", async () => {
    const r = await world();
    const job = r.job({ branch: "main" });
    for (const [method, params] of [
      ["media.pcm", { asset: "a1", ...PCM }],
      ["analysis.get", { ref: `ar:transcript:${"0".repeat(16)}` }],
      ["analysis.find", { fingerprint: FP1, kind: "transcript" }],
      ["job.submit", { kind: ANALYZE_KIND, params: {} }],
    ] as const) {
      const a = await r.call(job, method, params, "@test/probe@1.0.0|none|person.9.9");
      expect(a.ok || a.error, method).toMatchObject({ code: "PLUGIN_AUTHORITY_RETIRED", details: { retryable: true } });
    }
  });

  test("media_frames_feature_missing", async () => {
    const r = await world();
    const a = await r.call(r.job({ branch: "main" }), "media.frames", {});
    expect(a.ok || a.error).toMatchObject({ code: "INVALID_REQUEST", details: { method: "media.frames", feature: "call:media.frames", reason: "featureMissing" } });
  });

  test("the analysis calls are announced; a revoked invoker is refused first", async () => {
    const r = await world();
    const c = r.cold.host.contextOf(r.job(), { timeoutS: 10 });
    for (const m of ["media.pcm", "analysis.get", "analysis.find", "job.submit"]) expect(c.features).toContain(`call:${m}`);
    r.world.live = () => undefined;
    expect(codeOf(await r.call(r.job({ branch: "main" }), "analysis.find", { fingerprint: FP1, kind: "transcript" }))).toBe("CREDENTIAL_REVOKED");
  });
});
