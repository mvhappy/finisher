import { Schema } from "effect";
import { Rpc, RpcGroup } from "effect/rpc";
import { FEATURE_RPCS } from "./generated/rpc-index.ts";
import { FinError } from "./errors.ts";
import {
  PluginInfoPayload,
  PluginInfoSuccess,
  PluginListPayload,
  PluginListSuccess,
  PluginSearchPayload,
  PluginSearchSuccess,
  RegistryAddPayload,
  RegistryForgetPayload,
  RegistryIdPayload,
  RegistryRemovePayload,
  RegistryListSuccess,
  RegistryRefreshPayload,
  RegistryRefreshSuccess,
  RegistryStatusSuccess,
} from "./plugins.ts";
import {
  PluginDiscardPayload,
  PluginDiscardSuccess,
  PluginStatePayload,
  PluginInstallPayload,
  PluginInstallSuccess,
  PluginPlanPayload,
  PluginPlanSuccess,
  PluginRemovePayload,
  PluginRemoveSuccess,
  PluginStateSuccess,
  PluginSuggestPayload,
  PluginSuggestSuccess,
} from "./plugin-lifecycle.ts";
import { PluginContentGetPayload, PluginContentGetSuccess } from "./plugin-content.ts";
import { PluginCommandRunPayload, PluginCommandRunSuccess, PluginCommandsPayload, PluginCommandsSuccess } from "./plugin-commands.ts";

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

/** The RPCs still defined here, until each feature moves to `rpc/<feature>.ts` (#230 Task 4). */
export const INLINE_RPCS = [
  // Plugins and registries (sub-project 8A Tasks 9a and 9b): the registries and what they
  // offer, then plans, approvals and the lifecycle.
  Rpc.make("registry.list", { payload: Schema.Struct({}), success: RegistryListSuccess, error: FinError }),
  Rpc.make("registry.status", { payload: RegistryIdPayload, success: RegistryStatusSuccess, error: FinError }),
  Rpc.make("registry.add", { payload: RegistryAddPayload, success: RegistryStatusSuccess, error: FinError }),
  Rpc.make("registry.remove", { payload: RegistryRemovePayload, success: Schema.Struct({ removed: Schema.Boolean }), error: FinError }),
  Rpc.make("registry.forget", { payload: RegistryForgetPayload, success: Schema.Struct({ forgotten: Schema.Boolean }), error: FinError }),
  Rpc.make("registry.refresh", { payload: RegistryRefreshPayload, success: RegistryRefreshSuccess, error: FinError }),
  Rpc.make("plugin.list", { payload: PluginListPayload, success: PluginListSuccess, error: FinError }),
  Rpc.make("plugin.search", { payload: PluginSearchPayload, success: PluginSearchSuccess, error: FinError }),
  Rpc.make("plugin.info", { payload: PluginInfoPayload, success: PluginInfoSuccess, error: FinError }),
  Rpc.make("plugin.content.get", { payload: PluginContentGetPayload, success: PluginContentGetSuccess, error: FinError }),
  Rpc.make("plugin.plan", { payload: PluginPlanPayload, success: PluginPlanSuccess, error: FinError }),
  Rpc.make("plugin.discard", { payload: PluginDiscardPayload, success: PluginDiscardSuccess, error: FinError }),
  Rpc.make("plugin.install", { payload: PluginInstallPayload, success: PluginInstallSuccess, error: FinError }),
  Rpc.make("plugin.remove", { payload: PluginRemovePayload, success: PluginRemoveSuccess, error: FinError }),
  Rpc.make("plugin.enable", { payload: PluginStatePayload, success: PluginStateSuccess, error: FinError }),
  Rpc.make("plugin.disable", { payload: PluginStatePayload, success: PluginStateSuccess, error: FinError }),
  Rpc.make("plugin.suggest", { payload: PluginSuggestPayload, success: PluginSuggestSuccess, error: FinError }),
  // Plugin commands (8B Task 9): the list and a run, committed under the invoker with `Tx.via`.
  Rpc.make("plugin.commands", { payload: PluginCommandsPayload, success: PluginCommandsSuccess, error: FinError }),
  Rpc.make("plugin.command.run", { payload: PluginCommandRunPayload, success: PluginCommandRunSuccess, error: FinError }),
] as const;

/** Every RPC: the inline ones and the contract's feature modules' (`rpc/<feature>.ts`, #230). */
export const FinRpcs = RpcGroup.make(...INLINE_RPCS, ...FEATURE_RPCS);
