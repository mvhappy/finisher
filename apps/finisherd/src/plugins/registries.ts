// The server's registries and what they offer (8A Task 9a): fin-node's `Registry` for the
// folders and their TUF trust, and the `plugins` chain of `control.db` for who added each
// registry, what the last refresh found and which plugins are installed. fin-registry owns
// the trust; this module never decides it.
//
// - Adding needs a root (a root file of the folder or its SHA-256): without one nothing is added.
// - A refresh by anyone updates the trusted metadata and the registry's row; whether anything
//   may install from it depends on who asked (`byHuman`, Task 9b).
// - `control.db`'s `registries` rows and fin-registry's folders are reconciled at start (a
//   crash between the two writes leaves one without the other).
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { Registry } from "@finisher/fin-node";
import { dropOrphanHolds, holdRemoved } from "./advisories.ts";
import type { FinError, InstalledRow, PendingFound, PluginInfoResult, PluginSearchRequest, RefreshResult, RegistryAddRequest, RegistryEntry, RegistryListResult, RegistryRefreshResult } from "@finisher/contracts";
import type { Listing, PluginInfo, RefreshReport, RegistryList, RegistryStatus } from "@finisher/core-types";
import { Context, Effect, Layer } from "effect";
import { type Audit, AuditTag } from "../control/audit.ts";
import { ControlStoreTag } from "../control/db.ts";
import { attempt, attemptJson, finError, finErrorRaw, toFinError } from "../errors.ts";
import { Fonts } from "../fonts.ts";
import { type Installed, type Lifecycle, makeLifecycle } from "./lifecycle.ts";
import { type Bundled, type BundledStatus, defaultBundledRoot, makeBundled } from "./bundled.ts";
import { type Content, type ContentProblem, type FontSink, makeContent } from "./content.ts";
import { type CommandsOf, type ManifestCheck, makeCommandsOf, makeManifestCheck } from "./manifest-check.ts";
import { commandNamesOf } from "./command-names.ts";
import { type ReconcileOptions, reconcileStore, type StoreProblem } from "./store-sync.ts";
import { actorOf, PluginTables, type RegistryRow } from "./tables.ts";
import type { PluginHostHooks } from "./host/processes.ts";
import { ReviewStore } from "../reviews/store.ts";
import { type PluginSuggestions, pluginSuggestions } from "../reviews/suggestions.ts";
import { whatItIs } from "./provenance.ts";
import { pendingOfRow, pendingUpdates } from "./pending-updates.ts";

export { actorOf, PluginTables } from "./tables.ts";

/** Who asked, as the registries record it. */
export interface Asker {
  readonly kind: string;
  readonly id: string;
  readonly human: boolean;
  /**
   * A person is present at the call (`personPresent`, #242): the planner's person checks ask
   * this. A handler's asker reads it lazily (a getter), so never spread one before it is needed.
   */
  readonly present: boolean;
}

export interface PluginsShape {
  readonly tables: PluginTables;
  readonly registries: () => Effect.Effect<RegistryListResult, FinError>;
  readonly status: (id: string) => Effect.Effect<RegistryEntry, FinError>;
  readonly add: (req: RegistryAddRequest, by: Asker) => Effect.Effect<RegistryEntry, FinError>;
  readonly remove: (id: string) => Effect.Effect<void, FinError>;
  readonly forget: (rootSha256: string) => Effect.Effect<void, FinError>;
  /**
   * One registry (its failure fails the call) or every added one (failures are results). A
   * refresh that succeeds applies the registry's `disable` advisories; a person's also updates
   * content packs with automatic updates on (`updates`: what they did, for the audit log) and
   * reports the updates that wait because they ask for more (`applied.pending`, #877).
   */
  readonly refresh: (id: string | undefined, by: Asker) => Effect.Effect<RegistryRefreshResult & { readonly updates: ReadonlyArray<Installed> }, FinError>;
  /** Plans, approvals and the lifecycle (Task 9b). */
  readonly lifecycle: Lifecycle;
  readonly installed: () => Effect.Effect<InstalledRow[], FinError>;
  /**
   * Rows whose package folder is missing from the store, as the last start found them (L4),
   * and packs whose contributions are not in use (Task 12a).
   */
  readonly problems: () => ReadonlyArray<StoreProblem | ContentProblem>;
  /** The content packs' contributions: `plugin.content.get`, and the font catalogs' sync. */
  readonly content: Content;
  /** The bundled plugins' integrity, as the last start found it (Task 10). */
  readonly bundled: () => BundledStatus;
  /** A person's listing showed these bundled plugins (#877): their grants are acknowledged, their notices end. */
  readonly bundledSeen: (ids: ReadonlyArray<string>) => void;
  /** The signed `disable` advisories a previous process left unapplied, applied (at start; review, codex). */
  readonly applyAdvisories: () => Effect.Effect<ReadonlyArray<RegistryRefreshResult["applied"]["revocations"][number]>, FinError>;
  /** Installs, updates and checks the plugins that come with the app (Task 10); runs at start. */
  readonly syncBundled: () => Effect.Effect<BundledStatus, FinError>;
  /**
   * The start's store check (`store-sync.ts`): orphan folders are deleted, rows without a folder
   * listed (and disabled unless they guard); its notices, each also logged as a warning.
   */
  readonly reconcileStore: (options?: ReconcileOptions) => Effect.Effect<readonly string[], FinError>;
  /**
   * Records every installed code plugin's command names (#550) at start: plugins installed
   * before the table, and any an older build changed since. One whose manifest no longer
   * validates keeps the names it had (a warning). A plugin no longer installed keeps its names,
   * none live.
   */
  readonly recordCommandNames: () => Effect.Effect<void>;
  readonly search: (q: PluginSearchRequest) => Effect.Effect<Listing[], FinError>;
  readonly info: (id: string) => Effect.Effect<PluginInfoResult, FinError>;
}

export class PluginsTag extends Context.Service<PluginsTag, PluginsShape>()("finisherd/Plugins") {}

/** The codes that mean a registry's signed data did not verify (audited as `registry.verifyFail`). */
export function isVerifyFailure(code: string): boolean {
  return code.startsWith("TUF_") || code === "CLOCK_SUSPECT" || code === "REGISTRY_INVALID" || code === "REGISTRY_UNTRUSTED";
}

function entryOf(status: RegistryStatus, row: RegistryRow | undefined): RegistryEntry {
  return {
    ...status,
    addedBy: row?.addedBy ?? "unknown",
    addedAt: row?.addedAt ?? 0,
    ...(row?.lastRefresh === undefined ? {} : { lastRefresh: row.lastRefresh }),
  };
}

export interface MakePluginsOptions {
  /** Where the app's bundled plugin folders are (default `defaultBundledRoot()`). */
  readonly bundledRoot?: string;
  /** Audits the bundled installs (the layer passes the server's; tests without one skip it). */
  readonly audit?: Audit;
  /** Where the enabled packs' font catalogs go (the layer passes the server's font manager). */
  readonly fonts?: FontSink;
  /** Test builds only: plans for these ids are marked agent-facing (Decision 23). */
  readonly testAgentFacing?: (id: string) => boolean;
  /** The code plugins' processes (sp8b Task 5; `server.ts` passes the server's). */
  readonly host?: PluginHostHooks;
  /** Suggestions as review items (5E Decision 11; `server.ts` passes the server's, which publishes to the hub). */
  readonly suggestions?: PluginSuggestions;
  /** Tests only: the enable and approval check (default `makeManifestCheck(serverData)`; #300). */
  readonly manifestCheck?: ManifestCheck;
  /** Tests only: an installed version's command names (default `makeCommandsOf(serverData)`; #550). */
  readonly commandsOf?: CommandsOf;
}

/** An audit log that records nothing, for services made without one. */
const NO_AUDIT = { append: () => undefined, appendStrict: () => undefined } as unknown as Audit;

/** The plugins of the server whose data is `serverData` (`native` is its `Registry`). */
export function makePlugins(serverData: string, native: Registry, tables: PluginTables, clock: () => number = Date.now, options: MakePluginsOptions = {}): PluginsShape {
  const list = () => attemptJson<RegistryList>(() => native.registryList());
  const row = (id: string) => tables.registry(id);

  const registries = () =>
    Effect.map(list(), (l) => ({ registries: l.registries.map((s) => entryOf(s, row(s.id))), problems: l.problems }));

  const status = (id: string) =>
    Effect.map(attemptJson<RegistryStatus>(() => native.registryStatus(id)), (s) => entryOf(s, row(s.id)));

  const refreshOne = (id: string, by: Asker): Effect.Effect<RefreshResult> =>
    // The journal's "a person asked" is a person present, as `control.db` records it (#579).
    Effect.matchEffect(attemptJson<{ status: RegistryStatus; report: RefreshReport }>(() => native.registryRefresh(id, by.present)), {
      onFailure: (error) =>
        Effect.sync(() => {
          tables.recordRefresh(id, { at: clock(), by: actorOf(by), byHuman: by.present, ok: false, code: error.code });
          // `details` is an error's facts, an object (absent details are not sent either way).
          const details = error.details as { readonly [k: string]: unknown } | undefined;
          return { id, kind: "failed" as const, error: { code: error.code, message: error.message, ...(details === undefined ? {} : { details }), ...(error.fix === undefined ? {} : { fix: error.fix }) } };
        }),
      onSuccess: (r) =>
        Effect.sync(() => {
          tables.recordRefresh(id, { at: clock(), by: actorOf(by), byHuman: by.present, ok: true });
          return { id, kind: "refreshed" as const, registryView: entryOf(r.status, row(id)), report: r.report };
        }),
    });

  let problems: ReadonlyArray<StoreProblem> = [];
  const content = makeContent({ native, tables, fonts: options.fonts });
  const commandsOf: CommandsOf = options.commandsOf ?? makeCommandsOf(serverData);
  const failed = (r: RefreshResult) => (r.kind === "refreshed" ? undefined : finErrorRaw(r.error.code, r.error.message, r.error.details, r.error.fix));
  const lifecycle = makeLifecycle({
    native,
    tables,
    clock,
    changed: content.sync(),
    ...(options.testAgentFacing === undefined ? {} : { testAgentFacing: options.testAgentFacing }),
    ...(options.host === undefined ? {} : { host: options.host }),
    manifestCheck: options.manifestCheck ?? makeManifestCheck(serverData),
    commandsOf,
    suggestions: options.suggestions ?? pluginSuggestions(new ReviewStore(tables.store, clock)),
    refreshOne: (id, by) => Effect.flatMap(refreshOne(id, by), (r) => (r.kind === "refreshed" ? Effect.void : Effect.fail(failed(r)!))),
    audit: options.audit ?? NO_AUDIT,
  });

  const bundled: Bundled = makeBundled({ native, tables, lifecycle, audit: options.audit ?? NO_AUDIT, root: options.bundledRoot ?? defaultBundledRoot() });

  const pending = pendingUpdates(tables);
  /**
   * `row` with the update that waits for a person (#877), while its record still holds against
   * the registry's index (`infos`, read here when not given) and the installed row.
   */
  const withPending = (row: InstalledRow, infos?: ReadonlyArray<PluginInfo>): Effect.Effect<InstalledRow> =>
    Effect.gen(function* () {
      if (!pending.has(row.id)) return row;
      const listed = infos ?? (yield* Effect.orElseSucceed(attemptJson<PluginInfo[]>(() => native.info(row.id)), () => [] as PluginInfo[]));
      const found = pending.current(row.id, listed);
      return found === undefined ? row : { ...row, pendingUpdate: pendingOfRow(found) };
    });

  /** One registry's refresh and what it changed in the installed plugins, under the lifecycle's lock. */
  const refreshApplying = (id: string, by: Asker) =>
    Effect.map(lifecycle.refreshApplying(id, by, refreshOne(id, by)), (a) => ({ result: a.result, revoked: a.revoked, updates: a.updated, pending: a.pending }));

  return {
    tables,
    lifecycle,
    registries,
    status,
    // Under the lifecycle's lock: a registry never changes during an approval; and the native
    // change and its row are one uninterruptible step, so an interruption never leaves a row
    // naming a registry that is gone, or the reverse (review, codex).
    add: (req, by) =>
      lifecycle.exclusive(Effect.uninterruptible(Effect.gen(function* () {
        const added = yield* attemptJson<RegistryStatus>(() => native.registryAdd(JSON.stringify(req.cfg), JSON.stringify(req.root)));
        // The folder is trusted now; the row follows. If it cannot be written the registry is
        // taken back, so neither half is left behind.
        yield* Effect.try({
          try: () => tables.addRegistry({ id: added.id, kind: added.kind, rootSha256: added.rootSha256, freshness: added.freshness, addedBy: actorOf(by), addedAt: clock() }),
          catch: toFinError,
        }).pipe(Effect.tapError(() => Effect.ignore(attempt(() => native.registryRemove(added.id)))));
        return entryOf(added, row(added.id));
      }))),
    remove: (id) =>
      lifecycle.exclusive(Effect.uninterruptible(Effect.gen(function* () {
        const root = tables.rootOf(id);
        yield* attempt(() => native.registryRemove(id));
        tables.removeRegistry(id);
        // Its root's hold goes with it, unless another registry trusts that root (review, codex).
        if (root !== undefined) holdRemoved(tables, root);
      }))),
    // A native step alone (no row), uninterruptible like the others.
    forget: (rootSha256) => lifecycle.exclusive(Effect.uninterruptible(attempt(() => native.registryForget(rootSha256)))),
    refresh: (id, by) =>
      Effect.gen(function* () {
        const listed = id !== undefined ? undefined : yield* list();
        const ids = id !== undefined ? [id] : listed!.registries.map((r) => r.id);
        // A registry listed as a problem only because its trust store's generation is empty (an
        // older build's recovery) is refreshed too: the refresh opens it with `open_for_refresh`,
        // which repairs that. Its outcome is reported like any other, revocations included; any
        // other problem stays one, as before (review, codex).
        const repairable = (listed?.problems ?? []).map((p) => p.id).filter((rid) => emptyGeneration(serverData, tables.rootOf(rid)));
        const results: RefreshResult[] = [];
        const revoked: Array<RegistryRefreshResult["applied"]["revocations"][number]> = [];
        const updates: Installed[] = [];
        const pending: PendingFound[] = [];
        for (const rid of [...ids, ...repairable]) {
          const one = yield* refreshApplying(rid, by);
          if (id !== undefined && one.result.kind === "failed") return yield* Effect.fail(failed(one.result)!);
          results.push(one.result);
          revoked.push(...one.revoked);
          updates.push(...one.updates);
          pending.push(...one.pending);
        }
        const applied = { revocations: revoked, updates: updates.map((u) => ({ id: u.plugin.id, from: u.plan.from ?? "", to: u.plugin.version })), pending: pending.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)) };
        return { byHuman: by.present, results, applied, updates };
      }),
    problems: () => [...problems, ...content.problems()],
    content,
    bundled: bundled.status,
    bundledSeen: bundled.seen,
    applyAdvisories: () => lifecycle.applyAdvisories(),
    syncBundled: () => bundled.sync(),
    reconcileStore: (options) =>
      Effect.flatMap(reconcileStore(native, tables, clock, options), (r) => {
        problems = r.problems;
        return Effect.as(Effect.forEach(r.notices, (n) => Effect.logWarning(n), { discard: true }), r.notices);
      }),
    recordCommandNames: () =>
      Effect.andThen(
        // Rows of plugins no longer installed run nothing (an uninstall by an older build left them live).
        Effect.ignore(Effect.try({ try: () => commandNamesOf(tables.store).clearExcept(new Set(tables.installed().map((p) => p.id))), catch: toFinError })),
        Effect.forEach(
        tables.installed().filter((p) => p.kind === "code" && !whatItIs.oneRun(p)),
        (p) =>
          Effect.flatMap(commandsOf(tables.installedFull(p.id)!), (commands) => Effect.try({ try: () => tables.store.tx(() => commandNamesOf(tables.store).record(p.id, commands)), catch: toFinError })).pipe(
            Effect.catch((e) => Effect.logWarning(`finisherd: the command names of ${p.id} could not be recorded: ${e.code}: ${e.message}`)),
          ),
        { discard: true },
        ),
      ),
    installed: () =>
      Effect.gen(function* () {
        const stale = new Map((yield* list()).registries.flatMap((r) => (r.staleDays === undefined ? [] : [[r.id, r.staleDays] as const])));
        // A code plugin says whether its processes are confined (7C's `plugin` profile enforced).
        const confined = options.host?.confined() ?? false;
        const rows: InstalledRow[] = [];
        for (const p of tables.installed()) {
          const days = p.registryId === undefined ? undefined : stale.get(p.registryId);
          rows.push(yield* withPending({ ...withLoops(tables, p), ...(days === undefined ? {} : { registryStaleDays: days }), ...(p.kind === "code" ? { confined } : {}) }));
        }
        return rows;
      }),
    search: (q) => attemptJson<Listing[]>(() => native.search(JSON.stringify(q))),
    info: (id) =>
      Effect.gen(function* () {
        const registries = yield* attemptJson<PluginInfo[]>(() => native.info(id));
        const installed = tables.installedOne(id);
        if (registries.length === 0 && installed === undefined) {
          return yield* Effect.fail(finError("PLUGIN_NOT_FOUND", `no registry lists ${id} and it is not installed`, { id }, "Check the plugin's id, or add the registry that offers it."));
        }
        return { id, ...(installed === undefined ? {} : { installed: yield* withPending(withLoops(tables, installed), registries) }), registries };
      }),
  };
}

/** A row with its project's and library's crash loops as `problems` (8J Task 1), when it has any. */
function withLoops(tables: PluginTables, row: InstalledRow): InstalledRow {
  const problems = tables.crashLoops.problemsOf(row.id);
  return problems.length === 0 ? row : { ...row, problems };
}

/** Aligns the `registries` rows with the folders fin-registry has (see the file comment). */
export function reconcile(native: Registry, tables: PluginTables, clock: () => number): Effect.Effect<void, FinError> {
  return Effect.gen(function* () {
    const l = yield* attemptJson<RegistryList>(() => native.registryList());
    const real = new Map<string, RegistryStatus | undefined>([...l.registries.map((s) => [s.id, s] as const), ...l.problems.map((p) => [p.id, undefined] as const)]);
    for (const r of tables.registries()) if (!real.has(r.id)) tables.removeRegistry(r.id);
    // The holds of roots no registry trusts now go with them (a crash after a native removal).
    dropOrphanHolds(tables);
    for (const [id, s] of real) {
      if (tables.registry(id) !== undefined) continue;
      tables.addRegistry({ id, kind: s?.kind ?? "local", rootSha256: s?.rootSha256 ?? "", freshness: s?.freshness ?? "relaxed", addedBy: "system:reconcile", addedAt: clock() });
    }
  });
}

export interface PluginsOptions {
  readonly clock?: () => number;
  /** Where the app's bundled plugin folders are (default `defaultBundledRoot()`). */
  readonly bundledRoot?: string;
  /** How often expired plans are swept (Decision 18: every minute, and at start). */
  readonly sweepMs?: number;
  readonly host?: PluginHostHooks;
  readonly suggestions?: PluginSuggestions;
  /** The server's `Registry`, when its wiring opened it already (`pluginWiring`). */
  readonly native?: Registry;
}

export const layerPlugins = (serverData: string, { clock = Date.now, sweepMs = 60_000, bundledRoot, host, suggestions, native: given }: PluginsOptions = {}): Layer.Layer<PluginsTag, FinError, ControlStoreTag | AuditTag | Fonts> =>
  Layer.effect(
    PluginsTag,
    Effect.gen(function* () {
      const control = yield* ControlStoreTag;
      const native = given ?? (yield* Effect.try({ try: () => Registry.open(serverData), catch: toFinError }));
      const tables = new PluginTables(control);
      yield* reconcile(native, tables, clock);
      const audit = yield* AuditTag;
      const fonts = yield* Fonts;
      const plugins = makePlugins(serverData, native, tables, clock, { audit, fonts: fonts.setExtraCatalogs, ...(bundledRoot === undefined ? {} : { bundledRoot }), ...(host === undefined ? {} : { host }), ...(suggestions === undefined ? {} : { suggestions }) });
      // Again here, under the lifecycle's lock (`pluginWiring` applied them before the job engine).
      yield* Effect.catch(plugins.applyAdvisories(), (e) => Effect.logWarning(`finisherd: plugin advisories could not be applied: ${e.code}`));
      // Bundled rows without a folder wait for the bundled sync, which puts the folder back (#192).
      yield* plugins.reconcileStore({ bundled: "defer" });
      yield* plugins.recordCommandNames();
      // The plugins that come with the app: installed, updated or revoked before anything is served.
      yield* Effect.catch(plugins.syncBundled(), (e) => Effect.logWarning(`finisherd: bundled plugins could not be checked: ${e.code}`));
      // Then the problems as they stand, and the bundled rows still without a folder settled.
      yield* plugins.reconcileStore({ bundled: "only" });
      // The enabled packs' font catalogs join the server's before anything is served.
      yield* plugins.content.sync();
      // Two bundled packs defining one template name is a build error (fc §4.4 step 5): no start.
      yield* plugins.content.checkBundledNames();
      // Every plan a previous process stored goes, unexpired or not (#242 review): an older
      // build stored a plan as a person's under an older maker rule, and a row cannot tell.
      // A sweep that fails does not block start (#580): the lifecycle refuses those plans instead.
      yield* Effect.catch(plugins.lifecycle.sweep({ atStart: true }), (e) => Effect.logWarning(`finisherd: plugin plans of the previous run could not be swept: ${e.code}: ${e.message}`));
      yield* Effect.acquireRelease(
        Effect.sync(() => {
          const timer = setInterval(() => void Effect.runPromise(Effect.ignore(plugins.lifecycle.sweep())), sweepMs);
          timer.unref();
          return timer;
        }),
        (timer) => Effect.sync(() => clearInterval(timer)),
      );
      return plugins;
    }),
  );

/**
 * Whether trust root `root`'s store names a generation holding no files at all (an empty
 * `roles/`, as an older build's recovery committed it on a first refresh): the one listing
 * problem a refresh repairs (`open_for_refresh`). Any read failure: not that case.
 */
function emptyGeneration(serverData: string, root: string | undefined): boolean {
  if (root === undefined) return false;
  try {
    const dir = join(serverData, "plugins", "trust", root);
    const gen = join(dir, `gen-${readFileSync(join(dir, "current"), "utf8").trim()}`);
    return readdirSync(gen).every((n) => (n === "roles" || n === "kept") && readdirSync(join(gen, n)).length === 0);
  } catch {
    return false;
  }
}
