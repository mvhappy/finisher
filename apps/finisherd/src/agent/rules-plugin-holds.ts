// `where.pluginHolds` (8J Task 4, Decision 6; plugins-first-class §6.3 M5): what the server
// resolves of the plugin a call would run, from the call's own per-plugin name (`commandsOf`
// names every call that runs plugin code `plugin:<id>/…` first: `default-rules.ts`). Three cases:
// - **runs no plugin code**: no `plugin:` name; the condition never holds;
// - **resolved**: the plugin's row; the condition holds when its grants include a listed
//   permission. The "agents may call this plugin unasked" tick exempts the plugin from
//   `default.plugin-egress` alone (`tickExempts`): every other rule with `pluginHolds`, a managed
//   or a person's own, matches a ticked plugin by its holdings;
// - **unresolvable**: `plugin:?/…` (an analyzer no enabled plugin has), a plugin with no row, a
//   row that cannot be read (a grant entry without its `perm` included), or no records at all;
//   the condition holds (fail closed).
// `plugin:?/…` names are never remembered (`remember-scopes.ts` `neverRemembered`): no allow is
// written for one, and none lifts one (`rules.ts`). A call may name several plugins: each
// per-plugin name is resolved on its own (`pluginReachesOf`), and each name's rules read its own
// plugin. The plugin host's commit of a
// command run it already authorized resolves its plugin as any call: only `default.plugin-egress`
// is left out for it (`command-rules.ts`), never another rule's `pluginHolds`.
import type { RuleWhere } from "@finisher/contracts";

/** The spelling prefix of a call whose plugin cannot be resolved. */
export const UNRESOLVED_PLUGIN = "plugin:?/";

/** A plugin as the egress rule reads it: its version, granted permissions and the person's tick. */
export interface PluginRecord {
  readonly version: string;
  /** The granted permissions' names. */
  readonly perms: readonly string[];
  readonly unasked: boolean;
  /** The tick's epoch (plugins 0013): renewed on every change of `unasked`; what a remembered egress lift is bound to. Absent: none can be. */
  readonly tick?: string;
  /** `grantsDigest` of its grants (`egress-authorization.ts`). */
  readonly grants: string;
  /** `egressTokens` of its grants: what a remembered lift of it is bound to. */
  readonly egress: readonly string[];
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
  return name === undefined ? NONE : reachOfName(name, records);
}

/** Each per-plugin name of a call and the plugin it stands for (module docs). */
export function pluginReachesOf(names: readonly string[], records: PluginRecords | undefined): ReadonlyMap<string, PluginReach> {
  return new Map(names.filter((n) => n.startsWith("plugin:")).map((n) => [n, reachOfName(n, records)]));
}

/** The plugin id a per-plugin name names, else undefined. */
export const pluginIdOf = (name: string): string | undefined => PLUGIN_ID.exec(name)?.[1];

function reachOfName(name: string, records: PluginRecords | undefined): PluginReach {
  const id = PLUGIN_ID.exec(name)?.[1];
  if (id === undefined || records === undefined) return UNRESOLVABLE;
  try {
    const record = records.of(id);
    return record === undefined ? UNRESOLVABLE : { kind: "plugin", id, record };
  } catch {
    return UNRESOLVABLE;
  }
}

/**
 * Whether `where.pluginHolds` holds for `reach` (absent: not resolved, so the call runs no plugin
 * code). `tickExempts`: the rule is `default.plugin-egress`, the one rule the tick lifts.
 */
export function pluginHoldsHolds(listed: RuleWhere["pluginHolds"], reach: PluginReach | undefined, tickExempts: boolean): boolean {
  if (listed === undefined) return true;
  if (reach === undefined || reach.kind === "none") return false;
  if (reach.kind === "unresolvable") return true;
  return !(tickExempts && reach.record.unasked) && listed.some((p) => reach.record.perms.includes(p));
}
