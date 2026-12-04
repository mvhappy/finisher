// The `plugin.ui` v1 kind (plan 8K Task 8, Decision 6; first-class spec §5.4): one render of a
// plugin surface's state document (`ui.render {surface, context}` → `{state}`) is a job of the
// `plugin` family, warm, interactive, never retried, with no files and no resources of a pool.
// `plugins/ui/render.ts` submits it, one at a time per surface and viewer, and cancels it at
// `UI_RENDER_TIMEOUT_S` (counted from the submit); the kind's own timeout is the same 2 s. Its
// `start.extra` is the job's `PluginContext`. Never submittable by RPC (no `rpc`: `jobs.submit`
// answers `JOB_KIND_UNKNOWN`), and its `net.fetch` is refused (`EGRESS_DENIED {reason:
// surfaceJob}`, `plugins/host/egress.ts`).
import type { PluginContext, UiRender } from "@finisher/core-types";
import type { JobView } from "@finisher/contracts";
import { Effect } from "effect";
import { toFinError } from "../../errors.ts";
import type { KindSpec } from "../kinds.ts";

/** `fin_plugin_api::protocol::UI_KIND`. */
export const UI_KIND = "plugin.ui";
/** `UI_KIND_VERSION`. */
export const UI_KIND_VERSION = 1;
/** `UI_RENDER_TIMEOUT_S`: a surface waits on its render (fc §5.4). */
export const UI_RENDER_TIMEOUT_S = 2;

export interface UiKindDeps {
  /** `PluginHost.contextOf`. */
  readonly contextOf: (job: JobView, opts: { readonly timeoutS: number }) => PluginContext;
}

export function pluginUiKind(d: UiKindDeps): KindSpec<UiRender> {
  return {
    kind: UI_KIND,
    version: UI_KIND_VERSION,
    family: "plugin",
    scopes: [],
    requiresProject: true,
    resources: [],
    warm: true,
    defaultPriority: "interactive",
    qos: "normal",
    timeoutS: UI_RENDER_TIMEOUT_S,
    maxAttempts: 1,
    prepare: (ctx) =>
      Effect.try({
        try: () => ({ extra: d.contextOf(ctx.job, { timeoutS: UI_RENDER_TIMEOUT_S }) }),
        catch: toFinError,
      }),
  };
}
