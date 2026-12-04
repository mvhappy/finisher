// The plugin UI RPCs (plan 8K Task 7 on; first-class spec §5.10, §6.4). `plugin.ui.contributions`
// answers the UI contributions of the plugins a project offers (8I's enablement, fc §4.6), as
// the connection's client can show them (`ServerHelloPayload.ui`), behind one digest: no plugin
// process starts to answer it. The answer is fin-plugin-api's generated `PluginUiContributions`,
// relayed as the server writes it.
import { Schema } from "effect";
import { ClientContext } from "./client-context.ts";
import * as G from "./generated/schemas.ts";
import { kept } from "./kept.ts";
import { EmptySuccess } from "./rpc-results.ts";
import { strictStruct } from "./strict.ts";

export type {
  PluginUi,
  PluginUiActions,
  PluginUiActRequest,
  PluginUiActionsRequest,
  PluginUiCard,
  PluginUiCardRequest,
  PluginUiConfirmRequest,
  PluginUiContributions,
  PluginUiEditList,
  PluginUiEditListRequest,
  PluginUiEditSetRequest,
  PluginUiRenderRequest,
  PluginUiRenderResult,
  PluginUiRevealRequest,
  PluginUiStreamItem,
  PluginUiSubscribeRequest,
  UiActionRef,
  UiEditRecord,
  UiSkipped,
  UiSkipReason,
} from "@finisher/core-types";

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
  /** The reveal this render opens (8K Task 9): its ids reach the render once checked again. */
  reveal: Schema.optional(Schema.String),
  /** What the client's editor shows (arch D50, 8K Task 10): kept with the render's action references for the commands they run. */
  clientContext: Schema.optional(ClientContext),
});
export const PluginUiRenderSuccess = kept(G.PluginUiRenderResultSchema);

/** A reveal's arguments: name → an id or a list of ids (the server checks their shape and that they resolve). */
const RevealArgs = Schema.Record(Schema.String, Schema.Union([Schema.String, Schema.Array(Schema.String)]));

/**
 * `plugin.ui.reveal` (`project.read`, 8K Task 9, fc §5.15): `plugin`'s revealable `surface`
 * shown to the people viewing `projectId`'s `branch`, within the caller's reach there. A
 * person's opens it; anyone else's is a suggestion that never takes focus. Answers `{}`.
 */
export const PluginUiRevealPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.String,
  plugin: Schema.String,
  surface: Schema.String,
  args: Schema.optional(RevealArgs),
});
export const PluginUiRevealSuccess = EmptySuccess;

/**
 * `plugin.ui.subscribe` (a person's client, `project.read`): the plugin UI events of `projectId`
 * while the client views `branch`: toasts, reveals and state changes (`PluginUiStreamItem`).
 * `plugin.ui.subscribe.update` moves the connection's subscription on the project to another
 * branch, on the same stream.
 */
export const PluginUiSubscribePayload = Schema.Struct({ projectId: Schema.String, branch: Schema.String });
export const PluginUiStreamItemSuccess = kept(G.PluginUiStreamItemSchema);
export const PluginUiSubscribeUpdateSuccess = EmptySuccess;

/**
 * `plugin.ui.act` (a person's client, 8K Task 10; fc §5.4): runs the action `actionRef` names, as
 * the server recorded it when it rendered the surface to this connection, with the gesture inputs
 * the action declares (`UiActionRef.inputs`). Nothing else: a `via`, arguments, project, branch,
 * instance or card id beside the reference is a schema error. A write the host confirms is
 * refused `UI_CONFIRMATION_REQUIRED {plugin, command, title, args, token, origin, via}`; answers
 * as `plugin.command.run`.
 */
export const PluginUiActPayload = strictStruct({ actionRef: Schema.String, inputs: Schema.optional(Schema.Record(Schema.String, Schema.Unknown)) });

/** `plugin.ui.confirm` (the shell's own connection, never a panel's bridge): runs the write `token` binds, once. */
export const PluginUiConfirmPayload = Schema.Union([strictStruct({ actionRef: Schema.String, token: Schema.String }), strictStruct({ instance: Schema.String, token: Schema.String })]);

/** `plugin.ui.actions` (`project.read`): references for `plugin`'s menu entries, tools' commits and keybindings on `branch`, for this connection. */
export const PluginUiActionsPayload = strictStruct({ projectId: Schema.String, branch: Schema.optional(Schema.String), plugin: Schema.String, clientContext: Schema.optional(ClientContext) });
export const PluginUiActionsSuccess = kept(G.PluginUiActionsSchema);

/** `plugin.ui.card` (`project.read`): the card of command run `job`, its result as the document and its buttons' references, minted with the origin of whoever ran it. */
export const PluginUiCardPayload = strictStruct({ projectId: Schema.String, branch: Schema.optional(Schema.String), job: Schema.String, clientContext: Schema.optional(ClientContext) });
export const PluginUiCardSuccess = kept(G.PluginUiCardSchema);

/** `plugin.ui.edit.set` (a person's, `project.write`): "let this plugin's surfaces edit this project", set (`allow`) or cleared; audited `plugin.uiEdit`. */
export const PluginUiEditSetPayload = strictStruct({ projectId: Schema.String, plugin: Schema.String, allow: Schema.Boolean });
/** `plugin.ui.edit.list` (a person's, `project.read`): the project's records. */
export const PluginUiEditListPayload = strictStruct({ projectId: Schema.String });
export const PluginUiEditListSuccess = kept(G.PluginUiEditListSchema);
