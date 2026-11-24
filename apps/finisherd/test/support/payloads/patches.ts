// Sample payloads of the `patches.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const PATCHES_PAYLOADS: { readonly [T in Extract<FinRpcTag, `patches.${string}`>]: Record<string, unknown> } = {
  "patches.subscribe": { projectId: P, branch: "main", fromRev: 0, generation: { incarnation: "i", n: 0 } },
};
