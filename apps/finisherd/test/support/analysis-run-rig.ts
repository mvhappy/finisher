// The `analysis.run` rig (plan 8C Task 17-run): the cold rig's real job engine, plugin host,
// analysis cache and probe plugin, with the run's other sources faked (the project snapshot,
// the evidence, 6C's feed, the model manager, a library) and every call to them recorded.
import type { JobView, Principal } from "@finisher/contracts";
import type { EntryMeta } from "@finisher/core-types";
import { Effect } from "effect";
import { expect } from "vitest";
import { analysesOver } from "../../src/analysis/api.ts";
import { type AnalyzerRow, setAnalyzerSource } from "../../src/analysis/choose.ts";
import { makeMaking } from "../../src/analysis/making.ts";
import type { ModelChoiceView } from "../../src/analysis/model-choice.ts";
import type { MakingModels } from "../../src/analysis/models.ts";
import type { ReachAsk } from "../../src/analysis/reach.ts";
import { analysisHandlers } from "../../src/analysis/rpc.ts";
import { makeAnalysisRun, type AnalysisRunRequest, type RunDeps } from "../../src/analysis/run.ts";
import { type AnalysisRunLibraryRequest, makeAnalysisRunLibrary, type RunLibraryDeps } from "../../src/analysis/run-library.ts";
import type { Located, StageState } from "../../src/library/api.ts";
import { finError } from "../../src/errors.ts";
import { LOCAL } from "../../src/principal.ts";
import { refusedErrors } from "../../src/strict-errors.ts";
import { ANALYZER, closeColdRigs, coldRig, GRANTS, ID, MODEL, TRANSCRIPT, VERSION, writes } from "./plugin-cold-rig.ts";

export const P1 = "01p1aaaaaaaaaaaaaaaaaaaaaa";
export const P2 = "01p2bbbbbbbbbbbbbbbbbbbbbb";
export const FP = `fp2:${"1".repeat(64)}`;

/** The probe's analyzer, with params that drive the probe and defaults that write the transcript. */
export const RUN_ANALYZER = {
  ...ANALYZER,
  params: { type: "object", additionalProperties: false, properties: { n: { type: "integer" }, probe: { type: "object", additionalProperties: false, properties: { text: { type: "string" }, blake3: { type: "string" }, sleepMs: { type: "integer" }, release: { type: "string" }, calls: { type: "array", items: { type: "object", additionalProperties: false, properties: { method: { type: "string" }, params: { type: "object", additionalProperties: false, properties: { fingerprint: { type: "string" }, rate: { type: "integer" }, channels: { type: "integer" } } } } } } } } } },
  defaults: { n: 1, probe: writes() },
};

const uninstall: Array<() => void> = [];
/** `afterEach`: the analyzer source, the making rows and the cold rigs go. */
export async function closeRunRigs(): Promise<void> {
  for (const u of uninstall.splice(0).reverse()) u();
  await closeColdRigs();
}

const project = (assets: Record<string, unknown>) => ({ assets, timelines: [{ tracks: [{ kind: "audio", items: [{ id: "c1", asset: "a1" }] }] }] });

export interface Opts {
  readonly models?: boolean;
  readonly need?: (plugin: string, ids: ReadonlyArray<string>) => { readonly state: "ready" } | MakingModels;
  /** The model choice (8C Task 29; default: every model chosen and ready). */
  readonly choice?: ModelChoiceView;
  /** The analyzer's models and languages in place of the probe's one model (Task 29). */
  readonly modelSet?: { readonly models: ReadonlyArray<Record<string, unknown>>; readonly languages?: ReadonlyArray<string> };
  /** Whether the server holds evidence for an ask (default: yes). */
  readonly evidence?: (ask: ReachAsk) => boolean;
  /** The first project's content language, in its model JSON (`Project.contentLanguage`). */
  readonly contentLanguage?: string;
  readonly feedState?: "ready" | "making";
  /** How long a waiting feed takes to be made (default: at once). */
  readonly feedDelayMs?: number;
  /** Whether a waiting feed of this request fails (`FEED_FAILED`, an `ASSET_UNREADABLE`). */
  readonly feedFails?: (r: { readonly projectId: string; readonly wait: boolean }) => boolean;
  /** The job's rights throw (a host that cannot compute them). */
  readonly rightsThrow?: boolean;
  readonly waitMs?: number;
  /** The diagnostics journal a cache hit is recorded in (8C Task 21). */
  readonly journal?: RunDeps["journal"];
  /** The library run's sources (default: no file located, no feed, no stage rows). */
  readonly library?: Partial<Pick<RunLibraryDeps, "libraries" | "entriesFor">>;
}

export async function runRig(o: Opts = {}) {
  const set = o.modelSet;
  const refs = set?.models ?? (o.models === true ? [MODEL] : []);
  const analyzer = set === undefined ? (o.models === true ? { ...RUN_ANALYZER, models: [MODEL.id] } : RUN_ANALYZER) : { ...RUN_ANALYZER, models: refs.map((m) => m.id), appliesTo: { ...RUN_ANALYZER.appliesTo, ...(set.languages === undefined ? {} : { languages: set.languages }) } };
  const manifest = { contributes: { analyzers: [analyzer] }, ...(refs.length > 0 ? { models: refs } : {}) };
  const rig = await coldRig({ manifest });
  const row: AnalyzerRow = {
    id: `${ID}:transcribe`,
    plugin: { id: ID, version: VERSION, source: "registry", bundled: true },
    grants: [...GRANTS, { perm: "jobs:submit" }],
    contribution: manifest.contributes.analyzers[0] as never,
    models: refs as never,
  };
  uninstall.push(setAnalyzerSource(() => [row]));
  const analyses = analysesOver(rig.cache, rig.serverData, () => {});
  const projects: Record<string, unknown> = {
    [P1]: {
      ...project({ a1: { kind: "media", fingerprint: FP, duration: "10" }, still: { kind: "image", fingerprint: `fp2:${"9".repeat(64)}` } }),
      ...(o.contentLanguage === undefined ? {} : { contentLanguage: o.contentLanguage }),
    },
    [P2]: project({ a1: { kind: "media", fingerprint: FP, duration: "10" } }),
  };
  const calls: string[] = [];
  /** Each `need`'s model ids (Task 29). */
  const needs: string[][] = [];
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
      make: (_principal, r) =>
        Effect.flatMap(Effect.sync(() => calls.push(`feed:${r.asset}:${r.wait}`)), () =>
          r.wait
            ? Effect.flatMap(Effect.sleep(o.feedDelayMs ?? 0), () => (o.feedFails?.(r) === true ? Effect.fail(finError("ASSET_UNREADABLE", "the feed could not be made", {})) : Effect.succeed({ state: "ready" as const })))
            : Effect.succeed({ state: o.feedState ?? ("ready" as const) }),
        ),
    },
    engine: {
      submit: (owner, spec) => Effect.flatMap(Effect.sync(() => calls.push("submit")), () => rig.engine.submit(owner, spec)),
      wait: (ids, opts) => rig.engine.wait(ids, opts),
    },
    rightsOf: (p, grants) => {
      if (o.rightsThrow === true) throw new Error("no rights here");
      return rig.host.rightsOf({ kind: p.kind, id: p.id, scopes: p.scopes, projects: p.projects }, grants);
    },
    admit: (job, fp) => void admitted.set(job, fp),
    ort: () => ({ dir: rig.ortDir, version: "1.31.0" }),
    ...(refs.length > 0
      ? {
          models: {
            need: (plugin: string, ids: ReadonlyArray<string>) => Effect.sync(() => (needs.push([...ids]), o.need?.(plugin, ids) ?? { state: "ready" as const })),
            chosen: o.choice?.chosen ?? (() => true),
            ready: o.choice?.ready ?? (() => true),
          },
        }
      : {}),
    making,
    ...(o.waitMs === undefined ? {} : { waitMs: o.waitMs }),
    ...(o.journal === undefined ? {} : { journal: o.journal }),
  };
  const runs = makeAnalysisRun(deps);
  const run = (req: Partial<AnalysisRunRequest>, principal: Principal = LOCAL) => Effect.runPromise(Effect.result(runs.run(principal, { projectId: P1, asset: "a1", kind: "transcript", ...req }))).then(strict);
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
      libraries: o.library?.libraries ?? { locate: () => Effect.succeed(undefined as Located | undefined), prioritize: () => Effect.void, stageStates: () => Effect.succeed([] as StageState[]) },
      entriesFor: o.library?.entriesFor ?? (() => Effect.succeed([] as EntryMeta[])),
      pollMs: 20,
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
  const library = (req: Partial<AnalysisRunLibraryRequest>, principal: Principal = LOCAL) =>
    Effect.runPromise(Effect.result(runLibrary.run(principal, { library: "lib1", fingerprint: FP, kind: "transcript", ...req }))).then(strict);
  return { rig, analyses, calls, admitted, asked, run, ok, job, handlers, making, row, library, needs };
}

/**
 * Every error a run raises is in its catalogue row's shape (review B2, arch D51): what
 * `FIN_STRICT_ERRORS=1` would turn into `INTERNAL` fails the test here.
 */
function strict<R extends { readonly _tag: string }>(r: R): R {
  if (r._tag === "Failure") {
    const e = (r as unknown as { failure: { code: string; message: string; details?: unknown } }).failure;
    expect(refusedErrors({ code: e.code, message: e.message, details: e.details ?? {} }), JSON.stringify(e)).toEqual([]);
  }
  return r;
}

export const slow = (ms: number) => ({ probe: writes(TRANSCRIPT, { sleepMs: ms }) });

