// Sample payloads of the `eval.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const EVAL_PAYLOADS: { readonly [T in Extract<FinRpcTag, `eval.${string}`>]: Record<string, unknown> } = {
  "eval.frame": { projectId: P, at: "0" },
  "eval.audio": { projectId: P, from: "0", to: "1" },
};
