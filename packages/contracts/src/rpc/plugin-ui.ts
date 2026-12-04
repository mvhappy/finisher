// The plugin UI feature (plan 8K Batch B on; first-class spec §5): what a client shows of the
// plugins a project offers. Payloads are in `plugin-ui.ts`.
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { PluginUiContributionsPayload, PluginUiContributionsSuccess, PluginUiRenderPayload, PluginUiRenderSuccess } from "../plugin-ui.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  // 8K Task 7: the UI contributions a project offers, as the connection's client shows them.
  Rpc.make("plugin.ui.contributions", { payload: PluginUiContributionsPayload, success: PluginUiContributionsSuccess, error: FinError }),
  // 8K Task 8: a surface's state document, from a `plugin.ui` render in the plugin's process.
  Rpc.make("plugin.ui.render", { payload: PluginUiRenderPayload, success: PluginUiRenderSuccess, error: FinError }),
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
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
