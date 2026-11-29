// `where.pluginHolds` (8J Task 4, Decision 6; plugins-first-class §6.3 M5): what the server
// resolves of the plugin a call would run, from the call's own per-plugin name (`commandsOf`
// names every call that runs plugin code `plugin:<id>/…` first: `default-rules.ts`). Three cases:
// - **runs no plugin code**: no `plugin:` name; the condition never holds;
// - **resolved**: the plugin's row; the condition holds when its grants include a listed
//   permission and its "agents may call this plugin unasked" record is not set;
// - **unresolvable**: `plugin:?/…` (an analyzer no enabled plugin has), a plugin with no row, a
//   row that cannot be read, or no records at all; the condition holds (fail closed).
// `plugin:?/…` names are never remembered (`remember-scopes.ts` `neverRemembered`): no allow is
// written for one, and none lifts one (`rules.ts`).
import type { RuleWhere } from "@finisher/contracts";

/** The spelling prefix of a call whose plugin cannot be resolved. */
export const UNRESOLVED_PLUGIN = "plugin:?/";

/** A plugin as the egress rule reads it: its granted permissions' names and the person's tick. */
export interface PluginRecord {
  readonly perms: readonly string[];
  readonly unasked: boolean;
}

/** The plugins' records (`plugins/agent-access.ts` `pluginRecordsOf`): none for an id with no row. */
export interface PluginRecords {
  of(pluginId: string): PluginRecord | undefined;
}

export type PluginReach = { readonly kind: "none" } | { readonly kind: "unresolvable" } | { readonly kind: "plugin"; readonly id: string; readonly record: PluginRecord };

const NONE: PluginReach = { kind: "none" };
const UNRESOLVABLE: PluginReach = { kind: "unresolvable" };

/** `@scope/name` of `plugin:@scope/name/<rest>`; undefined for any other shape. */
const PLUGIN_ID = /^plugin:(@[a-z0-9][a-z0-9-]*\/[a-z0-9][a-z0-9-]*)\/./;

/** The plugin a call named `names` would run (module docs): the first `plugin:` name decides. */
export function pluginReachOf(names: readonly string[], records: PluginRecords | undefined): PluginReach {
  const name = names.find((n) => n.startsWith("plugin:"));
  if (name === undefined) return NONE;
  const id = PLUGIN_ID.exec(name)?.[1];
  if (id === undefined || records === undefined) return UNRESOLVABLE;
  try {
    const record = records.of(id);
    return record === undefined ? UNRESOLVABLE : { kind: "plugin", id, record };
  } catch {
    return UNRESOLVABLE;
  }
}

/** Whether `where.pluginHolds` holds for `reach` (absent: not resolved, so the call runs no plugin code). */
export function pluginHoldsHolds(listed: RuleWhere["pluginHolds"], reach: PluginReach | undefined): boolean {
  if (listed === undefined) return true;
  if (reach === undefined || reach.kind === "none") return false;
  if (reach.kind === "unresolvable") return true;
  return !reach.record.unasked && listed.some((p) => reach.record.perms.includes(p));
}
