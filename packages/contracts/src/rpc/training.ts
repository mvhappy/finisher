// The training feature (#230): the closed-target list of training (sp7 §12), its rules and its
// streams (none). Payloads are in `agent-admin.ts`.
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { TrainingClosedTargetsSetPayload, TrainingClosedTargetsSuccess } from "../agent-admin.ts";
import { FinError } from "../errors.ts";
import type { RulesFor } from "./rule.ts";

export const RPCS = [
  Rpc.make("training.closedTargets.get", { payload: Schema.Struct({}), success: TrainingClosedTargetsSuccess, error: FinError }),
  Rpc.make("training.closedTargets.set", { payload: TrainingClosedTargetsSetPayload, success: TrainingClosedTargetsSuccess, error: FinError }),
] as const;

export const RULES: RulesFor<typeof RPCS> = {
  "training.closedTargets.get": { scopes: ["server.read"] },
  "training.closedTargets.set": { scopes: ["settings.admin"] },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
