// `analysis.run` (plan 8C Task 17-run, Decisions 11, 13, 16, 19, 20) over a real job engine,
// plugin host and analysis cache (the cold rig's probe answers each `plugin.analyze` job with a
// transcript): the feed first, then one deduped job owned by the invoker whose input is admitted;
// a cache hit at once; a cross-project hit only on the server's evidence; models fetched first;
// the language canonical and in the recipe; `analysis.status`'s making half.
import { ruleOf } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import type { MakingModels } from "../src/analysis/models.ts";
import { FP, P1, P2, closeRunRigs, runRig, slow } from "./support/analysis-run-rig.ts";
import { ID, VERSION, writes } from "./support/plugin-cold-rig.ts";

afterEach(closeRunRigs);

describe("analysis.run", () => {
  test("run_ensures_pcm16m_then_submits", async () => {
    const r = await runRig();
    const got = await r.ok({});
    expect(got).toMatchObject({ state: "ready", kind: "transcript", analyzer: `${ID}:transcribe`, analyzerVersion: "1.0.0", fingerprint: FP, asset: "a1", cached: false });
    expect(got.job).not.toBeNull();
    // The feed was planned, then made with `wait` (6C's PcmService), then the job submitted.
    expect(r.calls).toEqual(["plan:a1", "feed:a1:true", "submit"]);
    const job = await r.job(got.job!);
    expect(job).toMatchObject({ kind: "plugin.analyze", state: "succeeded", owner: { kind: "local", id: "local" }, project: P1, priority: "normal", via: { plugin: `${ID}@${VERSION}` } });
    const params = job.params as { artifact: string; recipe: { spec: { analyzer: string; params: unknown }; input: Record<string, unknown> }; input: Record<string, unknown> };
    expect(params.artifact).toBe(got.artifact);
    expect(params.recipe.spec).toMatchObject({ analyzer: `${ID}:transcribe`, params: { n: 1, probe: writes() } });
    expect(params.recipe.input).toEqual({ fingerprint: FP, stream: 0, feed: expect.objectContaining({ recipe: "pcm16m", decoderClass: "ffmpeg-7" }) });
    expect(params.input).toEqual({ fingerprint: FP, durationMs: 10_000 });
    // Its input is admitted for the job (owner decision 2026-11-27), and the artifact serves P1.
    expect(r.admitted.get(got.job!)).toBe(FP);
    expect(await Effect.runPromise(r.analyses.get(got.artifact, P1))).toMatchObject({ artifact: got.artifact });
    // By a clip of the asset: the same artifact, now a cache hit.
    expect(await r.ok({ asset: undefined, clip: "c1" })).toMatchObject({ artifact: got.artifact, state: "ready", cached: true, job: null });
  });

  test("run_cache_hit_answers_at_once", async () => {
    const r = await runRig();
    const first = await r.ok({});
    r.calls.length = 0;
    const again = await r.ok({});
    expect(again).toMatchObject({ artifact: first.artifact, state: "ready", cached: true, job: null });
    // Nothing made, nothing submitted, and no file read for the evidence (it serves P1 already).
    expect(r.calls).toEqual(["plan:a1"]);
    expect(r.asked.at(-1)?.live).toBe(false);
  });

  test("run_cache_hit_records_one_analysis_run: cacheHit, no job, no free text", async () => {
    const recorded: Array<{ kind: string; kv: number; plugin: string; payload: Record<string, unknown> }> = [];
    const journal = { enabled: true, recordAnalysis: (kind: string, kv: number, plugin: string, json: string) => void recorded.push({ kind, kv, plugin, payload: JSON.parse(json) as Record<string, unknown> }) };
    const r = await runRig({ journal });
    const first = await r.ok({});
    expect(first.cached).toBe(false);
    expect(recorded).toEqual([]);
    const again = await r.ok({});
    expect(again.cached).toBe(true);
    expect(recorded).toEqual([
      {
        kind: "analysis.run",
        kv: 1,
        plugin: r.row.plugin.id,
        payload: { analyzer: r.row.id, models: [], language: "und", outcome: "succeeded", provider: "cpu", cacheHit: true, attempts: 0, inputSeconds: 10, artifact: again.artifact },
      },
    ]);
    // Only the fields the event knows; fin-node names or hashes the ids (no text reaches it).
    expect(Object.keys(recorded[0]!.payload).sort()).toEqual(["analyzer", "artifact", "attempts", "cacheHit", "inputSeconds", "language", "models", "outcome", "provider"]);
    // Off: nothing is sent.
    const off = await runRig({ journal: { enabled: false, recordAnalysis: () => { throw new Error("recorded while off"); } } });
    await off.ok({});
    await off.ok({});
  });

  test("a cross-project hit serves only on the server's evidence", async () => {
    const r = await runRig({ evidence: (ask) => ask.projectId !== P2 || ask.live });
    const made = await r.ok({});
    r.calls.length = 0;
    // P2 holds the same fingerprint; with evidence (the live check) the artifact serves it too.
    const p2 = await r.ok({ projectId: P2 });
    expect(p2).toMatchObject({ artifact: made.artifact, state: "ready", cached: true, job: null });
    expect(await Effect.runPromise(r.analyses.get(made.artifact, P2))).toBeDefined();
    expect(r.calls).not.toContain("submit");
  });

  test("without evidence nothing is served across projects and nothing starts", async () => {
    const r = await runRig({ evidence: (ask) => ask.projectId !== P2 });
    const made = await r.ok({});
    r.calls.length = 0;
    const p2 = await r.run({ projectId: P2 });
    expect(p2._tag === "Failure" && p2.failure).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { asset: "a1", kind: "transcript", reason: "unverified" } });
    expect(r.calls).toEqual(["plan:a1"]);
    expect(await Effect.runPromise(r.analyses.get(made.artifact, P2))).toBeUndefined();
  });

  test("run_dedupes_concurrent_requests", async () => {
    const r = await runRig();
    const [a, b, c] = await Promise.all([r.ok({ params: slow(600) }), r.ok({ params: slow(600) }), r.ok({ projectId: P2, params: slow(600) })]);
    expect(new Set([a.job, b.job, c.job]).size).toBe(1);
    expect(a.artifact).toBe(b.artifact);
    expect(c.artifact).toBe(a.artifact);
    // The job is P1's or P2's; both projects are served once it is committed.
    for (const p of [P1, P2]) expect(await Effect.runPromise(r.analyses.get(a.artifact, p)), p).toBeDefined();
  });

  test("a de run after a uk run is neither a cache hit nor a deduped job (owner decision 2026-11-27)", async () => {
    const r = await runRig();
    const uk = await r.ok({ language: "uk" });
    const de = await r.ok({ language: "DE" });
    expect(de).toMatchObject({ language: "de", state: "ready", cached: false });
    expect(de.artifact).not.toBe(uk.artifact);
    expect(de.job).not.toBe(uk.job);
    const params = (await r.job(de.job!)).params as { recipe: { input: { language?: string } }; input: { language?: string } };
    expect(params.recipe.input.language).toBe("de");
    expect(params.input.language).toBe("de");
    // Detection (no language) is a third recipe.
    expect((await r.ok({})).artifact).not.toBe(uk.artifact);
  });

  test("analysis_run_uses_the_field_and_a_request_language_still_wins", async () => {
    // The project's model JSON holds `contentLanguage` (sub-project 9 O19): a run naming none uses it.
    const r = await runRig({ contentLanguage: "pt-BR" });
    const got = await r.ok({});
    expect(got.language).toBe("pt-BR");
    expect(((await r.job(got.job!)).params as { input: { language?: string } }).input.language).toBe("pt-BR");
    // The request's language wins over the project's.
    const en = await r.ok({ language: "en" });
    expect(en.language).toBe("en");
    expect(en.artifact).not.toBe(got.artifact);
    const bad = await r.run({ language: "en_GB" });
    expect(bad._tag === "Failure" && bad.failure).toMatchObject({ code: "INVALID_REQUEST", details: { field: "language" } });
    // A project with none set, and a request naming none: the analyzer detects it.
    const unset = await runRig();
    const detected = await unset.ok({});
    expect(detected.language).toBeUndefined();
    expect(((await unset.job(detected.job!)).params as { input: { language?: string } }).input.language).toBeUndefined();
  });

  test("run_while_models_fetch_answers_making_with_models", async () => {
    const making: MakingModels = { state: "making", models: [{ id: "vad", bytes: 4, licence: "MIT", attribution: "Silero" }] };
    const r = await runRig({ models: true, need: () => making });
    const got = await r.ok({});
    expect(got).toMatchObject({ state: "making", cached: false, job: null, models: making.models });
    // Nothing else starts until they are ready: no feed, no job.
    expect(r.calls).toEqual(["plan:a1"]);
    expect(r.making.size()).toBe(0);
  });

  test("wait false answers making with the job, then serves", async () => {
    const r = await runRig();
    const got = await r.ok({ wait: false, params: slow(300) });
    expect(got).toMatchObject({ state: "making", cached: false });
    expect(got.job).not.toBeNull();
    expect(r.calls).toEqual(["plan:a1", "feed:a1:false", "submit"]);
    expect((await r.rig.wait(got.job!)).state).toBe("succeeded");
    expect(await Effect.runPromise(r.analyses.get(got.artifact, P1))).toBeDefined();
  });

  test("wait false while the feed is made: the job follows in the background", async () => {
    const r = await runRig({ feedState: "making" });
    const got = await r.ok({ wait: false, params: slow(100) });
    expect(got).toMatchObject({ state: "making", job: null });
    // The run made the feed (waiting) and submitted in the background.
    for (let i = 0; i < 100 && !r.calls.includes("submit"); i++) await new Promise((res) => setTimeout(res, 20));
    expect(r.calls).toEqual(["plan:a1", "feed:a1:false", "feed:a1:true", "submit"]);
    const id = [...r.admitted.keys()][0]!;
    expect((await r.rig.wait(id)).state).toBe("succeeded");
  });

  test("an asset that is no media file, or an unknown one, is refused", async () => {
    const r = await runRig();
    const still = await r.run({ asset: "still" });
    expect(still._tag === "Failure" && still.failure.code).toBe("ASSET_TYPE_UNSUPPORTED");
    const none = await r.run({ asset: "nope" });
    expect(none._tag === "Failure" && none.failure.code).toBe("ASSET_NOT_FOUND");
    const both = await r.run({ clip: "c1" });
    expect(both._tag === "Failure" && both.failure).toMatchObject({ code: "INVALID_REQUEST", details: { field: "clip" } });
    const clip = await r.run({ asset: undefined, clip: "nope" });
    expect(clip._tag === "Failure" && clip.failure).toMatchObject({ code: "NOT_FOUND", details: { item: "nope" } });
    expect(r.calls).not.toContain("submit");
  });

  test("status_lists_making_and_ready", async () => {
    const r = await runRig();
    const got = await r.ok({ wait: false, params: slow(1500) });
    const status = () => Effect.runPromise(r.handlers["analysis.status"]({ projectId: P1 }, {}));
    const during = await status();
    expect(during.making).toEqual([expect.objectContaining({ artifact: got.artifact, kind: "transcript", analyzer: `${ID}:transcribe`, fingerprint: FP, assets: ["a1"], job: got.job, state: expect.stringMatching(/^(queued|running)$/) })]);
    expect(during.ready).toEqual([]);
    // Another project sees none of it.
    expect((await Effect.runPromise(r.handlers["analysis.status"]({ projectId: P2 }, {}))).making).toEqual([]);
    expect((await r.rig.wait(got.job!)).state).toBe("succeeded");
    const after = await status();
    expect(after.making).toEqual([]);
    expect(after.ready).toEqual([expect.objectContaining({ artifact: got.artifact, served: true, assets: ["a1"] })]);
  });

  test("a failed job's error is relayed in its catalogue shape (review B2)", async () => {
    const r = await runRig();
    // An answer whose hash is not its bytes': the job fails with PLUGIN_OUTPUT_INVALID, which the
    // run relays with its own details (the rig refuses any error its catalogue row refuses).
    const got = await r.run({ params: { probe: { text: '{"not":"a transcript"}', blake3: "0".repeat(64) } } });
    expect(got._tag === "Failure" && got.failure.code).toBe("PLUGIN_OUTPUT_INVALID");
  });

  test("repeated wait false calls make one pipeline (review O2)", async () => {
    const r = await runRig({ feedState: "making", feedDelayMs: 300 });
    const answers = [];
    for (let i = 0; i < 5; i++) answers.push(await r.ok({ wait: false, params: slow(50) }));
    expect(new Set(answers.map((a) => a.artifact)).size).toBe(1);
    for (let i = 0; i < 150 && !r.calls.includes("submit"); i++) await new Promise((res) => setTimeout(res, 20));
    await new Promise((res) => setTimeout(res, 200));
    expect(r.calls.filter((c) => c === "feed:a1:true")).toHaveLength(1);
    expect(r.calls.filter((c) => c === "submit")).toHaveLength(1);
  });

  test("a caller's failure leaves another caller's part of a making row (review O3)", async () => {
    const r = await runRig();
    const row = { artifact: "ar:transcript:0123456789abcdef", kind: "transcript", analyzer: `${ID}:transcribe`, fingerprint: FP };
    const p1 = r.making.note({ ...row, projectId: P1 });
    const p2 = r.making.note({ ...row, projectId: P2 });
    r.making.settled(p1, true);
    const list = (p: string) => Effect.runPromise(r.making.list(p));
    expect(await list(P1)).toEqual([]);
    expect(await list(P2)).toEqual([expect.objectContaining({ artifact: row.artifact, state: "feed" })]);
    r.making.settled(p2, true);
    expect(r.making.size()).toBe(0);
  });

  test("a settle counts only on the row its note was made on (re-check 4)", async () => {
    const r = await runRig();
    const row = { artifact: "ar:transcript:fedcba9876543210", kind: "transcript", analyzer: `${ID}:transcribe`, fingerprint: FP };
    const old = r.making.note({ ...row, projectId: P1 });
    expect(old).toBeDefined();
    // Its job ended: the row goes, the note not yet settled.
    r.making.submitted(row.artifact, { id: "j-old", state: "failed" } as never);
    expect(r.making.size()).toBe(0);
    // A newer row of the same artifact: the old note's late settle leaves it, and twice is once.
    const fresh = r.making.note({ ...row, projectId: P1 });
    r.making.settled(old, true);
    r.making.settled(old, true);
    expect(await Effect.runPromise(r.making.list(P1))).toEqual([expect.objectContaining({ artifact: row.artifact })]);
    r.making.settled(fresh, false);
    expect(r.making.size()).toBe(0);
  });

  test("a joiner of background work stays counted until that work settles (re-check 1)", async () => {
    // A (P1) starts the background work; B (P2) joins it; C (P2) waits for its own feed and fails.
    // B still waits on A's work, so P2 stays on the row and is served once the job is committed.
    const r = await runRig({ feedState: "making", feedDelayMs: 300, feedFails: (q) => q.projectId === P2 });
    const a = await r.ok({ wait: false, params: slow(1500) });
    const b = await r.ok({ projectId: P2, wait: false, params: slow(1500) });
    expect(b).toMatchObject({ artifact: a.artifact, state: "making", job: null });
    const c = await r.run({ projectId: P2, params: slow(1500) });
    expect(c._tag === "Failure" && c.failure.code).toBe("ASSET_UNREADABLE");
    expect(await Effect.runPromise(r.making.list(P2))).toEqual([expect.objectContaining({ artifact: a.artifact })]);
    for (let i = 0; i < 150 && !r.calls.includes("submit"); i++) await new Promise((res) => setTimeout(res, 20));
    const id = [...r.admitted.keys()][0]!;
    expect((await r.rig.wait(id)).state).toBe("succeeded");
    await new Promise((res) => setTimeout(res, 50));
    expect(await Effect.runPromise(r.analyses.get(a.artifact, P2))).toBeDefined();
  });

  test("a joiner's part goes when the background work fails (re-check 1)", async () => {
    const r = await runRig({ feedState: "making", feedDelayMs: 200, feedFails: () => true });
    const a = await r.ok({ wait: false });
    await r.ok({ projectId: P2, wait: false });
    expect(await Effect.runPromise(r.making.list(P2))).toEqual([expect.objectContaining({ artifact: a.artifact })]);
    for (let i = 0; i < 50 && r.making.size() > 0; i++) await new Promise((res) => setTimeout(res, 20));
    expect(r.making.size()).toBe(0);
  });

  test("the RPCs' rules: project.read + jobs.submit; library.read + jobs.submit", () => {
    expect(ruleOf("analysis.run")).toMatchObject({ scopes: ["project.read", "jobs.submit"], resolve: ["project", "branch"], branchDefault: "main" });
    expect(ruleOf("analysis.runLibrary")).toMatchObject({ scopes: ["library.read", "jobs.submit"] });
  });
});
