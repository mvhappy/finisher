// Updates that wait for a person (owner decision 2026-11-30, Gitea #877): an update that adds or
// widens a plugin's permissions (`net` and `secrets` above all) is never installed by itself, on
// any path. A person's refresh that finds one keeps the installed version running and records the
// update here with its permission diff; `plugin.list`, `plugin.info` and the refresh's answer show
// it, and only a person's plan and approval (`plugin update`) installs it.
//
// A record is a `meta` row of `control.db` (`plugins.pendingUpdate.<id>`, JSON), so no table and
// no migration: it caches the diff of the plan the refresh made, which the registry's index cannot
// give (it signs a digest of each version's permissions, not the permissions). It is never trusted
// alone: it is shown only while the installed row is the one it was found against (its version and
// grants), the registry still has the root it was found under, and the index still lists the
// version, not yanked, with the same target. An install or a removal of the plugin deletes it.
import type { PendingFound, PendingUpdate } from "@finisher/contracts";
import type { InstallPlan, PermissionDiff, PluginInfo, VersionInfo } from "@finisher/core-types";
import { baseOf } from "./plans.ts";
import type { PluginTables } from "./tables.ts";

const PREFIX = "plugins.pendingUpdate.";

/** A record as stored: the wire's fields and what it was found against. */
interface Stored extends PendingFound {
  /** The installed version and grants (`baseOf`) the plan was made against. */
  readonly base: string | null;
  readonly rootSha256?: string;
  readonly targetSha256?: string;
}

/** Whether `d` asks for more than the installed version had: an added or widened permission, or more risk. */
export const diffAsksMore = (d: PermissionDiff): boolean => d.added.length > 0 || d.widened.length > 0 || d.riskUp;
/** Whether `plan` asks for more than the installed version had (`diffAsksMore` of its diff). */
export const asksMore = (plan: InstallPlan): boolean => diffAsksMore(plan.diff);

/** The part of a diff a person is shown: what it adds and widens, and whether the risk rises. */
export const asksMoreOfDiff = (d: PermissionDiff): Pick<PendingUpdate, "added" | "widened" | "riskUp"> => ({
  added: d.added,
  // `granted`/`asked`, not fin-plugin-api's `from`/`to`: those keys are strings in every other output.
  widened: d.widened.map((w) => ({ granted: w.from, asked: w.to })),
  riskUp: d.riskUp,
});
/** `asksMoreOfDiff` of a plan's diff. */
export const asksMoreOf = (plan: InstallPlan) => asksMoreOfDiff(plan.diff);

/** The versions registry `registryId` lists of a plugin (`native.info`'s answer), yanked ones included. */
export const versionsIn = (infos: ReadonlyArray<PluginInfo>, registryId: string): ReadonlyArray<VersionInfo> => infos.find((i) => i.registryId === registryId)?.versions ?? [];

export function pendingUpdates(tables: PluginTables) {
  const db = tables.store.db;
  const get = (id: string): Stored | undefined => {
    const row = db.prepare("SELECT value FROM meta WHERE key = ?").get(PREFIX + id) as { value: string } | undefined;
    if (row === undefined) return undefined;
    try {
      return JSON.parse(row.value) as Stored;
    } catch {
      return undefined;
    }
  };
  const wire = (s: Stored): PendingFound => ({ id: s.id, from: s.from, version: s.version, registryId: s.registryId, added: s.added, widened: s.widened, riskUp: s.riskUp, foundAt: s.foundAt });
  return {
    /** Whether `id` has a record, current or not (a read asks `current` only then). */
    has: (id: string): boolean => get(id) !== undefined,
    /** Records the update `plan` (made by a person's refresh against the installed version) as waiting. */
    record(plan: InstallPlan, at: number): PendingFound {
      const id = plan.plugin.id;
      const registryId = plan.source.registryId ?? "";
      const root = tables.rootOf(registryId);
      const stored: Stored = {
        id,
        from: plan.from ?? "",
        version: plan.plugin.version,
        registryId,
        ...asksMoreOf(plan),
        foundAt: at,
        base: baseOf(tables, id),
        ...(root === undefined ? {} : { rootSha256: root }),
        ...(plan.targetSha256 == null ? {} : { targetSha256: plan.targetSha256 }),
      };
      db.prepare("INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value").run(PREFIX + id, JSON.stringify(stored));
      return wire(stored);
    },
    clear(id: string): void {
      db.prepare("DELETE FROM meta WHERE key = ?").run(PREFIX + id);
    },
    /**
     * `id`'s record while it still holds (see the file comment), given what its registry lists of
     * the plugin now; `undefined` when there is none or it no longer describes a waiting update.
     */
    current(id: string, infos: ReadonlyArray<PluginInfo>): PendingFound | undefined {
      const s = get(id);
      const row = tables.installedOne(id);
      if (s === undefined || row === undefined || row.version !== s.from || row.registryId !== s.registryId) return undefined;
      if (baseOf(tables, id) !== s.base || tables.rootOf(s.registryId) !== s.rootSha256) return undefined;
      const v = versionsIn(infos, s.registryId).find((x) => x.version === s.version);
      if (v === undefined || v.yanked || (s.targetSha256 !== undefined && v.sha256 !== s.targetSha256)) return undefined;
      return wire(s);
    },
  };
}

export type PendingUpdates = ReturnType<typeof pendingUpdates>;

/** The wire's `pendingUpdate` of a row: the record without the plugin and the version it replaces. */
export const pendingOfRow = ({ id: _id, from: _from, ...rest }: PendingFound): PendingUpdate => rest;

const ACK = "plugins.bundledAck.";

/** The grants of a bundled plugin a person last acknowledged, and its version then. */
export interface BundledAck {
  readonly version: string;
  /** Canonical JSON of each permission, as `plugin_grants` holds them. */
  readonly grants: ReadonlyArray<string>;
}

/**
 * What a person last acknowledged of each bundled plugin (owner decision 2026-11-30, option (a),
 * Gitea #877): an app update installs a bundled version that asks for more, and the person's
 * notice is the widening of the installed grants over these, derived whenever it is read
 * (`appUpdateAsksMore`), so no step between an install and a listing can lose it. A `meta` row
 * each (`plugins.bundledAck.<id>`, JSON; no migration). Set to the installed grants when absent
 * (a first install, or one from before this record) and by a person's `plugin.list`; deleted only
 * by the plugin's removal.
 */
export function bundledAcks(tables: PluginTables) {
  const db = tables.store.db;
  const get = (id: string): BundledAck | undefined => {
    const row = db.prepare("SELECT value FROM meta WHERE key = ?").get(ACK + id) as { value: string } | undefined;
    if (row === undefined) return undefined;
    try {
      return JSON.parse(row.value) as BundledAck;
    } catch {
      return undefined;
    }
  };
  /** Acknowledges `id`'s installed version and grants; nothing when it is not installed. */
  const acknowledge = (id: string): void => {
    const row = tables.installedOne(id);
    if (row === undefined) return;
    const ack: BundledAck = { version: row.version, grants: tables.grants(id) };
    db.prepare("INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value").run(ACK + id, JSON.stringify(ack));
  };
  return {
    get,
    acknowledge,
    /** Acknowledges what is installed when nothing was yet: no notice for what nobody was told before. */
    ensure(id: string): void {
      if (get(id) === undefined) acknowledge(id);
    },
    clear(id: string): void {
      db.prepare("DELETE FROM meta WHERE key = ?").run(ACK + id);
    },
  };
}

export type BundledAcks = ReturnType<typeof bundledAcks>;
