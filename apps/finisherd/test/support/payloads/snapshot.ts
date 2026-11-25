// Sample payloads of the `snapshot.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const SNAPSHOT_PAYLOADS: { readonly [T in Extract<FinRpcTag, `snapshot.${string}`>]: Record<string, unknown> } = {
  "snapshot.get": { projectId: P, branch: "main" },
};
