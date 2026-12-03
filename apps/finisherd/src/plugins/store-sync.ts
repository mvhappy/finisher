// The store folders and the `plugins` rows agree at start (8A Task 9b review, L4). A crash
// between placing a version and writing its row, or a removal that stopped half way, leaves
// folders nobody owns; plan time reads the font ids of every folder in the store, so an orphan
// makes a pack's ids look taken (`catalogIdTaken`) for ever. The other way round, a row whose
// folder is gone (someone deleted it) cannot be used: it is listed as a problem, with a notice.
// An enabled code plugin granted `hooks:observe` on a blocking-before event stays enabled (owner
// decision OD2, 2026-11-17; 7F plan Task 15): deleting its folder must not lift its guards, which
// fail closed with `storeMissing` until a person reinstalls, disables or removes it
// (`plugins/host/hooks.ts`). Any other enabled row is disabled, as before.
//
// Runs before anything installs. A folder is kept when a row names it; any other goes (a copy of
// a row's tree under another name too, as a full-hash copy of an old-style folder): that one
// folder, checked to hold its identity `(id, version, treeHash)`, never by version nor every
// folder of the identity (8H Task 8, judge ruling 2), so a folder a row names is never removed.
// A folder whose tree hash the store could not take (an old-style folder that cannot be read)
// has no identity to remove by and stays.
import { Effect } from "effect";
import { type FinError, HOOK_CLASSES, type HookEvent } from "@finisher/contracts";
import type { Permission } from "@finisher/core-types";
import type { Registry } from "@finisher/fin-node";
import { attempt, attemptJson } from "../errors.ts";
import { reinstallFix } from "../hooks/plugin-closed.ts";
import type { PluginTables } from "./tables.ts";
import { installedBy, whatItIs } from "./provenance.ts";

/** A row whose package folder is not in the store. */
export interface StoreProblem {
  readonly id: string;
  readonly version: string;
  readonly reason: "storeMissing";
}

interface StoreDir {
  readonly id: string;
  readonly version: string;
  /** The tree's full hash; `null` when an old-style folder cannot be read. */
  readonly treeHash: string | null;
  readonly dir: string;
}

const BLOCKING = (Object.keys(HOOK_CLASSES) as HookEvent[]).filter((e) => HOOK_CLASSES[e] === "blockingBefore");

/**
 * Stored grants (canonical JSON) as permissions. One that does not parse (`control.db` edited)
 * stands as `hooks:observe` on every blocking-before event: it fails closed for that plugin
 * (its guards stay; #192 review) and never stops the server's start.
 */
export function grantsOf(stored: ReadonlyArray<string>): Permission[] {
  return stored.map((g) => {
    try {
      const p = JSON.parse(g) as Permission | null;
      // A `hooks:observe` without its event list is corrupt too (it would throw where it is read).
      if (p !== null && typeof p === "object" && typeof p.perm === "string" && (p.perm !== "hooks:observe" || Array.isArray(p.hooks))) return p;
    } catch {
      // As below.
    }
    return { perm: "hooks:observe", hooks: [...BLOCKING] } as Permission;
  });
}

/** Whether `grants` (as stored) name a blocking-before event in a `hooks:observe` grant: the plugin guards something. */
export function guardsByGrant(grants: ReadonlyArray<string>): boolean {
  return grantsOf(grants).some((p) => p.perm === "hooks:observe" && Array.isArray(p.hooks) && p.hooks.some((e) => typeof e === "string" && BLOCKING.includes(e as HookEvent)));
}

/** What a start notice says of a row whose folder is missing (`kept`: it stays enabled, failing closed). */
const missingNotice = (r: { readonly id: string; readonly version: string; readonly source: string }, kept: boolean): string =>
  `finisherd: plugin ${r.id} ${r.version}: plugin files missing: ${reinstallFix(r.id, installedBy.facts(r))}` +
  (kept ? "; it stays enabled and its blocking hooks fail closed until it is reinstalled, disabled or removed" : "; it was disabled");

export interface ReconcileOptions {
  /**
   * At start the bundled plugins' sync runs between two checks and puts a bundled row's missing
   * folder back (`lifecycle.installBundled`): `defer` (the first) lists such a row but leaves it
   * as it is, without a notice; `only` (the second) settles the bundled rows still missing and
   * lists the rest without a second notice. Without it, every row is settled.
   */
  readonly bundled?: "defer" | "only";
}

export function reconcileStore(
  native: Registry,
  tables: PluginTables,
  clock: () => number,
  options: ReconcileOptions = {},
): Effect.Effect<{ readonly removed: StoreDir[]; readonly problems: StoreProblem[]; readonly notices: string[] }, FinError> {
  return Effect.gen(function* () {
    const dirs = yield* attemptJson<StoreDir[]>(() => native.installedDirs());
    const rows = tables.installed().flatMap((r) => {
      const full = tables.installedFull(r.id);
      return full === undefined ? [] : [full];
    });
    const removed: StoreDir[] = [];
    for (const d of dirs) {
      const row = rows.find((r) => r.id === d.id);
      if (row !== undefined && row.dir === d.dir) continue;
      if (d.treeHash === null) continue;
      // Removal is by identity: a failure leaves the folder for the next start.
      const hash = d.treeHash;
      const done = yield* Effect.option(attempt(() => native.removeTree(d.id, d.version, hash, d.dir, false)));
      if (done._tag === "Some") removed.push(d);
    }
    const problems: StoreProblem[] = [];
    const notices: string[] = [];
    for (const r of rows) {
      // A developer plugin (sp8b Task 11) is served from its own folder, never the store.
      if (!whatItIs.hasStoreFolder(r) || dirs.some((d) => d.dir === r.dir)) continue;
      problems.push({ id: r.id, version: r.version, reason: "storeMissing" });
      if (!r.enabled || (options.bundled === "defer" && installedBy.byApp(r)) || (options.bundled === "only" && !installedBy.byApp(r))) continue;
      const kept = r.kind === "code" && guardsByGrant(tables.grants(r.id));
      // A plain record (8I Decision 7): only a row without guards is disabled, so nothing is held.
      if (!kept) tables.setState(r.id, false, r.state === "active" ? "disabled" : r.state, clock(), "storeMissing");
      notices.push(missingNotice(r, kept));
    }
    return { removed, problems, notices };
  });
}

/**
 * `plugin.remove` of an id with no row (8H Task 8 review): the row goes before its tree, so a
 * removal that failed half way leaves its folders, and with a purge its data; this retry removes
 * them, each folder by its identity, and succeeds; data it cannot see is `IO_ERROR`, never gone. With nothing left (no folder, and no data or no
 * purge asked) it fails with `missing`, `PLUGIN_NOT_INSTALLED`.
 */
export function removeLeftovers(native: Registry, id: string, purgeData: boolean, missing: FinError): Effect.Effect<undefined, FinError> {
  return Effect.gen(function* () {
    const dirs = (yield* attemptJson<StoreDir[]>(() => native.installedDirs())).filter((d) => d.id === id && d.treeHash !== null);
    const data = purgeData && (yield* attempt(() => native.pluginDataExists(id)));
    if (dirs.length === 0 && !data) return yield* Effect.fail(missing);
    for (const d of dirs) {
      const hash = d.treeHash!;
      yield* attempt(() => native.removeTree(id, d.version, hash, d.dir, false)).pipe(Effect.catchIf((e) => e.code === "PLUGIN_NOT_INSTALLED", () => Effect.void));
    }
    if (data) yield* attempt(() => native.removeTree(id, "", "", "", true));
    return undefined;
  });
}
