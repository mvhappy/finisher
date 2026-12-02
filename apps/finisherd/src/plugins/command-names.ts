// The host's record of plugin command names (#550, arch D54 for `plugin:` names; migration
// plugins 0008): the only module that touches `plugin_command_names`.
//
// - **Written with the `plugins` row.** An install, update or downgrade records the placed
//   version's commands in the same `control.db` transaction as its row (`lifecycle.ts`): each
//   command's name and aliases join one set (the set any of them is in already; a new one
//   otherwise), spellings are never removed, then `live` is cleared
//   and set again from the installed manifest's current names and live aliases (`command`, the
//   name each stood for, is kept when it stops being live: a retired spelling names its command).
//   A deny or ask
//   through a spelling a later version dropped (or an earlier one, after a downgrade) holds.
// - **Sets never merge or split** (#727, owner decision (b) on #550): a version offering a
//   spelling of one set for another command (two sets in one command, or one set in two) is
//   refused, `PLUGIN_COMMAND_REPOINTED`, at its plan (fin-registry, over `sets`) and again here
//   at its commit, under the lock: the host is the boundary, since a registry or a local file can
//   skip the publish gate. Sets an older build merged stay merged.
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
import { actsForAgent, type Principal } from "@finisher/contracts";
import type { CommandContribution, PluginCommandInfo } from "@finisher/core-types";
import { finError } from "../errors.ts";
import type { PluginNames, PluginSpelling } from "../agent/command-of.ts";
import type { ControlStore } from "../control/db.ts";
import { commandName, parseCommandName } from "./host/commands.ts";
import { scrubData } from "./host/command-data.ts";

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
   * transaction that writes the plugin's row; it throws `PLUGIN_COMMAND_REPOINTED` (and writes
   * nothing) when they would merge or split a set.
   */
  record(pluginId: string, commands: ReadonlyArray<ManifestCommand>, version?: string): void {
    const s = this.#need();
    const rows = this.all(pluginId);
    const setOf = (n: string) => rows.find((r) => r.spelling === n)?.setId;
    const named = namedSets(rows);
    const spellingsOf = (c: ManifestCommand) => [c.name, ...(c.aliases ?? []).map((a) => a.name)];
    // Each command's own set (its name's, else its first recorded spelling's) and the command
    // holding each set (the one the set is named for, else the first): Rust's `repointed`.
    const own = commands.map((c) => setOf(c.name) ?? spellingsOf(c).map(setOf).find((x) => x !== undefined));
    const holder = new Map<number, number>();
    own.forEach((set, i) => {
      if (set === undefined) return;
      const h = holder.get(set);
      if (h === undefined || (commands[i]!.name === named.get(set) && commands[h]!.name !== named.get(set))) holder.set(set, i);
    });
    const moved = commands.flatMap((c, i) =>
      spellingsOf(c).flatMap((n) => {
        const set = setOf(n);
        return set === undefined || (set === own[i] && holder.get(set) === i) ? [] : [{ name: n, command: c.name, was: named.get(set) ?? n }];
      }),
    );
    if (moved.length > 0) {
      const m = moved[0]!;
      throw finError(
        "PLUGIN_COMMAND_REPOINTED",
        `${pluginId} offers ${m.name} for ${m.command}, but it names ${m.was}: a command's names never move to another command`,
        { id: pluginId, ...(version === undefined ? {} : { version }), names: moved },
        "give the new command a name no version of the plugin has used",
      );
    }
    for (const [i, c] of commands.entries()) {
      const target = own[i] ?? (s.next!.get(pluginId) as { n: number }).n;
      for (const n of spellingsOf(c)) if (setOf(n) === undefined) s.add!.run(pluginId, n, target, c.name);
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

  /**
   * `pluginId`'s recorded sets (fin-registry's `NameSet`, a plan's `commandSets`): each set's
   * spellings, sorted, and the current name it last stood for (its own name's row when the set
   * holds one, else the first row's).
   */
  sets(pluginId: string): Array<{ command: string; spellings: string[] }> {
    const rows = this.all(pluginId);
    return [...namedSets(rows)].map(([set, command]) => ({ command, spellings: rows.filter((r) => r.setId === set).map((r) => r.spelling) }));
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

/**
 * Each set's current name: the installed version's running name for it (`command`), else a
 * name's own row (`spelling` = `last`), else its first row's. Rank, so a dropped old name never
 * names a set that still runs.
 */
function namedSets(rows: ReadonlyArray<SetSpelling & { readonly setId: number }>): Map<number, string> {
  const named = new Map<number, { name: string; rank: number }>();
  for (const r of rows) {
    const [name, rank] = r.command !== undefined ? [r.command, 2] : r.spelling === r.last ? [r.last, 1] : [r.last, 0];
    if ((named.get(r.setId)?.rank ?? -1) < rank) named.set(r.setId, { name, rank });
  }
  return new Map([...named].map(([set, n]) => [set, n.name]));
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

/** What a non-human caller reads of a command's title (characters) and of each argument's description (bytes): validation's own caps (`command_text.rs`). */
export const TITLE_MAX_CHARS = 120;
export const DESCRIPTION_MAX_BYTES = 1024;

const cutBytes = (t: string, max: number): string => {
  if (Buffer.byteLength(t) <= max) return t;
  let out = "";
  for (const c of t) {
    if (Buffer.byteLength(out) + Buffer.byteLength(c) > max) break;
    out += c;
  }
  return out;
};

/** `[A-Za-z][A-Za-z0-9_]{0,63}`: what validation requires of an argument name (`command_text.rs` `property_name_ok`). */
const TOKEN = /^[A-Za-z][A-Za-z0-9_]{0,63}$/;

/** Each property of `schema` with a description key, nested ones as `box.deep`; a name that is no token (a manifest an older host accepted) is left out, with what is under it. */
function describedArgs(schema: unknown, prefix: string, out: Array<{ name: string; key: string }>, depth = 0): void {
  if (depth > 16 || schema === null || typeof schema !== "object") return;
  const o = schema as { properties?: Record<string, unknown>; items?: unknown };
  for (const [name, child] of Object.entries(o.properties ?? {}).filter(([n]) => TOKEN.test(n)).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) {
    const at = prefix === "" ? name : `${prefix}.${name}`;
    const d = (child as { description?: unknown } | null)?.description;
    if (typeof d === "string") out.push({ name: at, key: d });
    describedArgs(child, at, out, depth + 1);
  }
  describedArgs(o.items, prefix, out, depth + 1);
}

/**
 * A plugin command as an MCP tool describes it (8J Task 13, fc §3.14, §6.3 M2): its title's `en`
 * text, then a line per described argument (`name: text`). `text` answers a message key (a key
 * with no text is written as itself, a token). For a non-human caller (`agent`, `mcp`: `actsForAgent`)
 * every text goes through `scrub` (the host's `dataScrubber`: each location `<path>`) after its
 * control, bidi, separator and tag characters become spaces, then is cut at the validation caps
 * (title 120 characters, a description 1 KiB); a person reads the manifest's text as written.
 * Validation refuses such text already; this is the wall for a manifest an older host accepted.
 */
export function commandDescription(
  info: Pick<PluginCommandInfo, "title" | "args">,
  text: (key: string) => string | undefined,
  caller: Pick<Principal, "kind">,
  scrub: (t: string) => string,
): string {
  const guard = actsForAgent(caller);
  const say = (key: string, cap: (t: string) => string): string => {
    const t = text(key) ?? key;
    return guard ? cap(scrubData(t, scrub) as string) : t;
  };
  const lines = [say(info.title, (t) => [...t].slice(0, TITLE_MAX_CHARS).join(""))];
  const args: Array<{ name: string; key: string }> = [];
  describedArgs(info.args, "", args);
  for (const a of args) lines.push(`${a.name}: ${say(a.key, (t) => cutBytes(t, DESCRIPTION_MAX_BYTES))}`);
  return lines.join("\n");
}
