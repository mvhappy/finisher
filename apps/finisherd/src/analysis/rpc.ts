// The analysis RPCs' read half (plan 8C Task 17, 17-read; Decisions 3, 17, 20 and 22; rules in
// `@finisher/contracts` `analysis.ts`), over the server's `Analyses` service (`api.ts`):
// - `analysis.get` by ref answers only an artifact that serves the project; by asset it resolves
//   the asset's fingerprint in the project, finds the newest artifact of the kind made from it
//   with no project filter (the asset is the reach), then serves the project with it. No runtime
//   class narrows the find while the host loads no ONNX Runtime (17-run prefers a matching one).
//   Pages and `expect` are fin-node's (`transcriptPage`).
// - `analysis.marks`: fin-core's marks of a transcript that serves the project.
// - `analysis.status`: the ready half (what the project can get: the newest artifact of each kind
//   of its assets' fingerprints, by asset, and what serves it, by ref; untouched); `making`
//   comes with 17-run. Without a project, the cache's totals.
import type { AnalysisGetRequest, AnalysisMarksRequest, AnalysisReady, AnalysisStatusReply, AnalysisStatusRequest, FinError } from "@finisher/contracts";
import { ANALYSIS_PAGE_MAX_BYTES } from "@finisher/contracts";
import type { AnalysisEntry } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { HandlerCtx } from "../handler-ctx.ts";
import type { AnalysesService } from "./api.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

/** An asset of a project as its record holds it (only the fingerprint is read). */
export interface AssetFingerprint {
  readonly fingerprint?: unknown;
}

export interface AnalysisRpcDeps {
  readonly analyses: AnalysesService;
  /** The project's assets on `branch` (its snapshot's `project.assets`). */
  readonly assets: (projectId: string, branch: string) => Effect.Effect<Readonly<Record<string, AssetFingerprint>>, FinError>;
  readonly guard: Guard;
}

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

export function analysisHandlers({ analyses, assets, guard }: AnalysisRpcDeps) {
  /** The ref `p` names that the project reaches (by asset: found, then served). */
  const resolve = (p: AnalysisGetRequest): Effect.Effect<string, FinError> =>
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
      if (typeof a.fingerprint !== "string") return yield* Effect.fail(notCached(asset, kind));
      const hit = yield* analyses.find(a.fingerprint, kind);
      if (hit === undefined) return yield* Effect.fail(notCached(asset, kind));
      yield* analyses.serve(p.projectId, hit.artifact);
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
    "analysis.get": (p: AnalysisGetRequest, _options: object) =>
      guard(
        "analysis.get",
        Effect.flatMap(resolve(p), (ref) => analyses.page(ref, p.cursor ?? 0, p.maxBytes ?? ANALYSIS_PAGE_MAX_BYTES, p.expect)),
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
    "analysis.status": (p: AnalysisStatusRequest, _options: object) =>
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
          for (const [id, a] of Object.entries(all)) {
            if (typeof a.fingerprint !== "string") continue;
            byFingerprint.set(a.fingerprint, [...(byFingerprint.get(a.fingerprint) ?? []), id].sort());
          }
          const entries = yield* analyses.listing([...byFingerprint.keys()], p.projectId);
          return { ready: ready(entries, byFingerprint), making: [] } satisfies AnalysisStatusReply;
        }),
      ),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => ctx.analysis; // made in `makeHandlerCtx` (`analysis/wiring.ts` `analysisRpcsLive`)
