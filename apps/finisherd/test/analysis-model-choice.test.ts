// The model choice's selection (plan 8C Task 29; owner decisions 2026-11-28): for a run's
// language, the analyzer's models that serve it, all chosen; with no language, the one language
// whose models are all chosen and ready is forced, two or more detect on the union of their
// models, and no model listing languages runs on all of them. The recipe's models are that
// subset; `prepare` and `job.submit` refuse any other; a detected language outside the chosen
// ones is a typed error, not the plugin's failure.
import type { FinError } from "@finisher/contracts";
import type { ModelRef } from "@finisher/core-types";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import type { AnalyzerRow } from "../src/analysis/choose.ts";
import { detectedLanguageError, type ModelChoiceView, PICKER_FIX, selectModels, serves, stageSelection, subsetRefusal } from "../src/analysis/model-choice.ts";
import { pickAnalyzer } from "../src/analysis/choose.ts";
import { feedOf, recipeOf } from "../src/analysis/recipe.ts";

const ref = (id: string, c: string, languages?: string[]): ModelRef =>
  ({ id, url: `https://models.example.org/${id}.onnx`, sha256: c.repeat(64), bytes: 10, license: "MIT", purpose: "m", ...(languages === undefined ? {} : { languages }) }) as ModelRef;

const VAD = ref("vad", "a");
const ASR_EN = ref("asr-en", "b", ["en"]);
const ASR = ref("asr", "c", ["de", "uk"]);
const ALIGN = ref("align", "d");

/** `languages: null`: the analyzer lists none (it covers any language). */
function rowOf(models: ModelRef[], languages: string[] | null = ["en", "de", "uk"]): AnalyzerRow {
  return {
    id: "@acme/speech:speech",
    plugin: { id: "@acme/speech", version: "1.0.0", source: "registry", bundled: false },
    grants: [],
    contribution: { id: "speech", version: "1.0.0", artifact: "transcript", kv: 1, inputs: { type: "audio", rate: 16000, channels: 1 }, params: { type: "object" }, appliesTo: { ...(languages === null ? {} : { languages }), media: ["audio"] }, resources: { memoryMiB: 1024, threads: 1 }, models: models.map((m) => m.id) } as never,
    models,
  };
}
const ROW = rowOf([VAD, ASR_EN, ASR, ALIGN]);

/** Chosen (and ready, unless listed in `notReady`) by SHA-256. */
const view = (chosen: ModelRef[], notReady: ModelRef[] = []): ModelChoiceView => ({
  chosen: (_plugin, sha) => chosen.some((m) => m.sha256 === sha),
  ready: (sha) => !notReady.some((m) => m.sha256 === sha),
});
const ALL = view([VAD, ASR_EN, ASR, ALIGN]);
const EN_ONLY = view([VAD, ASR_EN, ALIGN]);

const ids = (r: ReturnType<typeof selectModels>) => {
  if ("code" in r) throw new Error(JSON.stringify(r));
  return r.row.models.map((m) => m.id);
};

describe("the model choice", () => {
  test("recipe_models_are_the_language_subset", async () => {
    expect(ids(selectModels(ROW, "en", ALL))).toEqual(["vad", "asr-en", "align"]);
    expect(ids(selectModels(ROW, "de", ALL))).toEqual(["vad", "asr", "align"]);
    const recipe = (language: string) => {
      const got = selectModels(ROW, language, ALL);
      if ("code" in got) throw new Error(got.code);
      return Effect.runPromise(recipeOf({ row: got.row, params: {}, fingerprint: `fp2:${"1".repeat(64)}`, language, feed: feedOf("ffmpeg-7"), runtime: { ort: "1.31.0", provider: "cpu" } }));
    };
    const en = await recipe("en");
    const de = await recipe("de");
    expect(en.recipe.spec.models).toEqual([VAD.sha256, ASR_EN.sha256, ALIGN.sha256].sort());
    expect(de.recipe.spec.models).toEqual([VAD.sha256, ASR.sha256, ALIGN.sha256].sort());
    // Two languages' recipes differ by their models too.
    expect(en.artifact).not.toBe(de.artifact);
  });

  test("missing_choice_is_model_missing_with_picker_fix", () => {
    // A forced language: its models, each chosen; else the unchosen ones, and the picker.
    const e = selectModels(ROW, "en", view([VAD, ALIGN])) as FinError;
    expect(e.code).toBe("MODEL_MISSING");
    expect(e.details).toEqual({ models: ["asr-en"] });
    expect(e.fix).toBe(PICKER_FIX);
    expect(PICKER_FIX).toContain("models picker");
    expect(PICKER_FIX).toContain("finisherd models choose");
    expect(PICKER_FIX).not.toContain("fin models choose");
    // Nothing chosen and no language: every unchosen model, the same fix.
    const none = selectModels(ROW, undefined, view([])) as FinError;
    expect(none.code).toBe("MODEL_MISSING");
    expect(none.details).toEqual({ models: ["vad", "asr-en", "asr", "align"] });
    expect(none.fix).toBe(PICKER_FIX);
  });

  test("en_only_never_fetches_whisper: an en-only choice runs en on its own models", () => {
    const got = selectModels(ROW, "en", EN_ONLY);
    expect(ids(got)).toEqual(["vad", "asr-en", "align"]);
    // Asked for de, the unchosen recogniser is named, and nothing else.
    expect((selectModels(ROW, "de", EN_ONLY) as FinError).details).toEqual({ models: ["asr"] });
  });

  test("detect, one available language: forced, as a forced run", () => {
    const got = selectModels(ROW, undefined, EN_ONLY);
    if ("code" in got) throw new Error(got.code);
    expect(got.language).toBe("en");
    expect(got.row.models.map((m) => m.id)).toEqual(["vad", "asr-en", "align"]);
    // A language counts as available when its models are chosen and ready: de's recogniser still
    // downloading leaves en alone available.
    const downloading = selectModels(ROW, undefined, view([VAD, ASR_EN, ASR, ALIGN], [ASR]));
    expect("code" in downloading ? downloading : downloading.language).toBe("en");
    // Chosen, none ready yet: the chosen language, so its download is waited for.
    const fetching = selectModels(ROW, undefined, view([VAD, ASR, ALIGN], [VAD, ASR, ALIGN]));
    if ("code" in fetching) throw new Error(fetching.code);
    expect(fetching.language).toBeUndefined();
    expect(fetching.row.models.map((m) => m.id)).toEqual(["vad", "asr", "align"]);
  });

  test("detect, two or more available: the union, no language", () => {
    const got = selectModels(ROW, undefined, ALL);
    if ("code" in got) throw new Error(got.code);
    expect(got.language).toBeUndefined();
    expect(got.row.models.map((m) => m.id)).toEqual(["vad", "asr-en", "asr", "align"]);
  });

  test("detect, no model lists languages: every model", () => {
    const plain = rowOf([ref("vad", "a"), ref("asr", "c")]);
    const got = selectModels(plain, undefined, view(plain.models as ModelRef[]));
    if ("code" in got) throw new Error(got.code);
    expect(got.language).toBeUndefined();
    expect(got.row.models.map((m) => m.id)).toEqual(["vad", "asr"]);
    expect((selectModels(plain, undefined, view([plain.models[0]!])) as FinError).details).toEqual({ models: ["asr"] });
    // The analyzer's own list absent: the languages are the models' own.
    const open = rowOf([VAD, ASR_EN, ALIGN], null);
    const forced = selectModels(open, undefined, view([VAD, ASR_EN, ALIGN]));
    expect("code" in forced ? forced : forced.language).toBe("en");
  });

  test("stage_registers_when_a_language_is_chosen_and_ready: the stage's selection", () => {
    // Nothing chosen and ready: no stage.
    expect(stageSelection(ROW, view([]))).toBeUndefined();
    expect(stageSelection(ROW, view([VAD, ASR_EN, ALIGN], [ASR_EN]))).toBeUndefined();
    // One language ready: forced to it.
    const en = stageSelection(ROW, EN_ONLY)!;
    expect(en.language).toBe("en");
    expect(en.row.models.map((m) => m.id)).toEqual(["vad", "asr-en", "align"]);
    // Every language ready: it detects on the union.
    const all = stageSelection(ROW, ALL)!;
    expect(all.language).toBeUndefined();
    expect(all.row.models).toHaveLength(4);
  });

  test("prepare_refuses_model_outside_subset: the rule prepare and job.submit share", () => {
    const of = (...ms: ModelRef[]) => ms.map((m) => ({ id: m.id, sha256: m.sha256 }));
    const yes = () => true;
    expect(subsetRefusal(ROW, "en", of(VAD, ASR_EN, ALIGN), yes)).toBeUndefined();
    expect(subsetRefusal(ROW, undefined, of(VAD, ASR_EN, ASR, ALIGN), yes)).toBeUndefined();
    // A model outside the language's subset, one of it left out, a detect run on one language's
    // models (it is forced), or every model for a forced language.
    expect(subsetRefusal(ROW, "en", of(VAD, ASR_EN, ASR, ALIGN), yes)).toBe("models");
    expect(subsetRefusal(ROW, "en", of(VAD, ALIGN), yes)).toBe("models");
    expect(subsetRefusal(ROW, undefined, of(VAD, ASR_EN, ALIGN), yes)).toBe("models");
    expect(subsetRefusal(ROW, undefined, of(VAD, ASR_EN), yes)).toBe("models");
    // Every model of the subset must be chosen.
    expect(subsetRefusal(ROW, "en", of(VAD, ASR_EN, ALIGN), (sha) => sha !== ASR_EN.sha256)).toBe("notChosen");
  });

  test("a detected language outside the chosen ones is a typed error", () => {
    const missing = { code: "ANALYSIS_FAILED", message: "the job names no model asr-en", details: { stage: "model", reason: "missing", model: "asr-en" } };
    const job = [ASR, VAD, ALIGN].map((m) => ({ id: m.id, sha256: m.sha256 }));
    const e = detectedLanguageError(ROW, undefined, job, missing)!;
    expect(e.code).toBe("ANALYSIS_LANGUAGE_NOT_CHOSEN");
    expect(e.details).toEqual({ detected: ["en"], available: ["de", "uk"], model: "asr-en" });
    expect(e.fix).toBe(PICKER_FIX);
    // Anything else is left as it is: a forced run, a model the job has, another error.
    expect(detectedLanguageError(ROW, "de", job, missing)).toBeUndefined();
    expect(detectedLanguageError(ROW, undefined, job, { ...missing, details: { ...missing.details, model: "vad" } })).toBeUndefined();
    expect(detectedLanguageError(ROW, undefined, job, { ...missing, details: { stage: "asr" } })).toBeUndefined();
    expect(detectedLanguageError(ROW, undefined, job, { code: "PLUGIN_CRASHED", message: "x", details: {} })).toBeUndefined();
  });

  test("an empty appliesTo.languages (Decision 24: none passed the gate) is no stage and no run (review B1)", () => {
    const gated = rowOf([VAD, ASR_EN, ASR, ALIGN], []);
    expect(stageSelection(gated, ALL)).toBeUndefined();
    for (const language of [undefined, "en"]) {
      const e = selectModels(gated, language, ALL) as FinError;
      expect(e.code).toBe("ANALYSIS_LANGUAGE_UNSUPPORTED");
      expect(e.details).toEqual({ language: language ?? "und", supported: [] });
    }
    const job = [VAD, ASR_EN, ALIGN].map((m) => ({ id: m.id, sha256: m.sha256 }));
    expect(subsetRefusal(gated, "en", job, () => true)).toBe("unsupported");
    expect(subsetRefusal(gated, undefined, job, () => true)).toBe("unsupported");
  });

  test("a language no model lists is never available (review optional 1)", () => {
    // ja is offered, but only the every-language models serve it: with just those chosen, nothing.
    const row = rowOf([VAD, ASR_EN, ASR, ALIGN], ["en", "de", "ja"]);
    const plain = view([VAD, ALIGN]);
    expect((selectModels(row, undefined, plain) as FinError).code).toBe("MODEL_MISSING");
    expect(stageSelection(row, plain)).toBeUndefined();
    // With everything chosen, en and de detect; ja adds nothing.
    const all = selectModels(row, undefined, ALL);
    if ("code" in all) throw new Error(all.code);
    expect(all.language).toBeUndefined();
    expect(subsetRefusal(row, undefined, [VAD, ALIGN].map((m) => ({ id: m.id, sha256: m.sha256 })), () => true)).toBe("models");
  });

  test("a regional tag is served by its language's models, RFC 4647 basic filtering (review optional 2)", () => {
    const PT = ref("asr-pt", "e", ["pt"]);
    const row = rowOf([VAD, ASR_EN, PT, ALIGN], ["en", "pt"]);
    const all = view([VAD, ASR_EN, PT, ALIGN]);
    expect(ids(selectModels(row, "pt-BR", all))).toEqual(["vad", "asr-pt", "align"]);
    expect(ids(selectModels(row, "en-US", all))).toEqual(["vad", "asr-en", "align"]);
    expect(serves({ languages: ["pt-BR"] }, "pt")).toBe(false);
    expect(serves({ languages: ["pt-BR"] }, "pt-BR-x-test")).toBe(true);
    expect(serves({ languages: ["pt"] }, "ptx")).toBe(false);
    // The analyzer offering `pt` takes a `pt-BR` run, as its models do.
    expect("code" in pickAnalyzer([{ ...row, plugin: { ...row.plugin, bundled: true } }], "transcript", "pt-BR")).toBe(false);
  });

  test("ANALYSIS_LANGUAGE_NOT_CHOSEN names no kind of input it was not given (review optional 8)", () => {
    const missing = { code: "ANALYSIS_FAILED", details: { stage: "model", reason: "missing", model: "asr-en" } };
    const e = detectedLanguageError(ROW, undefined, [ASR, VAD, ALIGN], missing)!;
    expect(e.message).not.toMatch(/speech/);
    expect(e.message).toContain("en");
  });

  test("a forced language the analyzer does not offer, or no model lists, is unsupported (re-check O2)", () => {
    // Task 25 lists [en] only: a run or job forcing de, with de's models, is refused.
    const enOnly = rowOf([VAD, ASR_EN, ASR, ALIGN], ["en"]);
    const e = selectModels(enOnly, "de", ALL) as FinError;
    expect(e.code).toBe("ANALYSIS_LANGUAGE_UNSUPPORTED");
    expect(e.details).toEqual({ language: "de", supported: ["en"] });
    const de = [VAD, ASR, ALIGN].map((m) => ({ id: m.id, sha256: m.sha256 }));
    expect(subsetRefusal(enOnly, "de", de, () => true)).toBe("unsupported");
    // The analyzer's list absent: a language no model lists (it) runs on nothing but the every-language models: refused.
    const open = rowOf([VAD, ASR_EN, ALIGN], null);
    expect((selectModels(open, "it", view([VAD, ASR_EN, ALIGN])) as FinError).code).toBe("ANALYSIS_LANGUAGE_UNSUPPORTED");
    expect(subsetRefusal(open, "it", [VAD, ALIGN].map((m) => ({ id: m.id, sha256: m.sha256 })), () => true)).toBe("unsupported");
    // A regional tag of an offered, listed language stays fine.
    expect(subsetRefusal(enOnly, "en-US", [VAD, ASR_EN, ALIGN].map((m) => ({ id: m.id, sha256: m.sha256 })), () => true)).toBeUndefined();
    // No model listing languages: a forced language the analyzer offers runs on every model, as before.
    const plain = rowOf([ref("vad", "a"), ref("asr", "c")], ["en", "de"]);
    expect("code" in selectModels(plain, "de", view(plain.models as ModelRef[]))).toBe(false);
  });
});
