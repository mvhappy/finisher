// Sample payloads of the `ingest.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const INGEST_PAYLOADS: { readonly [T in Extract<FinRpcTag, `ingest.${string}`>]: Record<string, unknown> } = {
  "ingest.begin": { projectId: "nowhere", name: "clip.mp4", bytes: 1024, contentHash: `blake3:${"0".repeat(64)}` },
  "ingest.resume": { session: "nowhere" },
  "ingest.status": { session: "nowhere" },
  "ingest.list": {},
  "ingest.cancel": { session: "nowhere" },
};
