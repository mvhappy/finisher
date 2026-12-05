// The plugin UI host calls (plan 8K Task 9; first-class spec §5.4, §5.9, §5.15), as `host/calls.ts`
// hands them over once a call decoded, its job's key and the live invoker passed, and the job's
// project and branch lie in its rights (`authorizeMethod`). Each names its own plugin's surfaces
// only: the plugin is the job's (`via.plugin`), never a parameter.
// Each first checks that the job's plugin version is still the installed, enabled and active one
// (`PLUGIN_NOT_FOUND` otherwise: an upgraded plugin's old job speaks for its old version).
// - `ui.state.set {surface, documentJson}`: one of the job's plugin version's status items or panes
//   that declares `state` (`UI_SURFACE_UNKNOWN` otherwise), the plugin offered in the job's
//   project (`PLUGIN_NOT_ENABLED_FOR_PROJECT`), a surface's render job (`plugin.ui`) its own
//   surface only (`INVALID_REQUEST {reason: otherSurface}`), at most `STATE_SET_PER_SECOND` a
//   second per surface (`UI_RATE_LIMITED`), the document parsed and checked against the surface's
//   schema and 64 KiB (`UI_STATE_INVALID`, each problem's place and reason, never the value). It
//   is kept as the surface's state under the job's own authority (`state.ts`: an agent's job's
//   is the agent's, never a person's; a render job's is its viewer's) on the job's project and
//   branch, with where the job reads (`at`: its pinned or held snapshot, from `host/calls.ts`;
//   none, so its buttons mint nothing: 8K Task 10), and sent as JSON text to the subscribers
//   there whose authority it is.
// - `ui.notify {toast}` and `ui.reveal {surface, args}`: `notices.ts`, with the job's narrowed
//   rights and its owner (a person's job opens, anyone else's suggests). A surface's render job
//   (`plugin.ui`) may do neither: it answers its viewer alone (`INVALID_REQUEST {reason:
//   surfaceJob}`). A reveal by a job an agent owns (an `agent` or `mcp` principal) meets the
//   command rules under the name the RPC's reveal has, `plugin:<id>/reveal:<surface>`, as
//   `plugin.ui.reveal` would (`rules`): a deny refuses it, and so does an ask, since a job has no
//   one to ask (`RULE_DENIED {reason: noAskChannel}`); either way nothing is sent.
// Nothing of a toast or reveal returns to the job but `{}`.
import { actsForAgent, type FinError, ruleOf } from "@finisher/contracts";
import type { JobRights, Pane, StatusItem, UiNotify, UiReveal, UiStateSet } from "@finisher/core-types";
import { pluginUiState } from "@finisher/fin-node";
import { Effect } from "effect";
import type { Outcome, PolicyInput } from "../../chain/policy.ts";
import type { ChainProjects } from "../../chain/resolve.ts";
import { finError, toFinError } from "../../errors.ts";
import { type CallCtx, projectOfJob } from "../../jobs/kinds.ts";
import { UI_KIND } from "../../jobs/kinds/plugin.ui.ts";
import { authorityKey } from "../host/authority.ts";
import type { UiJobHost } from "./documents.ts";
import type { InstalledFull } from "../tables.ts";
import type { UiBudgets } from "./budget.ts";
import { rateLimited, type UiNotices } from "./notices.ts";
import { type StateAt, surfaceDigest, type UiStates, viewerKey } from "./state.ts";
import type { UiHub } from "./subscribe.ts";

/** The UI host methods. */
export type UiMethod = "ui.state.set" | "ui.notify" | "ui.reveal";

export interface UiHostCalls {
  /** `method` for the job of `ctx` (`narrowed`: its rights narrowed by the live invoker; `branch`: its checked branch; `at`: where it reads, if anywhere). */
  act(ctx: CallCtx, narrowed: JobRights, method: UiMethod, params: Record<string, unknown>, branch: string | undefined, at?: StateAt): Effect.Effect<unknown, FinError>;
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
  /** Whether the project offers the plugin (8I Task 11a); absent, every plugin is offered. */
  readonly offer?: (projectId: string, pluginId: string) => Effect.Effect<void, FinError>;
  /** The command rules (`agent/command-rules.ts`) and the projects they read; absent, no rule applies. */
  readonly rules?: { readonly check: (input: PolicyInput) => Effect.Effect<Outcome | undefined, FinError>; readonly projects: ChainProjects };
}

/** `<id>@<version>` split; `undefined` for any other shape. */
function pluginOf(via: string | undefined): { readonly id: string; readonly version: string } | undefined {
  if (via === undefined) return undefined;
  const at = via.lastIndexOf("@");
  return at <= 0 || at === via.length - 1 ? undefined : { id: via.slice(0, at), version: via.slice(at + 1) };
}

const invalidState = (plugin: string, surface: string, problems: ReadonlyArray<{ readonly path: string; readonly reason: string; readonly message: string }>): FinError =>
  finError("UI_STATE_INVALID", `${plugin}'s surface ${surface} was set a state its schema does not allow`, { plugin, surface, problems: [...problems] });

type JobPlugin = { readonly id: string; readonly version: string };

export function makeUiHostCalls(d: UiHostCallsDeps): UiHostCalls {
  /** The job's plugin version, while it is still the installed, enabled and active one. */
  const current = (plugin: JobPlugin): Effect.Effect<InstalledFull, FinError> => {
    const row = d.installed(plugin.id);
    if (row === undefined || !row.enabled || row.state !== "active" || row.version !== plugin.version) return Effect.fail(finError("PLUGIN_NOT_FOUND", `${plugin.id}@${plugin.version} is not installed and enabled`, { plugin: plugin.id }));
    return Effect.succeed(row);
  };

  /** The job's plugin version's surface with a state. */
  const stateSurface = (plugin: JobPlugin, surface: string): Effect.Effect<{ readonly row: InstalledFull; readonly surface: Pick<Pane | StatusItem, "id" | "state" | "dependsOn"> }, FinError> =>
    Effect.gen(function* () {
      const row = yield* current(plugin);
      const ui = yield* d.uiOf(row);
      const s = [...(ui?.surfaces?.statusItems ?? []), ...(ui?.surfaces?.panes ?? [])].find((x) => x.id === surface);
      if (s === undefined || s.state == null) return yield* Effect.fail(finError("UI_SURFACE_UNKNOWN", `${plugin.id} has no surface ${surface} with a state`, { plugin: plugin.id, surface }));
      return { row, surface: s };
    });

  const stateSet = (ctx: CallCtx, plugin: JobPlugin, project: string, branch: string, p: UiStateSet, at: StateAt | undefined): Effect.Effect<Record<string, never>, FinError> =>
    Effect.gen(function* () {
      // A render job sets the state of the surface it renders, never another's.
      const job = ctx.job.kind === UI_KIND ? (ctx.host as Partial<UiJobHost> | undefined)?.ui : undefined;
      const rendering = job?.surface;
      if (ctx.job.kind === UI_KIND && rendering !== p.surface) return yield* Effect.fail(finError("INVALID_REQUEST", "a surface's render may set its own surface's state only", { method: "ui.state.set", reason: "otherSurface" }));
      const { row, surface } = yield* stateSurface(plugin, p.surface);
      if (d.offer !== undefined) yield* d.offer(project, row.id);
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
      // A render's own state, put before it read: made at the head its ask was given (8K Task 10).
      d.states.put(viewerKey({ plugin: row.id, version: row.version, surface: surface.id, schema: surfaceDigest(surface), authority, project, branch: branchId }), state, at ?? job?.at);
      d.hub.state(project, branchId, (viewer) => d.authorityOf(viewer, row.id) === authority, { kind: "stateChanged", plugin: row.id, surface: surface.id, projectId: project, branch: branchId, documentJson: JSON.stringify(state) });
      return {};
    });

  return {
    act: (ctx, narrowed, method, params, branch, at) =>
      Effect.gen(function* () {
        const plugin = pluginOf(ctx.via?.plugin);
        const project = projectOfJob(ctx.job);
        if (plugin === undefined || ctx.rights === undefined) return yield* Effect.fail(finError("PLUGIN_PROTOCOL", "host calls come from a plugin job's worker", { method, reason: "notPluginJob" }));
        if (project === undefined || branch === undefined) return yield* Effect.fail(finError("INVALID_REQUEST", `${method} needs a job of a project and branch`, { method, reason: "noProject" }));
        if (method === "ui.state.set") return yield* stateSet(ctx, plugin, project, branch, params as unknown as UiStateSet, at);
        // A render answers its viewer alone.
        if (ctx.job.kind === UI_KIND) return yield* Effect.fail(finError("INVALID_REQUEST", `a surface's render may not call ${method}`, { method, reason: "surfaceJob" }));
        yield* current(plugin);
        const caller = { rights: narrowed, owner: ctx.owner };
        if (method === "ui.notify") return yield* d.notices.notify(caller, { projectId: project, plugin: plugin.id, toast: (params as unknown as UiNotify).toast });
        const r = params as unknown as UiReveal;
        const reveal = { projectId: project, branch, plugin: plugin.id, surface: r.surface, args: r.args };
        const undo = yield* ruled(ctx, narrowed, reveal);
        const sent = d.notices.reveal(caller, { ...reveal, method });
        return yield* undo === undefined ? sent : Effect.tapError(sent, () => undo);
      }),
  };

  /**
   * The command rules on a reveal by a job an agent owns, as `plugin.ui.reveal`'s; what an allow
   * took to give back if the reveal goes no further.
   */
  function ruled(ctx: CallCtx, narrowed: JobRights, reveal: { readonly projectId: string; readonly branch: string; readonly plugin: string; readonly surface: string; readonly args: UiReveal["args"] }): Effect.Effect<Effect.Effect<void> | undefined, FinError> {
    const owner = ctx.owner;
    if (d.rules === undefined || !actsForAgent(owner)) return Effect.succeed(undefined);
    const tag = "plugin.ui.reveal";
    const input: PolicyInput = {
      tag,
      rule: ruleOf(tag),
      principal: { kind: owner.kind, id: owner.id, scopes: [...narrowed.scopes], projects: narrowed.projects === "all" ? "*" : [...narrowed.projects], branches: "*", human: false },
      payload: reveal,
      projects: d.rules.projects,
      projectIds: [reveal.projectId],
    };
    return Effect.flatMap(d.rules.check(input), (o) => {
      if (o === undefined) return Effect.succeed(undefined);
      if ("deny" in o) return Effect.fail(o.deny);
      if ("ask" in o) {
        const a = o.ask;
        const command = a.command ?? `plugin:${reveal.plugin}/reveal:${reveal.surface}`;
        return Effect.fail(finError("RULE_DENIED", `${command} asks a person first, and a plugin job has no one to ask: nothing was revealed`, { command, ...(a.rule === undefined ? {} : { rule: a.rule }), ...(a.layer === undefined ? {} : { layer: a.layer }), reason: "noAskChannel" }, "Reveal it from a session that can ask, or a person changes the rule."));
      }
      return Effect.succeed(o.undo);
    });
  }
}
