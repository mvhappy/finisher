// The model manager in the server (plan 8C Task 13), kept out of `server.ts` and `handlers.ts`:
// the store and the manager open on the first `models.*` call (a server whose plugins name no
// model never touches `plugins/models/`), then check the ready models against their recorded
// identities. `analysis.models.autoFetch` is read from `settings.json` when an analysis asks;
// an unusable file keeps the last good value, or before any fetches nothing unasked. Which
// plugins' models are registered, and the triggers of Decision 21, are 8C Tasks 15a and 18's.
// The server makes its one manager in `server.ts` (`ModelsTag`, 8C Task 18): every transport's
// `models.*` and `analysis.run`, and the library stages, share it (`models.rm` asks the stages).
import type { DatabaseSync } from "node:sqlite";
import type { FinError } from "@finisher/contracts";
import { Context, Effect, Option, Stream } from "effect";
import { readAnalysisSettings } from "../config.ts";
import type { CallSlots } from "../call-slots.ts";
import { ControlStoreTag } from "../control/db.ts";
import { finError, toFinError } from "../errors.ts";
import { ModelManager } from "./models.ts";
import { modelHandlers, modelWatchSlots } from "./models-rpc.ts";
import { type AnalysesService, AnalysesTag } from "./api.ts";
import { type AnalysisRpcDeps, analysisHandlers, type RunHandlers } from "./rpc.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

export interface ModelWiring {
  readonly serverData: string | undefined;
  readonly db: DatabaseSync | undefined;
  readonly guard: Guard;
  readonly log?: (message: string) => void;
  /** Open `models.watch` streams per principal (default: `MODEL_WATCHES_MAX` each). */
  readonly slots?: CallSlots;
}

/** The server's one manager, made on first use, as every transport's handlers and the library stages share it. */
export class ModelsTag extends Context.Service<ModelsTag, () => ModelManager | undefined>()("finisherd/Models") {}

/** The lazily made manager, and its release (`close`: closed once, nothing made after). */
export type LazyModels = (() => ModelManager | undefined) & { readonly close: () => void };

/**
 * The server's one manager, made on first use (`undefined`: this server has no control store,
 * or it was closed). `stageOf`: the registered library stage that needs a model (`models.rm`'s
 * `MODEL_IN_USE`). `server.ts` closes it with the server's scope: no fetch starts after.
 */
export function lazyModels({ serverData, db, log, stageOf }: Omit<ModelWiring, "guard" | "slots"> & { readonly stageOf?: (sha256: string) => string | undefined }): LazyModels {
  let manager: ModelManager | undefined;
  let closed = false;
  let last: boolean | undefined;
  const autoFetch = (): boolean => {
    if (serverData === undefined) return false;
    const r = readAnalysisSettings(serverData);
    if (r.error === undefined) last = r.autoFetch ?? true;
    else log?.(`finisherd: warning: settings.json ignored for analysis.models (${last === undefined ? "auto-fetch off until it is fixed" : "keeping the last good value"}): ${r.error}`);
    return last ?? false;
  };
  const get = () => {
    if (closed) return undefined;
    if (manager !== undefined || serverData === undefined || serverData === "" || db === undefined) return manager;
    const store = ModelManager.openStore(serverData, db);
    manager = new ModelManager({ db, store, autoFetch, ...(log === undefined ? {} : { log }), ...(stageOf === undefined ? {} : { stageOf }) });
    manager.start().catch((e: unknown) => log?.(`finisherd: model check at start failed: ${toFinError(e).message}`));
    return manager;
  };
  return Object.assign(get, {
    close: () => {
      closed = true;
      manager?.close();
    },
  });
}

const unavailable = (): FinError => finError("SERVER_UNAVAILABLE", "this server has no model store (no control store)", {});

/**
 * `modelRpcs` over the server's control store, when it has one (8C Task 13; `handlers.ts` takes
 * call-site lines only), and the server's one manager they open, which `analysis.run` shares.
 */
export const modelsLive = (w: Omit<ModelWiring, "db">) =>
  Effect.gen(function* () {
    const c = yield* Effect.serviceOption(ControlStoreTag);
    // The server's own when it has one (`server.ts`); else this transport's (tests).
    const manager = Option.getOrUndefined(yield* Effect.serviceOption(ModelsTag)) ?? lazyModels({ ...w, db: Option.getOrUndefined(c)?.db });
    return { rpcs: modelRpcs({ ...w, db: Option.getOrUndefined(c)?.db }, manager), manager };
  });

/** The `models.*` handlers over the lazily opened manager (`get`: one shared with the server's analyses). */
export function modelRpcs(w: ModelWiring, shared?: () => ModelManager | undefined) {
  const get = shared ?? lazyModels(w);
  // One count for the server: `modelHandlers` is made per call.
  const slots = w.slots ?? modelWatchSlots();
  const with_ = (): Effect.Effect<ReturnType<typeof modelHandlers>, FinError> =>
    Effect.suspend(() => {
      try {
        const m = get();
        return m === undefined ? Effect.fail(unavailable()) : Effect.succeed(modelHandlers({ manager: m, guard: w.guard, slots }));
      } catch (e) {
        return Effect.fail(toFinError(e));
      }
    });
  return {
    "models.list": (req: object, o: object) => Effect.flatMap(with_(), (h) => h["models.list"](req, o)),
    "models.fetch": (req: { models: ReadonlyArray<string> }, o: object) => Effect.flatMap(with_(), (h) => h["models.fetch"](req, o)),
    "models.watch": (req: object, o: object) => Stream.unwrap(Effect.map(with_(), (h) => h["models.watch"](req, o))),
    "models.rm": (req: { models: ReadonlyArray<string> }, o: object) => Effect.flatMap(with_(), (h) => h["models.rm"](req, o)),
    "models.choose": (req: { plugin: string; model: string; chosen: boolean }, o: object) => Effect.flatMap(with_(), (h) => h["models.choose"](req, o)),
  };
}

/**
 * The `analysis.*` handlers (8C Task 17) over the server's one `Analyses` service (`makeAnalyses`,
 * opened in `server.ts`), the run half made over it by `runsOf` (`run-wiring.ts`); a server
 * without the cache answers `SERVER_UNAVAILABLE`.
 */
export const analysisRpcsLive = (w: Omit<AnalysisRpcDeps, "analyses" | "runs"> & { readonly runsOf?: (analyses: AnalysesService) => RunHandlers | undefined }) =>
  Effect.map(Effect.serviceOption(AnalysesTag), (a) =>
    Option.match(a, {
      onSome: (analyses) => {
        const runs = w.runsOf?.(analyses);
        return analysisHandlers({ ...w, analyses, runs: () => runs });
      },
      onNone: () => {
        const none = () => Effect.fail(finError("SERVER_UNAVAILABLE", "this server has no analysis cache", {}));
        return { "analysis.get": none, "analysis.marks": none, "analysis.run": none, "analysis.runLibrary": none, "analysis.status": none } as unknown as ReturnType<typeof analysisHandlers>;
      },
    }),
  );
