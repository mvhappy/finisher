// The library stage per analyzer (plan 8C Task 18, Decision 21), through the real stage pump:
// registered once its analyzer's models are ready, versioned by the effective recipe, after
// `pcm16m`, unregistered on disable (its jobs cancelled on the free path, its rows kept),
// fetching models for default stages, and the `transcripts` catalog extension kept in step.
import { EventEmitter } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { TRANSCRIPTS_EXTENSION, type TranscriptMatch } from "../src/analysis/catalog-ext.ts";
import { type AnalyzerRow, setAnalyzerOffer } from "../src/analysis/choose.ts";
import { kindRefused } from "../src/customise/offered.ts";
import { ModelManager } from "../src/analysis/models.ts";
import { makeAnalysisStages, stageNameOf, stageVersionOf } from "../src/analysis/stage.ts";
import { scanLibrary, setLibrary } from "../src/library/admin.ts";
import { FREE_CODES, itemFates } from "../src/library/stage-outcome.ts";
import { type TestStageKnobs, testStage } from "./library/support/stages.ts";
import {
  ACTOR, closeStageRigs, eventually, holding, ID, MODEL, MODEL_B, pcmEntry, writeWav, STAGE, STAGE_ANALYZER, type StageRig, stageRig, VERSION, WAIT,
} from "./support/analysis-stage-rig.ts";

afterEach(closeStageRigs, 60_000);

const T = 120_000;
const run = <A, E>(e: Effect.Effect<A, E>) => Effect.runPromise(e);

/** The analyze jobs of `fp`. */
const jobsOf = (rig: StageRig, fp: string) => rig.jobs().filter((j) => (j.params as { input?: { fingerprint?: string } }).input?.fingerprint === fp);

const done = (rig: StageRig, fp: string, lib?: string) => eventually(async () => ((await rig.row(fp, lib))?.state === "done" ? rig.row(fp, lib) : undefined));

const match = (rig: StageRig, lib: string, query: string) =>
  run(rig.live.catalogs.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { query, limit: 10 })) as Promise<TranscriptMatch[]>;

describe("registration", () => {
  test(
    "stage_registered_per_library_analyzer",
    async () => {
      const other = { ...STAGE_ANALYZER, id: "loose" };
      const { stage: _none, ...plain } = { ...STAGE_ANALYZER, id: "plain" };
      const rig = await stageRig({ analyzers: [STAGE_ANALYZER, plain, { ...other, stage: { library: false } }] });
      await rig.stages.start();
      expect(rig.registered.map((s) => s.name)).toEqual([STAGE]);
      const spec = rig.registered[0]!;
      expect(spec).toMatchObject({ jobKind: "plugin.analyze", batch: 1, maxInFlight: 1, priority: "background", dependsOn: ["pcm16m"] });
      expect(spec.version).toMatch(/^[0-9a-f]{16}$/);
      // The pump runs it: each file's transcript is made once.
      const fa = await rig.fp("a.wav");
      const fb = await rig.fp("b.wav");
      const ra = await done(rig, fa);
      await done(rig, fb);
      expect(jobsOf(rig, fa)).toHaveLength(1);
      // Done by its job, not from the cache: the plugin's answer passed its check, and the
      // committed result is in 5D's batch shape, which the pump read as this file's done row.
      expect(ra!.code).toBeUndefined();
      const [ja] = jobsOf(rig, fa);
      expect(ja!.state).toBe("succeeded");
      expect(ja!.result).toEqual({ artifact: expect.stringMatching(/^ar:transcript:/), existed: false, fingerprint: fa, items: { [fa]: { artifact: expect.any(String), existed: false, fingerprint: fa } }, itemErrors: [] });
      // A name the 5D grammar takes: `@scope/name` is `scope.name`, a long one hashed.
      expect(stageNameOf("@finisher/speech", "speech")).toBe("analyze:finisher.speech:speech");
      const long = stageNameOf(`@${"s".repeat(39)}/${"n".repeat(60)}`, "a".repeat(32));
      expect(long).toMatch(/^analyze:[0-9a-f]{16}$/);
    },
    T,
  );

  test(
    "forbidden_analyzer_has_no_library_stage (8I Task 11c review B2)",
    async () => {
      // `managed` forbids the analyzers kind: the server-wide offer refuses the plugin's analyzer.
      let forbidden = true;
      const undo = setAnalyzerOffer((projectId) => Effect.succeed((id: string) => (forbidden ? kindRefused(projectId, id, "analyzers") : undefined)));
      try {
        const rig = await stageRig({ files: ["a.wav"] });
        await rig.stages.start();
        expect(rig.registered).toEqual([]);
        const fa = await rig.fp("a.wav");
        await eventually(async () => (await run(rig.live.svc.stageStates(fa))).some((r) => r.stage === "pcm16m" && r.state === "done"));
        expect(jobsOf(rig, fa)).toEqual([]);
        // Offered again: registered on the next sync, and the pump runs it.
        forbidden = false;
        await rig.stages.sync();
        expect(rig.registered.map((s) => s.name)).toEqual([STAGE]);
        await done(rig, fa);
        // Forbidden after it registered: its params refuse a job until the sync unregisters it.
        forbidden = true;
        const spec = rig.registered[0]!;
        await expect(spec.params([{ fp: fa } as never], { library: "l", pools: [] } as never)).rejects.toMatchObject({ code: "PLUGIN_NOT_ENABLED_FOR_PROJECT" });
        await rig.stages.sync();
        expect(rig.unregistered).toContain(STAGE);
      } finally {
        undo();
      }
    },
    T,
  );

  test(
    "stage_not_registered_until_models_ready",
    async () => {
      const rig = await stageRig({ analyzers: [{ ...STAGE_ANALYZER, models: [MODEL.id] }], models: [MODEL] });
      await rig.stages.start();
      const fa = await rig.fp("a.wav");
      await eventually(async () => (await run(rig.live.svc.stageStates(fa))).some((r) => r.stage === "pcm16m" && r.state === "done"));
      expect(rig.registered).toEqual([]);
      // No row at all: nothing is `skipped` (which `prioritize` would read as lost for good).
      expect(await rig.row(fa)).toBeUndefined();
      expect(rig.jobs()).toEqual([]);
      // The fetch lands: registered at once, and the pump runs it.
      rig.models.land(MODEL.sha256);
      await eventually(() => rig.registered.length === 1);
      await done(rig, fa);
      // A model that fails unregisters it again (Decision 10), until it is ready again.
      rig.models.fail(MODEL.sha256);
      await eventually(() => rig.unregistered.includes(STAGE));
      rig.models.land(MODEL.sha256);
      await eventually(() => rig.registered.length === 2);
    },
    T,
  );

  test(
    "stage_registered_late_is_pumped",
    async () => {
      // The library is attached and its `pcm16m` rows are done before the stage exists.
      const rig = await stageRig({ analyzers: [{ ...STAGE_ANALYZER, models: [MODEL.id] }], models: [MODEL] });
      const fa = await rig.fp("a.wav");
      const fb = await rig.fp("b.wav");
      await eventually(async () => (await run(rig.live.svc.stageStates(fb))).some((r) => r.stage === "pcm16m" && r.state === "done"));
      await rig.stages.start();
      rig.models.land(MODEL.sha256);
      await done(rig, fa);
      await done(rig, fb);
    },
    T,
  );

  test(
    "enable_with_models_ready_registers_at_once",
    async () => {
      const rig = await stageRig({ analyzers: [{ ...STAGE_ANALYZER, models: [MODEL.id] }], models: [MODEL], ready: [MODEL.sha256] });
      rig.setEnabled(false);
      await rig.stages.start();
      expect(rig.registered).toEqual([]);
      rig.setEnabled(true);
      await eventually(() => rig.registered.length === 1);
      // Nothing was fetched: the models were ready.
      expect(rig.models.asked).toEqual([]);
      await done(rig, await rig.fp("a.wav"));
    },
    T,
  );

  test(
    "stage_depends_on_pcm16m",
    async () => {
      let failing = "";
      const rig = await stageRig({ pcm16m: (files) => (files[0]!.display === "a.wav" ? { failItems: { [files[0]!.fp]: "FEED_FAILED" } } : {}) });
      failing = await rig.fp("a.wav");
      await rig.stages.start();
      const fb = await rig.fp("b.wav");
      await done(rig, fb);
      // `a.wav`'s feed failed: no analysis of it is pending or submitted.
      expect(jobsOf(rig, failing)).toEqual([]);
      expect(await rig.row(failing)).toBeUndefined();
    },
    T,
  );

  test(
    "stage_job_carries_via_and_library_only_rights",
    async () => {
      const rig = await stageRig({ files: ["a.wav"] });
      await rig.stages.start();
      const fa = await rig.fp("a.wav");
      await done(rig, fa);
      const [job] = jobsOf(rig, fa);
      expect(job).toBeDefined();
      // `jobs/submit.ts`' plugin-job check passed: its plugin and its owner's rights.
      expect(job!.owner).toEqual({ kind: "system", id: "library" });
      expect(job!.via).toEqual({ plugin: `${ID}@${VERSION}` });
      expect(job!.library).toBe(rig.lib);
      expect(job!.project).toBeUndefined();
      expect(job!.priority).toBe("background");
      const rights = job!.rights!;
      expect(rights.principal).toEqual({ kind: "system", id: "library" });
      expect(rights.projects).toEqual([]);
      expect(rights.branch ?? undefined).toBeUndefined();
      expect(rights.libraries).toEqual([rig.lib]);
      expect(rights.scopes).not.toContain("project.read");
      expect(rights.scopes).not.toContain("project.write");
      expect(rights.rightsHash).toMatch(/^[0-9a-f]{32}$/);
    },
    T,
  );
});

describe("the stage's version", () => {
  const row = (o: { sha?: string; defaults?: unknown } = {}): AnalyzerRow => ({
    id: `${ID}:transcribe`,
    plugin: { id: ID, version: VERSION, source: "registry", bundled: false },
    grants: [],
    contribution: { ...(STAGE_ANALYZER as object), models: [MODEL.id], ...(o.defaults === undefined ? {} : { defaults: o.defaults }) } as never,
    models: [{ ...MODEL, sha256: o.sha ?? MODEL.sha256 } as never],
  });

  test("the stage version takes the forced language: same models, another language, another version (review optional 4)", async () => {
    // A plugin update may move which language a subset forces without moving its models or the
    // analyzer's version, so the language is not implied by the version's other terms.
    const ort = () => ({ dir: "/nowhere", version: "1.31.0" });
    const r = row();
    const none = await run(stageVersionOf(r, ort));
    const en = await run(stageVersionOf(r, ort, "en"));
    const de = await run(stageVersionOf(r, ort, "de"));
    expect(new Set([none, en, de]).size).toBe(3);
    expect(await run(stageVersionOf(r, ort, "en"))).toBe(en);
  });

  test(
    "stage_version_moves_with_effective_recipe",
    async () => {
      const ort = (version: string) => () => ({ dir: "/nowhere", version });
      const base = await run(stageVersionOf(row(), ort("1.31.0")));
      expect(await run(stageVersionOf(row(), ort("1.31.0")))).toBe(base);
      // A model's hash, a default param and the ORT version each move it.
      expect(await run(stageVersionOf(row({ sha: "c".repeat(64) }), ort("1.31.0")))).not.toBe(base);
      expect(await run(stageVersionOf(row({ defaults: { n: 2, probe: { text: "x" } } }), ort("1.31.0")))).not.toBe(base);
      expect(await run(stageVersionOf(row(), ort("1.32.0")))).not.toBe(base);

      // Through the pump: a new ORT re-registers the stage at its new version, and done rows run again.
      let version = "1.31.0";
      const rig = await stageRig({ analyzers: [{ ...STAGE_ANALYZER, models: [MODEL.id] }], models: [MODEL], ready: [MODEL.sha256], files: ["a.wav"], ort: () => version });
      await rig.stages.start();
      const fa = await rig.fp("a.wav");
      const first = await done(rig, fa);
      version = "1.32.0";
      await rig.stages.sync();
      expect(rig.unregistered).toEqual([STAGE]);
      expect(rig.registered.map((s) => s.version)).toEqual([first!.version, expect.not.stringMatching(first!.version)]);
      const second = await eventually(async () => {
        const r = await rig.row(fa);
        return r?.state === "done" && r.version !== first!.version ? r : undefined;
      });
      expect(second.version).toBe(rig.registered[1]!.version);
      expect(jobsOf(rig, fa)).toHaveLength(2);
    },
    T,
  );
});

describe("auto-fetch", () => {
  const withModels = { ...STAGE_ANALYZER, models: [MODEL.id, MODEL_B.id] };

  test(
    "autofetch_at_start_for_default_stage",
    async () => {
      const rig = await stageRig({ analyzers: [withModels], models: [MODEL, MODEL_B] });
      await rig.stages.start();
      // Every model the analyzer names (deviation: no per-language subset, see the plan's As built).
      expect(rig.models.asked).toEqual([{ plugin: ID, ids: [MODEL.id, MODEL_B.id] }]);
      expect(rig.registered).toEqual([]);
      // A stage that is not a default one fetches nothing unasked.
      const quiet = await stageRig({ analyzers: [{ ...withModels, stage: { library: true, default: false, dependsOn: ["pcm16m"] } }], models: [MODEL, MODEL_B] });
      await quiet.stages.start();
      expect(quiet.models.asked).toEqual([]);
      // With fetching switched off, nothing either (the refusal is the manager's).
      const off = await stageRig({ analyzers: [withModels], models: [MODEL, MODEL_B] });
      off.models.autoFetch = false;
      await off.stages.start();
      expect(off.registered).toEqual([]);
    },
    T,
  );

  test(
    "autofetch_on_library_attach_and_plugin_enable",
    async () => {
      const rig = await stageRig({ analyzers: [withModels], models: [MODEL, MODEL_B], noLibrary: true });
      await rig.stages.start();
      // No library runs the stage yet: nothing to fetch for.
      expect(rig.models.asked).toEqual([]);
      await rig.attach(["a.wav"]);
      await eventually(() => rig.models.asked.length === 1);
      // Disabled and enabled again: fetched again.
      rig.setEnabled(false);
      await rig.stages.sync();
      const before = rig.models.asked.length;
      rig.setEnabled(true);
      await eventually(() => rig.models.asked.length > before);
    },
    T,
  );

  test(
    "autofetch_needs_supported_languages",
    async () => {
      // An empty list (Decision 24: nothing passed the gate) fetches nothing.
      const none = await stageRig({ analyzers: [{ ...withModels, appliesTo: { media: ["audio"], languages: [] } }], models: [MODEL, MODEL_B] });
      await none.stages.start();
      expect(none.models.asked).toEqual([]);
      // A listed language, no model listing its own: every model the analyzer names (chosen).
      const en = await stageRig({ analyzers: [withModels], models: [MODEL, MODEL_B] });
      await en.stages.start();
      expect(en.models.asked).toEqual([{ plugin: ID, ids: [MODEL.id, MODEL_B.id] }]);
    },
    T,
  );
});

describe("the model choice (8C Task 29)", () => {
  // The speech package's shape: one model for every language, one for en, one for the others.
  const EN = { ...MODEL_B, id: "asr-en", url: "https://models.example.org/asr-en.onnx", sha256: "c".repeat(64), languages: ["en"] };
  const DE = { ...MODEL_B, languages: ["de"] };
  const analyzer = { ...STAGE_ANALYZER, appliesTo: { media: ["audio", "video"], languages: ["en", "de"] }, models: [MODEL.id, EN.id, DE.id] };
  const params = (j: { params: unknown }) => j.params as { models: Array<{ id: string }>; recipe: { input: { language?: string } } };

  test(
    "en_only_never_fetches_whisper",
    async () => {
      const rig = await stageRig({ analyzers: [analyzer], models: [MODEL, EN, DE], files: ["a.wav"] });
      // Nothing chosen: nothing asked for, no stage.
      rig.models.chosenAll = false;
      await rig.stages.start();
      expect(rig.models.asked).toEqual([]);
      expect(rig.registered).toEqual([]);
      // The en models chosen: only they are asked for, never the other languages' recogniser.
      rig.models.choose(MODEL.sha256, true);
      rig.models.choose(EN.sha256, true);
      await eventually(() => rig.models.asked.length > 0);
      expect(rig.models.asked.flatMap((a) => a.ids).sort()).toEqual([EN.id, MODEL.id]);
      rig.models.land(MODEL.sha256);
      rig.models.land(EN.sha256);
      await eventually(() => rig.stages.registered().length === 1);
      const fa = await rig.fp("a.wav");
      await done(rig, fa);
      const [job] = jobsOf(rig, fa);
      expect(params(job!).models.map((m) => m.id)).toEqual([MODEL.id, EN.id]);
      expect(params(job!).recipe.input.language).toBe("en");
      expect(rig.models.asked.flatMap((a) => a.ids)).not.toContain(DE.id);
    },
    T,
  );

  test(
    "an analyzer offering no language yet never gets a stage, whatever is chosen (review B1)",
    async () => {
      // The bundled speech package's interim shape (Decision 24): `appliesTo.languages: []`.
      const gated = { ...analyzer, appliesTo: { media: ["audio", "video"], languages: [] } };
      const rig = await stageRig({ analyzers: [gated], models: [MODEL, EN, DE], ready: [MODEL.sha256, EN.sha256], files: ["a.wav"] });
      rig.models.chosenAll = false;
      rig.models.choose(MODEL.sha256, true);
      rig.models.choose(EN.sha256, true);
      await rig.stages.start();
      await rig.stages.sync();
      expect(rig.registered).toEqual([]);
      expect(rig.models.asked).toEqual([]);
    },
    T,
  );

  test(
    "stage_registers_when_a_language_is_chosen_and_ready",
    async () => {
      const rig = await stageRig({ analyzers: [analyzer], models: [MODEL, EN, DE] });
      rig.models.chosenAll = false;
      await rig.stages.start();
      // Chosen, not ready: no stage yet.
      rig.models.choose(MODEL.sha256, true);
      rig.models.choose(DE.sha256, true);
      await rig.stages.sync();
      expect(rig.stages.registered()).toEqual([]);
      // Ready: de's stage, forcing de.
      rig.models.land(MODEL.sha256);
      rig.models.land(DE.sha256);
      await eventually(() => rig.stages.registered().length === 1);
      const deVersion = rig.registered.at(-1)!.version;
      expect(rig.stages.stageOf(EN.sha256)).toBeUndefined();
      expect(rig.stages.stageOf(DE.sha256)).toBe(STAGE);
      // en too: re-registered at another version, detecting on the union.
      rig.models.choose(EN.sha256, true);
      rig.models.land(EN.sha256);
      await eventually(() => rig.registered.length === 2);
      expect(rig.registered[1]!.version).not.toBe(deVersion);
      expect(rig.stages.stageOf(EN.sha256)).toBe(STAGE);
      // Unchosen, back to de alone; then nothing chosen of de: no stage at all.
      rig.models.choose(EN.sha256, false);
      await eventually(() => rig.registered.length === 3);
      expect(rig.registered[2]!.version).toBe(deVersion);
      rig.models.choose(DE.sha256, false);
      await eventually(() => rig.stages.registered().length === 0);
    },
    T,
  );
});

describe("disable and removal", () => {
  test(
    "disable_unregisters_stage_and_rows_stay",
    async () => {
      const rig = await stageRig({ files: ["a.wav"] });
      await rig.stages.start();
      const fa = await rig.fp("a.wav");
      const row = await done(rig, fa);
      rig.setEnabled(false);
      await eventually(() => rig.unregistered.includes(STAGE));
      // Its rows are left as they are.
      expect(await rig.row(fa)).toEqual(row);
      expect(rig.stages.registered()).toEqual([]);
    },
    T,
  );

  test(
    "disable_mid_job_spends_no_attempt",
    async () => {
      const rig = await stageRig({ analyzers: [{ ...STAGE_ANALYZER, defaults: holding("released") }], files: ["a.wav"] });
      await rig.stages.start();
      const fa = await rig.fp("a.wav");
      const job = await eventually(() => jobsOf(rig, fa).find((j) => j.state === "running"));
      rig.setEnabled(false);
      const ended = await rig.live.t.wait(job.id, WAIT);
      expect(ended.state).toBe("cancelled");
      // The job caught running is over: the next one need not wait.
      rig.release("released");
      // Back to pending, no attempt spent.
      const pending = await eventually(async () => {
        const r = await rig.row(fa);
        return r?.state === "stale" ? r : undefined;
      });
      expect(pending.attempts).toBe(0);
      // Registered again (at once: no model to wait for), `prioritize` finds it and runs it now.
      rig.setEnabled(true);
      await eventually(() => rig.registered.length === 2);
      await run(rig.live.svc.prioritize(fa, STAGE));
      await done(rig, fa);
    },
    T,
  );

  test(
    "a job that ends PLUGIN_AUTHORITY_RETIRED, PLUGIN_DISABLED or PLUGIN_REVOKED spends no attempt",
    async () => {
      for (const code of ["PLUGIN_AUTHORITY_RETIRED", "PLUGIN_DISABLED", "PLUGIN_REVOKED"]) {
        expect(FREE_CODES.has(code)).toBe(true);
        const fates = itemFates({ state: "failed", error: { code, message: "m", details: {} } } as never, ["fp1"], false);
        expect(fates.get("fp1")).toEqual({ fate: "pending", code });
      }
      // Through the real pump: the first job ends `PLUGIN_AUTHORITY_RETIRED`, the row goes back
      // to pending with no attempt spent, and the next job makes it.
      const rig = await stageRig({ files: ["a.wav"] });
      const fa = await rig.fp("a.wav");
      let calls = 0;
      rig.live.svc.registerStage(testStage("t.retired", { dependsOn: ["pcm16m"], knobs: (): TestStageKnobs => (calls++ === 0 ? { jobError: "PLUGIN_AUTHORITY_RETIRED" } : {}) }));
      const row = await eventually(async () => {
        const stored = await run(rig.live.catalogs.reader.stageRows(rig.lib, { fps: [fa], stage: "t.retired" }));
        return stored.rows.find((r) => r.state === "done");
      });
      expect(row.attempts).toBe(0);
      expect(calls).toBeGreaterThanOrEqual(2);
    },
    T,
  );

  test(
    "reregister_resumes_rows",
    async () => {
      // `b.wav`'s job is caught running at the disable; registered again at another version, it resumes.
      let version = "1.31.0";
      const rig = await stageRig({ analyzers: [{ ...STAGE_ANALYZER, models: [MODEL.id], defaults: holding("released") }], models: [MODEL], ready: [MODEL.sha256], files: ["b.wav"], ort: () => version });
      await rig.stages.start();
      const fb = await rig.fp("b.wav");
      const caught = await eventually(() => jobsOf(rig, fb).find((j) => j.state === "running"));
      rig.setEnabled(false);
      await eventually(async () => (await rig.row(fb))?.state === "stale");
      // Once the job caught running is over (cancelled by the disable, not finished), the resumed
      // one need not wait.
      const ended = await rig.live.t.wait(caught.id, WAIT);
      expect(ended.state).toBe("cancelled");
      rig.release("released");
      version = "1.32.0";
      rig.setEnabled(true);
      await eventually(() => rig.registered.length === 2);
      const r = await eventually(async () => {
        const x = await rig.row(fb);
        return x?.state === "done" ? x : undefined;
      }, 90_000);
      expect(rig.registered[1]!.version).not.toBe(rig.registered[0]!.version);
      expect(r.version).toBe(rig.registered[1]!.version);
    },
    150_000,
  );

  test(
    "model_rm_refused_while_stage_needs_it",
    async () => {
      const rig = await stageRig({ analyzers: [{ ...STAGE_ANALYZER, models: [MODEL.id] }], models: [MODEL], ready: [MODEL.sha256], files: ["a.wav"] });
      await rig.stages.start();
      expect(rig.stages.stageOf(MODEL.sha256)).toBe(STAGE);
      // The real manager asks the stages (its `stageOf`): `MODEL_IN_USE {stage}`.
      const control = (rig.live as unknown as { control: { db: import("node:sqlite").DatabaseSync } }).control;
      const manager = new ModelManager({ db: control.db, store: ModelManager.openStore(rig.serverData, control.db), autoFetch: () => false, stageOf: (sha) => rig.stages.stageOf(sha) });
      manager.register(ID, "registry", [MODEL as never]);
      const refused = await run(Effect.flip(manager.remove([MODEL.id])));
      expect(refused).toMatchObject({ code: "MODEL_IN_USE", details: { stage: STAGE, model: MODEL.id } });
      // Once the stage is unregistered, it can go.
      rig.setEnabled(false);
      await eventually(() => rig.stages.stageOf(MODEL.sha256) === undefined);
      expect(await run(manager.remove([MODEL.id]))).toEqual({ removedModels: [MODEL.id] });
      manager.close();
    },
    T,
  );
});

describe("done by artifact and the catalog", () => {
  test(
    "stage_is_done_by_artifact",
    async () => {
      const rig = await stageRig({ files: ["a.wav"] });
      await rig.stages.start();
      const fa = await rig.fp("a.wav");
      await done(rig, fa, rig.lib);
      expect(jobsOf(rig, fa)).toHaveLength(1);
      // Another library holding the same file: its row is done from the artifact, no job.
      const { copyFileSync, mkdirSync } = await import("node:fs");
      const other = join(rig.root, "..", "other");
      mkdirSync(other, { recursive: true });
      copyFileSync(join(rig.root, "a.wav"), join(other, "a.wav"));
      const lib2 = await rig.attach([], other);
      const r = await done(rig, fa, lib2);
      expect(r!.code).toBe("CACHED");
      expect(jobsOf(rig, fa)).toHaveLength(1);
      // Its catalog has the transcript too.
      await eventually(async () => (await match(rig, lib2, "hello")).length === 1);
    },
    T,
  );

  test(
    "catalog_upsert_and_remove_on_file_gone",
    async () => {
      const rig = await stageRig({ files: ["a.wav", "b.wav"] });
      await rig.stages.start();
      const fa = await rig.fp("a.wav");
      const fb = await rig.fp("b.wav");
      await done(rig, fa);
      await done(rig, fb);
      // The stage's succeeded jobs wrote the transcripts' text (`TRANSCRIPT`: "hello world").
      const hits = await eventually(async () => {
        const h = await match(rig, rig.lib, "world");
        return h.length === 2 ? h : undefined;
      });
      expect(hits.every((h) => h.language === "en" && h.words[0] === 0 && h.words[1] === 2 && h.artifact.startsWith("ar:transcript:"))).toBe(true);
      // `a.wav` goes: its rows go with it.
      rmSync(join(rig.root, "a.wav"));
      await scanLibrary(rig.live.svc, rig.lib, { full: true });
      await eventually(async () => (await match(rig, rig.lib, "world")).length === 1);
    },
    T,
  );
});

describe("the review's fixes", () => {
  test(
    "a stage that is not a default one runs only in a library that names it (B1)",
    async () => {
      const quiet = { ...STAGE_ANALYZER, models: [MODEL.id], stage: { library: true, default: false, dependsOn: ["pcm16m"] } };
      const rig = await stageRig({ analyzers: [quiet], models: [MODEL], ready: [MODEL.sha256], files: ["a.wav"] });
      await rig.stages.start();
      expect(rig.registered.map((s) => s.name)).toEqual([STAGE]);
      expect(rig.registered[0]!.default).toBe(false);
      const fa = await rig.fp("a.wav");
      await eventually(async () => (await run(rig.live.svc.stageStates(fa))).some((r) => r.stage === "pcm16m" && r.state === "done"));
      rig.live.svc.stages.kick(rig.lib);
      await rig.live.svc.stages.idle();
      await new Promise((r) => setTimeout(r, 1000));
      await rig.live.svc.stages.idle();
      // The library names no stages: a non-default one writes no rows and runs no job.
      expect(await rig.row(fa)).toBeUndefined();
      expect(rig.jobs()).toEqual([]);
      // `prioritize` finds no library that runs it.
      expect(await run(Effect.flip(rig.live.svc.prioritize(fa, STAGE)))).toMatchObject({ code: "FILE_NOT_FOUND" });
      // Named: it runs.
      await setLibrary(rig.live.svc, rig.lib, { stages: ["pcm16m", STAGE] }, ACTOR);
      await done(rig, fa);
      expect(jobsOf(rig, fa)).toHaveLength(1);
    },
    T,
  );

  test(
    "a file whose pcm16m entry was evicted does not hold up the others; its feed is made again (B2)",
    async () => {
      // `a.wav`'s first feed is evicted from the media cache once made: its `pcm16m` row says done.
      const evicted = new Set<string>();
      const runs = new Map<string, number>();
      const rig = await stageRig({
        files: ["a.wav", "b.wav", "c.wav"],
        entriesFor: (fp) => (evicted.has(fp) ? [] : [pcmEntry(fp)]),
        pcm16m: (files) => {
          const f = files[0]!;
          const n = (runs.get(f.display) ?? 0) + 1;
          runs.set(f.display, n);
          if (f.display === "a.wav") {
            if (n === 1) evicted.add(f.fp);
            else evicted.delete(f.fp);
          }
          return {};
        },
      });
      await rig.stages.start();
      const [fa, fb, fc] = [await rig.fp("a.wav"), await rig.fp("b.wav"), await rig.fp("c.wav")];
      // The others go on.
      await done(rig, fb);
      await done(rig, fc);
      // `a.wav`'s `pcm16m` row went back to pending, its feed was made again, and it was analyzed.
      await done(rig, fa);
      expect(runs.get("a.wav")).toBe(2);
      expect(jobsOf(rig, fa)).toHaveLength(1);
    },
    T,
  );

  test(
    "a sync keeps the models of the plugin's analyzers that are not stages (optional 1)",
    async () => {
      const unstaged = { ...STAGE_ANALYZER, id: "plain", models: [MODEL_B.id], stage: undefined };
      const rig = await stageRig({ analyzers: [{ ...STAGE_ANALYZER, models: [MODEL.id] }, unstaged], models: [MODEL, MODEL_B], noLibrary: true });
      const control = (rig.live as unknown as { control: { db: import("node:sqlite").DatabaseSync } }).control;
      const manager = new ModelManager({ db: control.db, store: ModelManager.openStore(rig.serverData, control.db), autoFetch: () => false });
      // As `run-wiring.ts` registers the plugin's models: every analyzer's.
      manager.register(ID, "registry", [MODEL, MODEL_B] as never);
      const stages = makeAnalysisStages({
        libraries: { list: () => [], registerStage: () => {}, unregisterStage: () => Effect.void, onFile: () => () => {} },
        indexer: rig.live.catalogs.indexer,
        reader: rig.live.catalogs.reader,
        analyses: { get: () => Effect.succeed(undefined), page: () => Effect.die("unused") } as never,
        rightsOf: (i, g) => rig.host.rightsOf(i, g),
        entriesFor: () => Promise.resolve([]),
        ort: () => ({ dir: "/nowhere", version: "1.31.0" }),
        models: () => manager,
        plugins: { onChange: () => () => {} },
        syncEveryMs: 0,
      });
      await stages.sync();
      stages.close();
      // `MODEL_B` is still the plugin's: asked for, it is missing (fetching is off), not unknown.
      expect(await run(Effect.flip(manager.need(ID, [MODEL_B.id])))).toMatchObject({ code: "MODEL_MISSING" });
      expect(manager.list().find((m) => m.sha256 === MODEL_B.sha256)?.plugins).toEqual([ID]);
      expect(control.db.prepare("SELECT plugin_id FROM model_uses WHERE sha256 = ?").all(MODEL_B.sha256)).toEqual([{ plugin_id: ID }]);
      manager.close();
    },
    T,
  );

  test(
    "one analyzer's invalid stage does not keep the others from registering (optional 2)",
    async () => {
      const deps = Array.from({ length: 17 }, (_, i) => `dep${i}`);
      const bad = { ...STAGE_ANALYZER, id: "bad", stage: { library: true, default: true, dependsOn: deps } };
      const lines: string[] = [];
      const rig = await stageRig({ analyzers: [bad, STAGE_ANALYZER], files: ["a.wav"], log: (m) => lines.push(m) });
      await rig.stages.start();
      expect(rig.stages.registered()).toEqual([STAGE]);
      expect(lines.some((l) => l.includes(stageNameOf(ID, "bad")))).toBe(true);
      await done(rig, await rig.fp("a.wav"));
      // Logged once, not on every sync.
      const before = lines.length;
      await rig.stages.sync();
      expect(lines.length).toBe(before);
    },
    T,
  );
});

describe("the re-check's fixes", () => {
  /** The library's file id of `fp`. */
  const fileIdOf = async (rig: StageRig, fp: string) => {
    const { matches } = await run(rig.live.catalogs.reader.lookup(rig.lib, { fingerprints: [fp] }));
    return matches[0]!.file.id;
  };

  test(
    "a model set the store refuses keeps no other analyzer from registering (O2)",
    async () => {
      const bad = { ...STAGE_ANALYZER, id: "bad", models: [MODEL_B.id] };
      const lines: string[] = [];
      const rig = await stageRig({ analyzers: [bad, STAGE_ANALYZER], models: [MODEL_B], files: ["a.wav"], log: (m) => lines.push(m) });
      // fin-node's `ModelStore.specOf` refuses a bad model ref by throwing.
      rig.models.register = () => {
        throw new Error("specOf: a bad model ref");
      };
      await rig.stages.start();
      expect(rig.stages.registered()).toEqual([STAGE]);
      expect(lines.some((l) => l.includes(stageNameOf(ID, "bad")) && l.includes("bad model ref"))).toBe(true);
      await done(rig, await rig.fp("a.wav"));
    },
    T,
  );

  test(
    "files passed over for a gone feed do not fill the window: a later file is submitted (finding 1)",
    async () => {
      // `a`–`d`'s feeds are evicted every time they are made (a library larger than the media cache).
      const gone = new Set(["a.wav", "b.wav", "c.wav", "d.wav"]);
      const fps = new Map<string, string>();
      const runs = new Map<string, number>();
      const rig = await stageRig({
        files: [...gone],
        entriesFor: (fp) => ([...gone].some((n) => fps.get(n) === fp) ? [] : [pcmEntry(fp)]),
        pcm16m: (files) => {
          const f = files[0]!;
          fps.set(f.display, f.fp);
          runs.set(f.display, (runs.get(f.display) ?? 0) + 1);
          return {};
        },
      });
      await rig.stages.start();
      // Each was seen gone once (its feed made again), and is now passed over for the hour.
      await eventually(() => [...gone].every((n) => (runs.get(n) ?? 0) >= 2));
      await rig.live.svc.stages.idle();
      // A file added now comes after all four in the pending order.
      writeWav(join(rig.root, "e.wav"), 99);
      await scanLibrary(rig.live.svc, rig.lib, { full: true });
      const fe = await rig.fp("e.wav");
      await done(rig, fe);
      expect(rig.jobs().filter((j) => [...gone].some((n) => fps.get(n) === (j.params as { input?: { fingerprint?: string } }).input?.fingerprint))).toEqual([]);
    },
    T,
  );

  test(
    "library.set refuses stages without their dependencies (finding 4)",
    async () => {
      const quiet = { ...STAGE_ANALYZER, stage: { library: true, default: false, dependsOn: ["pcm16m"] } };
      const rig = await stageRig({ analyzers: [quiet], files: ["a.wav"] });
      await rig.stages.start();
      const refused = await setLibrary(rig.live.svc, rig.lib, { stages: [STAGE] }, ACTOR).then(
        () => undefined,
        (e: unknown) => e as { code: string; details: unknown; fix?: string },
      );
      expect(refused).toMatchObject({ code: "INVALID_REQUEST", details: { field: "stages", missing: [{ stage: STAGE, needs: ["pcm16m"] }] } });
      expect(refused!.fix).toContain("pcm16m");
      expect(rig.live.svc.list().find((l) => l.id === rig.lib)!.stages).toEqual([]);
      // With its dependency named, it runs.
      await setLibrary(rig.live.svc, rig.lib, { stages: ["pcm16m", STAGE] }, ACTOR);
      await done(rig, await rig.fp("a.wav"));
    },
    T,
  );

  test(
    "a prioritized file whose feed was evicted keeps its priority (finding 5)",
    async () => {
      // `a.wav`'s analysis holds the library's one background slot until the test releases it;
      // `b.wav`'s feed is evicted once it is made. `b.wav` is added only once `a.wav`'s job runs:
      // with both there at the start, their `pcm16m` jobs run side by side and either analysis
      // could take the slot first, and a hold timed in wall-clock could end before the prioritize
      // on a loaded host. Either way `b.wav` would get a `background` job first (#989).
      const evicted = new Set<string>();
      const runs = new Map<string, number>();
      const rig = await stageRig({
        analyzers: [{ ...STAGE_ANALYZER, defaults: holding("held") }],
        files: ["a.wav"],
        entriesFor: (fp) => (evicted.has(fp) ? [] : [pcmEntry(fp)]),
        pcm16m: (files) => {
          const f = files[0]!;
          const n = (runs.get(f.display) ?? 0) + 1;
          runs.set(f.display, n);
          if (f.display === "b.wav" && n > 1) evicted.delete(f.fp);
          return {};
        },
      });
      await rig.stages.start();
      const fa = await rig.fp("a.wav");
      await eventually(() => jobsOf(rig, fa).find((j) => j.state === "running"));
      writeWav(join(rig.root, "b.wav"), 98);
      await scanLibrary(rig.live.svc, rig.lib, { full: true });
      const fb = await rig.fp("b.wav");
      await eventually(async () => (await run(rig.live.svc.stageStates(fb))).some((r) => r.stage === "pcm16m" && r.state === "done"));
      evicted.add(fb);
      await run(rig.live.svc.prioritize(fb, STAGE));
      // Its feed is made again and it runs at `normal`, while `a.wav`'s job still holds the slot.
      const jb = await eventually(() => jobsOf(rig, fb)[0]);
      expect(jobsOf(rig, fb)).toHaveLength(1);
      expect(jb.priority).toBe("normal");
      expect(runs.get("b.wav")).toBe(2);
      expect(jobsOf(rig, fa)[0]!.state).toBe("running");
      rig.release("held");
    },
    T,
  );

  test(
    "an index cut short between its ops is made whole after a restart (finding 3)",
    async () => {
      const rig = await stageRig({ files: ["a.wav"] });
      await rig.stages.start();
      const fa = await rig.fp("a.wav");
      await done(rig, fa);
      await eventually(async () => (await match(rig, rig.lib, "hello")).length === 1);
      const fileId = await fileIdOf(rig, fa);
      const artifact = (await match(rig, rig.lib, "hello"))[0]!.artifact;
      // A write that stopped after its first op: marked, its rows removed, nothing written yet.
      await run(rig.live.catalogs.indexer.exec(rig.lib, TRANSCRIPTS_EXTENSION, "mark", { fileIds: [fileId], artifact }));
      await run(rig.live.catalogs.indexer.exec(rig.lib, TRANSCRIPTS_EXTENSION, "remove", { fileIds: [fileId] }));
      expect(await match(rig, rig.lib, "hello")).toEqual([]);
      await rig.restart();
      await eventually(async () => (await match(rig, rig.lib, "hello")).length === 1);
      expect(await run(rig.live.catalogs.reader.query(rig.lib, TRANSCRIPTS_EXTENSION, "incomplete", { limit: 10 }))).toEqual([]);
    },
    T,
  );
});

describe("probe held() gate (#1028)", () => {
  type HeldFn = (
    ms: number | undefined,
    release: string | undefined,
    opts?: {
      dir?: URL;
      watchDir?: (dir: URL, opts: { signal: AbortSignal }, listener: () => void) => EventEmitter & { close?: () => void };
    },
  ) => Promise<void>;

  const loadHeld = async (): Promise<HeldFn> => {
    const mod = (await import(new URL("./fixtures/plugins/probe/main.mjs", import.meta.url).href)) as { held: HeldFn };
    return mod.held;
  };

  const withTmpDir = async (f: (dir: string, dirUrl: URL) => Promise<void>) => {
    const dir = mkdtempSync(join(tmpdir(), "fin-probe-held-"));
    try {
      await f(dir, pathToFileURL(`${dir}/`));
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  };

  test("returns at once when the release marker already exists without arming fs.watch", async () => {
    const held = await loadHeld();
    await withTmpDir(async (dir, dirUrl) => {
      writeFileSync(join(dir, "released"), "");
      let watchCalls = 0;
      await held(undefined, "released", {
        dir: dirUrl,
        watchDir: () => {
          watchCalls++;
          throw Object.assign(new Error("ENOSPC"), { code: "ENOSPC" });
        },
      });
      expect(watchCalls).toBe(0);
    });
  });

  test("catches a release marker written while arming the watcher and closes it", async () => {
    const held = await loadHeld();
    await withTmpDir(async (dir, dirUrl) => {
      let closed = 0;
      await held(undefined, "released", {
        dir: dirUrl,
        watchDir: () => {
          writeFileSync(join(dir, "released"), "");
          return Object.assign(new EventEmitter(), { close: () => closed++ });
        },
      });
      expect(closed).toBe(1);
    });
  });

  test("falls back and opens when watcher setup throws ENOSPC", async () => {
    const held = await loadHeld();
    await withTmpDir(async (dir, dirUrl) => {
      let opened = false;
      const gate = held(undefined, "released", {
        dir: dirUrl,
        watchDir: () => {
          throw Object.assign(new Error("ENOSPC"), { code: "ENOSPC" });
        },
      }).then(() => {
        opened = true;
      });
      await new Promise<void>((r) => setImmediate(r));
      expect(opened).toBe(false);
      writeFileSync(join(dir, "released"), "");
      await gate;
      expect(opened).toBe(true);
    });
  });

  test("falls back, cleans up, and opens when the watcher emits an error later", async () => {
    const held = await loadHeld();
    await withTmpDir(async (dir, dirUrl) => {
      let closed = 0;
      let watcher: (EventEmitter & { close: () => void }) | undefined;
      let opened = false;
      const gate = held(undefined, "released", {
        dir: dirUrl,
        watchDir: () => {
          watcher = Object.assign(new EventEmitter(), { close: () => closed++ });
          return watcher;
        },
      }).then(() => {
        opened = true;
      });
      expect(watcher).toBeDefined();
      watcher!.emit("error", Object.assign(new Error("ENOSPC"), { code: "ENOSPC" }));
      expect(closed).toBe(1);
      await new Promise<void>((r) => setImmediate(r));
      expect(opened).toBe(false);
      writeFileSync(join(dir, "released"), "");
      await gate;
      expect(opened).toBe(true);
    });
  });
});
