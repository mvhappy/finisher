// The models feature (#230): the model manager's RPCs (plan 8C Task 13, Decision 10), their rules
// and their streams. Payloads are in `analysis-models.ts`.
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { ModelEventSchema, ModelsChoosePayload, ModelsChooseSuccess, ModelsFetchPayload, ModelsListSuccess, ModelsRmPayload, ModelsRmSuccess, ModelsWatchPayload } from "../analysis-models.ts";
import { FinError } from "../errors.ts";
import type { RulesFor } from "./rule.ts";

export const RPCS = [
  Rpc.make("models.list", { payload: Schema.Struct({}), success: ModelsListSuccess, error: FinError }),
  Rpc.make("models.fetch", { payload: ModelsFetchPayload, success: ModelsListSuccess, error: FinError }),
  Rpc.make("models.watch", { payload: ModelsWatchPayload, success: ModelEventSchema, error: FinError, stream: true }),
  Rpc.make("models.rm", { payload: ModelsRmPayload, success: ModelsRmSuccess, error: FinError }),
  Rpc.make("models.choose", { payload: ModelsChoosePayload, success: ModelsChooseSuccess, error: FinError }),
] as const;

export const RULES: RulesFor<typeof RPCS> = {
  "models.list": { scopes: ["server.read"] },
  "models.fetch": { scopes: ["jobs.submit"] },
  "models.watch": { scopes: ["server.read"] },
  "models.rm": { scopes: ["plugin.admin"] },
  // A person's (8C Task 29, owner 2026-11-28): choosing starts downloads of gigabytes.
  "models.choose": { scopes: ["plugin.admin"] },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = ["models.watch"];
