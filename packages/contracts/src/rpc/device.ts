// 5B's RPCs (plan 5B Decision 1): pairing, devices, the environment and `settings.write`,
// with their rules and streams (#230: a contract feature module).
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import type { RulesFor } from "./rule.ts";
import {
  DeviceListPayload,
  DeviceListSuccess,
  DeviceRenamePayload,
  DeviceRenameSuccess,
  DeviceRevokePayload,
  DeviceRevokeSuccess,
  DevicesWatchItem,
  EnvConfirmPayload,
  EnvironmentSchema,
  EnvNamePayload,
  EnvResetSuccess,
  EnvRotateIdentitySuccess,
  PairApproveSuccess,
  PairOfferPayload,
  PairOfferSuccess,
  PairPendingIdPayload,
  PairPendingItem,
  PairRejectSuccess,
  SettingsWritePayload,
  SettingsWriteSuccess,
} from "../devices.ts";
import { FinError } from "../errors.ts";

export const RPCS = [
  Rpc.make("auth.pair.offer", { payload: PairOfferPayload, success: PairOfferSuccess, error: FinError }),
  Rpc.make("auth.pair.approve", { payload: PairPendingIdPayload, success: PairApproveSuccess, error: FinError }),
  Rpc.make("auth.pair.reject", { payload: PairPendingIdPayload, success: PairRejectSuccess, error: FinError }),
  Rpc.make("auth.pair.pending", { payload: Schema.Struct({}), success: PairPendingItem, error: FinError, stream: true }),
  Rpc.make("auth.device.list", { payload: DeviceListPayload, success: DeviceListSuccess, error: FinError }),
  Rpc.make("auth.device.rename", { payload: DeviceRenamePayload, success: DeviceRenameSuccess, error: FinError }),
  Rpc.make("auth.device.revoke", { payload: DeviceRevokePayload, success: DeviceRevokeSuccess, error: FinError }),
  Rpc.make("auth.devices.watch", { payload: Schema.Struct({}), success: DevicesWatchItem, error: FinError, stream: true }),
  Rpc.make("env.describe", { payload: Schema.Struct({}), success: EnvironmentSchema, error: FinError }),
  Rpc.make("env.name", { payload: EnvNamePayload, success: EnvironmentSchema, error: FinError }),
  Rpc.make("env.adopt", { payload: EnvConfirmPayload, success: EnvironmentSchema, error: FinError }),
  Rpc.make("env.reset", { payload: EnvConfirmPayload, success: EnvResetSuccess, error: FinError }),
  Rpc.make("env.rotateIdentity", { payload: EnvConfirmPayload, success: EnvRotateIdentitySuccess, error: FinError }),
  Rpc.make("settings.write", { payload: SettingsWritePayload, success: SettingsWriteSuccess, error: FinError }),
] as const;

export const RULES: RulesFor<typeof RPCS> = {
  // 5B (plan Decision 1, spec §5.9): pairing, devices and the environment are the owner's
  // (`auth.admin`, human-only); the streams and the device list only read. A console's `self`
  // offer (the desktop shell pairing its own renderer) needs no typed code (Decision 21).
  "auth.pair.offer": { scopes: ["auth.admin"], unconfirmedIf: (p) => (p.self === true ? "service" : undefined) },
  "auth.pair.approve": { scopes: ["auth.admin"] },
  "auth.pair.reject": { scopes: ["auth.admin"] },
  "auth.pair.pending": { scopes: ["auth.admin"], unconfirmed: "readOnly" },
  "auth.device.list": { scopes: ["auth.admin"], unconfirmed: "readOnly" },
  "auth.device.rename": { scopes: ["auth.admin"] },
  "auth.device.revoke": { scopes: ["auth.admin"] },
  "auth.devices.watch": { scopes: ["auth.admin"], unconfirmed: "readOnly" },
  "env.describe": { scopes: ["server.read"] },
  "env.name": { scopes: ["auth.admin"] },
  "env.adopt": { scopes: ["auth.admin"] },
  "env.reset": { scopes: ["auth.admin"] },
  "env.rotateIdentity": { scopes: ["auth.admin"] },
  "settings.write": { scopes: ["settings.admin"] },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = ["auth.pair.pending", "auth.devices.watch"];
