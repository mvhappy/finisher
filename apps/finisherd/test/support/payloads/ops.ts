// Sample payloads of the `ops.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const OPS_PAYLOADS: { readonly [T in Extract<FinRpcTag, `ops.${string}`>]: Record<string, unknown> } = {
  "ops.subscribe": { projectId: P, branch: "main", fromRev: 0, generation: { incarnation: "i", n: 0 } },
};
