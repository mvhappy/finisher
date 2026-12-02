// The analysis RPCs' read half (plan 8C Task 17, 17-read; Decisions 3, 17, 20 and 22; rules in
// `@finisher/contracts` `analysis.ts`), over the server's `Analyses` service (`api.ts`):
// - `analysis.get` by ref answers only an artifact that serves the project; by asset it resolves
//   the asset's fingerprint in the project and asks `fingerprintReach` (`reach.ts`; owner decision
//   2026-11-26, Gitea #684) whether the server has its own evidence the project holds that file.
//   With it, the newest artifact of the kind made from the fingerprint with no project filter,
//   which then serves the project; without it, only the newest that already serves the project,
//   else the miss's own `ARTIFACT_NOT_FOUND` (no serve link). The evidence is asked whatever
//   other projects' artifacts the cache holds (its file is read only while nothing serves the
//   project); evidence that cannot be read (a stalled volume) is that error unless something
//   serves the project. No runtime class narrows the find while the host loads no ONNX
//   Runtime (17-run prefers a matching one). Pages and `expect` are fin-node's (`transcriptPage`).
// - `analysis.marks`: fin-core's marks of a transcript that serves the project.
// - `analysis.status`: the ready half (what the project can get: the newest artifact of each kind
//   of its assets' fingerprints it reaches, by asset, and what serves it, by ref; untouched). The
//   reach here reads no file (no live check): an asset reached only by its file lists once a get
//   has served it. `making`: what this server is making for the project (`making.ts`). Without
//   a project, the cache's totals.
// - `analysis.run` and `analysis.runLibrary` (17-run): `run.ts`, `run-library.ts`; a server
//   without the plugin host's job engine answers `SERVER_UNAVAILABLE`.
import type {
  AnalysisGetRequest,
  AnalysisMarksRequest,
  AnalysisReady,
  AnalysisRunLibraryRequestWire,
  AnalysisRunRequestWire,
  AnalysisStatusReply,
  AnalysisStatusRequest,
  FinError,
} from "@finisher/contracts";
import { ANALYSIS_PAGE_MAX_BYTES } from "@finisher/contracts";
import type { AnalysisEntry } from "@finisher/fin-node";
import { Effect } from "effect";
import { authorizationIn, type CallDecision } from "../agent/egress-authorization.ts";
import { chainOf, spendGrant } from "../chain/chain.ts";
import { finError } from "../errors.ts";
import type { HandlerCtx } from "../handler-ctx.ts";
import { ANONYMOUS } from "../principal.ts";
import type { AnalysesService } from "./api.ts";
import type { Making } from "./making.ts";
import type { ReachAsk } from "./reach.ts";
import type { AnalysisRun } from "./run.ts";
import type { AnalysisRunLibraryRequest, makeAnalysisRunLibrary } from "./run-library.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

/** An asset of a project as its record holds it (only the fingerprint is read). */
export interface AssetFingerprint {
  readonly fingerprint?: unknown;
}

export interface AnalysisRpcDeps {
  readonly analyses: AnalysesService;
  /** The project's assets on `branch` (its snapshot's `project.assets`). */
  readonly assets: (projectId: string, branch: string) => Effect.Effect<Readonly<Record<string, AssetFingerprint>>, FinError>;
  /** `fingerprintReach` over the server's evidence (`reach.ts`): the fingerprints the project reaches across projects. */
  readonly reach: (ask: ReachAsk) => Effect.Effect<ReadonlySet<string>, FinError>;
  readonly guard: Guard;
  /** The run half (17-run), once the server's job engine and plugin host are up. */
  readonly runs?: () => RunHandlers | undefined;
}

export interface RunHandlers {
  readonly run: AnalysisRun["run"];
  readonly runLibrary: ReturnType<typeof makeAnalysisRunLibrary>["run"];
  readonly making: Pick<Making, "list">;
}

const noRuns = (): FinError => finError("SERVER_UNAVAILABLE", "this server does not run analyses (no job engine or plugin host)", {});

/** The chain's principal (`anonymous` outside it: reaches no library). */
const principalOf = (options: object) => chainOf(options)?.principal ?? ANONYMOUS;

const invalid = (message: string, field: string) => finError("INVALID_REQUEST", message, { field, reason: "analysisGet" }, "send a ref, or an asset with its kind");

const notCached = (asset: string, kind: string): FinError =>
  finError(
    "ARTIFACT_NOT_FOUND",
    `no ${kind} of asset ${asset} is cached on this server`,
    { asset, kind },
    `analyze the asset first; no analyzer runs on this server yet, so a ${kind} comes only from another server's cache`,
  );

const refNotFound = (ref: string): FinError =>
  finError("ARTIFACT_NOT_FOUND", `no cached artifact ${ref} for this project`, { artifact: ref }, "ask by the asset and kind instead (analysis.get with asset and kind)");

export function analysisHandlers({ analyses, assets, reach, guard, runs }: AnalysisRpcDeps) {
  const withRuns = <A>(f: (r: RunHandlers) => Effect.Effect<A, FinError>): Effect.Effect<A, FinError> =>
    Effect.suspend(() => {
      const r = runs?.();
      return r === undefined ? Effect.fail(noRuns()) : f(r);
    });

  /** The ref `p` names that the project reaches (by asset: reached, found, then served). */
  const resolve = (p: AnalysisGetRequest, options: object): Effect.Effect<string, FinError> =>
    Effect.gen(function* () {
      const byRef = p.ref !== undefined;
      if (byRef === (p.asset !== undefined || p.kind !== undefined)) return yield* Effect.fail(invalid("send either ref, or asset and kind", byRef ? "ref" : "asset"));
      if (p.ref !== undefined) {
        const hit = yield* analyses.get(p.ref, p.projectId);
        if (hit === undefined) return yield* Effect.fail(refNotFound(p.ref));
        return hit.artifact;
      }
      if (p.asset === undefined || p.kind === undefined) return yield* Effect.fail(invalid("an asset needs its kind", p.asset === undefined ? "asset" : "kind"));
      const asset = p.asset;
      const kind = p.kind;
      const all = yield* assets(p.projectId, p.branch ?? "main");
      const a = Object.hasOwn(all, asset) ? all[asset] : undefined;
      if (a === undefined) return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${asset} on ${p.branch ?? "main"}`, { asset }, "use the id of an existing asset"));
      const fingerprint = a.fingerprint;
      if (typeof fingerprint !== "string") return yield* Effect.fail(notCached(asset, kind));
      // What already serves the project, then the evidence, whatever else the cache holds (no answer
      // or timing tells of other projects'). The file is not read when the project is served already.
      const own = yield* analyses.find(fingerprint, kind, { projectId: p.projectId });
      const reached = yield* Effect.result(reach({ principal: principalOf(options), projectId: p.projectId, assets: [{ asset, record: a, fingerprint }], live: own === undefined }));
      if (reached._tag === "Failure") {
        // Evidence that could not be read (a stalled volume): what serves the project still answers.
        if (own !== undefined) return own.artifact;
        return yield* Effect.fail(reached.failure);
      }
      if (!reached.success.has(fingerprint)) {
        if (own === undefined) return yield* Effect.fail(notCached(asset, kind));
        return own.artifact;
      }
      const hit = yield* analyses.find(fingerprint, kind);
      if (hit === undefined) return yield* Effect.fail(notCached(asset, kind));
      if (hit.artifact !== own?.artifact) yield* analyses.serve(p.projectId, hit.artifact);
      return hit.artifact;
    });

  const ready = (entries: ReadonlyArray<AnalysisEntry & { served: boolean }>, byFingerprint: ReadonlyMap<string, string[]>): AnalysisReady[] =>
    entries.map((e) => ({
      artifact: e.artifact,
      kind: e.kind,
      fingerprint: e.fingerprint,
      assets: byFingerprint.get(e.fingerprint) ?? [],
      served: e.served,
      bytes: e.bytes,
      createdAt: e.createdAt,
      lastUseAt: e.lastUseAt,
    }));

  return {
    "analysis.get": (p: AnalysisGetRequest, options: object) =>
      guard(
        "analysis.get",
        Effect.flatMap(resolve(p, options), (ref) => analyses.page(ref, p.cursor ?? 0, p.maxBytes ?? ANALYSIS_PAGE_MAX_BYTES, p.expect)),
      ),
    "analysis.marks": (p: AnalysisMarksRequest, _options: object) =>
      guard(
        "analysis.marks",
        Effect.gen(function* () {
          const hit = yield* analyses.get(p.ref, p.projectId);
          if (hit === undefined) return yield* Effect.fail(refNotFound(p.ref));
          return yield* analyses.marks(hit.artifact, p.set, p.fromMs, p.toMs, p.maxMarks);
        }),
      ),
    "analysis.status": (p: AnalysisStatusRequest, options: object) =>
      guard(
        "analysis.status",
        Effect.gen(function* () {
          if (p.projectId === undefined) {
            const c = yield* analyses.status();
            const cache = { artifacts: c.entries, bytes: c.bytes, capBytes: c.capBytes, pinnedArtifacts: c.pinned, byKind: c.byKind };
            return { ready: [], making: [], cache } satisfies AnalysisStatusReply;
          }
          const all = yield* assets(p.projectId, p.branch ?? "main");
          const byFingerprint = new Map<string, string[]>();
          const held: Array<{ asset: string; record: unknown; fingerprint: string }> = [];
          for (const [id, a] of Object.entries(all)) {
            if (typeof a.fingerprint !== "string") continue;
            byFingerprint.set(a.fingerprint, [...(byFingerprint.get(a.fingerprint) ?? []), id].sort());
            held.push({ asset: id, record: a, fingerprint: a.fingerprint });
          }
          // Only the fingerprints it reaches (no file read); what serves the project is listed anyway.
          const reached = yield* reach({ principal: principalOf(options), projectId: p.projectId, assets: held, live: false });
          const entries = yield* analyses.listing([...reached], p.projectId);
          const rows = runs?.()?.making;
          const making = rows === undefined ? [] : (yield* rows.list(p.projectId)).map((m) => ({ ...m, assets: byFingerprint.get(m.fingerprint) ?? [] }));
          return { ready: ready(entries, byFingerprint), making } satisfies AnalysisStatusReply;
        }),
      ),
    // The analyzer the command rules decided on, and the chain's spend of a grant (8J Task 4 review).
    "analysis.run": (p: AnalysisRunRequestWire, options: object) => guard("analysis.run", withRuns((r) => r.run(principalOf(options), p, decisionOf(options)))),
    "analysis.runLibrary": (p: AnalysisRunLibraryRequestWire, options: object) => guard("analysis.runLibrary", withRuns((r) => r.runLibrary(principalOf(options), p as AnalysisRunLibraryRequest, decisionOf(options)))),
  };
}

/** What the chain decided for an analysis call (`egress-authorization.ts`). */
function decisionOf(options: object): CallDecision {
  const authorization = authorizationIn(options);
  return { ...(authorization === undefined ? {} : { authorization }), spend: () => spendGrant(options) };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => ctx.analysis; // made in `makeHandlerCtx` (`analysis/wiring.ts` `analysisRpcsLive`)
