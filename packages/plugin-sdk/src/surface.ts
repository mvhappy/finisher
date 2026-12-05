// The surface entry (plan 8K Task 8, first-class spec §5.4), `fin_plugin_sdk::surface`'s twin: a
// plugin whose manifest gives a status item or pane a `state` schema serves `plugin.ui` v1 jobs,
// one render each (`ui.render {surface, context}` → `{state}`). The handler named by the
// surface's id answers its state document, which the host checks against that schema and 64 KiB
// (`UI_STATE_INVALID`). The context holds only the host-context paths the surface declares in
// `dependsOn` (never a live source, §5.13); a render has no `net.fetch` (`EGRESS_DENIED {reason:
// surfaceJob}`): a surface that needs the network calls one of the plugin's commands.
// `defineSurface` starts a plugin of surfaces only; one with commands too passes `surfaces` to
// `definePlugin`. Held to the Rust SDK by `crates/fin-plugin-sdk/tests/fixtures/surface-contract.json`.
//
//   defineSurface({
//     takes: (call) => ({ rows: [{ title: `${call.context["selection.count"] ?? 0} selected` }] }),
//   });
import type { UiRender } from "@finisher/core-types";
import { type PluginError, protocolError } from "./errors.ts";
import type { Host } from "./host.ts";

/** The job kind of a surface render and its version (`fin_plugin_api::protocol::UI_KIND`). */
export const UI_KIND = "plugin.ui";
export const UI_KIND_VERSION = 1;

/** One render: the surface's id, the host context (path → value) and the project and branch it is on (a branch id). */
export interface SurfaceCall {
  readonly surface: string;
  readonly context: { readonly [path: string]: unknown };
  readonly project: string;
  readonly branch: string;
}

/** A surface's handler: it answers the surface's state document (`undefined` is `null`). */
export type SurfaceHandler = (call: SurfaceCall, host: Host) => unknown;

/** A surface the code lacks: `PLUGIN_PROTOCOL {reason: unknownSurface, surface}`. */
export const unknownSurface = (surface: string): PluginError =>
  protocolError(`the plugin does not implement the surface ${JSON.stringify(surface)}`, { reason: "unknownSurface", surface });

/** A `plugin.ui` job's params as a `SurfaceCall`; `PLUGIN_PROTOCOL {reason: params}` when they are not a render. */
export function decodeUiRender(params: unknown): SurfaceCall {
  const r = params as Partial<UiRender> | null;
  const ctx = typeof r === "object" && r !== null ? (r.context ?? {}) : undefined;
  if (r === null || typeof r !== "object" || typeof r.surface !== "string" || typeof r.project !== "string" || typeof r.branch !== "string" || typeof ctx !== "object" || ctx === null || Array.isArray(ctx)) {
    throw protocolError("a surface job's params are not a render", { reason: "params" });
  }
  return { surface: r.surface, context: ctx, project: r.project, branch: r.branch };
}
