// The streaming RPCs (#230): kept apart from the diagnostics schemas so that `diagnostics.ts`
// stays a leaf module a feature module may import.
import { FEATURE_STREAMS } from "./generated/rpc-index.ts";

/** The RPCs whose success is a stream: never timed into `rpc.stats` (a call's lifetime is not a latency). */
export const STREAM_RPCS: ReadonlyArray<string> = [
  "ops.subscribe",
  "patches.subscribe",
  "project.events",
  "jobs.watch",
  "library.watch",
  "agent.watch",
  // The contract's feature modules' streams (`rpc/<feature>.ts`, #230).
  ...FEATURE_STREAMS,
];
