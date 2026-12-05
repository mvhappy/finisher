// The `plugin.analyze` v1 kind (8C Task 15, Decisions 12-14): a cold, batch-of-one plugin job
// whose params fin-node validates (`AnalyzeRun`), whose answer (`AnalyzeResult`) is checked and
// whose artifact is committed from this job's `out/` after the process exited (the analysis
// cache's checked copy), never retried when the output is refused. A plugin whose manifest
// declares `models` gets each model folder and the host's ONNX Runtime read-only (`model:<id>`,
// `runtime:onnxruntime`); one without gets neither. The 8B probe serves the jobs.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { analysisArtifactRef, blake3Hex } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { makeKindRegistry } from "../src/jobs/kinds.ts";
import { ANALYZE_KIND, analyzeKind, analyzeSubmit } from "../src/jobs/kinds/analyze.ts";
import { registerPluginFamily } from "../src/plugins/host/family.ts";
import { setAnalyzerOffer, setAnalyzerSource } from "../src/analysis/choose.ts";
import { kindRefused } from "../src/customise/offered.ts";
import { ANALYZER, closeColdRigs, coldRig, GRANTS, ID, MODEL, PERSON, SHA_A, SYSTEM, TRANSCRIPT, VERSION, writes } from "./support/plugin-cold-rig.ts";
import { pluginConfined } from "./support/plugin-tmp.ts";

afterEach(closeColdRigs);

const LONG = 60_000;
const errorOf = (j: { error?: { code: string; details?: unknown } | undefined }) => j.error;

describe("plugin.analyze v1", () => {
  test("analyze_never_rpc_submittable", async () => {
    const rig = await coldRig();
    const kind = analyzeKind({ serverData: rig.serverData, host: rig.host, tables: rig.tables, analyses: () => undefined, ort: () => finError("PLUGIN_RUNTIME_UNAVAILABLE", "none", {}), modelDirs: () => Effect.succeed([]), chosen: () => true });
    expect(kind.kind).toBe(ANALYZE_KIND);
    expect(kind.rpc).toBeUndefined();
    // A plugin family's kind can never opt in (the registry refuses it): `jobs.submit` answers
    // `JOB_KIND_UNKNOWN` for it, as for any kind that did not.
    const r = makeKindRegistry();
    registerPluginFamily(r, { serverData: rig.serverData, installed: () => undefined });
    expect(() => r.registerKind({ ...kind, rpc: true, paramsReach: () => [], branchFields: [] })).toThrow(/cannot be submitted by RPC/);
  });

  test("analyze_params_validated", async () => {
    const rig = await coldRig();
    const { artifact: _a, ...noArtifact } = rig.run(writes());
    const refused = await Effect.runPromise(Effect.flip(rig.engine.submit(PERSON, { kind: ANALYZE_KIND, params: noArtifact, via: { plugin: `${ID}@${VERSION}` }, rights: rig.rightsOf(PERSON) })));
    expect(refused.code).toBe("JOB_PARAMS_INVALID");
    const extra = await Effect.runPromise(Effect.flip(rig.engine.submit(PERSON, { kind: ANALYZE_KIND, params: { ...rig.run(writes()), memoryMiB: 99 }, via: { plugin: `${ID}@${VERSION}` }, rights: rig.rightsOf(PERSON) })));
    expect(extra.code).toBe("JOB_PARAMS_INVALID");
    // An artifact id its recipe does not make, an analyzer the manifest does not name: refused
    // before the process starts (a plugin's own `job.submit` builds these params, Task 16).
    const wrongRef = await rig.wait((await rig.submit(ANALYZE_KIND, { ...rig.run(writes()), artifact: rig.run(writes(), { n: 2 }).artifact })).id);
    expect(errorOf(wrongRef)?.code).toBe("JOB_PARAMS_INVALID");
    const noAnalyzer = await rig.wait((await rig.submit(ANALYZE_KIND, { ...rig.run(writes()), analyzer: "nope" })).id);
    expect(errorOf(noAnalyzer)?.code).toBe("ANALYZER_NOT_FOUND");
    // A recipe that is not this run's (review blocker): another analyzer or version, input,
    // params or models, each with the artifact id that recipe makes, is refused.
    const run = rig.run(writes());
    const remade = (r: typeof run.recipe) => ({ ...run, recipe: r, artifact: analysisArtifactRef(r, "transcript") });
    const spec = run.recipe.spec;
    for (const forged of [
      remade({ ...run.recipe, spec: { ...spec, analyzer: "speech" } }),
      remade({ ...run.recipe, spec: { ...spec, analyzerVersion: "9.9.9" } }),
      remade({ ...run.recipe, spec: { ...spec, params: { n: 99 } } }),
      remade({ ...run.recipe, spec: { ...spec, models: [SHA_A] } }),
      remade({ ...run.recipe, input: { ...run.recipe.input, fingerprint: "fp-other" } }),
    ]) {
      const j = await rig.wait((await rig.submit(ANALYZE_KIND, forged)).id);
      expect(errorOf(j), JSON.stringify(forged.recipe)).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "recipe" } });
    }
  });

  test("a recipe names its analyzer qualified by the job's plugin (17-run, owner decision 2026-11-27)", async () => {
    const rig = await coldRig();
    const run = rig.run(writes());
    // Another plugin's analyzer of the same local id, or the bare local id: never this job's recipe,
    // so no plugin's run or submit can make another plugin's artifact id.
    for (const analyzer of ["transcribe", "@other/plugin:transcribe", `${ID}@${VERSION}:transcribe`, `${ID}:other`]) {
      const recipe = { ...run.recipe, spec: { ...run.recipe.spec, analyzer } };
      const j = await rig.wait((await rig.submit(ANALYZE_KIND, { ...run, recipe, artifact: analysisArtifactRef(recipe, "transcript") })).id);
      expect(errorOf(j), analyzer).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "recipe" } });
    }
    expect(run.recipe.spec.analyzer).toBe(`${ID}:transcribe`);
    const ok = await rig.wait((await rig.submit(ANALYZE_KIND, run)).id);
    expect(ok.state, JSON.stringify(ok.error)).toBe("succeeded");
  });

  test("a recipe whose language is not the run's input is refused (17-run, owner decision 2026-11-27)", async () => {
    const rig = await coldRig();
    const run = rig.run(writes());
    const withLanguage = (recipeLanguage: string | undefined, inputLanguage: string | undefined) => {
      const recipe = { ...run.recipe, input: { ...run.recipe.input, ...(recipeLanguage === undefined ? {} : { language: recipeLanguage }) } };
      return { ...run, recipe, artifact: analysisArtifactRef(recipe, "transcript"), input: { ...run.input, ...(inputLanguage === undefined ? {} : { language: inputLanguage }) } };
    };
    for (const [r, i] of [["de", undefined], [undefined, "de"], ["de", "uk"]] as const) {
      const j = await rig.wait((await rig.submit(ANALYZE_KIND, withLanguage(r, i))).id);
      expect(errorOf(j), `${r} ${i}`).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "recipe" } });
    }
    const ok = await rig.wait((await rig.submit(ANALYZE_KIND, withLanguage("de", "de"))).id);
    expect(ok.state, JSON.stringify(ok.error)).toBe("succeeded");
  });

  test("forbidden_after_queued_never_starts: the offer is asked again at prepare (8I Task 11c review B2)", async () => {
    const rig = await coldRig();
    const P = "01project0000000000000000a";
    const asked: Array<string | undefined> = [];
    const undo = setAnalyzerOffer((projectId) => Effect.sync(() => (asked.push(projectId), (id: string) => kindRefused(projectId, id, "analyzers"))));
    try {
      const run = rig.run(writes());
      const refused = await rig.wait((await rig.submit(ANALYZE_KIND, run, { project: P })).id);
      expect(errorOf(refused)).toMatchObject({ code: "PLUGIN_NOT_ENABLED_FOR_PROJECT", details: { plugin: ID, projectId: P, by: "managed", kind: "analyzers" } });
      expect(asked).toContain(P);
      // A library file's job (no project) asks the server-wide offer.
      const lib = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run(writes(), { n: 3 }))).id);
      expect(errorOf(lib)).toMatchObject({ code: "PLUGIN_NOT_ENABLED_FOR_PROJECT", details: { plugin: ID, by: "managed", kind: "analyzers" } });
      expect(asked).toContain(undefined);
    } finally {
      undo();
    }
    const ok = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run(writes()), { project: P })).id);
    expect(ok.state, JSON.stringify(ok.error)).toBe("succeeded");
  });

  test("a well-formed answer is committed to the cache, serving the job's project", async () => {
    const rig = await coldRig();
    const run = rig.run(writes());
    const job = await rig.wait((await rig.submit(ANALYZE_KIND, run, { project: "01project0000000000000000a" })).id);
    expect(job.state, JSON.stringify(job.error)).toBe("succeeded");
    expect(job.result).toMatchObject({ artifact: run.artifact, existed: false });
    expect(await rig.cache.get(run.artifact, "01project0000000000000000a")).toMatchObject({ artifact: run.artifact });
    expect(readFileSync(rig.cache.fileOf(run.artifact)!, "utf8")).toBe(TRANSCRIPT);
  });

  test("output_name_is_plain_and_job_local", async () => {
    const rig = await coldRig();
    const sibling = (await rig.wait((await rig.submit(ANALYZE_KIND, rig.run(writes(), { n: 9 }))).id)).id;
    const cases: Array<Record<string, unknown>> = [
      { file: join(rig.serverData, "jobs", sibling, "out", "artifact.json"), writeAs: "artifact.json" },
      { file: "../artifact.json", writeAs: "artifact.json" },
      { file: `../../${sibling}/out/artifact.json`, writeAs: "artifact.json" },
      { file: "con.json", writeAs: "artifact.json" },
      { file: "Artifact.json", writeAs: "artifact.json" },
      // A second artifact the analyzer does not declare (exactly one of its kind in 8C).
      { extra: [{ kind: "transcript", file: "two.json", bytes: 2, contentBlake3: blake3Hex(Buffer.from("{}")) }] },
    ];
    for (const [i, c] of cases.entries()) {
      const job = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run(writes(TRANSCRIPT, c), { n: 100 + i }), { priority: "normal" })).id);
      expect(errorOf(job), JSON.stringify(c)).toMatchObject({ code: "PLUGIN_OUTPUT_INVALID", details: { reason: "schema" } });
      expect(job.attempts, JSON.stringify(c)).toBe(1);
      expect(JSON.stringify(job.error)).not.toContain(rig.serverData);
    }
  });

  test("output_copied_after_exit_and_validated", async () => {
    const rig = await coldRig();
    // Declares B, writes A, answers, then writes B before it exits: the host reads the file only
    // once the process is gone, so it sees B and commits it.
    const b = TRANSCRIPT.replace("hello", "jello");
    const lateRun = rig.run({ text: TRANSCRIPT, blake3: blake3Hex(Buffer.from(b)), rewrite: b }, { n: 2 });
    const late = await rig.wait((await rig.submit(ANALYZE_KIND, lateRun)).id);
    expect(late.state, JSON.stringify(late.error)).toBe("succeeded");
    expect(readFileSync(rig.cache.fileOf(lateRun.artifact)!, "utf8")).toBe(b);
    // Declares A, then rewrites B of the same size after answering: the copy is B, refused.
    const swappedRun = rig.run(writes(TRANSCRIPT, { rewrite: b }), { n: 3 });
    const swapped = await rig.wait((await rig.submit(ANALYZE_KIND, swappedRun, { priority: "normal" })).id);
    expect(errorOf(swapped)?.code).toBe("PLUGIN_OUTPUT_INVALID");
    expect(swapped.attempts).toBe(1);
    expect(await rig.cache.get(swappedRun.artifact)).toBeNull();
  });

  test("invalid_output_is_plugin_output_invalid_not_retried", async () => {
    const rig = await coldRig();
    const bad = JSON.stringify({ language: "en", words: [{ text: "x" }] });
    const job = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run(writes(bad)), { priority: "normal" })).id);
    expect(errorOf(job)).toMatchObject({ code: "PLUGIN_OUTPUT_INVALID", details: { reason: "schema" } });
    expect(job.attempts).toBe(1);
    // A size it did not write, and a kind it does not declare.
    const size = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run(writes(TRANSCRIPT, { bytes: 3 }), { n: 4 }), { priority: "normal" })).id);
    expect(errorOf(size)).toMatchObject({ code: "PLUGIN_OUTPUT_INVALID", details: { reason: "size" } });
    const kind = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run(writes(TRANSCRIPT, { kind: "@acme/vision:faces" }), { n: 5 }), { priority: "normal" })).id);
    expect(errorOf(kind)).toMatchObject({ code: "PLUGIN_OUTPUT_INVALID", details: { reason: "schema" } });
    for (const j of [size, kind]) expect(j.attempts).toBe(1);
  });

  test("models_and_ort_granted_read_only and context_has_onnx_only_with_models", async () => {
    const rig = await coldRig({ manifest: { models: [MODEL], contributes: { analyzers: [{ ...ANALYZER, models: ["vad"] }] } } });
    mkdirSync(rig.modelDir(SHA_A), { recursive: true });
    writeFileSync(join(rig.modelDir(SHA_A), "vad.onnx"), "onnx");
    const models = [{ id: "vad", sha256: SHA_A, files: ["vad.onnx"] }];
    const probe = {
      observe: true,
      read: [{ handle: "model:vad", path: "vad.onnx" }, { handle: "runtime:onnxruntime", path: "libonnxruntime.so" }],
      write: [{ handle: "model:vad", path: "planted" }, { handle: "runtime:onnxruntime", path: "planted" }],
      ...writes(),
    };
    const job = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run(probe, { models }))).id);
    expect(job.state, JSON.stringify(job.error)).toBe("succeeded");
    const seen = rig.observed(job);
    expect(seen.handles).toMatchObject({ "model:vad": { kind: "dir", access: "read" }, "runtime:onnxruntime": { kind: "dir", access: "read" } });
    expect(seen.runtimes).toEqual({ onnxruntime: { version: "1.31.0" } });
    const roots = seen.roots as Record<string, string>;
    expect(roots.FIN_PLUGIN_ROOT_MODEL_766164).toBe(rig.modelDir(SHA_A));
    expect(roots.FIN_PLUGIN_ROOT_RUNTIME_6F6E6E7872756E74696D65).toBe(rig.ortDir);
    expect(seen.reads).toEqual({ "model:vad/vad.onnx": "ok", "runtime:onnxruntime/libonnxruntime.so": "ok" });
    if (pluginConfined()) for (const r of Object.values(seen.writes as Record<string, string>)) expect(r).not.toBe("ok");
    // Without `models` in its manifest: no model, no runtime.
    const plain = await coldRig();
    const j2 = await plain.wait((await plain.submit(ANALYZE_KIND, plain.run({ observe: true, ...writes() }))).id);
    expect(j2.state, JSON.stringify(j2.error)).toBe("succeeded");
    const s2 = plain.observed(j2);
    expect(Object.keys(s2.handles as object).sort()).toEqual(["in", "out", "pkg", "tmp"]);
    expect(s2.runtimes ?? {}).toEqual({});
    expect(Object.keys(s2.roots as object).filter((k) => /MODEL|RUNTIME/.test(k))).toEqual([]);
  });

  test("a plugin with models and no runtime, or a model not ready, never starts", async () => {
    const manifest = { models: [MODEL], contributes: { analyzers: [{ ...ANALYZER, models: ["vad"] }] } };
    const models = [{ id: "vad", sha256: SHA_A, files: ["vad.onnx"] }];
    const noOrt = await coldRig({ manifest, analyze: { ort: () => finError("PLUGIN_RUNTIME_UNAVAILABLE", "no ONNX Runtime", { runtime: "onnxruntime", reason: "notBundled" }) } });
    mkdirSync(noOrt.modelDir(SHA_A), { recursive: true });
    const a = await noOrt.wait((await noOrt.submit(ANALYZE_KIND, noOrt.run(writes(), { models }), { priority: "normal" })).id);
    expect(errorOf(a)).toMatchObject({ code: "PLUGIN_RUNTIME_UNAVAILABLE", details: { runtime: "onnxruntime" } });
    expect(a.attempts).toBe(1);
    const notReady = await coldRig({ manifest });
    const b = await notReady.wait((await notReady.submit(ANALYZE_KIND, notReady.run(writes(), { models }), { priority: "normal" })).id);
    expect(errorOf(b)?.code).toBe("MODEL_MISSING");
    // A model the manifest does not name is the caller's mistake.
    const c = await notReady.wait((await notReady.submit(ANALYZE_KIND, notReady.run(writes(), { models: [{ id: "other", sha256: SHA_A, files: [] }] }))).id);
    expect(errorOf(c)?.code).toBe("JOB_PARAMS_INVALID");
  });

  test("prepare_refuses_model_outside_subset (8C Task 29)", async () => {
    // Three models: one for every language, one for en, one for de (the speech package's shape).
    const ref = (id: string, c: string, languages?: string[]) => ({ ...MODEL, id, url: `https://models.example.org/${id}.onnx`, sha256: c.repeat(64), ...(languages === undefined ? {} : { languages }) });
    const vad = ref("vad", "a");
    const en = ref("asr-en", "b", ["en"]);
    const de = ref("asr-de", "c", ["de"]);
    const manifest = { models: [vad, en, de], contributes: { analyzers: [{ ...ANALYZER, appliesTo: { ...ANALYZER.appliesTo, languages: ["en", "de"] }, models: ["vad", "asr-en", "asr-de"] }] } };
    const chosen = new Set([vad.sha256, en.sha256, de.sha256]);
    const rig = await coldRig({ manifest, analyze: { chosen: (_p, sha) => chosen.has(sha) } });
    for (const m of [vad, en, de]) mkdirSync(rig.modelDir(m.sha256), { recursive: true });
    const path = (m: { id: string; sha256: string }) => ({ id: m.id, sha256: m.sha256, files: [`${m.id}.onnx`] });
    const ended = async (models: ReturnType<typeof path>[], language?: string) =>
      rig.wait((await rig.submit(ANALYZE_KIND, rig.run(writes(), { models, ...(language === undefined ? {} : { language }) }), { priority: "normal" })).id);
    // en's subset runs; every model for en, or de's recogniser in an en run, is refused.
    expect((await ended([vad, en].map(path), "en")).state).toBe("succeeded");
    for (const models of [[vad, en, de], [vad, de], [vad]]) {
      const j = await ended(models.map(path), "en");
      expect(errorOf(j)).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "models" } });
      expect(j.attempts).toBe(1);
    }
    // A detecting run: the union of two languages' models, never one language's alone.
    expect((await ended([vad, en, de].map(path))).state).toBe("succeeded");
    expect(errorOf(await ended([vad, en].map(path)))).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "models" } });
    // Unchosen since the submit: not used, the picker named.
    chosen.delete(en.sha256);
    const j = await ended([vad, en].map(path), "en");
    expect(errorOf(j)).toMatchObject({ code: "MODEL_MISSING", details: { models: ["asr-en"] } });
  });

  test("a detected language whose models the job lacks is ANALYSIS_LANGUAGE_NOT_CHOSEN (8C Task 29)", async () => {
    const ref = (id: string, c: string, languages?: string[]) => ({ ...MODEL, id, url: `https://models.example.org/${id}.onnx`, sha256: c.repeat(64), ...(languages === undefined ? {} : { languages }) });
    const vad = ref("vad", "a");
    const en = ref("asr-en", "b", ["en"]);
    const asr = ref("asr", "c", ["de", "uk"]);
    const manifest = { models: [vad, en, asr], contributes: { analyzers: [{ ...ANALYZER, appliesTo: { ...ANALYZER.appliesTo, languages: ["en", "de", "uk"] }, models: ["vad", "asr-en", "asr"] }] } };
    const rig = await coldRig({ manifest });
    for (const m of [vad, asr]) mkdirSync(rig.modelDir(m.sha256), { recursive: true });
    const models = [vad, asr].map((m) => ({ id: m.id, sha256: m.sha256, files: [`${m.id}.onnx`] }));
    // The analyzer heard en and asks for the en recogniser the job was not given.
    const fail = { code: "ANALYSIS_FAILED", message: "the job names no model asr-en", details: { stage: "model", reason: "missing", model: "asr-en" } };
    const j = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run({ ...writes(), fail }, { models }), { priority: "normal" })).id);
    expect(errorOf(j)).toMatchObject({ code: "ANALYSIS_LANGUAGE_NOT_CHOSEN", details: { detected: ["en"], available: ["de", "uk"], model: "asr-en" } });
    expect(j.attempts).toBe(1);
    // Any other analyzer failure stays the plugin's (`PLUGIN_COMMAND_FAILED`, sp8b).
    const other = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run({ ...writes(), fail: { ...fail, details: { stage: "asr" } } }, { models, n: 2 }), { priority: "normal" })).id);
    expect(errorOf(other)?.code).toBe("PLUGIN_COMMAND_FAILED");
  });

  test("prepare reads the analyzer's languages as the run does: none offered refuses, the analyzer source's widening runs (8C Task 29 review B1)", async () => {
    const vad = { ...MODEL, purpose: "m" };
    const gated = { ...ANALYZER, appliesTo: { ...ANALYZER.appliesTo, languages: [] }, models: ["vad"] };
    const rig = await coldRig({ manifest: { models: [vad], contributes: { analyzers: [gated] } } });
    mkdirSync(rig.modelDir(SHA_A), { recursive: true });
    const models = [{ id: "vad", sha256: SHA_A, files: ["vad.onnx"] }];
    const refused = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run(writes(), { models, language: "en" }), { priority: "normal" })).id);
    expect(errorOf(refused)).toMatchObject({ code: "ANALYSIS_LANGUAGE_UNSUPPORTED", details: { language: "en", supported: [] }, fix: "no language passes this analyzer's quality gate yet" });
    // The analyzer source offering en (as a test-hooks build's FIN_TEST_SPEECH_LANGUAGES does): it runs.
    const row = { id: `${ID}:transcribe`, plugin: { id: ID, version: VERSION, source: "registry", bundled: true }, grants: GRANTS, contribution: { ...gated, appliesTo: { ...gated.appliesTo, languages: ["en"] } } as never, models: [vad as never] };
    const undo = setAnalyzerSource(() => [row]);
    try {
      const ran = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run(writes(), { models, language: "en", n: 2 }), { priority: "normal" })).id);
      expect(ran.state, JSON.stringify(ran.error)).toBe("succeeded");
    } finally {
      undo();
    }
  });

  test("dedupe_by_artifact_id", async () => {
    const rig = await coldRig();
    const run = rig.run(writes(TRANSCRIPT, { sleepMs: 500 }));
    const [a, b] = [await rig.submit(ANALYZE_KIND, run), await rig.submit(ANALYZE_KIND, run)];
    expect(b.id).toBe(a.id);
    const other = await rig.submit(ANALYZE_KIND, rig.run(writes(TRANSCRIPT, { sleepMs: 500 }), { n: 7 }));
    expect(other.id).not.toBe(a.id);
    for (const id of [a.id, other.id]) expect((await rig.wait(id)).state).toBe("succeeded");
  });

  test("the job's memory is its analyzer's declared memoryMiB", async () => {
    const rig = await coldRig();
    const kind = analyzeKind({ serverData: rig.serverData, host: rig.host, tables: rig.tables, analyses: () => undefined, ort: () => finError("PLUGIN_RUNTIME_UNAVAILABLE", "none", {}), modelDirs: () => Effect.succeed([]), chosen: () => true });
    const job = { via: { plugin: `${ID}@${VERSION}` } } as never;
    const memory = kind.memory as (p: unknown, j: unknown) => unknown;
    expect(memory(rig.run({}), job)).toEqual({ fixedMiB: 3072 });
  });

  test(
    "crash_restarts_once_then_fails_plugin_crashed",
    async () => {
      const rig = await coldRig();
      const job = await rig.wait((await rig.submit(ANALYZE_KIND, rig.run({ crash: true }), { priority: "normal" })).id, LONG);
      expect(job.state).toBe("failed");
      expect(errorOf(job)?.code).toBe("PLUGIN_CRASHED");
      expect(job.attempts).toBe(2);
    },
    LONG,
  );

  test(
    "crash_counts_toward_crash_loop",
    async () => {
      const rig = await coldRig();
      const ids = [];
      for (const n of [1, 2, 3]) ids.push((await rig.submit(ANALYZE_KIND, rig.run({ crash: true }, { n }), { priority: "normal" })).id);
      for (const id of ids) expect(errorOf(await rig.wait(id, LONG))).toMatchObject({ code: "PLUGIN_CRASHED" });
      expect(rig.tables.installedFull(ID)?.state).toBe("crashLoop");
    },
    LONG * 2,
  );

  test("stage_owner_is_system_with_plugin_grants", async () => {
    const rig = await coldRig();
    const spec = analyzeSubmit(rig.host, { owner: SYSTEM, plugin: { id: ID, version: VERSION, grants: GRANTS }, run: rig.run(writes()), priority: "background" });
    const v = await Effect.runPromise(rig.engine.submit(SYSTEM, spec));
    const job = await rig.wait(v.id);
    expect(job.state, JSON.stringify(job.error)).toBe("succeeded");
    expect(job.owner).toEqual(SYSTEM);
    expect(job.priority).toBe("background");
    expect(job.rights).toMatchObject({ principal: SYSTEM, class: "system", grants: GRANTS, scopes: expect.arrayContaining(["project.read", "library.read"]) });
    expect((job.rights as { scopes: string[] }).scopes).toHaveLength(2);
  });

  test("server_ts_under_limit", () => {
    const main = readFileSync(fileURLToPath(new URL("../src/server.ts", import.meta.url)), "utf8");
    expect(main.split("\n").length).toBeLessThanOrEqual(600);
  });
});
