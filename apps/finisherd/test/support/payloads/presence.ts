// Sample payloads of the `presence.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const PRESENCE_PAYLOADS: { readonly [T in Extract<FinRpcTag, `presence.${string}`>]: Record<string, unknown> } = {
  "presence.subscribe": { projectId: P },
  "presence.update": { projectId: P, branch: "main", state: { timeline: "tl1", playhead: { time: "0" } } },
};
