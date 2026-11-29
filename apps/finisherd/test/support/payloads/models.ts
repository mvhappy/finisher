// Sample payloads of the `models.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const MODELS_PAYLOADS: { readonly [T in Extract<FinRpcTag, `models.${string}`>]: Record<string, unknown> } = {
  "models.list": {},
  "models.fetch": { models: ["silero-vad"] },
  "models.watch": {},
  "models.rm": { models: ["silero-vad"] },
  "models.choose": { plugin: "@finisher/speech", model: "silero-vad", chosen: true },
};
