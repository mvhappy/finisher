// The recipe of an analysis and the run that makes it (plan 8C Task 17-run, Decisions 1, 12, 19;
// fin-core's `Recipe`, whose canonical JSON and id fin-node computes: the one implementation).
// Built by the host, never by a plugin, before the job is submitted:
// - `spec`: the analyzer by its **qualified** id `<plugin>:<analyzer>` (owner decision
//   2026-11-27: no plugin's run or `job.submit` can make another plugin's ids; the analyze
//   kind's `prepare` refuses any other), the manifest's analyzer version, the models' SHA-256s
//   and the **resolved** params (`params.ts`);
// - `input`: the asset's fingerprint, stream 0, the forced language in fin-core's one spelling
//   (`analysisLanguage`; absent: the analyzer detects it), and the `pcm16m` feed's recipe and
//   versions with the decoder class its plan names (6C);
// - `runtime`: this host's loaded ONNX Runtime version, CPU, for an analyzer that declares
//   models; one that declares none loads no runtime (Decision 12) and records `ort: "none"`, so
//   its ids do not move with the host's runtime.
import type { FinError } from "@finisher/contracts";
import type { AnalyzeRun, FeedRef, ModelPath, Recipe, RuntimeClass } from "@finisher/core-types";
import { analysisArtifactRef, analysisLanguage, mediaVersions, ModelStore } from "@finisher/fin-node";
import { Effect } from "effect";
import { toFinError } from "../errors.ts";
import type { AnalyzerRow } from "./choose.ts";
import type { OrtRuntime } from "./ort.ts";
import type { CanonicalParams } from "./params.ts";

/** The runtime class of an analyzer that loads no runtime (it declares no models). */
export const NO_RUNTIME = "none";
/** The analysis feed (Decision 16): 6C's 16 kHz mono PCM. */
export const ANALYSIS_FEED = "pcm16m";

const isFinError = (v: unknown): v is FinError => v !== null && typeof v === "object" && typeof (v as { code?: unknown }).code === "string" && typeof (v as { message?: unknown }).message === "string";

/** `tag` in its canonical spelling (`INVALID_REQUEST {field: language}` when malformed). */
export const canonicalLanguage = (tag: string): Effect.Effect<string, FinError> => Effect.try({ try: () => analysisLanguage(tag), catch: toFinError });

/** The runtime class `row`'s results depend on (module docs), or why this host has none. */
export function runtimeClassOf(row: AnalyzerRow, ort: () => OrtRuntime | FinError): RuntimeClass | FinError {
  if ((row.allModels ?? row.models).length === 0) return { ort: NO_RUNTIME, provider: "cpu" };
  const o = ort();
  return isFinError(o) ? o : { ort: o.version, provider: "cpu" };
}

/** The `pcm16m` feed of this build with the decoder class of its plan. */
export function feedOf(decoderClass: string): FeedRef {
  const v = mediaVersions();
  return { recipe: ANALYSIS_FEED, recipeVersion: v.recipes[ANALYSIS_FEED] ?? 0, renderVersion: v.renderVersion, audioVersion: v.audioVersion, decoderClass };
}

export interface RecipeArgs {
  readonly row: AnalyzerRow;
  readonly params: CanonicalParams;
  readonly fingerprint: string;
  readonly language?: string | undefined;
  readonly feed: FeedRef;
  readonly runtime: RuntimeClass;
}

/** The recipe of module docs and its artifact id (`INVALID_REQUEST` for what the canonical form refuses). */
export function recipeOf(a: RecipeArgs): Effect.Effect<{ readonly recipe: Recipe; readonly artifact: string }, FinError> {
  return Effect.try({
    try: () => {
      const recipe: Recipe = {
        spec: { analyzer: a.row.id, analyzerVersion: a.row.contribution.version, models: a.row.models.map((m) => m.sha256).sort(), params: a.params as Recipe["spec"]["params"] },
        input: { fingerprint: a.fingerprint, stream: 0, ...(a.language === undefined ? {} : { language: a.language }), feed: a.feed },
        runtime: a.runtime,
      };
      return { recipe, artifact: analysisArtifactRef(recipe, a.row.contribution.artifact) };
    },
    catch: toFinError,
  });
}

/** The models a run of `row` is given (each once, its files by name; the kind's `prepare` checks them). */
export function modelPathsOf(row: AnalyzerRow): ModelPath[] {
  return row.models.map((m) => ({ id: m.id, sha256: m.sha256, files: ModelStore.specOf(m, row.plugin.id, row.plugin.source).files.map((f) => f.name) }));
}

/** The `plugin.analyze` params of a recipe (the job's `dedupe` is its artifact id). */
export function analyzeRunOf(row: AnalyzerRow, r: { readonly recipe: Recipe; readonly artifact: string }, durationMs: number): AnalyzeRun {
  const language = r.recipe.input.language;
  return {
    analyzer: row.contribution.id,
    artifact: r.artifact,
    recipe: r.recipe,
    input: { fingerprint: r.recipe.input.fingerprint, durationMs, ...(language == null ? {} : { language }) },
    params: r.recipe.spec.params,
    models: modelPathsOf(row),
  };
}
