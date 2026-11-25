// The host's record of plugin command names (#550, arch D54 for `plugin:` names; migration
// plugins 0008): the only module that touches `plugin_command_names`.
//
// - **Written with the `plugins` row.** An install, update or downgrade records the placed
//   version's commands in the same `control.db` transaction as its row (`lifecycle.ts`): each
//   command's name and aliases join one set (the set any of them is in already, sets merged when
//   they span several; a new one otherwise), spellings are never removed, then `live` is cleared
//   and set again from the installed manifest's current names and live aliases (`command`, the
//   name each stood for, is kept when it stops being live: a retired spelling names its command).
//   A deny or ask
//   through a spelling a later version dropped (or an earlier one, after a downgrade) holds.
// - **Kept on uninstall** (owner question (e) on #550, the recommended answer): the rows stay,
//   none of them live, so uninstalling and installing again cannot shed a deny.
// - **Developer plugins are not recorded**: their manifest changes at will. Their sets are their
//   manifest's own (`useDev`), in memory for the run.
// - **Plugins installed before the table** are recorded at start (`recordInstalled`), as are any an
//   older build changed since: recording is idempotent.
//
// `pluginNames` answers the agent runtime's naming (`command-of.ts` `PluginNames`): a spelling's
// set, each spelling with the current name it stands for when the installed version runs it.
import type { DatabaseSync, StatementSync } from "node:sqlite";
import type { CommandContribution } from "@finisher/core-types";
import type { PluginNames, PluginSpelling } from "../agent/command-of.ts";
import type { ControlStore } from "../control/db.ts";
import { commandName, parseCommandName } from "./host/commands.ts";

/** What a manifest says of one command's names. */
export type ManifestCommand = Pick<CommandContribution, "name" | "aliases">;

/**
 * One spelling of a set, bare (`tidy`): `command` the current name it runs as, when it runs;
 * `last` the current name it stood for when a manifest last named it (a retired alias's command).
 */
export interface SetSpelling {
  readonly spelling: string;
  readonly command?: string;
  readonly last: string;
}

interface Row {
  spelling: string;
  setId: number;
  live: number;
  command: string;
}

/** The sets of `commands` alone (a developer plugin's): one per command, none merged. */
function manifestSets(commands: ReadonlyArray<ManifestCommand>): SetSpelling[][] {
  return commands.map((c) => [
    { spelling: c.name, command: c.name, last: c.name },
    ...(c.aliases ?? []).map((a) => (a.state === "live" ? { spelling: a.name, command: c.name, last: c.name } : { spelling: a.name, last: c.name })),
  ]);
}

export class PluginCommandNames {
  readonly #db: DatabaseSync;
  #s: Record<string, StatementSync> | null | undefined;
  readonly #dev = new Map<string, SetSpelling[][]>();

  constructor(db: DatabaseSync) {
    this.#db = db;
  }

  /** The statements, prepared once; `null` when the table does not exist (a store without the plugins chain). */
  #st(): Record<string, StatementSync> | null {
    if (this.#s !== undefined) return this.#s;
    const exists = this.#db.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'plugin_command_names'").get();
    if (exists === undefined) return null; // not cached: the chain may be migrated later
    const p = (sql: string) => this.#db.prepare(sql);
    this.#s = {
      setOf: p("SELECT setId FROM plugin_command_names WHERE pluginId = ? AND spelling = ?"),
      inSet: p("SELECT spelling, setId, live, command FROM plugin_command_names WHERE pluginId = ? AND setId = ? ORDER BY spelling"),
      all: p("SELECT spelling, setId, live, command FROM plugin_command_names WHERE pluginId = ? ORDER BY setId, spelling"),
      next: p("SELECT COALESCE(MAX(setId), 0) + 1 AS n FROM plugin_command_names WHERE pluginId = ?"),
      merge: p("UPDATE plugin_command_names SET setId = ? WHERE pluginId = ? AND setId = ?"),
      add: p("INSERT INTO plugin_command_names (pluginId, spelling, setId, live, command) VALUES (?, ?, ?, 0, ?)"),
      clear: p("UPDATE plugin_command_names SET live = 0 WHERE pluginId = ?"),
      mark: p("UPDATE plugin_command_names SET live = ?, command = ? WHERE pluginId = ? AND spelling = ?"),
      plugins: p("SELECT DISTINCT pluginId FROM plugin_command_names WHERE live = 1"),
    };
    return this.#s;
  }

  #need(): Record<string, StatementSync> {
    const s = this.#st();
    if (s === null) throw new Error("plugin_command_names does not exist: the plugins chain is not migrated");
    return s;
  }

  /**
   * Records `pluginId`'s installed version's `commands` (module docs). Run it inside the
   * transaction that writes the plugin's row.
   */
  record(pluginId: string, commands: ReadonlyArray<ManifestCommand>): void {
    const s = this.#need();
    for (const c of commands) {
      const spellings = [c.name, ...(c.aliases ?? []).map((a) => a.name)];
      const sets = [...new Set(spellings.flatMap((n) => {
        const r = s.setOf!.get(pluginId, n) as { setId: number } | undefined;
        return r === undefined ? [] : [r.setId];
      }))].sort((a, b) => a - b);
      const target = sets[0] ?? (s.next!.get(pluginId) as { n: number }).n;
      for (const other of sets.slice(1)) s.merge!.run(target, pluginId, other);
      for (const n of spellings) if (s.setOf!.get(pluginId, n) === undefined) s.add!.run(pluginId, n, target, c.name);
    }
    s.clear!.run(pluginId);
    for (const c of commands) {
      s.mark!.run(1, c.name, pluginId, c.name);
      for (const a of c.aliases ?? []) s.mark!.run(a.state === "live" ? 1 : 0, c.name, pluginId, a.name);
    }
  }

  /**
   * At start: no spelling of a plugin outside `installed` runs (an uninstall an older build made
   * left its rows live). Answers the plugin ids cleared.
   */
  clearExcept(installed: ReadonlySet<string>): string[] {
    const s = this.#st();
    if (s === null) return [];
    const stale = (s.plugins!.all() as Array<{ pluginId: string }>).map((r) => r.pluginId).filter((id) => !installed.has(id));
    for (const id of stale) s.clear!.run(id);
    return stale;
  }

  /** No version of `pluginId` is installed any more: its spellings stay, none of them live. */
  uninstalled(pluginId: string): void {
    this.#st()?.clear!.run(pluginId);
  }

  /** The developer plugin `pluginId` of this run names its commands by `commands` (none recorded). */
  useDev(pluginId: string, commands: ReadonlyArray<ManifestCommand>): void {
    this.#dev.set(pluginId, manifestSets(commands));
  }

  dropDev(pluginId: string): void {
    this.#dev.delete(pluginId);
  }

  /** The set `spelling` (bare) of `pluginId` is in, sorted by spelling; none when it was never named. */
  setOf(pluginId: string, spelling: string): SetSpelling[] | undefined {
    const dev = this.#dev.get(pluginId);
    if (dev !== undefined) return dev.find((set) => set.some((x) => x.spelling === spelling));
    const s = this.#st();
    const r = s?.setOf!.get(pluginId, spelling) as { setId: number } | undefined;
    if (s === null || s === undefined || r === undefined) return undefined;
    return (s.inSet!.all(pluginId, r.setId) as unknown as Row[]).map(toSpelling);
  }

  /** Every recorded spelling of `pluginId`, by set then spelling (tests, diagnostics). */
  all(pluginId: string): Array<SetSpelling & { readonly setId: number }> {
    const s = this.#st();
    if (s === null) return [];
    return (s.all!.all(pluginId) as unknown as Row[]).map((r) => ({ ...toSpelling(r), setId: r.setId }));
  }

  /** The spellings the installed version of `pluginId` runs (its current names and live aliases), sorted. */
  running(pluginId: string): string[] {
    return this.all(pluginId)
      .filter((r) => r.command !== undefined)
      .map((r) => r.spelling)
      .sort();
  }
}

function toSpelling(r: Row): SetSpelling {
  return r.live === 1 ? { spelling: r.spelling, command: r.command, last: r.command } : { spelling: r.spelling, last: r.command };
}

const BY_STORE = new WeakMap<ControlStore, PluginCommandNames>();

/** The one record of `store` (the lifecycle, developer mode and the agent runtime share it). */
export function commandNamesOf(store: ControlStore): PluginCommandNames {
  let n = BY_STORE.get(store);
  if (n === undefined) BY_STORE.set(store, (n = new PluginCommandNames(store.db)));
  return n;
}

/** The record as the naming reads it: full `plugin:<id>/<command>` spellings. */
export function pluginNames(names: PluginCommandNames): PluginNames {
  return {
    setOf: (spelling) => {
      const parsed = parseCommandName(spelling);
      if (parsed === undefined) return undefined;
      return names.setOf(parsed.id, parsed.command)?.map(
        (x): PluginSpelling => ({ spelling: commandName(parsed.id, x.spelling), ...(x.command === undefined ? {} : { command: commandName(parsed.id, x.command) }), last: commandName(parsed.id, x.last) }),
      );
    },
  };
}
