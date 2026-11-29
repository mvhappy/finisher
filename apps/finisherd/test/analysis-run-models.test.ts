// `analysis.run` on chosen models only (plan 8C Task 29): for the run's language, the
// analyzer's models that serve it, all chosen; with no language, the one available language
// forced. Over the run rig's real engine, plugin host and cache, with the choice faked.
import { mkdirSync } from "node:fs";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { PICKER_FIX } from "../src/analysis/model-choice.ts";
import type { Located } from "../src/library/api.ts";
import { closeRunRigs, type Opts, runRig } from "./support/analysis-run-rig.ts";
import { MODEL } from "./support/plugin-cold-rig.ts";

afterEach(closeRunRigs);

const ref = (id: string, c: string, languages?: string[]) => ({ ...MODEL, id, purpose: "model.test", url: `https://models.example.org/${id}.onnx`, sha256: c.repeat(64), ...(languages === undefined ? {} : { languages }) });
const VAD = ref("vad", "a");
const ASR_EN = ref("asr-en", "b", ["en"]);
/** The other languages' recogniser (whisper's place in the speech package). */
const ASR = ref("asr", "c", ["de", "uk"]);
const SET = { models: [VAD, ASR_EN, ASR], languages: ["en", "de", "uk"] };

/** A rig whose person chose `chosen` (each ready, its folder placed). */
async function rigWith(chosen: ReadonlyArray<{ sha256: string }>, o: Opts = {}) {
  const shas = new Set(chosen.map((m) => m.sha256));
  const r = await runRig({ ...o, modelSet: SET, choice: { chosen: (_p, sha) => shas.has(sha), ready: (sha) => shas.has(sha) } });
  for (const sha of shas) mkdirSync(r.rig.modelDir(sha), { recursive: true });
  return r;
}

const jobModels = async (r: Awaited<ReturnType<typeof rigWith>>, job: string) => ((await r.job(job)).params as { models: Array<{ id: string }> }).models.map((m) => m.id);

describe("analysis.run on chosen models", () => {
  test("run_uses_only_chosen_models_for_its_language", async () => {
    const r = await rigWith([VAD, ASR_EN, ASR]);
    const en = await r.ok({ language: "en" });
    expect(await jobModels(r, en.job!)).toEqual(["vad", "asr-en"]);
    const de = await r.ok({ language: "de" });
    expect(await jobModels(r, de.job!)).toEqual(["vad", "asr"]);
    expect(de.artifact).not.toBe(en.artifact);
    // Each run asked for its own language's models alone.
    expect(r.needs).toEqual([
      ["vad", "asr-en"],
      ["vad", "asr"],
    ]);
  });

  test("missing_choice_is_model_missing_with_picker_fix", async () => {
    const r = await rigWith([VAD, ASR_EN]);
    const got = await r.run({ language: "de" });
    if (got._tag !== "Failure") throw new Error("expected a refusal");
    expect(got.failure).toMatchObject({ code: "MODEL_MISSING", details: { models: ["asr"] }, fix: PICKER_FIX });
    // Nothing was asked for, nothing submitted.
    expect(r.needs).toEqual([]);
    expect(r.calls).not.toContain("submit");
  });

  test("en_only_never_fetches_whisper: an en-only choice detects as en", async () => {
    const r = await rigWith([VAD, ASR_EN]);
    // No language asked: en alone is available, so it is forced, in the recipe too.
    const got = await r.ok({});
    expect(got.language).toBe("en");
    const params = (await r.job(got.job!)).params as { recipe: { input: { language?: string } }; models: Array<{ id: string }> };
    expect(params.recipe.input.language).toBe("en");
    expect(params.models.map((m) => m.id)).toEqual(["vad", "asr-en"]);
    expect(r.needs.flat()).not.toContain("asr");
  });

  test("detect with every language chosen: the union, no language", async () => {
    const r = await rigWith([VAD, ASR_EN, ASR]);
    const got = await r.ok({});
    expect(got.language).toBeUndefined();
    expect(await jobModels(r, got.job!)).toEqual(["vad", "asr-en", "asr"]);
  });

  test("a library run takes the same subset", async () => {
    // A file the library holds (its feed never asked for: the choice refuses first).
    const located = { library: "lib1", fileId: 1, root: "/lib", rel: { components: ["a.wav"] }, display: "a.wav", expect: { size: 1, mtimeNs: "1" }, hydrate: false, state: "live", match: "fingerprint", offline: false } as unknown as Located;
    const r = await rigWith([VAD, ASR_EN], { library: { libraries: { locate: () => Effect.succeed(located), prioritize: () => Effect.void, stageStates: () => Effect.succeed([]) } } });
    const got = await r.library({ language: "de" });
    if (got._tag !== "Failure") throw new Error("expected a refusal");
    expect(got.failure).toMatchObject({ code: "MODEL_MISSING", details: { models: ["asr"] }, fix: PICKER_FIX });
  });
});
