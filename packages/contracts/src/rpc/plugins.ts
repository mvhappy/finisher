// The plugins feature (#230): registries, plugins, their lifecycle and commands (sub-project 8A
// Tasks 9a and 9b, 8B Task 9), their rules and their streams (none). Payloads are in `plugins.ts`
// and the `plugin-*.ts` files.
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { PluginCommandRunPayload, PluginCommandRunSuccess, PluginCommandsPayload, PluginCommandsSuccess } from "../plugin-commands.ts";
import { PluginContentGetPayload, PluginContentGetSuccess } from "../plugin-content.ts";
import { PluginAgentsSetPayload, PluginDiscardPayload, PluginDiscardSuccess, PluginEnablePayload, PluginInstallPayload, PluginInstallSuccess, PluginPlanPayload, PluginPlanSuccess, PluginRemovePayload, PluginRemoveSuccess, PluginStatePayload, PluginStateSuccess, PluginSuggestPayload, PluginSuggestSuccess } from "../plugin-lifecycle.ts";
import { PluginProjectListPayload, PluginProjectListSuccess, PluginProjectSetPayload, PluginProjectSetSuccess } from "../plugin-project.ts";
import { PluginInfoPayload, PluginInfoSuccess, PluginListPayload, PluginListSuccess, PluginSearchPayload, PluginSearchSuccess, RegistryAddPayload, RegistryForgetPayload, RegistryIdPayload, RegistryListSuccess, RegistryRefreshPayload, RegistryRefreshSuccess, RegistryRemovePayload, RegistryStatusSuccess } from "../plugins.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  // Plugins and registries (sub-project 8A Tasks 9a and 9b): the registries and what they
  // offer, then plans, approvals and the lifecycle.
  Rpc.make("registry.list", { payload: Schema.Struct({}), success: RegistryListSuccess, error: FinError }),
  Rpc.make("registry.status", { payload: RegistryIdPayload, success: RegistryStatusSuccess, error: FinError }),
  Rpc.make("registry.add", { payload: RegistryAddPayload, success: RegistryStatusSuccess, error: FinError }),
  Rpc.make("registry.remove", { payload: RegistryRemovePayload, success: Schema.Struct({ removed: Schema.Boolean }), error: FinError }),
  Rpc.make("registry.forget", { payload: RegistryForgetPayload, success: Schema.Struct({ forgotten: Schema.Boolean }), error: FinError }),
  Rpc.make("registry.refresh", { payload: RegistryRefreshPayload, success: RegistryRefreshSuccess, error: FinError }),
  Rpc.make("plugin.list", { payload: PluginListPayload, success: PluginListSuccess, error: FinError }),
  Rpc.make("plugin.search", { payload: PluginSearchPayload, success: PluginSearchSuccess, error: FinError }),
  Rpc.make("plugin.info", { payload: PluginInfoPayload, success: PluginInfoSuccess, error: FinError }),
  Rpc.make("plugin.content.get", { payload: PluginContentGetPayload, success: PluginContentGetSuccess, error: FinError }),
  Rpc.make("plugin.plan", { payload: PluginPlanPayload, success: PluginPlanSuccess, error: FinError }),
  Rpc.make("plugin.discard", { payload: PluginDiscardPayload, success: PluginDiscardSuccess, error: FinError }),
  Rpc.make("plugin.install", { payload: PluginInstallPayload, success: PluginInstallSuccess, error: FinError }),
  Rpc.make("plugin.remove", { payload: PluginRemovePayload, success: PluginRemoveSuccess, error: FinError }),
  Rpc.make("plugin.enable", { payload: PluginEnablePayload, success: PluginStateSuccess, error: FinError }),
  Rpc.make("plugin.disable", { payload: PluginStatePayload, success: PluginStateSuccess, error: FinError }),
  Rpc.make("plugin.agents.set", { payload: PluginAgentsSetPayload, success: PluginStateSuccess, error: FinError }),
  Rpc.make("plugin.suggest", { payload: PluginSuggestPayload, success: PluginSuggestSuccess, error: FinError }),
  // Plugin commands (8B Task 9): the list and a run, committed under the invoker with `Tx.via`.
  Rpc.make("plugin.commands", { payload: PluginCommandsPayload, success: PluginCommandsSuccess, error: FinError }),
  Rpc.make("plugin.command.run", { payload: PluginCommandRunPayload, success: PluginCommandRunSuccess, error: FinError }),
  // Per-project enablement (8I Task 11a): a person's own switch per project, and why each plugin is offered or not.
  Rpc.make("plugin.project.set", { payload: PluginProjectSetPayload, success: PluginProjectSetSuccess, error: FinError }),
  Rpc.make("plugin.project.list", { payload: PluginProjectListPayload, success: PluginProjectListSuccess, error: FinError }),
] as const;

const PROJECT: ReadonlyArray<ResolverName> = ["project"];
// A closed project is served from what is indexed, never reopened; its folder is captured (`projectDirs`).
const PROJECT_REACH: ReadonlyArray<ResolverName> = ["projectReach"];

export const RULES: RulesFor<typeof RPCS> = {
  // Plugins and registries (sub-project 8A Decision 29). Reads and refreshes are open to any
  // principal with `plugin.read` (a refresh by a non-human installs nothing); the registries
  // themselves are the owner's (`plugin.admin` is human-only).
  "registry.list": { scopes: ["plugin.read"] },
  "registry.status": { scopes: ["plugin.read"] },
  "registry.add": { scopes: ["plugin.admin"], resolve: ["registryPaths"] },
  "registry.remove": { scopes: ["plugin.admin"] },
  "registry.forget": { scopes: ["plugin.admin"] },
  "registry.refresh": { scopes: ["plugin.read"] },
  "plugin.list": { scopes: ["plugin.read"] },
  "plugin.search": { scopes: ["plugin.read"] },
  "plugin.info": { scopes: ["plugin.read"] },
  // With `projectId` (8I Task 11a), that project's offer: in reach, its folder captured.
  "plugin.content.get": { scopes: ["plugin.read"], resolve: PROJECT_REACH },
  // The lifecycle (9b): anyone with `plugin.read` may plan (nothing runs, and only a person's
  // plan installs); a downgrade is a person's choice. Installing, updating and removing are the
  // owner's (`plugin.install`), enabling and disabling too (`plugin.admin`). A suggestion is
  // about a project the caller reads.
  "plugin.plan": { scopes: ["plugin.read"], escalate: (p) => (p.allowDowngrade === true ? ["plugin.install"] : []) },
  // Giving up a plan is its maker's (the handler checks who made it); nothing else changes.
  "plugin.discard": { scopes: ["plugin.read"] },
  "plugin.install": { scopes: ["plugin.install"] },
  "plugin.remove": { scopes: ["plugin.install"] },
  "plugin.enable": { scopes: ["plugin.admin"] },
  "plugin.disable": { scopes: ["plugin.admin"] },
  // "Agents may call this plugin unasked" is the owner's (8J Task 2), as enabling is.
  "plugin.agents.set": { scopes: ["plugin.admin"] },
  "plugin.suggest": { scopes: ["plugin.suggest", "project.read"], resolve: PROJECT },
  // Plugin commands (8B Task 9): a run reads the project, and a command that writes needs
  // `project.write` too. Its commit goes through `tx.commit`'s own rule as the live invoker
  // (branch limits, author, guard), so the run itself names no `writes`. Listing is what the
  // caller can run, filtered to it, so it needs what a run needs, `project.read` (Task 10:
  // agent sessions hold no `plugin.read`, and `fin @<id> <command>` maps its line by the list).
  // With `projectId` (8I Task 11a) the list is that project's offer: the project must be in
  // reach, and its folder is captured for the project file's `disable`.
  "plugin.commands": { scopes: ["project.read"], resolve: PROJECT_REACH },
  "plugin.command.run": { branchDefault: "main", scopes: ["project.read"], resolve: ["project", "branch", "pluginCommand"], escalate: (_, facts) => (facts.commandWrites === true ? ["project.write"] : []) },
  // Per-project enablement (8I Task 11a, fc §4.6, §4.8): a person's switch is the owner's
  // (`plugin.admin`, human-only, confirmed with the challenge code); reading why is `plugin.read`.
  // Both name a project in reach; its folder is captured for the project file.
  "plugin.project.set": { scopes: ["plugin.admin"], resolve: PROJECT_REACH },
  "plugin.project.list": { scopes: ["plugin.read"], resolve: PROJECT_REACH },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
