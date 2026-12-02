// The plugin UI RPCs (plan 8K Task 7 on; first-class spec §5.10, §6.4). `plugin.ui.contributions`
// answers the UI contributions of the plugins a project offers (8I's enablement, fc §4.6), as
// the connection's client can show them (`ServerHelloPayload.ui`), behind one digest: no plugin
// process starts to answer it. The answer is fin-plugin-api's generated `PluginUiContributions`,
// relayed as the server writes it.
import { Schema } from "effect";
import * as G from "./generated/schemas.ts";
import { kept } from "./kept.ts";

export type { PluginUi, PluginUiContributions, UiSkipped, UiSkipReason } from "@finisher/core-types";

/**
 * `plugin.ui.contributions` (`project.read`): `projectId`'s offer. `branch` is accepted for the
 * surfaces that will read one (slots, 8H) and does not change the answer yet.
 */
export const PluginUiContributionsPayload = Schema.Struct({ projectId: Schema.String, branch: Schema.optional(Schema.String) });
export const PluginUiContributionsSuccess = kept(G.PluginUiContributionsSchema);
