// The plugin UI RPCs (plan 8K Task 7 on; first-class spec §5.10, §6.4). `plugin.ui.contributions`
// answers the UI contributions of the plugins a project offers (8I's enablement, fc §4.6), as
// the connection's client can show them (`ServerHelloPayload.ui`), behind one digest: no plugin
// process starts to answer it. The answer is fin-plugin-api's generated `PluginUiContributions`,
// relayed as the server writes it.
import { Schema } from "effect";
import * as G from "./generated/schemas.ts";
import { kept } from "./kept.ts";

export type { PluginUi, PluginUiContributions, PluginUiRenderRequest, PluginUiRenderResult, UiSkipped, UiSkipReason } from "@finisher/core-types";

/**
 * `plugin.ui.contributions` (`project.read`): `projectId`'s offer. No `branch` yet: nothing in the
 * answer depends on one, and a branch is checked against the open project while this read serves
 * a closed one from its index (`projectReach`); the surfaces that read a branch (slots, 8H) add it.
 */
export const PluginUiContributionsPayload = Schema.Struct({ projectId: Schema.String });
export const PluginUiContributionsSuccess = kept(G.PluginUiContributionsSchema);

/**
 * `plugin.ui.render` (`project.read`, 8K Task 8): `plugin`'s surface (a status item's or pane's
 * `id`) on `projectId`'s `branch` (`main` when absent), with the host context the client holds
 * (`context`, path → value). The server keeps only the paths the surface declares in `dependsOn`
 * (never a live source, fc §5.13) and answers its state document as JSON text (`documentJson`:
 * the plugin's own shape, which no output schema types): none for a surface with no `state`,
 * whose content is host context alone (no plugin process runs).
 */
export const PluginUiRenderPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.optional(Schema.String),
  plugin: Schema.String,
  surface: Schema.String,
  context: Schema.optional(Schema.Record(Schema.String, Schema.Unknown)),
});
export const PluginUiRenderSuccess = kept(G.PluginUiRenderResultSchema);
