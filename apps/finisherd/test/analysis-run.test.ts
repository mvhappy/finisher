// `analysis.run` (plan 8C Task 17-run, Decisions 11, 13, 16, 19, 20) over a real job engine,
// plugin host and analysis cache (the cold rig's probe answers each `plugin.analyze` job with a
// transcript): the feed first, then one deduped job owned by the invoker whose input is admitted;
// a cache hit at once; a cross-project hit only on the server's evidence; models fetched first;
// the language canonical and in the recipe; `analysis.status`'s making half.
import type { Principal } from "@finisher/contracts";
import { ruleOf } from "@finisher/contracts";
import type { JobView } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { analysesOver } from "../src/analysis/api.ts";
import { type AnalyzerRow, setAnalyzerSource } from "../src/analysis/choose.ts";
import { makeMaking } from "../src/analysis/making.ts";
import type { MakingModels } from "../src/analysis/models.ts";
import type { ReachAsk } from "../src/analysis/reach.ts";
import { analysisHandlers } from "../src/analysis/rpc.ts";
import { makeAnalysisRun, type AnalysisRunRequest, type RunDeps } from "../src/analysis/run.ts";
import { makeAnalysisRunLibrary } from "../src/analysis/run-library.ts";
import { LOCAL } from "../src/principal.ts";
import { ANALYZER, closeColdRigs, coldRig, GRANTS, ID, MODEL, TRANSCRIPT, VERSION, writes } from "./support/plugin-cold-rig.ts";

const P1 = "01p1aaaaaaaaaaaaaaaaaaaaaa";
const P2 = "01p2bbbbbbbbbbbbbbbbbbbbbb";
const FP = `fp2:${"1".repeat(64)}`;

/** The probe's analyzer, with params that drive the probe and defaults that write the transcript. */
export const RUN_ANALYZER = {
  ...ANALYZER,
  params: { type: "object", additionalProperties: false, properties: { n: { type: "integer" }, probe: { type: "object", additionalProperties: false, properties: { text: { type: "string" }, blake3: { type: "string" }, sleepMs: { type: "integer" } } } } },
  defaults: { n: 1, probe: writes() },
};

const uninstall: Array<() => void> = [];
afterEach(async () => {
  for (const u of uninstall.splice(0).reverse()) u();
  await closeColdRigs();
});

const project = (assets: Record<string, unknown>) => ({ assets, timelines: [{ tracks: [{ kind: "audio", items: [{ id: "c1", asset: "a1" }] }] }] });

interface Opts {
  readonly models?: boolean;
  readonly need?: () => { readonly state: "ready" } | MakingModels;
  /** Whether the server holds evidence for an ask (default: yes). */
  readonly evidence?: (ask: ReachAsk) => boolean;
  readonly contentLanguage?: string;
  readonly feedState?: "ready" | "making";
  readonly waitMs?: number;
}

async function runRig(o: Opts = {}) {
  const manifest = { contributes: { analyzers: [o.models === true ? { ...RUN_ANALYZER, models: [MODEL.id] } : RUN_ANALYZER] }, ...(o.models === true ? { models: [MODEL] } : {}) };
  const rig = await coldRig({ manifest });
  const row: AnalyzerRow = {
    id: `${ID}:transcribe`,
    plugin: { id: ID, version: VERSION, source: "registry", bundled: true },
    grants: [...GRANTS, { perm: "jobs:submit" }],
    contribution: manifest.contributes.analyzers[0] as never,
    models: o.models === true ? [MODEL as never] : [],
  };
  uninstall.push(setAnalyzerSource(() => [row]));
  const analyses = analysesOver(rig.cache, rig.serverData, () => {});
  const projects: Record<string, unknown> = {
    [P1]: project({ a1: { kind: "media", fingerprint: FP, duration: "10" }, still: { kind: "image", fingerprint: `fp2:${"9".repeat(64)}` } }),
    [P2]: project({ a1: { kind: "media", fingerprint: FP, duration: "10" } }),
  };
  const calls: string[] = [];
  const admitted = new Map<string, string>();
  const asked: ReachAsk[] = [];
  const making = makeMaking({ engine: rig.engine, serve: (p, a) => Effect.asVoid(analyses.serve(p, a)) });
  uninstall.push(() => making.close());
  const deps: RunDeps = {
    analyses,
    project: (p) => Effect.succeed(projects[p] ?? {}),
    reach: (ask) => {
      asked.push(ask);
      return Effect.succeed(new Set((o.evidence ?? (() => true))(ask) ? ask.assets.map((a) => a.fingerprint) : []));
    },
    feed: {
      plan: (_p, _b, asset) => Effect.sync(() => (calls.push(`plan:${asset}`), { decoderClass: "ffmpeg-7" })),
      make: (_principal, r) => Effect.sync(() => (calls.push(`feed:${r.asset}:${r.wait}`), { state: r.wait ? ("ready" as const) : (o.feedState ?? "ready") })),
    },
    engine: {
      submit: (owner, spec) => Effect.flatMap(Effect.sync(() => calls.push("submit")), () => rig.engine.submit(owner, spec)),
      wait: (ids, opts) => rig.engine.wait(ids, opts),
    },
    rightsOf: (p, grants) => rig.host.rightsOf({ kind: p.kind, id: p.id, scopes: p.scopes, projects: p.projects }, grants),
    admit: (job, fp) => void admitted.set(job, fp),
    ort: () => ({ dir: rig.ortDir, version: "1.31.0" }),
    ...(o.models === true ? { models: { need: () => Effect.succeed(o.need?.() ?? { state: "ready" as const }) } } : {}),
    ...(o.contentLanguage === undefined ? {} : { contentLanguageOf: () => o.contentLanguage }),
    making,
    ...(o.waitMs === undefined ? {} : { waitMs: o.waitMs }),
  };
  const runs = makeAnalysisRun(deps);
  const run = (req: Partial<AnalysisRunRequest>, principal: Principal = LOCAL) => Effect.runPromise(Effect.result(runs.run(principal, { projectId: P1, asset: "a1", kind: "transcript", ...req })));
  const ok = async (req: Partial<AnalysisRunRequest>, principal?: Principal) => {
    const r = await run(req, principal);
    if (r._tag === "Failure") throw new Error(JSON.stringify(r.failure));
    return r.success;
  };
  const job = (id: string) => Effect.runPromise(rig.engine.get(id)) as Promise<JobView>;
  const runLibrary = makeAnalysisRunLibrary(
    {
      ...deps,
      libraryOf: (_p, ref) => (ref === "lib1" ? Effect.succeed({ id: "lib1" }) : Effect.fail({ code: "LIBRARY_NOT_FOUND", message: "no", details: { id: ref } } as never)),
      libraries: { locate: () => Effect.succeed(undefined), prioritize: () => Effect.void, stageStates: () => Effect.succeed([]) },
      entriesFor: () => Effect.succeed([]),
    },
    runs,
  );
  const handlers = analysisHandlers({
    analyses,
    assets: (p) => Effect.succeed(((projects[p] as { assets?: Record<string, { fingerprint?: unknown }> } | undefined)?.assets ?? {}) as never),
    reach: deps.reach,
    guard: (_tag, e) => e,
    runs: () => ({ run: runs.run, runLibrary: runLibrary.run, making }),
  });
  return { rig, analyses, calls, admitted, asked, run, ok, job, handlers, making, row };
}

const slow = (ms: number) => ({ probe: writes(TRANSCRIPT, { sleepMs: ms }) });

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

  test("language_from_project_content_language", async () => {
    const r = await runRig({ contentLanguage: "PT-br" });
    const got = await r.ok({});
    expect(got.language).toBe("pt-BR");
    expect(((await r.job(got.job!)).params as { input: { language?: string } }).input.language).toBe("pt-BR");
    // The request's language wins over the project's.
    expect((await r.ok({ language: "en" })).language).toBe("en");
    const bad = await r.run({ language: "en_GB" });
    expect(bad._tag === "Failure" && bad.failure).toMatchObject({ code: "INVALID_REQUEST", details: { field: "language" } });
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

  test("the RPCs' rules: project.read + jobs.submit; library.read + jobs.submit", () => {
    expect(ruleOf("analysis.run")).toMatchObject({ scopes: ["project.read", "jobs.submit"], resolve: ["project", "branch"], branchDefault: "main" });
    expect(ruleOf("analysis.runLibrary")).toMatchObject({ scopes: ["library.read", "jobs.submit"] });
  });
});
