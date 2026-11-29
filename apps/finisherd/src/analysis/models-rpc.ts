// The `models.*` RPCs (plan 8C Task 13; rules in `@finisher/contracts` `analysis-models.ts`):
// `models.list` and `models.watch` read (`server.read`); `models.fetch` is anyone's who may run an
// analysis (`jobs.submit`, owner question 5 (a)); `models.rm` is a person's (`plugin.admin`,
// human-only, with the console's challenge), refused while a stage or a job uses the model;
// `models.choose` is a person's too (`plugin.admin`, 8C Task 29): only chosen models are fetched.
// A principal holds at most `MODEL_WATCHES_MAX` open `models.watch` streams (`TOO_MANY_WATCHES`, #12).
import { type FinError, MODEL_WATCHES_MAX, type ModelWatchEvent, WATCH_BUFFER } from "@finisher/contracts";
import type { ModelInfo } from "@finisher/core-types";
import { Cause, Effect, Queue, Stream } from "effect";
import { CallSlots } from "../call-slots.ts";
import { chainOf } from "../chain/chain.ts";
import { finError, toFinError } from "../errors.ts";
import { ANONYMOUS } from "../principal.ts";
import type { ModelManager } from "./models.ts";
import type { HandlerCtx } from "../handler-ctx.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

export interface ModelRpcDeps {
  readonly manager: ModelManager;
  readonly guard: Guard;
  /** Open `models.watch` streams per principal; the server keeps one across calls (`modelRpcs`). */
  readonly slots?: CallSlots;
}

/** `models.watch`'s own count, at most `MODEL_WATCHES_MAX` per principal. */
export const modelWatchSlots = (): CallSlots => new CallSlots(MODEL_WATCHES_MAX, "models.watch streams");

const lagging = (buffer: number): FinError =>
  finError("WATCH_LAGGING", `this watcher fell ${buffer} model events behind and was ended`, { buffer }, "list the models again (models.list), then watch again");

/** Every model event from now on; a watcher `buffer` events behind ends `WATCH_LAGGING`. */
export function watchModels(manager: Pick<ModelManager, "watch">, buffer: number = WATCH_BUFFER): Stream.Stream<ModelWatchEvent, FinError> {
  return Stream.callback<ModelWatchEvent, FinError>(
    (queue) =>
      Effect.gen(function* () {
        let ended = false;
        const off = manager.watch((e) => {
          if (ended || Queue.offerUnsafe(queue, e)) return;
          ended = true;
          off();
          Queue.failCauseUnsafe(queue, Cause.fail(lagging(buffer)));
        });
        yield* Effect.addFinalizer(() => Effect.sync(off));
      }),
    { bufferSize: buffer, strategy: "dropping" },
  );
}

export function modelHandlers({ manager, guard, slots = modelWatchSlots() }: ModelRpcDeps) {
  return {
    "models.list": (_req: object, _options: object) => guard("models.list", Effect.sync(() => ({ models: manager.list() as ReadonlyArray<ModelInfo> }))),
    "models.fetch": ({ models }: { models: ReadonlyArray<string> }, _options: object) =>
      guard("models.fetch", Effect.map(manager.fetch(models), (rows) => ({ models: rows as ReadonlyArray<ModelInfo> }))),
    // The slot is the stream's scope's: given back however the stream ends (a dropped connection interrupts it).
    "models.watch": (_req: object, options: object) =>
      Stream.unwrap(Effect.as(slots.hold(chainOf(options)?.principal ?? ANONYMOUS), watchModels(manager))).pipe(Stream.catchDefect((d) => Stream.fail(toFinError(d)))),
    "models.rm": ({ models }: { models: ReadonlyArray<string> }, _options: object) => guard("models.rm", manager.remove(models)),
    "models.choose": ({ plugin, model, chosen }: { plugin: string; model: string; chosen: boolean }, _options: object) =>
      guard("models.choose", Effect.map(manager.choose(plugin, model, chosen), (row) => ({ model: row as ModelInfo }))),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => ctx.models; // looked up in `makeHandlerCtx` (`analysis/wiring.ts` `modelRpcsLive`)
