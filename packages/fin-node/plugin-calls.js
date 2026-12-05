// The plugin host's call helpers (sp8b Task 7; `crates/fin-node/src/plugin_calls.rs`).
import { native, sync } from "./native.js";

/** A host call's params decoded by its `fin-plugin-api` type (see `plugin-calls.d.ts`). */
export function decodePluginCall(method, params) {
  return JSON.parse(sync(() => native.decodePluginCall(method, JSON.stringify(params === undefined ? null : params))));
}

/** The host-API feature ids this host has, sorted (arch D39; `fin_plugin_api::features`). */
export function pluginHostFeatures() {
  return sync(() => native.pluginHostFeatures());
}

/** Each permission's risk within the set, in order (sp8b Task 11). */
export function permissionRisks(permissions) {
  return sync(() => native.permissionRisks(JSON.stringify(permissions)));
}

/** `fin view`'s screenplay of a snapshot's project, offline: `{lines, elided, tokens}`. */
export function pluginProjectView(projectJson, range, budget) {
  return JSON.parse(sync(() => native.pluginProjectView(projectJson, range ?? null, budget ?? null)));
}

/** `projectJson` as a plugin reads it (#439, #545): each absolute asset path, and each path inside a text position, is its file name; JSON. */
export function pluginRedactProject(projectJson, roots) {
  return sync(() => native.pluginRedactProject(projectJson, roots === undefined ? null : [...roots]));
}

/** `json` (a hook payload) as a plugin reads it (#511, #545): each path, whole or inside text, is its file name; JSON. */
export function pluginRedactPaths(json, roots) {
  return sync(() => native.pluginRedactPaths(json, roots === undefined ? null : [...roots]));
}

/** A command's argument schema compiled once (sp8b Task 9): `validate(args)`. */
export class PluginCommandArgs {
  #native;
  constructor(schema) {
    this.#native = sync(() => new native.PluginCommandArgs(JSON.stringify(schema)));
  }
  validate(args) {
    return JSON.parse(sync(() => this.#native.validate(JSON.stringify(args === undefined ? null : args))));
  }
}

/** A `plugin.command` job's result decoded and, for a transaction, checked against the project the plugin saw. */
export function pluginCommandOutcome(projectJson, out, txFields, seenJson) {
  return JSON.parse(sync(() => native.pluginCommandOutcome(projectJson, JSON.stringify(out === undefined ? null : out), JSON.stringify(txFields), seenJson ?? null)));
}

/** A render's state checked against its surface's `state` schema and 64 KiB (8K Task 8): `{ok}` or `{ok: false, problems}`. */
export function pluginUiState(schema, state) {
  return JSON.parse(sync(() => native.pluginUiState(JSON.stringify(schema), JSON.stringify(state === undefined ? null : state))));
}

/** A render's `context` (8K Task 8): the surface's declared host-context paths from `context`, the project and branch the host's. */
export function pluginUiRenderContext(dependsOn, context, project, branch) {
  return JSON.parse(sync(() => native.pluginUiRenderContext(JSON.stringify(dependsOn ?? []), JSON.stringify(context ?? {}), project, branch)));
}

/** The ids of `ids` that are not on the project (8K Task 9: a reveal's ids, resolved on its branch). */
export function pluginUiMissingIds(projectJson, ids) {
  return sync(() => native.pluginUiMissingIds(projectJson, JSON.stringify(ids)));
}
