// The server's `default` rule layer (8J Task 4, Decision 6; plugins-first-class §3.2 "The server's
// default rules stop living in role files", §6.3 M5): compiled-in data, last in the tie-break
// order (`rules.ts` `LAYER_ORDER`), applied to every `agent` principal whether or not it has a
// session (`rule-layers.ts`), so a pack role, a person's own role and a hook's or a triggered
// workflow's session-less credential all meet it. A role file can neither drop nor redefine it: a
// role rule id starting `default.` is `ROLE_INVALID {reason: reservedId}` (`roles.ts`).
//
// - `default.plugin-install`: an agent never installs a plugin.
// - `default.render-long-draft`: a draft session's render of more than 10 minutes asks.
// - `default.plugin-egress` (M5; owner, §14.0 answer 10): an agent's call that runs the code of a
//   plugin holding `net` or `secrets` asks, unless the person ticked "agents may call this plugin
//   unasked" for it (`plugins/agent-access.ts`; bundled plugins come pre-ticked). Its pattern names
//   plugins only (`plugin:**`), never an RPC, so a remembered allow lifts it for one plugin: the
//   calls that run plugin code (`PLUGIN_RUNNING_CALLS`) are each named per plugin first by
//   `commandsOf` (`command-of.ts`), and `where.pluginHolds` is resolved from that name
//   (`rules-plugin-holds.ts`). `test/agent-rules-plugin-egress.test.ts` fails when a new site
//   submits a `via.plugin` job without its call here.
import type { Rule } from "@finisher/contracts";

/** The prefix of every default rule's id, which no role file may use. */
export const DEFAULT_RULE_PREFIX = "default.";

const rule = (r: Omit<Rule, "layer" | "source" | "createdAt">): Rule => ({ ...r, layer: "default", source: "default", createdAt: 0 });

export const DEFAULT_RULES: readonly Rule[] = [
  rule({ id: "default.plugin-install", effect: "deny", command: "plugin.install" }),
  rule({ id: "default.render-long-draft", effect: "ask", command: "render", where: { minutesOver: 10, mode: "draft" } }),
  rule({ id: "default.plugin-egress", effect: "ask", command: "plugin:**", where: { pluginHolds: ["net", "secrets"] } }),
];

/**
 * The agent calls that run a plugin's code, each named per plugin by `commandsOf`:
 * `plugin.command.run` (`plugin:<id>/<cmd>`), the host's `tx.commit` of a command run (the same
 * name, from the host's `via`), and `analysis.run` / `analysis.runLibrary`
 * (`plugin:<id>/analyze:<analyzer>`, the analyzer's plugin), and `library.set` naming `stages`
 * (`plugin:<id>/stage:<analyzer>:lib:<library>`, each plugin stage it runs: the pump submits their
 * jobs as `system`, so the ask is at the call that activates them).
 */
export const PLUGIN_RUNNING_CALLS: ReadonlySet<string> = new Set(["plugin.command.run", "tx.commit", "analysis.run", "analysis.runLibrary", "library.set"]);
