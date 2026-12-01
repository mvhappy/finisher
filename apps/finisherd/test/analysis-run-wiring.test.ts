// The run half's server wiring (plan 8C Task 17-run, review O1): `analysisRunsOf` and
// `analyzerSourceOf` over the real plugin host, its analysis calls and job engine. A run's job
// reads its input's pcm by `media.pcm` only because the run admitted that input (no vetted row,
// no catalogue: the live check was the run's evidence); an agent's job carries its session's
// branch; an analyzer's models are registered with the manager before `need`; the source lists
// only enabled, active code plugins and marks the bundled ones.
import { analyzerAuthorization, type CallDecision } from "../src/agent/egress-authorization.ts";
import { existsSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import { type FinError, type Mode, type Principal, SCOPES, type Session } from "@finisher/contracts";
import type { JobRights } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { agentJobPolicy } from "../src/agent/job-policy.ts";
import { chooseAnalyzer, setAnalyzerSource } from "../src/analysis/choose.ts";
import type { MakingModels, ModelManager } from "../src/analysis/models.ts";
import { analysisRunsOf } from "../src/analysis/run-wiring.ts";
import { analyzerSourceOf } from "../src/analysis/run-wiring.ts";
import type { AnalysisRunRequest } from "../src/analysis/run.ts";
import type { LibraryService } from "../src/library/service.ts";
import type { PcmService } from "../src/media/pcm.ts";
import { finError } from "../src/errors.ts";
import { LOCAL } from "../src/principal.ts";
import { refusedErrors } from "../src/strict-errors.ts";
import { RUN_ANALYZER } from "./support/analysis-run-rig.ts";
import { AGENT, analysisRig, closeAnalysisRigs, P1, tone } from "./support/plugin-analysis-rig.ts";
import { GRANTS, ID, MODEL, VERSION, writes } from "./support/plugin-cold-rig.ts";

const FP = `fp2:${"6".repeat(64)}`;
/** The cold rig's model as a manifest declares it (with its purpose). */
const VAD = { ...MODEL, purpose: "voice activity" };
const PCM = { fingerprint: FP, rate: 16_000, channels: 1 };

const uninstall: Array<() => void> = [];
afterEach(async () => {
  for (const u of uninstall.splice(0).reverse()) u();
  await closeAnalysisRigs();
});

async function wired(o: { models?: boolean; ready?: boolean; mode?: Mode } = {}) {
  const analyzer = o.models === true ? { ...RUN_ANALYZER, models: [VAD.id] } : RUN_ANALYZER;
  const r = await analysisRig({ manifest: { contributes: { analyzers: [analyzer] }, ...(o.models === true ? { models: [VAD] } : {}) } });
  r.cold.tables.setGrants(ID, VERSION, [...GRANTS, { perm: "jobs:submit" }].map((g) => JSON.stringify(g)), "test", 1);
  r.world.assets[P1] = { main: { a1: { kind: "media", fingerprint: FP, duration: "10" } } };
  await r.pcm(FP, tone(16_000));
  const decoderClass = r.lastDecoderClass()!;
  uninstall.push(setAnalyzerSource(analyzerSourceOf({ serverData: r.cold.serverData, tables: r.cold.tables })));
  const calls: string[] = [];
  const pcm = {
    planFeed: () => Effect.succeed({ decoderClass } as never),
    request: () => Effect.succeed({ state: "ready" } as never),
  } as unknown as Pick<PcmService, "planFeed" | "request">;
  const manager = {
    register: (plugin: string, source: string, refs: ReadonlyArray<{ id: string }>) => void calls.push(`register:${plugin}:${source}:${refs.map((m) => m.id).join(",")}`),
    // As the manager answers (`analysis-models.test.ts`): `fetch: false` starts nothing and fails MODEL_MISSING.
    need: (plugin: string, ids: ReadonlyArray<string>, opts?: { fetch?: boolean }) =>
      Effect.suspend((): Effect.Effect<{ readonly state: "ready" } | MakingModels, FinError> => {
        calls.push(`need:${plugin}:${ids.join(",")}${opts?.fetch === false ? ":nofetch" : ""}`);
        if (o.ready === true) return Effect.succeed({ state: "ready" as const });
        if (opts?.fetch === false) return Effect.fail(finError("MODEL_MISSING", "not ready", { models: [...ids] }));
        return Effect.succeed({ state: "making" as const, models: [{ id: MODEL.id, bytes: MODEL.bytes, licence: MODEL.license }] });
      }),
    // A person chose every model (8C Task 29); ready as the test says.
    isChosen: () => true,
    isReady: () => o.ready === true,
  } as unknown as ModelManager;
  const runs = analysisRunsOf({
    analyses: r.analyses,
    host: r.cold.host,
    engine: r.cold.engine,
    pcm,
    library: {} as LibraryService,
    media: { cache: r.media },
    models: () => manager,
    project: (projectId, branch) => Effect.succeed({ assets: r.world.assets[projectId]?.[branch] ?? {} }),
    // The live check was the run's evidence: nothing a job could look up again.
    reach: (ask) => Effect.succeed(new Set(ask.live ? ask.assets.map((a) => a.fingerprint) : [])),
    sessionOf: (p) => (p.id === AGENT.id ? ({ rootBranch: "main", mode: o.mode ?? "draft", base: { branch: "main" } } as unknown as Session) : undefined),
    ort: () => ({ dir: r.cold.ortDir, version: "1.31.0" }),
  });
  const run = (req: Partial<AnalysisRunRequest>, principal: Principal = LOCAL, decided: CallDecision = {}) => Effect.runPromise(Effect.result(runs.run(principal, { projectId: P1, asset: "a1", kind: "transcript", analyzer: `${ID}:transcribe`, ...req }, decided)));
  return { r, run, calls };
}

const reads = { probe: { ...writes(), calls: [{ method: "media.pcm", params: PCM }] } };

describe("analysisRunsOf", () => {
  test("the run's admission is what lets its job read its pcm", async () => {
    const { r, run } = await wired();
    const got = await run({ params: reads });
    if (got._tag === "Failure") throw new Error(JSON.stringify(got.failure));
    expect(got.success).toMatchObject({ state: "ready", cached: false });
    // Another branchless job of the project, not admitted, misses the same input.
    const other = r.job({ id: "not-admitted" });
    r.inDir(other);
    const a = await r.call(other, "media.pcm", PCM);
    expect(!a.ok && a.error.code).toBe("ARTIFACT_NOT_FOUND");
  });

  test("a failed job's typed error is relayed in its catalogue row's shape (review B2)", async () => {
    // The manager says the model is ready, but its folder is not there: the analyze kind's
    // `prepare` ends the job MODEL_MISSING {models}, whose row takes no `job`.
    const { run } = await wired({ models: true, ready: true });
    const got = await run({});
    if (got._tag === "Success") throw new Error("the run succeeded");
    expect(got.failure).toMatchObject({ code: "MODEL_MISSING", details: { models: [MODEL.id] } });
    expect(refusedErrors({ code: got.failure.code, message: got.failure.message, details: got.failure.details })).toEqual([]);
  });

  test("an agent's run carries its session's branch and reads only its admitted input", async () => {
    const { r, run } = await wired();
    const agent: Principal = { kind: "agent", id: AGENT.id, scopes: [...SCOPES] as never, projects: "*", branches: "*", human: false };
    const got = await run({ params: reads }, agent);
    if (got._tag === "Failure") throw new Error(JSON.stringify(got.failure));
    const job = await Effect.runPromise(r.cold.engine.get(got.success.job!));
    expect((job.rights as JobRights).branch).toEqual({ root: "main", subtree: true });
    expect(job.owner).toEqual(AGENT);
  });

  test("the analyzer's models are registered with the manager before need", async () => {
    const { run, calls } = await wired({ models: true });
    const got = await run({});
    expect(got._tag === "Success" && got.success).toMatchObject({ state: "making", job: null, models: [{ id: MODEL.id }] });
    expect(calls).toEqual([`register:${ID}:registry:${MODEL.id}`, `need:${ID}:${MODEL.id}`]);
  });
});

/** A session's principal, the agent the wired sessions know. */
const agent: Principal = { kind: "agent", id: AGENT.id, scopes: [...SCOPES] as never, projects: "*", branches: "*", human: false };

// Owner decision 2026-11-27: transcription is plan-mode perception, but a plan session never
// downloads a model. The mode is the server's own session record (`sessionOf`), never the request's.
describe("a plan session's analysis", () => {
  test("models not ready: no fetch starts, and the run is MODEL_MISSING naming them", async () => {
    const { run, calls } = await wired({ models: true, mode: "plan" });
    const got = await run({}, agent);
    if (got._tag === "Success") throw new Error(JSON.stringify(got.success));
    expect(got.failure).toMatchObject({ code: "MODEL_MISSING", details: { models: [MODEL.id] } });
    // 8C Task 29 (owner, 2026-11-28): the fix names the models picker and the console, never `fin`.
    expect(got.failure.fix).toMatch(/draft or auto session, or a person/);
    expect(got.failure.fix).toContain("models picker");
    expect(got.failure.fix).toContain(`finisherd models fetch ${MODEL.id}`);
    expect(calls).toEqual([`register:${ID}:registry:${MODEL.id}`, `need:${ID}:${MODEL.id}:nofetch`]);
    expect(refusedErrors({ code: got.failure.code, message: got.failure.message, details: got.failure.details })).toEqual([]);
  });

  test("models ready: the job is submitted past the plan job policy and the transcript is served", async () => {
    const { r, run, calls } = await wired({ models: true, ready: true, mode: "plan" });
    const dir = join(r.cold.serverData, "plugins", "models", MODEL.sha256);
    if (!existsSync(dir)) mkdirSync(dir, { recursive: true });
    const plan = { id: AGENT.id, mode: "plan" } as unknown as Session;
    r.cold.engine.admit(agentJobPolicy({ get: (id) => (id === AGENT.id ? plan : undefined) }));
    // As the command rules decided it (8J Task 4 review): the admission refuses an agent's analysis
    // without it, and dispatch refuses one with no basis. The probe can send data out, so the
    // person's yes on its egress card let it through (an `approval` basis stands at dispatch).
    const row = await Effect.runPromise(chooseAnalyzer("transcript", undefined, P1, `${ID}:transcribe`));
    const got = await run({ params: reads }, agent, { authorization: { ...analyzerAuthorization(row), basis: { kind: "approval" } } });
    if (got._tag === "Failure") throw new Error(JSON.stringify(got.failure));
    expect(got.success).toMatchObject({ state: "ready", cached: false });
    const job = await Effect.runPromise(r.cold.engine.get(got.success.job!));
    expect(job).toMatchObject({ kind: "plugin.analyze", owner: AGENT, state: "succeeded" });
    expect(calls.at(-1)).toBe(`need:${ID}:${MODEL.id}:nofetch`);
  });

  test("a draft or auto session's same request still starts the fetch: making, with the models", async () => {
    for (const mode of ["draft", "auto"] as const) {
      const { run, calls } = await wired({ models: true, mode });
      const got = await run({}, agent);
      expect(got._tag === "Success" && got.success, mode).toMatchObject({ state: "making", job: null, models: [{ id: MODEL.id }] });
      expect(calls.at(-1), mode).toBe(`need:${ID}:${MODEL.id}`);
      await closeAnalysisRigs();
    }
  });
});

describe("analyzerSourceOf", () => {
  test("only enabled, active code plugins; bundled marked by source", async () => {
    const { r } = await wired();
    const source = analyzerSourceOf({ serverData: r.cold.serverData, tables: r.cold.tables });
    const ids = () => source(undefined).map((row) => `${row.id}:${row.plugin.bundled}`);
    expect(ids()).toEqual([`${ID}:transcribe:false`]);
    expect(source(undefined)[0]?.grants).toEqual(expect.arrayContaining([{ perm: "media:read" }]));
    // A bundled plugin of the same manifest is marked bundled.
    const row = r.cold.tables.installedFull(ID)!;
    r.cold.tables.addPlugin({ id: "@finisher/bundled", version: VERSION, source: "bundled", treeHash: "t", dir: row.dir, kind: "code", enabled: true, state: "active", installedBy: "system:bundled", installedAt: 1 });
    expect(ids()).toEqual(expect.arrayContaining([`${ID}:transcribe:false`, "@finisher/bundled:transcribe:true"]));
    // Disabled, or enabled but not active: not listed.
    r.cold.tables.setState(ID, false, "disabled", 2);
    expect(ids()).toEqual(["@finisher/bundled:transcribe:true"]);
    r.cold.tables.setState("@finisher/bundled", true, "crashLoop", 3);
    expect(ids()).toEqual([]);
    // A content pack is never a source of analyzers.
    r.cold.tables.addPlugin({ id: "@acme/pack", version: VERSION, source: "registry", treeHash: "t", dir: row.dir, kind: "content", enabled: true, state: "active", installedBy: "system:x", installedAt: 4 });
    expect(ids()).toEqual([]);
  });
});
