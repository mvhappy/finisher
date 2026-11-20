// The model manager's RPCs (plan 8C Task 13, Decision 10), spread into `FinRpcs` (`rpc.ts`)
// and their rules into `RPC_SCOPES` (`scopes.ts`), so those files stay small. Rows and events
// are fin-plugin-api's generated `ModelInfo` and `ModelEvent`.
import type { ModelEvent, ModelInfo } from "@finisher/core-types";
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { FinError } from "./errors.ts";
import type { RuleOf } from "./scopes.ts";

/** At most this many models named in one `models.fetch` or `models.rm`. */
export const MODELS_MAX = 64;

const Models = Schema.Array(Schema.String).check(Schema.isMinLength(1), Schema.isMaxLength(MODELS_MAX));

/** `models.list {}`: every model an enabled plugin names, with its licence, attribution and state. */
export const ModelsListSuccess = Schema.Struct({ models: Schema.Array(Schema.Unknown) });
export type ModelsList = { readonly models: ReadonlyArray<ModelInfo> };

/**
 * `models.fetch {models}` (`jobs.submit`: anyone who may run an analysis may fetch what it needs,
 * owner question 5 (a)): starts fetching the named models (ids or SHA-256s) and answers at once
 * with their rows; `models.watch` follows them. An unknown name is `MODEL_UNKNOWN`.
 */
export const ModelsFetchPayload = Schema.Struct({ models: Models });

/** `models.watch {}`: every model's state change and progress, as they happen. */
export const ModelsWatchPayload = Schema.Struct({});
export const ModelEventSchema = Schema.Unknown;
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
export const ModelsRmSuccess = Schema.Struct({ removed: Schema.Array(Schema.String) });

export const MODEL_RPCS = [
  Rpc.make("models.list", { payload: Schema.Struct({}), success: ModelsListSuccess, error: FinError }),
  Rpc.make("models.fetch", { payload: ModelsFetchPayload, success: ModelsListSuccess, error: FinError }),
  Rpc.make("models.watch", { payload: ModelsWatchPayload, success: ModelEventSchema, error: FinError, stream: true }),
  Rpc.make("models.rm", { payload: ModelsRmPayload, success: ModelsRmSuccess, error: FinError }),
] as const;

/** Their rules (`RPC_SCOPES`). */
export const MODEL_RULES: {
  readonly "models.list": RuleOf<"models.list">;
  readonly "models.fetch": RuleOf<"models.fetch">;
  readonly "models.watch": RuleOf<"models.watch">;
  readonly "models.rm": RuleOf<"models.rm">;
} = {
  "models.list": { scopes: ["server.read"] },
  "models.fetch": { scopes: ["jobs.submit"] },
  "models.watch": { scopes: ["server.read"] },
  "models.rm": { scopes: ["plugin.admin"] },
};
