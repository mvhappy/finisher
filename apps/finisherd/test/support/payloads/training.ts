// Sample payloads of the `training.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const TRAINING_PAYLOADS: { readonly [T in Extract<FinRpcTag, `training.${string}`>]: Record<string, unknown> } = {
  "training.closedTargets.get": {},
  "training.closedTargets.set": { state: "pendingCounsel" },
};
