// What a project offers, applied to each surface (8I Task 11a; plugins-first-class §4.6): the
// command list (`plugin.commands {projectId}`), a content read (`plugin.content.get {projectId}`)
// and the analyzers a project's analysis chooses from. Pure: the offer is asked of
// `customise/offered.ts` by the caller. Hooks have no filter here, by design: a profile or a
// project file never stops a hook (a person's own per-project off and `managed` do:
// `customise/hook-stops.ts`, Task 11b).
import type { FinError } from "@finisher/contracts";
import type { PluginCommandInfo, PluginCommandList } from "@finisher/core-types";
import { Effect } from "effect";
import type { AnalyzerRow } from "../analysis/choose.ts";

/** Whether a plugin (`@pub/name`) is offered in the project asked about. */
export type Offered = (pluginId: string) => boolean;

/** A plugin id without its version (`@pub/name@1.0.0` → `@pub/name`). */
export const bareId = (plugin: string): string => {
  const at = plugin.lastIndexOf("@");
  return at > 0 ? plugin.slice(0, at) : plugin;
};

/** The commands of offered plugins, with the digest of that list (`digest`: the registry's hash of a command list). */
export function offeredCommands(list: PluginCommandList, offered: Offered, digest: (commands: ReadonlyArray<PluginCommandInfo>) => string): PluginCommandList {
  const commands = list.commands.filter((c) => offered(bareId(c.plugin)));
  return commands.length === list.commands.length ? list : { digest: digest(commands), commands };
}

/** The analyzers of offered plugins. */
export function offeredAnalyzers(rows: ReadonlyArray<AnalyzerRow>, offered: Offered): ReadonlyArray<AnalyzerRow> {
  return rows.filter((r) => offered(r.plugin.id));
}

/** The contribution kind (`managed`'s `forbid.kinds`) a content read serves. */
const CONTENT_KINDS: Readonly<Record<string, string>> = { captionStyle: "captionStyles", formatTemplate: "formatTemplates" };

/**
 * A content read first asks whether the pack is offered (`check` fails
 * `PLUGIN_NOT_ENABLED_FOR_PROJECT`): in the project it names, else on the server (`managed`
 * alone, Task 11b); with the contribution kind it serves (Task 11c: a forbidden kind is served
 * from no pack).
 */
export function offeredContent<R extends { readonly id: string; readonly projectId?: string | undefined; readonly kind?: string }, A>(
  get: (req: R) => Effect.Effect<A, FinError>,
  check: (projectId: string | undefined, pluginId: string, kind?: string) => Effect.Effect<void, FinError>,
): (req: R) => Effect.Effect<A, FinError> {
  return (req) => Effect.andThen(check(req.projectId, req.id, req.kind === undefined ? undefined : CONTENT_KINDS[req.kind]), get(req));
}
