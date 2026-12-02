// The `server.*` handlers (contracts' `rpc/server.ts`) as a handler module over the server's one
// context (#230): the public handshake's hello, the server's status and its stop.
import { type ClientUi, FinRpcs, SERVER_FEATURES } from "@finisher/contracts";
import type { Connection } from "./connections.ts";
import { Effect } from "effect";
import { SERVER_VERSION } from "./config.ts";
import { serverStatus, serverStop } from "./server-admin.ts";
import { type HandlerCtx, handlersOf } from "./handler-ctx.ts";
import { UNBUILT_RPCS } from "./ingest/rpc.ts";

/** The RPC tags this server implements. */
export const RPC_TAGS: ReadonlyArray<string> = [...FinRpcs.requests.keys()].sort();
/**
 * Advertised in `server.hello`: the RPC tags and the features (`tx.commit.dryRun`), sorted;
 * not the RPCs held back (`UNBUILT_RPCS`, remote ingest until its Task 8's sweeper).
 */
export const CAPABILITIES: ReadonlyArray<string> = [...RPC_TAGS.filter((t) => !UNBUILT_RPCS.has(t)), ...SERVER_FEATURES].sort();

/** `conn` with what its client renders (8K Task 7): each hello sets it, none named clears it. */
function withUi(conn: Connection | undefined, ui: ClientUi | undefined): Connection | undefined {
  if (conn !== undefined) conn.ui = ui;
  return conn;
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { connections, handshake, admin, guard } = ctx;
  return handlersOf({
    // Public: the handshake (5A Decisions 8 and 9).
    "server.hello": (req, { client }) =>
      guard(
        "server.hello",
        Effect.map(handshake.hello(withUi(connections.get(client.id), req.ui), connections.endpoint(), req), ({ protocolVersion, ...proof }) => ({
          protocolVersion,
          serverVersion: SERVER_VERSION,
          capabilities: CAPABILITIES,
          ...proof,
        })),
      ),
    // The server itself (5A Task 8, `server-admin.ts`).
    "server.status": () => guard("server.status", serverStatus(admin)),
    "server.stop": (_, options) => guard("server.stop", serverStop(admin, connections.link(options.client.id)?.afterReply)),
  });
};
