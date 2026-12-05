// `analysis.run {projectId, branch?, asset | clip, kind, language?, analyzer?, params?, wait?}`
// (plan 8C Task 17-run, Decisions 11, 13, 16, 19, 20; `project.read` + `jobs.submit`):
// 1. **The input**: the asset (a clip's asset) on the branch, by the fingerprint its record holds.
// 2. **The language**: the request's, else the project's content language (`contentLanguageOf`:
//    the model's `contentLanguage` on the branch, arch §17.1), in fin-core's one spelling; none:
//    the analyzer detects it.
// 3. **The analyzer** (`chooseAnalyzer`), **its models** (8C Task 29, `model-choice.ts`: the
//    chosen ones serving the language; with none asked, the one available language is forced,
//    or two or more detect on their models' union; none chosen is `MODEL_MISSING` naming the
//    picker), its **params** (`resolveAnalyzerParams`), the feed's
//    plan (6C's `pcm16m` decoder class, no decode) and this host's **runtime class**: the
//    **recipe** and its artifact id (`recipe.ts`), computed here, never by the plugin.
// 4. **The evidence** (`fingerprintReach`, Gitea #684, the live check allowed) that the project
//    holds the asset's file, asked whatever the cache holds. An artifact already serving the
//    project answers `ready` at once (`cached: true`); with the evidence, so does one another
//    project made, which then serves this one. Without it nothing is served across projects and
//    nothing starts: `ARTIFACT_NOT_FOUND {asset, kind, reason: unverified}` (probe the asset
//    again so the server vets its file).
// 5. **The models** (Decision 11): while any is fetched the answer is `making` with each
//    model's size, licence and attribution, and nothing else starts (ask again once they are
//    ready); `MODEL_MISSING` when fetching is switched off.
// 6. **The feed first** (Decision 16): 6C's `PcmService` makes the `pcm16m` entry (`wait`), so
//    the job's `media.pcm` never waits on another job; with `wait: false` this goes on in the
//    background and the answer is `making` (`job: null` until it is submitted), one background
//    pipeline per artifact, which later calls join (review O2).
// 7. **The job**: `plugin.analyze` owned by the invoker, its rights invoker ∩ the plugin's
//    grants (an agent's limited to its session's subtree), deduped by the artifact id, so
//    concurrent requests share one job (and one row of `making.ts`). Its input is **admitted**
//    for the job (`calls-analysis.ts`, owner decision 2026-11-27): the live check is evidence a
//    job cannot repeat, so every run's job reaches exactly the input checked here. With `wait`
//    (the default) the answer is `ready` once the job succeeded (its error otherwise), or
//    `making` with the job after `RUN_WAIT_MS`.
import type { FinError, JobView, Principal } from "@finisher/contracts";
import type { JobRights, Permission } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { finError, finErrorRaw } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { ownerOf } from "../jobs/access.ts";
import { analyzeSubmitAs } from "./run-submit.ts";
import type { AnalysesService } from "./api.ts";
import { type AnalyzerRow, chooseAnalyzer } from "./choose.ts";
import { analyzerAuthorization, type CallDecision, drift, egressHost } from "../agent/egress-authorization.ts";
import { type ModelChoiceView, PICKER_FIX, type Selection, selectModels } from "./model-choice.ts";
import type { Making, MakingNote } from "./making.ts";
import type { MakingModels } from "./models.ts";
import type { OrtRuntime } from "./ort.ts";
import { resolveAnalyzerParams } from "./params.ts";
import type { ReachAsk } from "./reach.ts";
import { analyzeRunOf, canonicalLanguage, feedOf, recipeOf, runtimeClassOf } from "./recipe.ts";
import { type AnalysisJournal, recordCacheHit } from "./journal.ts";

/** How long a waiting `analysis.run` waits for its job before it answers `making`. */
export const RUN_WAIT_MS = 10 * 60_000;

export interface AnalysisRunRequest {
  readonly projectId: string;
  readonly branch?: string | undefined;
  readonly asset?: string | undefined;
  readonly clip?: string | undefined;
  readonly kind: string;
  readonly language?: string | undefined;
  readonly analyzer?: string | undefined;
  readonly params?: unknown;
  readonly wait?: boolean | undefined;
}

export interface RunModel {
  readonly id: string;
  readonly bytes: number;
  readonly licence: string;
  readonly attribution?: string;
}

export interface AnalysisRunReply {
  readonly state: "ready" | "making";
  readonly artifact: string;
  readonly kind: string;
  /** The analyzer's qualified id (fc §4.1). */
  readonly analyzer: string;
  readonly analyzerVersion: string;
  readonly fingerprint: string;
  readonly asset: string;
  readonly language?: string;
  /** It was cached before this call. */
  readonly cached: boolean;
  /** The `plugin.analyze` job making it (`null`: none, or not submitted yet). */
  readonly job: string | null;
  /** The models being fetched first (Decision 11). */
  readonly models?: ReadonlyArray<RunModel>;
}

interface AssetJson {
  readonly kind?: string;
  readonly fingerprint?: unknown;
  readonly duration?: unknown;
}

interface ProjectJson {
  /** `Project.contentLanguage` (model schema 15): a canonical BCP 47 tag, absent while unset. */
  readonly contentLanguage?: unknown;
  readonly assets?: Readonly<Record<string, AssetJson>>;
  readonly timelines?: ReadonlyArray<{ readonly tracks?: ReadonlyArray<{ readonly items?: ReadonlyArray<{ readonly id?: unknown; readonly asset?: unknown }> }> }>;
}

/** What a run needs of the feed (6C's `PcmService` for `pcm16m`). */
export interface RunFeed {
  /** The `pcm16m` plan of an asset: its decoder class (no decode). */
  readonly plan: (projectId: string, branch: string, asset: string) => Effect.Effect<{ readonly decoderClass: string }, FinError>;
  /** Makes the asset's `pcm16m` entry (`wait`: until it is cached). */
  readonly make: (principal: Principal, req: { readonly projectId: string; readonly branch: string; readonly asset: string; readonly wait: boolean }) => Effect.Effect<{ readonly state: "ready" | "making" }, FinError>;
}

export interface RunDeps {
  readonly analyses: AnalysesService;
  /** The project's model JSON on `branch` (its snapshot). */
  readonly project: (projectId: string, branch: string) => Effect.Effect<unknown, FinError>;
  /** `fingerprintReach` over the server's evidence. */
  readonly reach: (ask: ReachAsk) => Effect.Effect<ReadonlySet<string>, FinError>;
  readonly feed: RunFeed;
  readonly engine: Pick<JobEngine, "submit" | "wait">;
  /** The job's rights: `principal` ∩ `grants` (an agent's limited to its session, `rightsOf` of the host). */
  readonly rightsOf: (principal: Principal, grants: ReadonlyArray<Permission>) => JobRights;
  /** The input the submitted job may read (`calls-analysis.ts` `admit`). */
  readonly admit: (job: string, fingerprint: string) => void;
  readonly ort: () => OrtRuntime | FinError;
  /**
   * The model manager (none: an analyzer that declares models cannot run here): `need`
   * (`fetch: false` starts none) and the choice (`chosen`, `ready`: 8C Task 29).
   */
  readonly models?: { readonly need: (plugin: string, ids: ReadonlyArray<string>, opts?: { readonly fetch?: boolean }) => Effect.Effect<{ readonly state: "ready" } | MakingModels, FinError> } & ModelChoiceView;
  /** Whether `principal` is a plan-mode agent session, by the server's own session record (never the request). */
  readonly planSession?: (principal: Principal) => boolean;
  readonly making: Making;
  readonly waitMs?: number;
  readonly log?: (message: string) => void;
  /** The diagnostics journal: a cache hit is one `analysis.run` with `cacheHit: true` (8C Task 21). */
  readonly journal?: AnalysisJournal;
}

const isObj = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

/** A rational of seconds (`n` or `n/d`) in whole milliseconds, rounded up (every time of the artifact fits). */
export function durationMsOf(v: unknown): number | undefined {
  if (typeof v !== "string") return undefined;
  const m = /^(\d{1,15})(?:\/(\d{1,15}))?$/.exec(v);
  if (m === null) return undefined;
  const n = BigInt(m[1]!);
  const d = m[2] === undefined ? 1n : BigInt(m[2]);
  if (d === 0n) return undefined;
  const ms = (n * 1000n + d - 1n) / d;
  return ms <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(ms) : undefined;
}

/** The asset `req` names (by id or by a clip of it) and its record. */
function assetOf(project: ProjectJson, req: AnalysisRunRequest, branch: string): { asset: string; record: AssetJson } | FinError {
  if ((req.asset === undefined) === (req.clip === undefined)) {
    return finError("INVALID_REQUEST", "send either asset or clip", { field: req.asset === undefined ? "asset" : "clip", reason: "analysisRun" }, "name the asset, or a clip of it");
  }
  let asset = req.asset;
  if (req.clip !== undefined) {
    for (const tl of project.timelines ?? []) for (const tr of tl.tracks ?? []) for (const it of tr.items ?? []) if (it.id === req.clip && typeof it.asset === "string") asset = it.asset;
    if (asset === undefined) return finError("NOT_FOUND", `no clip ${req.clip} on ${branch}`, { item: req.clip }, "name a clip of the branch");
  }
  const assets = project.assets ?? {};
  const record = Object.hasOwn(assets, asset!) ? assets[asset!] : undefined;
  if (record === undefined) return finError("ASSET_NOT_FOUND", `no asset ${asset} on ${branch}`, asset === undefined ? {} : { asset }, "use the id of an existing asset");
  return { asset: asset!, record };
}

/** The content language of a project's model JSON (arch §17.1, sub-project 9 O19); none while it is unset. */
export function contentLanguageOf(project: unknown): string | undefined {
  const language = isObj(project) ? project.contentLanguage : undefined;
  return typeof language === "string" ? language : undefined;
}

const isFinError = (v: unknown): v is FinError => isObj(v) && typeof v.code === "string" && typeof v.message === "string";

const unverified = (asset: string, kind: string): FinError =>
  finError(
    "ARTIFACT_NOT_FOUND",
    `the server cannot tell that asset ${asset}'s file is this project's, so it neither serves nor makes its ${kind}`,
    { asset, kind, reason: "unverified" },
    "probe the asset's file again (fin asset reprobe) so this server vets it, then analyze it",
  );

/**
 * The error a run's job ended with, relayed as it is (its details are its catalogue row's, so
 * nothing is added: review B2, arch D51; as `media/pcm.ts` relays a feed's), or `JOB_FAILED
 * {job, state}` when it ended without one.
 */
export const jobError = (job: JobView): FinError => {
  const e = job.error;
  if (e === undefined || e === null) return finError("JOB_FAILED", `the analysis ended ${job.state}`, { job: job.id, state: job.state });
  // A detected language whose models are not chosen (8C Task 29): the job's error has no fix field; the picker is it.
  return finErrorRaw(e.code, e.message, e.details ?? {}, e.fix ?? (e.code === "ANALYSIS_LANGUAGE_NOT_CHOSEN" ? PICKER_FIX : undefined));
};

/**
 * The models `row` needs before it runs (Decision 11): ready, or `making` while they download.
 * A plan session's run never starts a download (owner, 2026-11-27): models not ready are
 * `MODEL_MISSING {models}`, for a draft or auto session, or the user, to fetch.
 */
export function needModels(deps: Pick<RunDeps, "models" | "planSession">, principal: Principal, row: AnalyzerRow): Effect.Effect<{ readonly state: "ready" } | MakingModels, FinError> {
  const ids = row.models.map((m) => m.id);
  if (deps.models === undefined) return Effect.fail(finError("MODEL_MISSING", "this server has no model store", { models: ids }));
  if (deps.planSession?.(principal) !== true) return deps.models.need(row.plugin.id, ids);
  return Effect.mapError(deps.models.need(row.plugin.id, ids, { fetch: false }), (e) => {
    if (e.code !== "MODEL_MISSING") return e;
    const names = (e.details as { models?: ReadonlyArray<string> }).models ?? ids;
    return finError(
      "MODEL_MISSING",
      `models ${names.join(", ")} are not ready on this server, and a plan session never downloads them`,
      { models: [...names] },
      // Chosen already (the selection checked it): a person or another session fetches them (8C Task 29: never `fin`'s choice).
      `a draft or auto session, or a person, fetches them (the client's models picker, or finisherd models fetch ${names.join(" ")} on the server); then run this again`,
    );
  });
}

/**
 * The models a run of `row` in `language` uses (8C Task 29, `model-choice.ts`): `row` narrowed
 * to them, and the language it forces (a detecting run with one available language). An
 * analyzer that declares none runs as it is.
 */
export function selectionOf(deps: Pick<RunDeps, "models">, row: AnalyzerRow, language: string | undefined): Effect.Effect<Selection, FinError> {
  if (row.models.length === 0) return Effect.succeed({ row, ...(language === undefined ? {} : { language }) });
  if (deps.models === undefined) return Effect.fail(finError("MODEL_MISSING", "this server has no model store", { models: row.models.map((m) => m.id) }));
  const got = selectModels(row, language, deps.models);
  return "code" in got ? Effect.fail(got as FinError) : Effect.succeed(got.language === undefined && language !== undefined ? { ...got, language } : got);
}

export function makeAnalysisRun(deps: RunDeps) {
  const waitMs = deps.waitMs ?? RUN_WAIT_MS;
  /**
   * Artifacts whose `wait: false` pipeline runs in the background now, one each (review O2),
   * with the notes of the callers waiting on it (settled when it settles: re-check 1).
   */
  const background = new Map<string, MakingNote[]>();

  /** Submits the run (owned by `principal`; `rights`: the invoker ∩ the plugin's grants by default), admits its input and notes its job. */
  const submit = (principal: Principal, row: AnalyzerRow, run: ReturnType<typeof analyzeRunOf>, projectId: string | undefined, rights?: JobRights, decided: CallDecision = {}): Effect.Effect<JobView, FinError> =>
    Effect.gen(function* () {
      const spec = { ...analyzeSubmitAs(row, run, rights ?? deps.rightsOf(principal, row.grants), projectId), ...egressHost(decided.authorization) };
      // From here plugin code may run: a one-time grant the call consumed is used up (8J Task 4 review).
      decided.spend?.();
      const job = yield* deps.engine.submit(ownerOf(principal), spec);
      deps.admit(job.id, run.input.fingerprint);
      deps.making.submitted(run.artifact, job);
      return job;
    });

  /** `decided`: the analyzer the command rules decided on (8J Task 4 review), checked against the one chosen here. */
  const run = (principal: Principal, req: AnalysisRunRequest, decided: CallDecision = {}): Effect.Effect<AnalysisRunReply, FinError> =>
    Effect.gen(function* () {
      const branch = req.branch ?? "main";
      const project = (yield* deps.project(req.projectId, branch)) as ProjectJson;
      const found = assetOf(isObj(project) ? project : {}, req, branch);
      if (isFinError(found)) return yield* Effect.fail(found);
      const { asset, record } = found;
      const fingerprint = record.fingerprint;
      const durationMs = durationMsOf(record.duration);
      if (record.kind !== "media" || typeof fingerprint !== "string" || durationMs === undefined) {
        return yield* Effect.fail(finError("ASSET_TYPE_UNSUPPORTED", `asset ${asset} is not a media file this server can analyze`, { asset, kind: record.kind ?? null }, "analyze an asset with a fingerprint and a duration"));
      }
      const asked = req.language ?? contentLanguageOf(project);
      const requested = asked === undefined ? undefined : yield* canonicalLanguage(asked);
      const chosen = yield* chooseAnalyzer(req.kind, requested, req.projectId, req.analyzer);
      const { row, language } = yield* selectionOf(deps, chosen, requested);
      const changed = drift(decided.authorization, analyzerAuthorization(row));
      if (changed !== undefined) return yield* Effect.fail(changed);
      const params = yield* resolveAnalyzerParams(row, req.params);
      const runtime = runtimeClassOf(row, deps.ort);
      if (isFinError(runtime)) return yield* Effect.fail(runtime);
      const plan = yield* deps.feed.plan(req.projectId, branch, asset);
      const made = yield* recipeOf({ row, params, fingerprint, language, feed: feedOf(plan.decoderClass), runtime });
      const base = { artifact: made.artifact, kind: req.kind, analyzer: row.id, analyzerVersion: row.contribution.version, fingerprint, asset, ...(language === undefined ? {} : { language }) };
      // 4. What serves the project, then the evidence whatever else the cache holds.
      const own = yield* deps.analyses.get(made.artifact, req.projectId);
      const reached = yield* Effect.result(deps.reach({ principal, projectId: req.projectId, assets: [{ asset, record, fingerprint }], live: own === undefined }));
      // A cache hit is recorded here; a job's `analysis.run` is recorded when it ends (`journal.ts`).
      const hit = (): void => {
        if (deps.journal !== undefined) recordCacheHit(deps.journal, (_level, m) => deps.log?.(m), { plugin: row.plugin.id, analyzer: row.contribution.id, language, durationMs, artifact: made.artifact });
      };
      if (own !== undefined) return (hit(), { ...base, state: "ready", cached: true, job: null }) satisfies AnalysisRunReply;
      if (reached._tag === "Failure") return yield* Effect.fail(reached.failure);
      if (!reached.success.has(fingerprint)) return yield* Effect.fail(unverified(asset, req.kind));
      const other = yield* deps.analyses.get(made.artifact);
      if (other !== undefined) {
        yield* deps.analyses.serve(req.projectId, made.artifact);
        hit();
        return { ...base, state: "ready", cached: true, job: null } satisfies AnalysisRunReply;
      }
      // 5. The models.
      if (row.models.length > 0) {
        const need = yield* needModels(deps, principal, row);
        if (need.state === "making") return { ...base, state: "making", cached: false, job: null, models: need.models } satisfies AnalysisRunReply;
      }
      // 6–7. The feed, then the job. Each caller is counted on the making row until it settles.
      const runParams = analyzeRunOf(row, made, durationMs);
      const note = () => deps.making.note({ artifact: made.artifact, kind: req.kind, analyzer: row.id, fingerprint, projectId: req.projectId });
      /** Runs `self` with this caller's note, settled as it ends. */
      const noted = <A>(self: Effect.Effect<A, FinError>) =>
        Effect.suspend(() => {
          const n = note();
          return Effect.onExit(self, (exit) => Effect.sync(() => deps.making.settled(n, Exit.isFailure(exit))));
        });
      const pipeline = Effect.gen(function* () {
        yield* deps.feed.make(principal, { projectId: req.projectId, branch, asset, wait: true });
        return yield* submit(principal, row, runParams, req.projectId, undefined, decided);
      });
      if (req.wait === false) {
        // The background work of an earlier call is joined, never repeated (review O2); a
        // joiner's note stays counted until that work settles (re-check 1).
        const joined = background.get(made.artifact);
        if (joined !== undefined) {
          joined.push(note());
          return { ...base, state: "making", cached: false, job: null } satisfies AnalysisRunReply;
        }
        // This caller's note goes on with the background work, or settles with this call.
        const n = note();
        const settle = (exit: Exit.Exit<unknown, unknown>) => Effect.sync(() => deps.making.settled(n, Exit.isFailure(exit)));
        const feed = yield* Effect.onExit(deps.feed.make(principal, { projectId: req.projectId, branch, asset, wait: false }), (exit) => (Exit.isFailure(exit) ? settle(exit) : Effect.void));
        if (feed.state === "ready") {
          const job = yield* Effect.onExit(submit(principal, row, runParams, req.projectId, undefined, decided), settle);
          return { ...base, state: "making", cached: false, job: job.id } satisfies AnalysisRunReply;
        }
        const notes = [n];
        background.set(made.artifact, notes);
        Effect.runPromise(
          Effect.onExit(pipeline, (exit) =>
            Effect.sync(() => {
              background.delete(made.artifact);
              for (const n of notes) deps.making.settled(n, Exit.isFailure(exit));
            }),
          ),
        ).catch((e: unknown) => deps.log?.(`finisherd: analysis: ${made.artifact} did not start (${(e as { code?: string }).code ?? "error"})`));
        return { ...base, state: "making", cached: false, job: null } satisfies AnalysisRunReply;
      }
      const job = yield* noted(pipeline);
      const waited = yield* Effect.result(deps.engine.wait([job.id], { timeoutMs: waitMs }));
      if (waited._tag === "Failure") {
        if (waited.failure.code === "WAIT_TIMEOUT") return { ...base, state: "making", cached: false, job: job.id } satisfies AnalysisRunReply;
        return yield* Effect.fail(waited.failure);
      }
      const done = waited.success[0] as JobView;
      if (done.state !== "succeeded") return yield* Effect.fail(jobError(done));
      // A deduped request joined a job another project started: this project is served too.
      yield* deps.analyses.serve(req.projectId, made.artifact);
      return { ...base, state: "ready", cached: false, job: job.id } satisfies AnalysisRunReply;
    });

  return { run, submit };
}

export type AnalysisRun = ReturnType<typeof makeAnalysisRun>;
