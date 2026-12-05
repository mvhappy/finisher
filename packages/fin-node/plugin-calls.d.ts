// The plugin host's call helpers (`plugin-calls.js`): host-call params, `project.view`, the
// redacted project a plugin reads, a command's args and outcome.

/**
 * Each permission's risk within the whole set (`fin_plugin_api::risks`: combinations count), in
 * order (sp8b Task 11: the developer-mode approval screen).
 */
export declare function permissionRisks(permissions: ReadonlyArray<unknown>): Array<"low" | "medium" | "high">;

/**
 * A plugin host call's params decoded by its `fin-plugin-api` type (unknown fields refused): `{ok: true, params}`
 * (canonical), `{ok: false, feature}` (a reserved method's `call:` id, arch D39), `{ok: false, unknown: true}` or `{ok: false, error}`.
 */
export declare function decodePluginCall(
  method: string,
  params: unknown,
): { ok: true; params: unknown } | { ok: false; feature: string } | { ok: false; unknown: true } | { ok: false; error: string };

/** The host-API feature ids this host has (`features::HOST_FEATURES`, sorted; arch D39): what `PluginContext.features` announces. */
export declare function pluginHostFeatures(): string[];

/**
 * `fin view`'s screenplay of `projectJson` (a snapshot's project) without font file states:
 * every timeline, limited to `range` (`2s..5s`), within `budget` tokens. Throws
 * `INVALID_RANGE`/`INVALID_TIME` for a bad range.
 */
export declare function pluginProjectView(projectJson: string, range?: string, budget?: number): { lines: string[]; elided: unknown[]; tokens: number };

/**
 * `projectJson` (a snapshot's project) as a plugin reads it, as JSON with sorted keys (#439,
 * `fin_core::plugin_paths`): each absolute asset path (`/…`, `\\srv\…`, `C:\…`, `C:x`, a
 * `file:` or `scheme://` URL) is its file name; a relative one is kept. Each text position
 * (names, labels, caption words, text params) has the paths inside it as their file names
 * (#545, `redact_for_plugin_in`, best effort): under one of `roots` (the host's folders) exactly,
 * a bare one reading `<folder>`, elsewhere by a conservative shape scan; a caption keeps its word
 * count. Throws `INTERNAL` when the project does not decode.
 */
export declare function pluginRedactProject(projectJson: string, roots?: readonly string[]): string;

/**
 * `json` (a plugin-bound hook payload) as a plugin reads it, as JSON with sorted keys (#511,
 * `fin_core::plugin_paths::redact_value`): every string value, at any depth and whatever its
 * key, that is outside the project (absolute, a URL, or escaping through `..`) is its file
 * name; then each path inside longer text is (#545, `redact_value_in`, best effort): under one
 * of `roots` (the host's folders, every spelling, spaces and all) exactly, elsewhere by a
 * conservative shape scan. Throws `INVALID_REQUEST` when `json` is not JSON.
 */
export declare function pluginRedactPaths(json: string, roots?: readonly string[]): string;

/**
 * A command's argument schema (a manifest's `args`), compiled once (sp8b Task 9). The
 * constructor throws `PLUGIN_MANIFEST_INVALID {at, problem}` for a schema outside the subset.
 */
export declare class PluginCommandArgs {
  constructor(schema: unknown);
  validate(args: unknown): { ok: true } | { ok: false; problems: Array<{ path: string; reason: string; message: string }> };
}

/**
 * A `plugin.command` job's result (`CommandOut`) decoded; a transaction is built on `txFields`
 * and applied to `projectJson` (the real project at `baseRev`, of which the plugin saw the
 * redacted form): its asset paths are checked first (#439, `fin_core::plugin_paths`), and a
 * text it writes back exactly as it read it at the same position is the real text again (#545),
 * compared with `seenJson` (the pinned `pluginRedactProject` answer the plugin read; without
 * it, the project redacted again with no known root).
 */
export declare function pluginCommandOutcome(
  projectJson: string,
  out: unknown,
  txFields: { txId: string; author: string; branch: string; baseRev: number; via: { plugin: string; command: string } },
  seenJson?: string,
):
  | { ok: true; kind: "data"; value: unknown }
  | { ok: true; kind: "tx"; tx: import("@finisher/core-types").Tx; bindings: Record<string, string>; diff: unknown }
  | { ok: false; protocol: string }
  | { ok: false; invalid: { code: string; message: string; details?: Record<string, unknown>; fix?: string } };

/**
 * A surface's render state (8K Task 8, `crates/fin-node/src/plugin_ui.rs`) checked against the
 * surface's `state` schema (a schema subset) and `MAX_STATE_BYTES` (64 KiB, serialised; a
 * `size` problem at path `""`, checked first). Problems name where and why, never the value.
 * Throws `INVALID_REQUEST` for a schema outside the subset.
 */
export declare function pluginUiState(
  schema: unknown,
  state: unknown,
): { ok: true } | { ok: false; problems: Array<{ path: string; reason: string; message: string }> };

/**
 * A render's `context` (8K Task 8, fc §5.13; `fin_plugin_api::protocol::render_context`): each
 * of the surface's `dependsOn` paths that is a host-context path, its value from `context`
 * (`null` when absent), `project.id` and `branch.id` the host's `project` and `branch`. A live
 * source or an undeclared path never enters it. Throws `INVALID_REQUEST` when `context` is no object.
 */
export declare function pluginUiRenderContext(
  dependsOn: readonly string[] | undefined,
  context: Readonly<Record<string, unknown>> | undefined,
  project: string,
  branch: string,
): Record<string, unknown>;

/**
 * The ids of `ids` that name nothing in `projectJson` (a branch's canonical project JSON), in
 * order (8K Task 9, `crates/fin-node/src/plugin_ui.rs`): a reveal's ids resolve only on its branch.
 */
export declare function pluginUiMissingIds(projectJson: string, ids: readonly string[]): string[];
