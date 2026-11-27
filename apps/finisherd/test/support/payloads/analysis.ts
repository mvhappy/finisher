// Sample payloads of the `analysis.*` RPCs; the mapped type makes a missing one a type error here.
import { P, type FinRpcTag } from "./shared.ts";

export const ANALYSIS_PAYLOADS: { readonly [T in Extract<FinRpcTag, `analysis.${string}`>]: Record<string, unknown> } = {
  "analysis.get": { projectId: P, asset: "a1", kind: "transcript" },
  "analysis.marks": { projectId: P, ref: "ar:transcript:0123456789abcdef", set: "words", fromMs: 0, toMs: 1000, maxMarks: 100 },
  "analysis.run": { projectId: P, asset: "a1", kind: "transcript" },
  "analysis.runLibrary": { library: "lib1", fingerprint: `fp2:${"1".repeat(64)}`, kind: "transcript" },
  "analysis.status": { projectId: P },
};
