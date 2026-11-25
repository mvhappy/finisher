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
// Runs once, before anything installs. A folder with the row's own version but another hash
// is left alone (it may be the row's replacement caught half way), as is any folder while its
// plugin has no row but the store is not ours to judge: only versions no row names go.
import { Effect } from "effect";
import { type FinError, HOOK_CLASSES, type HookEvent } from "@finisher/contracts";
import type { Registry } from "@finisher/fin-node";
import { attempt, attemptJson } from "../errors.ts";
import type { PluginTables } from "./tables.ts";

/** A row whose package folder is not in the store. */
export interface StoreProblem {
  readonly id: string;
  readonly version: string;
  readonly reason: "storeMissing";
}

interface StoreDir {
  readonly id: string;
  readonly version: string;
  readonly dir: string;
}

/** Whether `grants` (as stored) name a blocking-before event in a `hooks:observe` grant: the plugin guards something. */
export function guardsByGrant(grants: ReadonlyArray<string>): boolean {
  return grants.some((g) => {
    const p = JSON.parse(g) as { perm?: unknown; hooks?: unknown };
    return p.perm === "hooks:observe" && Array.isArray(p.hooks) && p.hooks.some((e) => typeof e === "string" && Object.hasOwn(HOOK_CLASSES, e) && HOOK_CLASSES[e as HookEvent] === "blockingBefore");
  });
}

/** What a start notice says of a row whose folder is missing (`kept`: it stays enabled, failing closed). */
const missingNotice = (r: { readonly id: string; readonly version: string }, kept: boolean): string =>
  `finisherd: plugin ${r.id} ${r.version}: plugin files missing: reinstall (finisherd plugin install ${r.id}@${r.version})` +
  (kept ? "; it stays enabled and its blocking hooks fail closed until it is reinstalled, disabled or removed" : "; it was disabled");

export function reconcileStore(
  native: Registry,
  tables: PluginTables,
  clock: () => number,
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
      if (row !== undefined && (row.dir === d.dir || row.version === d.version)) continue;
      // Removal is by version: a failure leaves the folder for the next start.
      const done = yield* Effect.option(attempt(() => native.removePlugin(d.id, d.version, false)));
      if (done._tag === "Some") removed.push(d);
    }
    const problems: StoreProblem[] = [];
    const notices: string[] = [];
    for (const r of rows) {
      // A developer plugin (sp8b Task 11) is served from its own folder, never the store.
      if (r.source === "dev" || dirs.some((d) => d.dir === r.dir)) continue;
      problems.push({ id: r.id, version: r.version, reason: "storeMissing" });
      if (!r.enabled) continue;
      const kept = r.kind === "code" && guardsByGrant(tables.grants(r.id));
      if (!kept) tables.setState(r.id, false, r.state === "active" ? "disabled" : r.state, clock());
      notices.push(missingNotice(r, kept));
    }
    return { removed, problems, notices };
  });
}
