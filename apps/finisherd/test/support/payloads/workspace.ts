// Sample payloads of the `workspace.*` RPCs (7G Task 11); the mapped type makes a missing one a type error here.
import { P, type FinRpcTag } from "./shared.ts";

export const WORKSPACE_PAYLOADS: { readonly [T in Extract<FinRpcTag, `workspace.${string}`>]: Record<string, unknown> } = {
  "workspace.list": { projectId: P },
  "workspace.gc": { projectId: P, dryRun: true },
  "workspace.watch": { projectId: P },
};
