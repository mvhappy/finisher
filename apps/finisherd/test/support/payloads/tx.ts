// Sample payloads of the `tx.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const TX_PAYLOADS: { readonly [T in Extract<FinRpcTag, `tx.${string}`>]: Record<string, unknown> } = {
  "tx.commit": { projectId: P, tx: {}, generation: { incarnation: "i", n: 0 } },
  "tx.get": { projectId: P, txId: "01bbbbbbbbbbbbbbbbbbbbbbbb" },
};
