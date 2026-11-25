// Sample payloads of the `branch.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P, W } from "./shared.ts";

export const BRANCH_PAYLOADS: { readonly [T in Extract<FinRpcTag, `branch.${string}`>]: Record<string, unknown> } = {
  "branch.create": { ...W, from: "main" },
  "branch.list": { projectId: P },
  "branch.set": { ...W, branch: "main", name: "x" },
  "branch.seen": { projectId: P, branch: "main", upTo: 0 },
  "branch.seen.ack": { projectId: P, branch: "main", receipt: "x" },
};
