// The `plugins` chain's tables (8A Task 9a, spec §5.1): the only module that touches
// `registries`, `plugins`, `plugin_grants`, `plugin_plans` (`plugin_authority` is `host/authority.ts`'s, `models` and `model_uses` `analysis/models.ts`'s, `plugin_command_names` `command-names.ts`'s, `plugin_crash_loops` `crash-loops.ts`'s, `plugin_project` `project-store.ts`'s). Importing it registers the chain
// (`server.ts` imports it before it opens the control store). Statements are prepared once.
import type { StatementSync } from "node:sqlite";
import type { InstalledRow, RegistryEntry } from "@finisher/contracts";
import type { ControlStore } from "../control/db.ts";
import { registerChain } from "../control/migrations.ts";
import { CrashLoops } from "./crash-loops.ts";
import { verifiedBy } from "./provenance.ts";
import { plugins0001 } from "../control/migrations/plugins/0001.ts";
import { plugins0002 } from "../control/migrations/plugins/0002.ts";
import { plugins0003 } from "../control/migrations/plugins/0003.ts";
import { plugins0004 } from "../control/migrations/plugins/0004.ts";
import { plugins0005 } from "../control/migrations/plugins/0005.ts";
import { plugins0006 } from "../control/migrations/plugins/0006.ts";
import { plugins0007 } from "../control/migrations/plugins/0007.ts";
import { plugins0008 } from "../control/migrations/plugins/0008.ts";
import { plugins0009 } from "../control/migrations/plugins/0009.ts";
import { plugins0010 } from "../control/migrations/plugins/0010.ts";
import { plugins0011 } from "../control/migrations/plugins/0011.ts";
import { plugins0012 } from "../control/migrations/plugins/0012.ts";
import { plugins0013 } from "../control/migrations/plugins/0013.ts";
import { plugins0014 } from "../control/migrations/plugins/0014.ts";
import { plugins0015 } from "../control/migrations/plugins/0015.ts";

// `minReaderVersion: 10`: a server before 0009 (8J Task 1) would run a project's or a library's
// crash-looped plugin again (it never reads `plugin_crash_loops`); one before 0010 (8J Task 2)
// would update a plugin without reading or resetting `agentsUnasked`, so an update that widens
// `net` or `secrets` would keep "agents may call this plugin unasked". Either refuses this
// database (`CONTROL_DB_TOO_NEW`): fail closed. 0011 (8C Task 29, `model_choices`) only adds a
// table, which an older reader that passed that bar would leave alone. 0012 (8I Task 9,
// `disabledBy`) only adds a column: an older reader writes no record. A row without one reads by
// the migration's own rule (`recordOf`): a registry row both revoked and disabled reads `advisory`
// (only a revocation sets both), so a revocation an older server made after the upgrade's
// migration still holds its guards once this server runs again (fail closed); any other reads
// `person`. An older reader lifts an advisory's guards while it runs, as it did before. 0013 (8J
// Task 4 review) adds `agentsEpoch` with the triggers that renew it, which fire on an older
// reader's writes too. 0014 (8I Task 11a, `plugin_project`) only adds a table an older reader leaves
// alone: it offers a plugin a person switched off for a project in that project (it narrows only
// what is offered, never a guard). 0015 (8K Task 10, `plugin_ui_edit`) only adds a table: an older
// reader confirms every surface write (it never reads the record), the safe side, and leaves a
// removed plugin's rows, which a reinstall then finds (the reader that cleared them on removal is
// this one; `minReaderVersion` stays: an older server confirms more, never less).
/** The plugins chain, in order; its `formatVersion` is the last migration's number (tests pin by it). */
export const PLUGINS_MIGRATIONS = [plugins0001, plugins0002, plugins0003, plugins0004, plugins0005, plugins0006, plugins0007, plugins0008, plugins0009, plugins0010, plugins0011, plugins0012, plugins0013, plugins0014, plugins0015] as const;
export const PLUGINS_FORMAT_VERSION = PLUGINS_MIGRATIONS.length;
registerChain("plugins", PLUGINS_MIGRATIONS, { formatVersion: PLUGINS_FORMAT_VERSION, minReaderVersion: 10 });

/** Who disabled a row (8I Decision 7): only `advisory` keeps its guards (`plugins/host/hooks.ts`). */
export type DisabledBy = NonNullable<InstalledRow["disabledBy"]>;

/** `<kind>:<id>` of a principal, as stored in `addedBy`, `installedBy` and `lastRefreshBy`. */
export const actorOf = (p: { readonly kind: string; readonly id: string }): string => `${p.kind}:${p.id}`;

/** What `control.db` adds to a registry's status (the rest is fin-registry's). */
export interface RegistryRow {
  readonly id: string;
  readonly kind: string;
  readonly rootSha256: string;
  readonly freshness: string;
  readonly addedBy: string;
  readonly addedAt: number;
  readonly lastRefresh?: RegistryEntry["lastRefresh"];
}

export interface RefreshRecord {
  readonly at: number;
  readonly by: string;
  readonly byHuman: boolean;
  readonly ok: boolean;
  readonly code?: string | undefined;
}

/** A `plugins` row to insert (an install, Task 9b; tests seed rows with it). */
export interface NewPluginRow {
  readonly id: string;
  readonly version: string;
  readonly source: InstalledRow["source"];
  readonly registryId?: string;
  readonly targetSha256?: string;
  /** The root of the registry the version was verified under (M1). */
  readonly rootSha256?: string;
  readonly treeHash: string;
  readonly dir: string;
  readonly kind: InstalledRow["kind"];
  readonly enabled?: boolean;
  readonly state?: InstalledRow["state"];
  readonly autoUpdate?: boolean;
  /** "Agents may call this plugin unasked" (8J Task 2): absent or null when it holds neither `net` nor `secrets`. */
  readonly agentsUnasked?: boolean | null;
  /** Who disabled it (8I Task 9): ignored while `enabled`; a disabled row without one is `person`'s. */
  readonly disabledBy?: DisabledBy;
  readonly installedBy: string;
  readonly installedAt: number;
}

interface RegistryDbRow {
  id: string;
  kind: string;
  rootSha256: string;
  freshness: string;
  addedBy: string;
  addedAt: number;
  lastRefreshAt: number | null;
  lastRefreshBy: string | null;
  lastRefreshByHuman: number | null;
  lastRefreshOk: number | null;
  lastRefreshCode: string | null;
}

/** An installed plugin as a plan is made against it (fin-registry's `InstalledPlugin` fields). */
export interface InstalledFull extends InstalledRow {
  readonly treeHash: string;
  readonly targetSha256?: string;
  /** The root of the registry the version was verified under (M1); absent for bundled and dev. */
  readonly rootSha256?: string;
  readonly dir: string;
}

/** A `plugin_plans` row (Decision 18; review M4: who made it). */
export interface PlanRow {
  readonly id: string;
  readonly digest: string;
  readonly pluginId: string;
  readonly version: string;
  readonly source: string;
  readonly registryId?: string;
  readonly action: string;
  readonly byKind: string;
  readonly byId: string;
  readonly human: boolean;
  /** The installed version and grants the plan was made against (review M2), JSON or null. */
  readonly base: string | null;
  /** The root of the registry the plan's package was verified under (M1). */
  readonly rootSha256?: string;
  /** A non-human principal's plan: its staged files are gone and no approval can use it (M2). */
  readonly unusable: boolean;
  readonly createdAt: number;
  readonly expiresAt: number;
}

interface PluginDbRow {
  id: string;
  version: string;
  source: InstalledRow["source"];
  registryId: string | null;
  kind: InstalledRow["kind"];
  enabled: number;
  state: InstalledRow["state"];
  autoUpdate: number;
  installedBy: string;
  installedAt: number;
  problem: string | null;
  agentsUnasked: number | null;
  disabledBy: DisabledBy | null;
}

/** A written row's `disabledBy`: none while enabled, else its reason or a person's. */
const disabledOf = (r: { readonly enabled?: boolean; readonly disabledBy?: DisabledBy }): DisabledBy | null => (r.enabled === true ? null : (r.disabledBy ?? "person"));

/** A nullable boolean column's value: 1, 0 or NULL. */
const sqlBool = (b: boolean | null | undefined): number | null => (b === true ? 1 : b === false ? 0 : null);

function toRegistryRow(r: RegistryDbRow): RegistryRow {
  const base = { id: r.id, kind: r.kind, rootSha256: r.rootSha256, freshness: r.freshness, addedBy: r.addedBy, addedAt: r.addedAt };
  if (r.lastRefreshAt === null) return base;
  return {
    ...base,
    lastRefresh: {
      endedAt: r.lastRefreshAt,
      by: r.lastRefreshBy ?? "",
      byHuman: r.lastRefreshByHuman === 1,
      ok: r.lastRefreshOk === 1,
      ...(r.lastRefreshCode === null ? {} : { code: r.lastRefreshCode }),
    },
  };
}

/**
 * A disabled row's reason; a row without one (an older server disabled it) reads by 0012's rule:
 * `advisory` for a registry row both revoked and disabled (only a registry's signed metadata
 * revokes: `verifiedBy.registryRoot`), else `person`; `setState` keeps what it reads.
 */
const recordOf = (r: Pick<PluginDbRow, "source" | "state" | "disabledBy">): DisabledBy => r.disabledBy ?? (r.state === "revoked" && verifiedBy.registryRoot(r) ? "advisory" : "person");

function toInstalled(r: PluginDbRow): InstalledRow {
  return {
    id: r.id,
    version: r.version,
    source: r.source,
    ...(r.registryId === null ? {} : { registryId: r.registryId }),
    kind: r.kind,
    enabled: r.enabled === 1,
    state: r.state,
    autoUpdate: r.autoUpdate === 1,
    installedBy: r.installedBy,
    installedAt: r.installedAt,
    ...(r.problem === null ? {} : { problem: r.problem }),
    // NULL is absent, not unasked: the grants decide whether the question arises (`agentsSettable`).
    ...(r.agentsUnasked === null ? {} : { agentsUnasked: r.agentsUnasked === 1 }),
    // Only a disabled row has one; none recorded (an older server's disable) reads by `recordOf` (8I Task 9).
    ...(r.enabled === 1 ? {} : { disabledBy: recordOf(r) }),
  };
}

/** Listeners of each control store's installed plugins (one set per store: several `PluginTables` may share one). */
const listeners = new WeakMap<ControlStore, Set<() => void>>();
const pending = new WeakSet<ControlStore>();

/** Tells `store`'s listeners, once, after the current turn (a transaction then has ended). */
function changed(store: ControlStore): void {
  const set = listeners.get(store);
  if (set === undefined || set.size === 0 || pending.has(store)) return;
  pending.add(store);
  setImmediate(() => {
    pending.delete(store);
    for (const f of [...set]) {
      try {
        f();
      } catch {
        // A listener's failure is its own.
      }
    }
  });
}

export class PluginTables {
  readonly store: ControlStore;
  /** The per-project and per-library crash loops (8J Task 1). */
  readonly crashLoops: CrashLoops;
  readonly #s: Record<string, StatementSync>;

  constructor(store: ControlStore) {
    this.store = store;
    this.crashLoops = new CrashLoops(store);
    const p = (sql: string): StatementSync => store.db.prepare(sql);
    const REG = "id, kind, rootSha256, freshness, addedBy, addedAt, lastRefreshAt, lastRefreshBy, lastRefreshByHuman, lastRefreshOk, lastRefreshCode";
    const PLG = "id, version, source, registryId, kind, enabled, state, autoUpdate, installedBy, installedAt, problem, agentsUnasked, disabledBy";
    this.#s = {
      registries: p(`SELECT ${REG} FROM registries ORDER BY id`),
      registry: p(`SELECT ${REG} FROM registries WHERE id = ?`),
      addRegistry: p("INSERT INTO registries (id, kind, rootSha256, freshness, addedBy, addedAt) VALUES (?, ?, ?, ?, ?, ?)"),
      removeRegistry: p("DELETE FROM registries WHERE id = ?"),
      refreshed: p(
        "UPDATE registries SET lastRefreshAt = ?, lastRefreshBy = ?, lastRefreshByHuman = ?, lastRefreshOk = ?, lastRefreshCode = ? WHERE id = ?",
      ),
      plugins: p(`SELECT ${PLG} FROM plugins ORDER BY id`),
      plugin: p(`SELECT ${PLG} FROM plugins WHERE id = ?`),
      addPlugin: p(
        "INSERT INTO plugins (id, version, source, registryId, targetSha256, rootSha256, treeHash, dir, kind, enabled, state, autoUpdate, agentsUnasked, installedBy, installedAt, updatedAt, disabledBy) " +
          "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
      ),
      full: p(`SELECT ${PLG}, treeHash, targetSha256, rootSha256, dir FROM plugins WHERE id = ?`),
      replacePlugin: p(
        "UPDATE plugins SET version = ?, source = ?, registryId = ?, targetSha256 = ?, rootSha256 = ?, treeHash = ?, dir = ?, kind = ?, enabled = ?, state = ?, autoUpdate = ?, agentsUnasked = ?, updatedAt = ?, disabledBy = ? WHERE id = ?",
      ),
      // Enabled: no record. Disabled: the reason given, else the one a disabled row has (an enabled
      // row's is stale: an older server enabled it), else a person's.
      setState: p("UPDATE plugins SET enabled = ?1, state = ?2, updatedAt = ?3, disabledBy = CASE WHEN ?1 = 1 THEN NULL ELSE coalesce(?4, CASE WHEN enabled = 0 THEN disabledBy END, 'person') END WHERE id = ?5"),
      setProblem: p("UPDATE plugins SET problem = ? WHERE id = ?"),
      setAgents: p("UPDATE plugins SET agentsUnasked = ?, updatedAt = ? WHERE id = ?"),
      agentsEpoch: p("SELECT agentsEpoch FROM plugins WHERE id = ?"),
      deletePlugin: p("DELETE FROM plugins WHERE id = ?"),
      grants: p("SELECT permission FROM plugin_grants WHERE pluginId = ? ORDER BY rowid"),
      deleteGrants: p("DELETE FROM plugin_grants WHERE pluginId = ?"),
      deleteUiEdit: p("DELETE FROM plugin_ui_edit WHERE plugin = ?"),
      addGrant: p("INSERT INTO plugin_grants (pluginId, version, permission, grantedBy, grantedAt) VALUES (?, ?, ?, ?, ?)"),
      plan: p("SELECT * FROM plugin_plans WHERE id = ?"),
      addPlan: p(
        "INSERT INTO plugin_plans (id, digest, pluginId, version, source, registryId, action, byKind, byId, human, base, createdAt, expiresAt, rootSha256, unusable) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
      ),
      deletePlan: p("DELETE FROM plugin_plans WHERE id = ?"),
      expiredPlans: p("DELETE FROM plugin_plans WHERE expiresAt <= ?"),
      allPlans: p("DELETE FROM plugin_plans RETURNING id"),
      openPlans: p("SELECT COUNT(*) AS n FROM plugin_plans WHERE byKind = ? AND byId = ? AND human = ? AND expiresAt > ?"),
    };
  }

  /**
   * Called (coalesced, after the current turn) when an installed plugin's row or grants change
   * through any `PluginTables` of this store: installed, updated, enabled, disabled, revoked,
   * crash-looped or removed (8C Task 18: the library stages follow). Returns the unsubscribe.
   */
  onChange(f: () => void): () => void {
    const set = listeners.get(this.store) ?? new Set<() => void>();
    listeners.set(this.store, set);
    set.add(f);
    return () => set.delete(f);
  }

  registries(): RegistryRow[] {
    return (this.#s.registries!.all() as unknown as RegistryDbRow[]).map(toRegistryRow);
  }

  registry(id: string): RegistryRow | undefined {
    const r = this.#s.registry!.get(id) as RegistryDbRow | undefined;
    return r === undefined ? undefined : toRegistryRow(r);
  }

  addRegistry(r: Omit<RegistryRow, "lastRefresh">): void {
    this.#s.addRegistry!.run(r.id, r.kind, r.rootSha256, r.freshness, r.addedBy, r.addedAt);
  }

  removeRegistry(id: string): boolean {
    return Number(this.#s.removeRegistry!.run(id).changes) > 0;
  }

  recordRefresh(id: string, r: RefreshRecord): void {
    this.#s.refreshed!.run(r.at, r.by, r.byHuman ? 1 : 0, r.ok ? 1 : 0, r.code ?? null, id);
  }

  installed(): InstalledRow[] {
    return (this.#s.plugins!.all() as unknown as PluginDbRow[]).map(toInstalled);
  }

  installedOne(id: string): InstalledRow | undefined {
    const r = this.#s.plugin!.get(id) as PluginDbRow | undefined;
    return r === undefined ? undefined : toInstalled(r);
  }

  addPlugin(r: NewPluginRow): void {
    this.#s.addPlugin!.run(
      r.id,
      r.version,
      r.source,
      r.registryId ?? null,
      r.targetSha256 ?? null,
      r.rootSha256 ?? null,
      r.treeHash,
      r.dir,
      r.kind,
      r.enabled === true ? 1 : 0,
      r.state ?? "active",
      r.autoUpdate === true ? 1 : 0,
      sqlBool(r.agentsUnasked),
      r.installedBy,
      r.installedAt,
      r.installedAt,
      disabledOf(r),
    );
    changed(this.store);
  }

  /** The installed row with its store fields, for a plan's `installed`. */
  installedFull(id: string): InstalledFull | undefined {
    const r = this.#s.full!.get(id) as (PluginDbRow & { treeHash: string; targetSha256: string | null; rootSha256: string | null; dir: string }) | undefined;
    if (r === undefined) return undefined;
    return {
      ...toInstalled(r),
      treeHash: r.treeHash,
      ...(r.targetSha256 === null ? {} : { targetSha256: r.targetSha256 }),
      ...(r.rootSha256 === null ? {} : { rootSha256: r.rootSha256 }),
      dir: r.dir,
    };
  }

  /** The granted permissions of `id`, as stored (canonical JSON), in grant order. */
  grants(id: string): string[] {
    return (this.#s.grants!.all(id) as Array<{ permission: string }>).map((g) => g.permission);
  }

  /** Replaces `id`'s grants with `permissions` (canonical JSON) for `version`. */
  setGrants(id: string, version: string, permissions: ReadonlyArray<string>, by: string, at: number): void {
    this.#s.deleteGrants!.run(id);
    for (const perm of permissions) this.#s.addGrant!.run(id, version, perm, by, at);
    changed(this.store);
  }

  /** Points the row of `r.id` at a new version at `at` (an update), keeping who first installed it. */
  replacePlugin(r: Omit<NewPluginRow, "installedBy" | "installedAt">, at: number): void {
    this.#s.replacePlugin!.run(
      r.version,
      r.source,
      r.registryId ?? null,
      r.targetSha256 ?? null,
      r.rootSha256 ?? null,
      r.treeHash,
      r.dir,
      r.kind,
      r.enabled === true ? 1 : 0,
      r.state ?? "active",
      r.autoUpdate === true ? 1 : 0,
      sqlBool(r.agentsUnasked),
      at,
      disabledOf(r),
      r.id,
    );
    changed(this.store);
  }

  /**
   * Sets the switch and state; `by` says who disabled it (8I Task 9). Without `by` a disabled row
   * keeps the record it has, or the one it reads as (`recordOf`; a crash loop, a bundled
   * revocation change only the state), else `person`; an enabled row has none.
   */
  setState(id: string, enabled: boolean, state: InstalledRow["state"], at: number, by?: DisabledBy): boolean {
    // A disabled row kept disabled without a reason keeps the record it reads as (`recordOf`).
    const cur = by === undefined && !enabled ? (this.#s.plugin!.get(id) as PluginDbRow | undefined) : undefined;
    const kept = cur !== undefined && cur.enabled === 0 ? recordOf(cur) : undefined;
    const done = Number(this.#s.setState!.run(enabled ? 1 : 0, state, at, by ?? kept ?? null, id).changes) > 0;
    if (done) changed(this.store);
    return done;
  }

  /** "Agents may call this plugin unasked" (8J Task 2): `null` when the question does not arise. */
  setAgentsUnasked(id: string, unasked: boolean | null, at: number): boolean {
    const done = Number(this.#s.setAgents!.run(sqlBool(unasked), at, id).changes) > 0;
    if (done) changed(this.store);
    return done;
  }

  /** The tick's epoch (plugins 0013): new on every install and every change of "agents may call this plugin unasked"; undefined for no row. */
  agentsEpoch(id: string): string | undefined {
    const row = this.#s.agentsEpoch!.get(id) as { agentsEpoch: string | null } | undefined;
    return row?.agentsEpoch ?? undefined;
  }

  /** Why a code plugin does not run (sp8b Task 5), or `null` once it may again. */
  setProblem(id: string, problem: string | null): void {
    this.#s.setProblem!.run(problem, id);
  }

  deletePlugin(id: string): void {
    this.#s.deletePlugin!.run(id);
    this.#s.deleteGrants!.run(id);
    // Its surfaces-edit records go with it (8K Task 10): a reinstall asks again.
    this.#s.deleteUiEdit!.run(id);
    changed(this.store);
  }

  plan(id: string): PlanRow | undefined {
    const r = this.#s.plan!.get(id) as (Omit<PlanRow, "human" | "registryId" | "rootSha256" | "unusable"> & { human: number; registryId: string | null; rootSha256: string | null; unusable: number }) | undefined;
    if (r === undefined) return undefined;
    const { registryId, rootSha256, human, unusable, ...rest } = r;
    return { ...rest, human: human === 1, unusable: unusable === 1, ...(registryId === null ? {} : { registryId }), ...(rootSha256 === null ? {} : { rootSha256 }) };
  }

  addPlan(r: PlanRow): void {
    this.#s.addPlan!.run(r.id, r.digest, r.pluginId, r.version, r.source, r.registryId ?? null, r.action, r.byKind, r.byId, r.human ? 1 : 0, r.base, r.createdAt, r.expiresAt, r.rootSha256 ?? null, r.unusable ? 1 : 0);
  }

  deletePlan(id: string): void {
    this.#s.deletePlan!.run(id);
  }

  /** Deletes the plans expired at `now`; returns how many. */
  deleteExpiredPlans(now: number): number {
    return Number(this.#s.expiredPlans!.run(now).changes);
  }

  /** Deletes every plan (the start's sweep); returns their ids. */
  deleteAllPlans(): string[] {
    return (this.#s.allPlans!.all() as Array<{ id: string }>).map((r) => r.id);
  }

  /**
   * How many plans `by` has that have not expired at `now` (usable or not), counted apart for a
   * person present and for the same key without one (an agent's process, #579): plans made from
   * an agent's process never fill the person's cap.
   */
  openPlans(by: { readonly kind: string; readonly id: string; readonly present: boolean }, now: number): number {
    return Number((this.#s.openPlans!.get(by.kind, by.id, by.present ? 1 : 0, now) as { n: number }).n);
  }

  /** The root of registry `id` as `control.db` records it (M1); absent when it is not added. */
  rootOf(registryId: string): string | undefined {
    return this.registry(registryId)?.rootSha256 || undefined;
  }

  /** Whether `row` still comes from the root its registry has now (M1). */
  rootMatches(row: { readonly registryId?: string | undefined; readonly rootSha256?: string | undefined }): boolean {
    if (row.registryId === undefined || row.rootSha256 === undefined) return false;
    return this.rootOf(row.registryId) === row.rootSha256;
  }

  /** Whether the installed `pluginId` was verified under the root its registry has now (M1). */
  installedRootMatches(pluginId: string): boolean {
    const row = this.installedFull(pluginId);
    return row !== undefined && this.rootMatches(row);
  }

}
