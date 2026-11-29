// `analysis.runLibrary {library, fingerprint, kind, language?, analyzer?, params?, wait?}`
// (plan 8C Task 17-run, Decisions 16, 20, 21; `library.read` + `jobs.submit`; owner decision
// 2026-11-27 to build it here): the analysis of a library file, which serves no project.
// - **Reach**: the library by id or name in the caller's reach (`LIBRARY_NOT_FOUND` otherwise,
//   as for one that does not exist), and a live catalogue row of the fingerprint in it
//   (`fingerprintReach`'s evidence 2 for that library alone; else `ARTIFACT_NOT_FOUND
//   {fingerprint}`, whatever the cache holds).
// - **The feed first** (Decision 16): the file's current `pcm16m` entry, made by the library's
//   own `pcm16m` stage (`prioritize`, then waited for: the stage's row failing or being skipped
//   is `ANALYSIS_FAILED {stage: feed, reason: <its code>}`); the entry is the one the job's
//   `media.pcm` reads (the newest current one, of the recipe's decoder class), whose decoder
//   class the recipe names, and the input's duration is its length. No language comes from a project: the request's, else detected.
// - **A cache hit** (any project's artifact of that recipe) answers `ready` at once; nothing is
//   served (no project).
// - **The job**: `plugin.analyze` owned by the invoker, its rights the invoker ∩ the plugin's
//   grants with library reach only (`libraryOnlyRights`: no project, no branch, this library),
//   so its `media.pcm` reaches the file by its catalogue row alone; deduped by the artifact id.
import type { FinError, JobView, Principal } from "@finisher/contracts";
import type { EntryMeta } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { finError } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import type { Libraries } from "../library/api.ts";
import { libraryOnlyRights } from "../plugins/host/rights.ts";
import { pcm16mEntryFor } from "../plugins/host/calls-analysis.ts";
import type { AnalysesService } from "./api.ts";
import { chooseAnalyzer } from "./choose.ts";
import { analyzerAuthorization, type CallDecision, drift } from "../agent/egress-authorization.ts";
import type { Making } from "./making.ts";
import { resolveAnalyzerParams } from "./params.ts";
import type { ReachAsk } from "./reach.ts";
import { ANALYSIS_FEED, analyzeRunOf, canonicalLanguage, feedOf, recipeOf, runtimeClassOf } from "./recipe.ts";
import { type AnalysisRun, type AnalysisRunReply, jobError, needModels, type RunDeps, RUN_WAIT_MS, selectionOf } from "./run.ts";

/** How often a run polls for the library's `pcm16m` entry while its stage makes it. */
export const FEED_POLL_MS = 250;

export interface AnalysisRunLibraryRequest {
  readonly library: string;
  readonly fingerprint: string;
  readonly kind: string;
  readonly language?: string | undefined;
  readonly analyzer?: string | undefined;
  readonly params?: unknown;
  readonly wait?: boolean | undefined;
}

/** As `analysis.run`'s, with the library; no `artifact` yet while the file's feed is made (`wait: false`). */
export type AnalysisRunLibraryReply = Omit<AnalysisRunReply, "asset" | "artifact"> & { readonly library: string; readonly artifact?: string };

export interface RunLibraryDeps extends Pick<RunDeps, "reach" | "rightsOf" | "ort" | "models" | "planSession" | "making" | "waitMs" | "log"> {
  readonly analyses: AnalysesService;
  readonly engine: Pick<JobEngine, "submit" | "wait">;
  /** The library `ref` names in `principal`'s reach (`library/reach.ts` `libraryOf`). */
  readonly libraryOf: (principal: Principal, ref: string) => Effect.Effect<{ readonly id: string }, FinError>;
  readonly libraries: Pick<Libraries, "locate" | "prioritize" | "stageStates">;
  /** The media cache's entries of a fingerprint. */
  readonly entriesFor: (fingerprint: string) => Effect.Effect<ReadonlyArray<EntryMeta>, FinError>;
  readonly pollMs?: number;
}

const outOfReach = (fingerprint: string): FinError =>
  finError("ARTIFACT_NOT_FOUND", "no file of that fingerprint is in the library", { fingerprint }, "name a fingerprint the library's catalogue holds (fin library files lists each file's fp)");

export function makeAnalysisRunLibrary(deps: RunLibraryDeps, runs: Pick<AnalysisRun, "submit">) {
  const waitMs = deps.waitMs ?? RUN_WAIT_MS;
  const pollMs = deps.pollMs ?? FEED_POLL_MS;

  /** The entry the job's `media.pcm` will read too: the newest current one (`pcm16mEntryFor`, review O4). */
  const entry = (fingerprint: string): Effect.Effect<EntryMeta | undefined, FinError> => Effect.map(deps.entriesFor(fingerprint), (all) => pcm16mEntryFor(all));
  /** Library runs whose `wait: false` work goes on in the background now, by library, file and request (review O2). */
  const background = new Set<string>();

  /** The file's `pcm16m` entry, made by its library's stage first (`wait`: until it is, else `undefined` while it is made). */
  const feed = (library: string, fingerprint: string, wait: boolean): Effect.Effect<EntryMeta | undefined, FinError> =>
    Effect.gen(function* () {
      const have = yield* entry(fingerprint);
      if (have !== undefined) return have;
      yield* deps.libraries.prioritize(fingerprint, ANALYSIS_FEED);
      if (!wait) return undefined;
      const until = Date.now() + waitMs;
      for (;;) {
        const got = yield* entry(fingerprint);
        if (got !== undefined) return got;
        const row = (yield* deps.libraries.stageStates(fingerprint)).find((s) => s.library === library && s.stage === ANALYSIS_FEED);
        if (row !== undefined && (row.state === "failed" || row.state === "skipped")) {
          // The stage row's code is the reason (its own details stay the stage's: review B2).
          return yield* Effect.fail(finError("ANALYSIS_FAILED", `the library could not make the file's ${ANALYSIS_FEED} feed (${row.state})`, { stage: "feed", reason: row.code ?? row.state }, "check the file with fin library show"));
        }
        if (Date.now() >= until) return yield* Effect.fail(finError("WAIT_TIMEOUT", "the file's analysis feed is still being made", { timeoutMs: waitMs }, "ask again in a while"));
        yield* Effect.sleep(pollMs);
      }
    });

  /** `decided`: the analyzer the command rules decided on (8J Task 4 review), checked against the one chosen here. */
  const run = (principal: Principal, req: AnalysisRunLibraryRequest, decided: CallDecision = {}): Effect.Effect<AnalysisRunLibraryReply, FinError> =>
    Effect.gen(function* () {
      const lib = yield* deps.libraryOf(principal, req.library);
      const { fingerprint } = req;
      const located = yield* deps.libraries.locate({ fingerprint }, (l) => l === lib.id);
      const reached = yield* deps.reach({ principal, projectId: "", assets: [{ asset: "", record: null, fingerprint }], live: false, libraries: [lib.id] });
      if (located === undefined || located.library !== lib.id || !reached.has(fingerprint)) return yield* Effect.fail(outOfReach(fingerprint));
      const requested = req.language === undefined ? undefined : yield* canonicalLanguage(req.language);
      // The chosen models serving the language (8C Task 29), as `analysis.run` takes them.
      const { row, language } = yield* selectionOf(deps, yield* chooseAnalyzer(req.kind, requested, undefined, req.analyzer), requested);
      const changed = drift(decided.authorization, analyzerAuthorization(row));
      if (changed !== undefined) return yield* Effect.fail(changed);
      const params = yield* resolveAnalyzerParams(row, req.params);
      const runtime = runtimeClassOf(row, deps.ort);
      if (!("ort" in runtime)) return yield* Effect.fail(runtime);
      const meta = yield* feed(lib.id, fingerprint, req.wait !== false);
      const base = { kind: req.kind, analyzer: row.id, analyzerVersion: row.contribution.version, fingerprint, library: lib.id, ...(language === undefined ? {} : { language }) };
      if (meta === undefined) {
        // `wait: false`: the stage makes the feed, and the run goes on in the background once it
        // is there: once per library, file and request, which repeated calls join (review O2).
        const key = JSON.stringify([lib.id, fingerprint, req.kind, language ?? null, row.id, params]);
        if (!background.has(key)) {
          background.add(key);
          // The background run keeps the decision, never its spend: this call has answered.
          Effect.runPromise(run(principal, { ...req, wait: true }, decided.authorization === undefined ? {} : { authorization: decided.authorization }))
            .catch((e: unknown) => deps.log?.(`finisherd: analysis: a library run did not start (${(e as { code?: string }).code ?? "error"})`))
            .finally(() => background.delete(key));
        }
        return { ...base, state: "making", cached: false, job: null } satisfies AnalysisRunLibraryReply;
      }
      const made = yield* recipeOf({ row, params, fingerprint, language, feed: feedOf(meta.decoderClass), runtime });
      const hit = yield* deps.analyses.get(made.artifact);
      if (hit !== undefined) return { ...base, artifact: made.artifact, state: "ready", cached: true, job: null } satisfies AnalysisRunLibraryReply;
      if (row.models.length > 0) {
        const need = yield* needModels(deps, principal, row);
        if (need.state === "making") return { ...base, artifact: made.artifact, state: "making", cached: false, job: null, models: need.models } satisfies AnalysisRunLibraryReply;
      }
      const frames = meta.files.reduce((n, f) => n + f.bytes, 0) / 4;
      const durationMs = Math.ceil((frames * 1000) / 16_000);
      // The note and its settle are one effect: nothing between them can leave a row (re-check 3).
      const job: JobView = yield* Effect.suspend(() => {
        const n = deps.making.note({ artifact: made.artifact, kind: req.kind, analyzer: row.id, fingerprint });
        return Effect.onExit(
          Effect.suspend(() => runs.submit(principal, row, analyzeRunOf(row, made, durationMs), undefined, libraryOnlyRights(deps.rightsOf(principal, row.grants), [lib.id]), decided)),
          (exit) => Effect.sync(() => deps.making.settled(n, Exit.isFailure(exit))),
        );
      });
      if (req.wait === false) return { ...base, artifact: made.artifact, state: "making", cached: false, job: job.id } satisfies AnalysisRunLibraryReply;
      const waited = yield* Effect.result(deps.engine.wait([job.id], { timeoutMs: waitMs }));
      if (waited._tag === "Failure") {
        if (waited.failure.code === "WAIT_TIMEOUT") return { ...base, artifact: made.artifact, state: "making", cached: false, job: job.id } satisfies AnalysisRunLibraryReply;
        return yield* Effect.fail(waited.failure);
      }
      const done = waited.success[0] as JobView;
      if (done.state !== "succeeded") return yield* Effect.fail(jobError(done));
      return { ...base, artifact: made.artifact, state: "ready", cached: false, job: job.id } satisfies AnalysisRunLibraryReply;
    });

  return { run };
}
