// Sample payloads of the `history.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P, W } from "./shared.ts";

export const HISTORY_PAYLOADS: { readonly [T in Extract<FinRpcTag, `history.${string}`>]: Record<string, unknown> } = {
  "history.undo": { ...W, branch: "main" },
  "history.redo": { ...W, branch: "main" },
  "history.checkpoint": { ...W, branch: "main", name: "c" },
  "history.merge": { ...W, from: "try", into: "main" },
  "history.cherryPick": { ...W, origin: "01cccccccccccccccccccccccc", into: "main" },
  "history.drop": { ...W, from: "try", into: "main", drops: ["01cccccccccccccccccccccccc"] },
  "history.revert": { ...W, mergeId: "01cccccccccccccccccccccccc", branch: "main" },
  "history.log": { projectId: P, branch: "main", limit: 20 },
};
