// A connection's `ui` (8K Task 7): what its client renders, from its last `server.hello` answered
// with a protocol both speak; a refused hello, or one whose range does not meet the server's,
// leaves the last one's (`server-rpc.ts`).
import type { ClientUi, FinError } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { expect, test } from "vitest";
import type { HelloAnswer, HelloRequest } from "../src/auth/handshake.ts";
import type { Connection } from "../src/connections.ts";
import { finErrorRaw } from "../src/errors.ts";
import type { HandlerCtx } from "../src/handler-ctx.ts";
import { rpcHandlers } from "../src/server-rpc.ts";

test("a hello records the client's ui only when it is answered", async () => {
  const conn = {} as Connection;
  // The handshake refuses a malformed nonce and answers an unmet range with the server's own.
  const hello = (_c: Connection | undefined, _e: string, req: HelloRequest): Effect.Effect<HelloAnswer, FinError> =>
    req.clientNonce === "bad"
      ? Effect.fail(finErrorRaw("INVALID_REQUEST", "clientNonce is malformed"))
      : Effect.succeed(req.protocol?.max === 0 ? { protocolVersion: 0, protocol: { min: 1, max: 1 } } : { protocolVersion: 1 });
  const ctx = {
    connections: { get: () => conn, endpoint: () => "ws://test" },
    handshake: { hello },
    admin: {},
    guard: <A>(_tag: string, self: Effect.Effect<A, FinError>) => self,
  } as unknown as HandlerCtx;
  const h = rpcHandlers(ctx)["server.hello"] as (req: object, o: object) => Effect.Effect<unknown, FinError>;
  const say = (req: object) => Effect.runPromiseExit(h(req, { client: { id: 1 } }));
  const a: ClientUi = { surfaces: ["ui.themes"], gestures: ["point"] };
  const b: ClientUi = { surfaces: ["ui.menus"], gestures: [] };

  expect(Exit.isSuccess(await say({ ui: a }))).toBe(true);
  expect(conn.ui).toEqual(a);
  // Another answered hello replaces it.
  expect(Exit.isSuccess(await say({ ui: b }))).toBe(true);
  expect(conn.ui).toEqual(b);
  // A refused hello, and one whose range does not meet the server's, leave it.
  expect(Exit.isFailure(await say({ clientNonce: "bad" }))).toBe(true);
  expect(conn.ui).toEqual(b);
  expect(Exit.isSuccess(await say({ ui: a, protocol: { min: 0, max: 0 } }))).toBe(true);
  expect(conn.ui).toEqual(b);
  // An answered hello naming none clears it: the console's set again.
  expect(Exit.isSuccess(await say({}))).toBe(true);
  expect(conn.ui).toBeUndefined();
});
