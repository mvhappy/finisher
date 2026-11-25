// Sample payloads of the `fonts.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const FONTS_PAYLOADS: { readonly [T in Extract<FinRpcTag, `fonts.${string}`>]: Record<string, unknown> } = {
  "fonts.catalog": {},
  "fonts.status": {},
  "fonts.fetch": {},
  "fonts.plan": { projectId: P, branch: "main", ops: [] },
  "fonts.url": { projectId: P, sha256: "a".repeat(64) },
};
