// Sample payloads of the `server.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const SERVER_PAYLOADS: { readonly [T in Extract<FinRpcTag, `server.${string}`>]: Record<string, unknown> } = {
  "server.hello": {},
  "server.status": {},
  "server.stop": {},
};
