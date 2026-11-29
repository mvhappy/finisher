// The remote-ingest feature (arch §20, plan 2026-11-28-remote-ingest): `ingest.*` open, resume,
// inspect, list and cancel an upload session. The bytes do not travel here: they go over HTTP
// (`PUT|HEAD /ingest/<sessionId>`, `ingest.ts`), and there is no job-only upload RPC. Payloads
// and the protocol constants are in `ingest.ts`.
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { IngestBeginPayload, IngestBeginSuccess, IngestCancelSuccess, IngestListPayload, IngestListSuccess, IngestResumeSuccess, IngestSessionPayload, IngestStatusSuccess } from "../ingest.ts";
import type { RulesFor } from "./rule.ts";

export const RPCS = [
  /** A device begins an upload of one file into a project's `sources/`: a session, or the file already placed. */
  Rpc.make("ingest.begin", { payload: IngestBeginPayload, success: IngestBeginSuccess, error: FinError }),
  /** A fresh capability token for the device's own open session (the old one dies). */
  Rpc.make("ingest.resume", { payload: IngestSessionPayload, success: IngestResumeSuccess, error: FinError }),
  Rpc.make("ingest.status", { payload: IngestSessionPayload, success: IngestStatusSuccess, error: FinError }),
  /** The caller's own sessions only. */
  Rpc.make("ingest.list", { payload: IngestListPayload, success: IngestListSuccess, error: FinError }),
  /** Deletes the staging at once and frees the reservation. */
  Rpc.make("ingest.cancel", { payload: IngestSessionPayload, success: IngestCancelSuccess, error: FinError }),
] as const;

export const RULES: RulesFor<typeof RPCS> = {
  // Decision 5: a paired device's own sessions (`project.ingest` is human-only: no agent, MCP or
  // `local` credential holds it). Only `begin` and `list` name a project; the others name a
  // session, which belongs to one device and is `INGEST_NOT_FOUND` to any other.
  "ingest.begin": { scopes: ["project.ingest"], resolve: ["project"] },
  "ingest.resume": { scopes: ["project.ingest"] },
  "ingest.status": { scopes: ["project.ingest"] },
  "ingest.list": { scopes: ["project.ingest"], resolve: ["project"] },
  "ingest.cancel": { scopes: ["project.ingest"] },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
