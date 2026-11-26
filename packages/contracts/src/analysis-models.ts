// The model manager's payloads (plan 8C Task 13, Decision 10); its RPCs, rules and streams are
// the models feature module's (`rpc/models.ts`, #230). Rows and events
// are fin-plugin-api's generated `ModelInfo` and `ModelEvent`.
import type { ModelEvent, ModelInfo } from "@finisher/core-types";
import { Schema } from "effect";
import { stored } from "./generated/schemas.ts";

/** At most this many models named in one `models.fetch` or `models.rm`. */
export const MODELS_MAX = 64;

const Models = Schema.Array(Schema.String).check(Schema.isMinLength(1), Schema.isMaxLength(MODELS_MAX));

/** `models.list {}`: every model an enabled plugin names, with its licence, attribution and state. */
export const ModelsListSuccess = Schema.Struct({ models: Schema.Array(stored<unknown>("ModelInfo")) });
export type ModelsList = { readonly models: ReadonlyArray<ModelInfo> };

/**
 * `models.fetch {models}` (`jobs.submit`: anyone who may run an analysis may fetch what it needs,
 * owner question 5 (a)): starts fetching the named models (ids or SHA-256s) and answers at once
 * with their rows; `models.watch` follows them. An unknown name is `MODEL_UNKNOWN`.
 */
export const ModelsFetchPayload = Schema.Struct({ models: Models });

/**
 * Open `models.watch` streams one principal may hold at once, a count of their own (not
 * `jobs.watch`'s); past it `TOO_MANY_WATCHES {limit}` (exit 5: end one, then retry).
 */
export const MODEL_WATCHES_MAX = 16;

/** `models.watch {}`: every model's state change and progress, as they happen (`MODEL_WATCHES_MAX` open per principal). */
export const ModelsWatchPayload = Schema.Struct({});
export { ModelEventWire as ModelEventSchema } from "./rpc-results.ts";
export type ModelWatchEvent = Omit<ModelEvent, "verified">;

/**
 * `models.rm {models}` (human-only, `plugin.admin`, with the console's challenge): deletes the
 * named models' files. A model a registered stage or a running job uses is `MODEL_IN_USE
 * {model, stage}` (exit 5; the stage's name, Decision 21); one being fetched or checked is
 * `MODEL_IN_USE {model, reason: fetching | verifying}`. Its row goes too; the next analysis
 * that needs it fetches it again.
 */
// `auth.ts`'s `ChallengeField`, spelled out: `scopes.ts` imports this file, and `auth.ts` it.
export const ModelsRmPayload = Schema.Struct({ models: Models, challenge: Schema.optional(Schema.String) });
/** `removedModels`: the ids removed (#571: `removed` is a yes/no elsewhere). */
export const ModelsRmSuccess = Schema.Struct({ removedModels: Schema.Array(Schema.String) });
