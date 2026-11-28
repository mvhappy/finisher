import { RpcGroup } from "effect/rpc";
import { FEATURE_RPCS } from "./generated/rpc-index.ts";

/**
 * Envelope types generated from the Rust types they carry (`@finisher/core-types`). The Effect
 * schemas that validate them at runtime (`rpc/project.schemas.ts` and `media.ts`, re-exported
 * below) are checked against the same generated schema (`envelopes.test.ts`).
 */
export type {
  AudioPlan,
  EngineEvent,
  FileState,
  FontCatalog,
  FontFileStatus,
  FontsPlan,
  FontsStatus,
  FramePlan,
  Generation,
  Probe,
  TxSetAside,
} from "@finisher/core-types";

export * from "./rpc/project.schemas.ts";
export * from "./media.ts";
export * from "./media-refresh.ts";
export * from "./audio.ts";

/** Every RPC: the contract's feature modules' (`rpc/<feature>.ts`, #230). */
export const FinRpcs = RpcGroup.make(...FEATURE_RPCS);
