// What the per-feature sample payloads share: the tag type and the ids they name.
import type { FinRpcs } from "@finisher/contracts";
import type { RpcGroup } from "effect/rpc";

export type FinRpcTag = RpcGroup.Rpcs<typeof FinRpcs>["_tag"];

export const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
export const S = "01eeeeeeeeeeeeeeeeeeeeeeee";
export const W = { projectId: P, txId: "01bbbbbbbbbbbbbbbbbbbbbbbb", author: "test" };
