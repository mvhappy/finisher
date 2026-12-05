// The plugin UI feature (plan 8K Batch B on; first-class spec §5): what a client shows of the
// plugins a project offers. Payloads are in `plugin-ui.ts`.
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { PluginCommandRunSuccess } from "../rpc-results.ts";
import {
  PluginUiActionsPayload,
  PluginUiActionsSuccess,
  PluginUiActPayload,
  PluginUiCardPayload,
  PluginUiCardSuccess,
  PluginUiConfirmPayload,
  PluginUiContributionsPayload,
  PluginUiContributionsSuccess,
  PluginUiEditListPayload,
  PluginUiEditListSuccess,
  PluginUiEditSetPayload,
  PluginUiRenderPayload,
  PluginUiRenderSuccess,
  PluginUiRevealPayload,
  PluginUiRevealSuccess,
  PluginUiStreamItemSuccess,
  PluginUiSubscribePayload,
  PluginUiSubscribeUpdateSuccess,
} from "../plugin-ui.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  // 8K Task 7: the UI contributions a project offers, as the connection's client shows them.
  Rpc.make("plugin.ui.contributions", { payload: PluginUiContributionsPayload, success: PluginUiContributionsSuccess, error: FinError }),
  // 8K Task 8: a surface's state document, from a `plugin.ui` render in the plugin's process.
  Rpc.make("plugin.ui.render", { payload: PluginUiRenderPayload, success: PluginUiRenderSuccess, error: FinError }),
  // 8K Task 9: a plugin's surface revealed to the people viewing a branch.
  Rpc.make("plugin.ui.reveal", { payload: PluginUiRevealPayload, success: PluginUiRevealSuccess, error: FinError }),
  // 8K Task 9: a person's client's toasts, reveals and state changes on the branch it views.
  Rpc.make("plugin.ui.subscribe", { payload: PluginUiSubscribePayload, success: PluginUiStreamItemSuccess, error: FinError, stream: true }),
  Rpc.make("plugin.ui.subscribe.update", { payload: PluginUiSubscribePayload, success: PluginUiSubscribeUpdateSuccess, error: FinError }),
  // 8K Task 10: surface writes. A render's actions carry references; menus, tools and keybindings
  // get theirs from `actions`, a conversation card's from `card`; every write is `act`, and a write
  // the host confirms is the shell's `confirm`. The person's surfaces-edit choice per project.
  Rpc.make("plugin.ui.actions", { payload: PluginUiActionsPayload, success: PluginUiActionsSuccess, error: FinError }),
  Rpc.make("plugin.ui.card", { payload: PluginUiCardPayload, success: PluginUiCardSuccess, error: FinError }),
  Rpc.make("plugin.ui.act", { payload: PluginUiActPayload, success: PluginCommandRunSuccess, error: FinError }),
  Rpc.make("plugin.ui.confirm", { payload: PluginUiConfirmPayload, success: PluginCommandRunSuccess, error: FinError }),
  Rpc.make("plugin.ui.edit.set", { payload: PluginUiEditSetPayload, success: PluginUiEditListSuccess, error: FinError }),
  Rpc.make("plugin.ui.edit.list", { payload: PluginUiEditListPayload, success: PluginUiEditListSuccess, error: FinError }),
] as const;

// A closed project is served from what is indexed, never reopened; its folder is captured (`projectDirs`)
// so the trusted project file's narrowing applies (8I Task 11a, as `plugin.commands`).
const PROJECT_REACH: ReadonlyArray<ResolverName> = ["projectReach"];

export const RULES: RulesFor<typeof RPCS> = {
  // Reading what a project's plugins show is reading the project (fc §5.10); only a person's client
  // reads it: `fin` and agents get no UI surface (U5, D16), which keeps plugin UI text out of models.
  "plugin.ui.contributions": { scopes: ["project.read"], resolve: PROJECT_REACH, only: "people" },
  // A render reads the branch it shows (its host calls read that branch's head), so the project is
  // open and the branch resolved; people only, as the contributions it renders.
  "plugin.ui.render": { branchDefault: "main", scopes: ["project.read"], resolve: ["project", "branch"], only: "people" },
  // Anyone who reads the branch may ask its viewers to look (fc §5.15); an agent's call meets the
  // command rules as `plugin:<id>/reveal:<surface>` (M5, M6) and is a suggestion only.
  "plugin.ui.reveal": { scopes: ["project.read"], resolve: ["project", "branch"] },
  // A person's client watches the branch it views; never `fin` or an agent (U5, D16).
  "plugin.ui.subscribe": { scopes: ["project.read"], resolve: ["project", "branch"], only: "people" },
  "plugin.ui.subscribe.update": { scopes: ["project.read"], resolve: ["project", "branch"], only: "people" },
  // Minting references is rendering (8K Task 10): the branch they act on is resolved, people only.
  "plugin.ui.actions": { branchDefault: "main", scopes: ["project.read"], resolve: ["project", "branch"], only: "people" },
  // `job`'s relation is resolved for the record only: the handler answers another's job without
  // `jobs.read` as an unknown one (`NOT_FOUND`), which an escalation to `jobs.read` would not.
  "plugin.ui.card": { branchDefault: "main", scopes: ["project.read"], resolve: ["project", "branch", "job"], only: "people" },
  // A surface write names no project: the server's record of the reference does (minted for this
  // connection under the render's own rule); the run is the person's own (`plugin.command.run`'s
  // rights) and its commit `tx.commit`'s through the chain, as the person, with that rule
  // (`project.write`, branch limits). People only: `fin` and agents run commands by
  // `plugin.command.run`, never through a surface.
  "plugin.ui.act": { scopes: ["project.read"], only: "people" },
  "plugin.ui.confirm": { scopes: ["project.read"], only: "people" },
  // "Let this plugin's surfaces edit this project" is a person's choice about writing the project
  // (fc §5.4: class A, a control.db record, audited); reading it is reading the project.
  "plugin.ui.edit.set": { scopes: ["project.write"], resolve: PROJECT_REACH, only: "people" },
  "plugin.ui.edit.list": { scopes: ["project.read"], resolve: PROJECT_REACH, only: "people" },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = ["plugin.ui.subscribe"];
