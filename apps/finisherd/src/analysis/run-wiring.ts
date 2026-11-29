// The run half's sources in the server (plan 8C Task 17-run), kept out of `handler-ctx.ts`:
// - `analyzerSourceOf`: the enabled analyzers `analyzersFor` answers (every enabled, active
//   code plugin's installed manifest's analyzers, the models each names, the grants approved),
//   installed by the plugin wiring when the analyze kind is registered;
// - `analysisRunsOf`: `analysis.run` and `analysis.runLibrary` over the plugin host (its rights,
//   and the analysis calls' `admit`), the job engine, 6C's `PcmService` for `pcm16m`, the
//   library service, the media cache, the shared model manager (its models registered for the
//   plugin, then `need`) and the server's fingerprint evidence.
import type { FinError, Principal, Session } from "@finisher/contracts";
import { isAgentSession } from "@finisher/contracts";
import type { ModelRef, Permission } from "@finisher/core-types";
import { Effect } from "effect";
import { attempt, finError } from "../errors.ts";
import { ownerOf } from "../jobs/access.ts";
import type { JobEngine } from "../jobs/api.ts";
import { installedManifest } from "../jobs/kinds/analyze.ts";
import type { LibraryService } from "../library/service.ts";
import { libraryOf } from "../library/reach.ts";
import type { MediaCacheService } from "../media/cache.ts";
import type { PcmService } from "../media/pcm.ts";
import type { AnalysisCalls } from "../plugins/host/calls-analysis.ts";
import type { PluginHost } from "../plugins/host/processes.ts";
import { sessionReach } from "../plugins/host/rights.ts";
import { grantsOf } from "../plugins/store-sync.ts";
import type { PluginTables } from "../plugins/tables.ts";
import type { AnalysesService } from "./api.ts";
import { type AnalyzerRow, type AnalyzerSource, analyzersFor, qualifiedAnalyzer } from "./choose.ts";
import { makeMaking } from "./making.ts";
import type { ModelManager } from "./models.ts";
import type { ReachAsk } from "./reach.ts";
import type { RunHandlers } from "./rpc.ts";
import { ANALYSIS_FEED } from "./recipe.ts";
import { makeAnalysisRun } from "./run.ts";
import { makeAnalysisRunLibrary } from "./run-library.ts";
import type { AnalysisJournal } from "./journal.ts";
import { shortName } from "../plugins/provenance.ts";

/** Every enabled analyzer of this server (8C knows no per-project enablement: 8I narrows it in `analyzersFor`). */
export function analyzerSourceOf(d: { readonly serverData: string; readonly tables: Pick<PluginTables, "installed" | "installedFull" | "grants"> }): AnalyzerSource {
  return () => {
    const rows: AnalyzerRow[] = [];
    for (const r of d.tables.installed()) {
      if (r.kind !== "code" || !r.enabled || r.state !== "active") continue;
      const manifest = installedManifest({ serverData: d.serverData, tables: d.tables }, `${r.id}@${r.version}`);
      const analyzers = manifest?.contributes?.analyzers ?? [];
      if (analyzers.length === 0) continue;
      const grants: Permission[] = grantsOf(d.tables.grants(r.id));
      const models = new Map((manifest?.models ?? []).map((m) => [m.id, m]));
      for (const a of analyzers) {
        const named = (a.models ?? []).map((id) => models.get(id)).filter((m): m is ModelRef => m !== undefined);
        rows.push({ id: qualifiedAnalyzer(r.id, a.id), plugin: { id: r.id, version: r.version, source: r.source, bundled: shortName.flag(r) }, grants, contribution: a, models: named });
      }
    }
    return rows;
  };
}

export interface RunSources {
  readonly analyses: AnalysesService;
  readonly host: Pick<PluginHost, "rightsOf"> & { readonly calls: { readonly analysis: Pick<AnalysisCalls, "admit"> } };
  readonly engine: Pick<JobEngine, "submit" | "wait" | "get" | "onDone">;
  readonly pcm: Pick<PcmService, "planFeed" | "request"> | undefined;
  readonly library: LibraryService;
  readonly media: Pick<MediaCacheService, "cache">;
  readonly models: () => ModelManager | undefined;
  readonly project: (projectId: string, branch: string) => Effect.Effect<unknown, FinError>;
  readonly reach: (ask: ReachAsk) => Effect.Effect<ReadonlySet<string>, FinError>;
  readonly sessionOf: (p: Principal) => Session | undefined;
  readonly ort: RunHandlersOrt;
  readonly log?: (message: string) => void;
  /** The diagnostics journal (cache hits' `analysis.run`, 8C Task 21). */
  readonly journal?: AnalysisJournal;
}

type RunHandlersOrt = Parameters<typeof makeAnalysisRun>[0]["ort"];

const noFeed = (): FinError => finError("SERVER_UNAVAILABLE", "this server makes no PCM feeds (no media service)", {});

/** The run half's handlers over the server's sources. */
export function analysisRunsOf(s: RunSources): RunHandlers {
  const making = makeMaking({ engine: s.engine, serve: (p, a) => Effect.asVoid(s.analyses.serve(p, a)), ...(s.log === undefined ? {} : { log: s.log }) });
  const rightsOf = (p: Principal, grants: ReadonlyArray<Permission>) =>
    s.host.rightsOf({ kind: p.kind, id: p.id, scopes: p.scopes, projects: p.projects }, grants, isAgentSession(p) ? sessionReach(s.sessionOf(p)) : undefined);
  const models = {
    need: (plugin: string, ids: ReadonlyArray<string>, opts?: { readonly fetch?: boolean }) =>
      Effect.suspend(() => {
        const m = s.models();
        if (m === undefined) return Effect.fail(finError("MODEL_MISSING", "this server has no model store", { models: [...ids] }));
        // The plugin's models, as every analyzer of it names them (registering replaces its set).
        const rows = analyzersFor(undefined).filter((r) => r.plugin.id === plugin);
        const refs = new Map(rows.flatMap((r) => r.models.map((x) => [x.id, x] as const)));
        if (rows[0] !== undefined) m.register(plugin, rows[0].plugin.source, [...refs.values()]);
        return m.need(plugin, ids, opts);
      }),
    // The choice (8C Task 29): a person's, in control.db; nothing is chosen without a store.
    chosen: (plugin: string, sha256: string) => s.models()?.isChosen(plugin, sha256) === true,
    ready: (sha256: string) => s.models()?.isReady(sha256) === true,
  };
  // The session's mode as this server records it (owner, 2026-11-27: a plan session never downloads a model).
  const planSession = (p: Principal) => isAgentSession(p) && s.sessionOf(p)?.mode === "plan";
  const runs = makeAnalysisRun({
    analyses: s.analyses,
    project: s.project,
    reach: s.reach,
    feed: {
      plan: (projectId, branch, asset) => (s.pcm === undefined ? Effect.fail(noFeed()) : Effect.map(s.pcm.planFeed(projectId, branch, asset, ANALYSIS_FEED), (p) => ({ decoderClass: p.decoderClass }))),
      make: (principal, r) =>
        s.pcm === undefined ? Effect.fail(noFeed()) : Effect.map(s.pcm.request(ownerOf(principal), { projectId: r.projectId, asset: r.asset, branch: r.branch, recipe: ANALYSIS_FEED, wait: r.wait }), (a) => ({ state: a.state })),
    },
    engine: s.engine,
    rightsOf,
    admit: (job, fp) => s.host.calls.analysis.admit(job, fp),
    ort: s.ort,
    models,
    planSession,
    making,
    ...(s.log === undefined ? {} : { log: s.log }),
    ...(s.journal === undefined ? {} : { journal: s.journal }),
  });
  const library = makeAnalysisRunLibrary(
    {
      analyses: s.analyses,
      engine: s.engine,
      reach: s.reach,
      rightsOf,
      ort: s.ort,
      models,
      planSession,
      making,
      libraryOf: (p, ref) => libraryOf(s.library, p, ref),
      libraries: s.library,
      entriesFor: (fingerprint) => {
        const cache = s.media.cache;
        return cache === undefined ? Effect.succeed([]) : attempt(() => cache.entriesFor({ fingerprint }));
      },
      ...(s.log === undefined ? {} : { log: s.log }),
    },
    runs,
  );
  return { run: runs.run, runLibrary: library.run, making };
}
