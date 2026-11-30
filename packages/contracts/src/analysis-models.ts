// The model manager's payloads (plan 8C Task 13, Decision 10); its RPCs, rules and streams are
// the models feature module's (`rpc/models.ts`, #230). Rows and events
// are fin-plugin-api's generated `ModelInfo` and `ModelEvent`.
import type { ModelChoiceEvent, ModelEvent, ModelInfo } from "@finisher/core-types";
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
 * with their rows; `models.watch` follows them. An unknown name is `MODEL_UNKNOWN`; a model no
 * person chose (8C Task 29, `models.choose`) is `MODEL_MISSING {models}`, the fix the picker.
 */
export const ModelsFetchPayload = Schema.Struct({ models: Models });

/**
 * Open `models.watch` streams one principal may hold at once, a count of their own (not
 * `jobs.watch`'s); past it `TOO_MANY_WATCHES {limit}` (exit 5: end one, then retry).
 */
export const MODEL_WATCHES_MAX = 16;

/** `models.watch {}`: every model's state change and progress, and every choice made or taken back, as they happen (`MODEL_WATCHES_MAX` open per principal). */
export const ModelsWatchPayload = Schema.Struct({});
export { ModelEventWire as ModelEventSchema } from "./rpc-results.ts";
/** A model's state and progress (`event: "state"`). */
export type ModelStateWatchEvent = { readonly event: "state" } & Omit<ModelEvent, "verified">;
/** A choice made or taken back (`event: "choice"`; 8C Task 29, `models.choose` from any client). */
export type ModelChoiceWatchEvent = { readonly event: "choice" } & ModelChoiceEvent;
/** A `models.watch` element, tagged by `event` (#848). */
export type ModelWatchEvent = ModelStateWatchEvent | ModelChoiceWatchEvent;

/** Whether `e` is a choice (`models.choose`), not a state change. */
export const isChoiceEvent = (e: ModelWatchEvent): e is ModelChoiceWatchEvent => e.event === "choice";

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

/** A plugin id as `models.choose` names it (fin-plugin-api's grammar is checked by the manager's lookup). */
const PluginIdField = Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(214));
/** A model id or SHA-256. */
const ModelName = Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(128));

/**
 * `models.choose {plugin, model, chosen}` (plan 8C Task 29; a person's: `plugin.admin`,
 * human-only, with the console's challenge): chooses `plugin`'s `model` (an id or a SHA-256) on
 * this server, which starts its download when it is not ready, or takes the choice back
 * (`chosen: false`: nothing uses it, its files stay until `models.rm`). Only chosen models are
 * fetched, and an analysis runs on chosen models alone. A model the plugin does not name is
 * `MODEL_UNKNOWN`.
 */
export const ModelsChoosePayload = Schema.Struct({ plugin: PluginIdField, model: ModelName, chosen: Schema.Boolean, challenge: Schema.optional(Schema.String) });
/** The model's row after the choice. */
export const ModelsChooseSuccess = Schema.Struct({ model: stored<unknown>("ModelInfo") });
export type ModelsChoose = { readonly model: ModelInfo };
