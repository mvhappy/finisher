// The plugin UI host calls (plan 8K Task 9; first-class spec §5.4, §5.9, §5.15), as `host/calls.ts`
// hands them over once a call decoded, its job's key and the live invoker passed, and the job's
// project and branch lie in its rights (`authorizeMethod`). Each names its own plugin's surfaces
// only: the plugin is the job's (`via.plugin`), never a parameter.
// - `ui.state.set {surface, documentJson}`: one of the job's plugin version's status items or panes
//   that declares `state` (`UI_SURFACE_UNKNOWN` otherwise), at most `STATE_SET_PER_SECOND` a
//   second per surface (`UI_RATE_LIMITED`), the document parsed and checked against the surface's
//   schema and 64 KiB (`UI_STATE_INVALID`, each problem's place and reason, never the value). It
//   is kept as the surface's state under the job's own authority (`state.ts`: an agent's job's
//   is the agent's, never a person's; a render job's is its viewer's) on the job's project and
//   branch, and sent as JSON text to the subscribers there whose authority it is.
// - `ui.notify {toast}` and `ui.reveal {surface, args}`: `notices.ts`, with the job's narrowed
//   rights and its owner (a person's job opens, anyone else's suggests). A surface's render job
//   (`plugin.ui`) may do neither: it answers its viewer alone (`INVALID_REQUEST {reason:
//   surfaceJob}`).
// Nothing of a toast or reveal returns to the job but `{}`.
import type { FinError } from "@finisher/contracts";
import type { JobRights, Pane, StatusItem, UiNotify, UiReveal, UiStateSet } from "@finisher/core-types";
import { pluginUiState } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import { type CallCtx, projectOfJob } from "../../jobs/kinds.ts";
import { UI_KIND } from "../../jobs/kinds/plugin.ui.ts";
import { authorityKey } from "../host/authority.ts";
import type { InstalledFull } from "../tables.ts";
import type { UiBudgets } from "./budget.ts";
import { rateLimited, type UiNotices } from "./notices.ts";
import { surfaceDigest, type UiStates, viewerKey } from "./state.ts";
import type { UiHub } from "./subscribe.ts";

/** The UI host methods. */
export type UiMethod = "ui.state.set" | "ui.notify" | "ui.reveal";

export interface UiHostCalls {
  /** `method` for the job of `ctx` (`narrowed`: its rights narrowed by the live invoker; `branch`: its checked branch). */
  act(ctx: CallCtx, narrowed: JobRights, method: UiMethod, params: Record<string, unknown>, branch: string | undefined): Effect.Effect<unknown, FinError>;
}

export interface UiHostCallsDeps {
  readonly installed: (id: string) => InstalledFull | undefined;
  readonly uiOf: (row: InstalledFull) => Effect.Effect<import("@finisher/core-types").UiContributions | undefined, FinError>;
  readonly projects: { resolveBranch(projectId: string, branch: string): Effect.Effect<string, FinError> };
  readonly states: Pick<UiStates, "put">;
  readonly notices: UiNotices;
  readonly hub: UiHub;
  readonly budgets: UiBudgets;
  /** The authority key `p` would view `plugin`'s surfaces under now. */
  readonly authorityOf: (p: import("@finisher/contracts").Principal, plugin: string) => string;
}

/** `<id>@<version>` split; `undefined` for any other shape. */
function pluginOf(via: string | undefined): { readonly id: string; readonly version: string } | undefined {
  if (via === undefined) return undefined;
  const at = via.lastIndexOf("@");
  return at <= 0 || at === via.length - 1 ? undefined : { id: via.slice(0, at), version: via.slice(at + 1) };
}

const invalidState = (plugin: string, surface: string, problems: ReadonlyArray<{ readonly path: string; readonly reason: string; readonly message: string }>): FinError =>
  finError("UI_STATE_INVALID", `${plugin}'s surface ${surface} was set a state its schema does not allow`, { plugin, surface, problems: [...problems] });

export function makeUiHostCalls(d: UiHostCallsDeps): UiHostCalls {
  /** The job's plugin version's surface with a state. */
  const stateSurface = (plugin: { readonly id: string; readonly version: string }, surface: string): Effect.Effect<{ readonly row: InstalledFull; readonly surface: Pick<Pane | StatusItem, "id" | "state" | "dependsOn"> }, FinError> =>
    Effect.gen(function* () {
      const row = d.installed(plugin.id);
      if (row === undefined || !row.enabled || row.state !== "active" || row.version !== plugin.version) return yield* Effect.fail(finError("PLUGIN_NOT_FOUND", `${plugin.id}@${plugin.version} is not installed and enabled`, { plugin: plugin.id }));
      const ui = yield* d.uiOf(row);
      const s = [...(ui?.surfaces?.statusItems ?? []), ...(ui?.surfaces?.panes ?? [])].find((x) => x.id === surface);
      if (s === undefined || s.state == null) return yield* Effect.fail(finError("UI_SURFACE_UNKNOWN", `${plugin.id} has no surface ${surface} with a state`, { plugin: plugin.id, surface }));
      return { row, surface: s };
    });

  const stateSet = (ctx: CallCtx, plugin: { readonly id: string; readonly version: string }, project: string, branch: string, p: UiStateSet): Effect.Effect<Record<string, never>, FinError> =>
    Effect.gen(function* () {
      const { row, surface } = yield* stateSurface(plugin, p.surface);
      const wait = d.budgets.stateSet(plugin.id, surface.id);
      if (wait !== undefined) return yield* Effect.fail(rateLimited(plugin.id, "ui.state.set", wait));
      let state: unknown;
      try {
        state = JSON.parse(p.documentJson);
      } catch {
        return yield* Effect.fail(invalidState(plugin.id, surface.id, [{ path: "", reason: "json", message: "the document is not JSON" }]));
      }
      const checked = yield* Effect.try({ try: () => pluginUiState(surface.state, state), catch: toFinError });
      if (!checked.ok) return yield* Effect.fail(invalidState(plugin.id, surface.id, checked.problems));
      // The job's own authority: what its render would be kept under for its owner.
      const rights = ctx.rights!;
      const authority = authorityKey(rights.class, rights.rightsHash, rights.generation);
      const branchId = yield* d.projects.resolveBranch(project, branch);
      d.states.put(viewerKey({ plugin: row.id, version: row.version, surface: surface.id, schema: surfaceDigest(surface), authority, project, branch: branchId }), state);
      d.hub.state(project, branchId, (viewer) => d.authorityOf(viewer, row.id) === authority, { kind: "stateChanged", plugin: row.id, surface: surface.id, projectId: project, branch: branchId, documentJson: JSON.stringify(state) });
      return {};
    });

  return {
    act: (ctx, narrowed, method, params, branch) =>
      Effect.gen(function* () {
        const plugin = pluginOf(ctx.via?.plugin);
        const project = projectOfJob(ctx.job);
        if (plugin === undefined || ctx.rights === undefined) return yield* Effect.fail(finError("PLUGIN_PROTOCOL", "host calls come from a plugin job's worker", { method, reason: "notPluginJob" }));
        if (project === undefined || branch === undefined) return yield* Effect.fail(finError("INVALID_REQUEST", `${method} needs a job of a project and branch`, { method, reason: "noProject" }));
        if (method === "ui.state.set") return yield* stateSet(ctx, plugin, project, branch, params as unknown as UiStateSet);
        // A render answers its viewer alone.
        if (ctx.job.kind === UI_KIND) return yield* Effect.fail(finError("INVALID_REQUEST", `a surface's render may not call ${method}`, { method, reason: "surfaceJob" }));
        const caller = { rights: narrowed, owner: ctx.owner };
        if (method === "ui.notify") return yield* d.notices.notify(caller, { projectId: project, plugin: plugin.id, toast: (params as unknown as UiNotify).toast });
        const r = params as unknown as UiReveal;
        return yield* d.notices.reveal(caller, { projectId: project, branch, plugin: plugin.id, surface: r.surface, args: r.args, method });
      }),
  };
}
