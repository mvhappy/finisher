// The server feature (#230): the handshake's hello and the server's own state and graceful stop
// (5A Task 8), their rules and their streams (none). Payloads are in `auth.ts`.
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { ServerHelloPayload, ServerHelloSuccess, ServerStatusSuccess, ServerStopPayload, ServerStopSuccess } from "../auth.ts";
import { FinError } from "../errors.ts";
import type { RulesFor } from "./rule.ts";

export const RPCS = [
  Rpc.make("server.hello", { payload: ServerHelloPayload, success: ServerHelloSuccess, error: FinError }),
  Rpc.make("server.status", { payload: Schema.Struct({}), success: ServerStatusSuccess, error: FinError }),
  Rpc.make("server.stop", { payload: ServerStopPayload, success: ServerStopSuccess, error: FinError }),
] as const;

export const RULES: RulesFor<typeof RPCS> = {
  "server.hello": { scopes: ["public"] },
  // 5A Task 8. Stopping is the owner's, but service managers call it without a terminal.
  "server.status": { scopes: ["server.read"] },
  "server.stop": { scopes: ["auth.admin"], unconfirmed: "service" },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
