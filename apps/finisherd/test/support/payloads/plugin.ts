// Sample payloads of the `plugin.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const PLUGIN_PAYLOADS: { readonly [T in Extract<FinRpcTag, `plugin.${string}`>]: Record<string, unknown> } = {
  "plugin.list": {},
  "plugin.search": {},
  "plugin.info": { id: "@acme/pack" },
  "plugin.plan": { id: "@acme/pack" },
  "plugin.discard": { planId: "p" + "0".repeat(24) },
  "plugin.install": { planId: "p" + "0".repeat(24), digest: "0".repeat(64) },
  "plugin.remove": { id: "@acme/pack" },
  "plugin.enable": { id: "@acme/pack" },
  "plugin.content.get": { id: "@acme/pack", kind: "captionStyle", name: "bold" },
  "plugin.disable": { id: "@acme/pack" },
  "plugin.agents.set": { id: "@acme/pack", unasked: true },
  "plugin.suggest": { id: "@acme/pack", reason: "captions in the house style", projectId: P },
  "plugin.commands": {},
  "plugin.command.run": { projectId: P, name: "plugin:@acme/tools/trim", args: {} },
  "plugin.file.list": {},
  "plugin.file.run": { projectId: P, name: "plugin:@acme/tools/import-srt", from: "subs.srt", args: {} },
  "plugin.project.set": { projectId: P, id: "@acme/pack", enabled: false },
  "plugin.project.list": { projectId: P },
  "plugin.ui.contributions": { projectId: P },
  "plugin.ui.render": { projectId: P, plugin: "@acme/pack", surface: "takes" },
  "plugin.ui.reveal": { projectId: P, branch: "main", plugin: "@acme/pack", surface: "takes" },
  "plugin.ui.subscribe": { projectId: P, branch: "main" },
  "plugin.ui.subscribe.update": { projectId: P, branch: "main" },
};
