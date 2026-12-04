// The `plugin.analyze` v1 kind (8C Task 15, Decisions 12-14; `fin_plugin_api::protocol::
// ANALYZE_KIND`): one analysis by a plugin's analyzer contribution, on `coldPluginKind`
// (`plugins/host/cold.ts`). Never submittable by RPC (a plugin family's kind cannot opt in):
// `analysis.run` (17-run), the library stage (Task 18) and a plugin's own `job.submit` (Task 16)
// submit it in process, through `analyzeSubmit`.
// - Params `AnalyzeRun`, validated by fin-node (`jobhost/plugin_params.rs`) at every submit;
//   `prepare` re-checks what a submitter could get wrong: the analyzer is the plugin's (its
//   installed manifest, by `job.via.plugin`), the artifact id is its recipe's, the recipe names
//   the analyzer qualified by that plugin (`<plugin>:<analyzer>`, 17-run) and the run's own
//   input, language and params, and every model is one the analyzer names, with the manifest's hash;
//   the models are the subset a run in the recipe's language uses, each chosen on this server
//   (8C Task 29, `analysis/model-choice.ts`: another set is `JOB_PARAMS_INVALID {field: models}`,
//   an unchosen one `MODEL_MISSING` with the picker's fix).
// - A detecting run whose analyzer asks for a model it was not given (it heard a language whose
//   models are not chosen) ends `ANALYSIS_LANGUAGE_NOT_CHOSEN {detected, available, model}`, the
//   host's own error, not the plugin's (`workerError`).
// - A batch of one item (the input fingerprint; 5D's stage contract; the result after the commit in 5D's shape too: `analyzeOutcome`), `crashRestarts` (a crash
//   restarts from the start; the transcript is deterministic), at most 2 attempts, pool `cpu`,
//   4 h, a stall after 120 s without progress, deduped by artifact id (per owner: a deduped
//   submit for another project shares the job, and its project is served by its caller, 17-run). Memory: the analyzer's
//   declared `resources.memoryMiB` (at most 16 GiB), from the manifest, never from the params.
// - A plugin whose manifest declares `models` gets each of the job's models read-only as
//   `model:<id>` (only `ready` ones: `MODEL_MISSING` otherwise) and the host's ONNX Runtime as
//   `runtime:onnxruntime` with `runtimes.onnxruntime = {version}` (`PLUGIN_RUNTIME_UNAVAILABLE`
//   when this host has none); a plugin without gets neither.
// - After the process exited: its answer is fin-plugin-api's `AnalyzeResult` (fin-node
//   `analyzeResultCheck`), exactly one artifact of the analyzer's declared kind, committed from
//   this job's `out/` by the analysis cache's checked copy (Decision 14), serving the job's
//   project if it has one. Any refusal is `PLUGIN_OUTPUT_INVALID {reason}`, never retried.
import { readFileSync, statSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { join } from "node:path";
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { AnalyzeRun, AnalyzerContribution, ModelPath, ModelRef, Permission } from "@finisher/core-types";
import { analysisArtifactRef, analyzeResultCheck } from "@finisher/fin-node";
import { Effect } from "effect";
import { versionRefusal } from "../../agent/egress-authorization.ts";
import type { AnalysesService } from "../../analysis/api.ts";
import { analyzerRefusal, analyzersFor, qualifiedAnalyzer } from "../../analysis/choose.ts";
import { detectedLanguageError, gated, offeredLanguages, PICKER_FIX, subsetRefusal, unsupported } from "../../analysis/model-choice.ts";
import type { OrtRuntime } from "../../analysis/ort.ts";
import { finError, toFinError } from "../../errors.ts";
import { coldPluginKind, type ColdHandle } from "../../plugins/host/cold.ts";
import { PLUGIN_MEMORY } from "../../plugins/host/family.ts";
import { MANIFEST_FILE, splitVia, storeDirOf } from "../../plugins/host/program.ts";
import type { PluginHost } from "../../plugins/host/processes.ts";
import { type Invoker, systemInvoker } from "../../plugins/host/rights.ts";
import type { PluginTables } from "../../plugins/tables.ts";
import type { SubmitSpec } from "../api.ts";
import type { KindSpec } from "../kinds.ts";

export const ANALYZE_KIND = "plugin.analyze";
export const ANALYZE_KIND_VERSION = 1;
/** Decision 13. */
export const ANALYZE_TIMEOUT_S = 4 * 3600;
export const ANALYZE_STALL_S = 120;
/** pl §3.3: an analyzer may declare up to 16 GiB. */
export const MAX_ANALYZER_MIB = 16_384;

/** What an analysis commits: the artifact, whether it was cached already, and its input. */
export interface AnalyzeCommitted {
  readonly artifact: string;
  readonly existed: boolean;
  readonly fingerprint: string;
}

/**
 * The job's result (what `onOutput` answers, after the commit): the commit, and 5D's batch shape
 * `{items, itemErrors}` keyed by the input fingerprint, so a library stage's pump reads it as
 * done (8C Task 18; `stage-outcome.ts`). The plugin's own answer is checked before (`combine`
 * keeps it as the plugin gave it).
 */
export type AnalyzeOutcome = AnalyzeCommitted & { readonly items: Readonly<Record<string, AnalyzeCommitted>>; readonly itemErrors: readonly [] };

/** `committed` as the job's result (`AnalyzeOutcome`). */
export const analyzeOutcome = (committed: AnalyzeCommitted): AnalyzeOutcome => ({ ...committed, items: { [committed.fingerprint]: committed }, itemErrors: [] });

export interface AnalyzeKindDeps {
  readonly serverData: string;
  /** `<server-data>/jobs` (default). */
  readonly jobsRoot?: string;
  readonly host: Pick<PluginHost, "contextOf">;
  readonly tables: Pick<PluginTables, "installedFull">;
  /** The analysis cache service (`undefined`: none; the commit is then `CACHE_IO`). */
  readonly analyses: () => AnalysesService | undefined;
  /** This host's ONNX Runtime (`analysis/ort.ts` `locateOrt`), or why there is none. */
  readonly ort: () => OrtRuntime | FinError;
  /** Each model's folder when it is `ready` (`MODEL_MISSING` otherwise). */
  readonly modelDirs: (models: ReadonlyArray<ModelPath>) => Effect.Effect<ReadonlyArray<{ readonly id: string; readonly dir: string }>, FinError>;
  /** Whether a person chose model `sha256` for `plugin` on this server (8C Task 29, `models.choose`). */
  readonly chosen: (plugin: string, sha256: string) => boolean;
  /** Why a plugin's analyzer may not run for a project now (default: `analyzerRefusal`, the installed offer). */
  readonly refused?: (projectId: string | undefined) => Effect.Effect<(pluginId: string) => FinError | undefined, FinError>;
}

export interface ManifestView {
  readonly models?: ReadonlyArray<ModelRef>;
  readonly contributes?: { readonly analyzers?: ReadonlyArray<AnalyzerContribution> };
}

/** Installed manifests by store dir, with the manifest file's mtime they were read at (a `@dev` folder may change). */
const manifests = new Map<string, { readonly mtimeMs: number; readonly manifest: ManifestView | undefined }>();

/** The installed manifest of `job.via.plugin`, or `undefined` (validated at install; re-read when its file changes). */
function manifestOf(d: Pick<AnalyzeKindDeps, "serverData" | "tables">, job: Pick<JobView, "via">): ManifestView | undefined {
  const { id, version } = splitVia(job.via?.plugin ?? "");
  const row = d.tables.installedFull(id);
  if (row === undefined || row.version !== version) return undefined;
  const file = join(storeDirOf(d.serverData, row), MANIFEST_FILE);
  let mtimeMs: number;
  try {
    mtimeMs = statSync(file).mtimeMs;
  } catch {
    manifests.delete(file);
    return undefined;
  }
  const known = manifests.get(file);
  if (known?.mtimeMs === mtimeMs) return known.manifest;
  let manifest: ManifestView | undefined;
  try {
    manifest = JSON.parse(readFileSync(file, "utf8")) as ManifestView;
  } catch {
    manifest = undefined;
  }
  manifests.set(file, { mtimeMs, manifest });
  return manifest;
}

/** The installed manifest of `via` (`<id>@<version>`), as the analyze kind reads it (17-run's analyzer rows). */
export function installedManifest(d: Pick<AnalyzeKindDeps, "serverData" | "tables">, via: string): ManifestView | undefined {
  return manifestOf(d, { via: { plugin: via } });
}

/** An installed analyzer as `job.submit` checks a submit of it: its id, kind, and the analyzer with its models (8C Task 29). */
export interface InstalledAnalyzer {
  readonly id: string;
  readonly artifact: string;
  readonly row?: { readonly contribution: AnalyzerContribution; readonly models: ReadonlyArray<ModelRef> };
}

/** The analyzers the installed manifest of `via` (`<id>@<version>`) declares (`job.submit`, Task 16). */
export function installedAnalyzers(d: Pick<AnalyzeKindDeps, "serverData" | "tables">, via: string): ReadonlyArray<InstalledAnalyzer> {
  const m = manifestOf(d, { via: { plugin: via } });
  return m?.contributes?.analyzers?.map((a) => ({ id: a.id, artifact: a.artifact, row: fullRow(m, a, via) })) ?? [];
}

const analyzerOf = (m: ManifestView | undefined, id: string): AnalyzerContribution | undefined => m?.contributes?.analyzers?.find((a) => a.id === id);

/**
 * The job's manifest and analyzer, or why there is none: the plugin installed at another version
 * is refused as at dispatch (`versionRefusal`: an agent's decided job is `CONFLICT {reason:
 * pluginChanged}`, so its call is decided again), else `ANALYZER_NOT_FOUND`.
 */
function jobAnalyzer(d: Pick<AnalyzeKindDeps, "serverData" | "tables">, job: JobView & { params: AnalyzeRun }): Effect.Effect<{ readonly manifest: ManifestView | undefined; readonly analyzer: AnalyzerContribution }, FinError> {
  const { id, version } = splitVia(job.via?.plugin ?? "");
  const installed = d.tables.installedFull(id)?.version;
  if (installed !== undefined && installed !== version) return Effect.fail(versionRefusal(job, id, version, installed));
  const manifest = manifestOf(d, job);
  const analyzer = analyzerOf(manifest, job.params.analyzer);
  return analyzer === undefined ? Effect.fail(finError("ANALYZER_NOT_FOUND", `${job.via?.plugin ?? "the plugin"} has no analyzer ${job.params.analyzer}`, { analyzer: job.params.analyzer })) : Effect.succeed({ manifest, analyzer });
}

/**
 * The analyzer and the manifest's models it names, in its order (what `model-choice.ts` reads).
 * Its offered languages are the analyzer source's when it lists the plugin's analyzer (`via`),
 * as runs and stages read them (a test-hooks build widens the bundled speech analyzer's there),
 * else the installed manifest's: the gate is judged one way everywhere (8C Task 29 review B1).
 */
const fullRow = (m: ManifestView | undefined, a: AnalyzerContribution, via?: string) => {
  const byId = new Map((m?.models ?? []).map((x) => [x.id, x]));
  const { id, version } = splitVia(via ?? "");
  const listed = via === undefined ? undefined : analyzersFor(undefined).find((r) => r.plugin.id === id && r.plugin.version === version && r.contribution.id === a.id);
  const contribution = listed === undefined ? a : { ...a, appliesTo: listed.contribution.appliesTo };
  return { contribution, models: (a.models ?? []).map((x) => byId.get(x)).filter((x): x is ModelRef => x !== undefined) };
};

const isFinError = (v: unknown): v is FinError => v !== null && typeof v === "object" && typeof (v as { code?: unknown }).code === "string" && typeof (v as { message?: unknown }).message === "string";

const paramsInvalid = (field: string, why: string): FinError => finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "analyses are started by the host; report it if it repeats");

const outputInvalid = (rule: string, why: string): FinError =>
  finError("PLUGIN_OUTPUT_INVALID", `the analyzer's result ${why}`, { reason: "schema", rule }, "the analyzer answered a result the host refuses; re-run it, and report it if it repeats");

/** The job's analyzer and checks of its params against the manifest; the extra handles. */
function prepareAnalyze(d: AnalyzeKindDeps, job: JobView & { params: AnalyzeRun }) {
  return Effect.gen(function* () {
    const p = job.params;
    const { manifest, analyzer } = yield* jobAnalyzer(d, job);
    // Offered where it runs now (8I Task 11c review): a job queued before `managed` forbade its
    // plugin or the `analyzers` kind (a person's off for its project too) never starts.
    const why = (yield* (d.refused ?? analyzerRefusal)(job.project))(splitVia(job.via?.plugin ?? "").id);
    if (why !== undefined) return yield* Effect.fail(why);
    const made = yield* Effect.try({ try: () => analysisArtifactRef(p.recipe, analyzer.artifact), catch: toFinError });
    if (made !== p.artifact) return yield* Effect.fail(paramsInvalid("artifact", "is not the id its recipe makes for the analyzer's kind"));
    // The recipe is this analyzer's run, field for field: a submitter (a plugin's own `job.submit`,
    // Task 16) cannot commit its output under another analyzer's, version's or input's artifact.
    // Its analyzer is qualified by the job's plugin (17-run, owner decision 2026-11-27): no
    // plugin's run or submit makes another plugin's artifact ids.
    const spec = p.recipe.spec;
    if (spec.analyzer !== qualifiedAnalyzer(splitVia(job.via?.plugin ?? "").id, p.analyzer) || spec.analyzerVersion !== analyzer.version) return yield* Effect.fail(paramsInvalid("recipe", "names another analyzer or version than the job runs"));
    if (p.recipe.input.fingerprint !== p.input.fingerprint) return yield* Effect.fail(paramsInvalid("recipe", "is of another input than the job reads"));
    // The forced language is the recipe's (17-run, owner decision 2026-11-27): none in both, or the same.
    if ((p.recipe.input.language ?? null) !== (p.input.language ?? null)) return yield* Effect.fail(paramsInvalid("recipe", "forces another language than the job is given"));
    if (!isDeepStrictEqual(spec.params, p.params)) return yield* Effect.fail(paramsInvalid("recipe", "holds other params than the job runs with"));
    const declared = new Map((manifest?.models ?? []).map((m) => [m.id, m.sha256]));
    const wanted = analyzer.models ?? [];
    for (const m of p.models) {
      if (!wanted.includes(m.id) || declared.get(m.id) !== m.sha256) return yield* Effect.fail(paramsInvalid("models", "names a model the analyzer does not declare"));
    }
    if (new Set(p.models.map((m) => m.id)).size !== p.models.length) return yield* Effect.fail(paramsInvalid("models", "names a model twice"));
    // The subset a run in the recipe's language uses, each chosen (8C Task 29).
    const plugin = splitVia(job.via?.plugin ?? "").id;
    const row = fullRow(manifest, analyzer, job.via?.plugin);
    const refusal = subsetRefusal(row, p.recipe.input.language ?? undefined, p.models, (sha) => d.chosen(plugin, sha));
    if (refusal === "unsupported") {
      return yield* Effect.fail(unsupported(p.recipe.input.language ?? undefined, gated(row) ? [] : offeredLanguages(row)));
    }
    if (refusal === "models") return yield* Effect.fail(paramsInvalid("models", "is not the models a run in its language uses"));
    if (refusal === "notChosen") {
      const ids = p.models.filter((m) => !d.chosen(plugin, m.sha256)).map((m) => m.id);
      return yield* Effect.fail(finError("MODEL_MISSING", `models ${ids.join(", ")} are not chosen on this server`, { models: ids }, PICKER_FIX));
    }
    if (!isDeepStrictEqual([...spec.models].sort(), p.models.map((m) => m.sha256).sort())) return yield* Effect.fail(paramsInvalid("recipe", "names other models than the job reads"));
    // Decision 12: the runtime and the models only for a plugin that declares models.
    if ((manifest?.models ?? []).length === 0) return {};
    const ort = d.ort();
    if (isFinError(ort)) return yield* Effect.fail(ort);
    const dirs = yield* d.modelDirs(p.models);
    const handles: ColdHandle[] = [...dirs.map((m) => ({ handle: `model:${m.id}`, root: m.dir })), { handle: "runtime:onnxruntime", root: ort.dir }];
    return { handles, runtimes: { onnxruntime: { version: ort.version } } };
  });
}

/** The committed artifact of the job's answer (after the process exited). */
function commitAnalyze(d: AnalyzeKindDeps, job: JobView & { params: AnalyzeRun }, result: unknown, outDir: string) {
  return Effect.gen(function* () {
    const p = job.params;
    const checked = yield* Effect.try({ try: () => analyzeResultCheck(result), catch: toFinError });
    const { analyzer } = yield* jobAnalyzer(d, job);
    const [one, ...more] = checked.artifacts;
    if (one === undefined || more.length > 0) return yield* Effect.fail(outputInvalid("artifacts", "does not list exactly one artifact"));
    if (one.kind !== analyzer.artifact) return yield* Effect.fail(outputInvalid("kind", "lists an artifact of a kind its analyzer does not declare"));
    const analyses = d.analyses();
    if (analyses === undefined) return yield* Effect.fail(finError("CACHE_IO", "the analysis cache is not open", { reason: "io" }, "check the volume that holds the server data, then restart finisherd"));
    const pack = analyzer.artifact.includes(":");
    const committed = yield* analyses.commit({
      outDir,
      file: one.file,
      bytes: one.bytes,
      contentBlake3: one.contentBlake3,
      artifact: p.artifact,
      recipe: p.recipe,
      durationMs: p.input.durationMs,
      projects: job.project === undefined ? [] : [job.project],
      ...(pack && analyzer.artifactSchema !== undefined ? { schema: analyzer.artifactSchema } : {}),
    });
    return analyzeOutcome({ artifact: committed.entry.artifact, existed: committed.existed, fingerprint: p.input.fingerprint });
  });
}

/** `plugin.analyze` v1. */
export function analyzeKind(d: AnalyzeKindDeps): KindSpec<AnalyzeRun, AnalyzeOutcome> {
  return coldPluginKind<AnalyzeRun, AnalyzeOutcome>({
    kind: ANALYZE_KIND,
    version: ANALYZE_KIND_VERSION,
    timeoutS: ANALYZE_TIMEOUT_S,
    stallS: ANALYZE_STALL_S,
    maxAttempts: 2,
    defaultPriority: "normal",
    resources: ["cpu"],
    batch: { items: (p) => [p.input.fingerprint], restrict: (p) => p, combine: (results) => results.at(-1) ?? null },
    crashRestarts: true,
    dedupe: (p) => JSON.stringify([ANALYZE_KIND, p.artifact]),
    // The limit is fixed at dispatch: a job whose analyzer is gone gets the family's and is refused at `prepare`.
    memory: (p, job) => {
      const mib = analyzerOf(manifestOf(d, job), p.analyzer)?.resources.memoryMiB;
      return mib === undefined ? PLUGIN_MEMORY : { fixedMiB: Math.min(MAX_ANALYZER_MIB, mib) };
    },
    jobsRoot: d.jobsRoot ?? join(d.serverData, "jobs"),
    contextOf: (job, o) => d.host.contextOf(job, o),
    prepareCold: (job) => prepareAnalyze(d, job),
    // A detected language whose models the job was not given (8C Task 29): the host's own error.
    workerError: (e, job) => {
      const manifest = manifestOf(d, job);
      const analyzer = analyzerOf(manifest, job.params.analyzer);
      if (analyzer === undefined) return undefined;
      const typed = detectedLanguageError(fullRow(manifest, analyzer, job.via?.plugin), job.params.recipe.input.language ?? undefined, job.params.models, e);
      return typed === undefined ? undefined : { code: typed.code, message: typed.message, details: typed.details, retry: "never" };
    },
    onOutput: ({ job, result, outDir }) => commitAnalyze(d, job, result, outDir),
  });
}

export interface AnalyzeSubmit {
  /** The job's owner: the invoker of a request, `system` for a library stage. */
  readonly owner: JobOwner;
  /** The invoker's reach (`systemInvoker(owner.id)` for `system`, the default). */
  readonly invoker?: Invoker;
  /** The analyzer's plugin and the grants its owner approved. */
  readonly plugin: { readonly id: string; readonly version: string; readonly grants: ReadonlyArray<Permission> };
  readonly run: AnalyzeRun;
  readonly priority?: "normal" | "background";
  readonly project?: string;
}

/** The submit of an analysis: owned by its invoker (a stage's by `system`), with invoker ∩ the plugin's grants. */
export function analyzeSubmit(host: Pick<PluginHost, "rightsOf">, s: AnalyzeSubmit): SubmitSpec {
  const invoker = s.invoker ?? systemInvoker(s.owner.id);
  return {
    kind: ANALYZE_KIND,
    params: s.run,
    via: { plugin: `${s.plugin.id}@${s.plugin.version}` },
    rights: host.rightsOf(invoker, s.plugin.grants),
    ...(s.priority === undefined ? {} : { priority: s.priority }),
    ...(s.project === undefined ? {} : { project: s.project }),
  };
}
