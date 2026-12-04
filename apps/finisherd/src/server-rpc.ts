// The `server.*` handlers (contracts' `rpc/server.ts`) as a handler module over the server's one
// context (#230): the public handshake's hello, the server's status and its stop.
import { type ClientUi, FinRpcs, SERVER_FEATURES } from "@finisher/contracts";
import type { Connection } from "./connections.ts";
import { Effect } from "effect";
import { SERVER_VERSION } from "./config.ts";
import { serverStatus, serverStop } from "./server-admin.ts";
import { type HandlerCtx, handlersOf } from "./handler-ctx.ts";

/** The RPC tags this server implements. */
export const RPC_TAGS: ReadonlyArray<string> = [...FinRpcs.requests.keys()].sort();
/** Advertised in `server.hello`: the RPC tags and the features (`tx.commit.dryRun`), sorted. */
export const CAPABILITIES: ReadonlyArray<string> = [...RPC_TAGS, ...SERVER_FEATURES].sort();

/**
 * Records what `conn`'s client renders (8K Task 7) once its hello is answered with a protocol both
 * speak: each such hello sets it, one naming none clears it, and a refused hello or one whose range
 * does not meet the server's (answered with the server's `protocol`) leaves the last one's.
 */
const recordUi = (conn: Connection | undefined, ui: ClientUi | undefined) =>
  Effect.sync(() => {
    if (conn !== undefined) conn.ui = ui;
  });

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { connections, handshake, admin, guard } = ctx;
  return handlersOf({
    // Public: the handshake (5A Decisions 8 and 9).
    "server.hello": (req, { client }) => {
      const conn = connections.get(client.id);
      return guard(
        "server.hello",
        Effect.map(Effect.tap(handshake.hello(conn, connections.endpoint(), req), (a) => (a.protocol === undefined ? recordUi(conn, req.ui) : Effect.void)), ({ protocolVersion, ...proof }) => ({
          protocolVersion,
          serverVersion: SERVER_VERSION,
          capabilities: CAPABILITIES,
          ...proof,
        })),
      );
    },
    // The server itself (5A Task 8, `server-admin.ts`).
    "server.status": () => guard("server.status", serverStatus(admin)),
    "server.stop": (_, options) => guard("server.stop", serverStop(admin, connections.link(options.client.id)?.afterReply)),
  });
};
