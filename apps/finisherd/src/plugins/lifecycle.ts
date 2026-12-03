// The plugin lifecycle (8A Task 9b, spec §5.3; Decisions 19–23, 26): approve and install a
// plan, update, enable, disable, remove, suggest, and what a refresh changes in the installed
// plugins (signed `disable` advisories for anyone's refresh; automatic content updates and the
// pending updates that ask for more for a person's only, `refresh-updates.ts`).
//
// Every change to the installed plugins runs under one lock, so `control.db`'s plugin rows
// cannot change between an approval's re-check and its write (review M2). An approval:
//   1. reads the plan's row: missing or expired is `PLAN_EXPIRED`; a plan a non-human principal
//      made is `HUMAN_ONLY`, whoever submits it (review M4), before anything is committed;
//   2. re-checks that the installed version and grants are still the plan's base
//      (`PLAN_MISMATCH {reason: installed}`);
//   3. commits through fin-registry, which re-checks the digest, the expiry, the acceptances,
//      the staged tree's hash and that the pack's font ids are still free (the installed rows'
//      directories are passed in);
//   4. in one `control.db` transaction re-checks the base again and writes the row, the grants
//      exactly as planned, the placed version's command names (#550, `command-names.ts`) and the
//      plan's deletion. If that transaction fails, the version just
//      placed in the store is removed again: the store keeps no index, so nothing is installed.
// The Rust commit runs on fin-node's worker thread; holding a SQLite transaction open across
// it would sweep unrelated writers on the connection into it, so the lock stands in for the
// transaction's isolation between steps 2 and 4.
import { type FinError, type InstalledRow, type PendingFound, type PluginInstallRequest, type PluginPlanRequest, type RefreshApplied, samePrincipal } from "@finisher/contracts";
import type { InstallPlan, InstalledPlugin } from "@finisher/core-types";
import { Effect, Exit, Semaphore } from "effect";
import { ulid } from "../control/ulid.ts";
import { attempt, attemptJson, finError, toFinError } from "../errors.ts";
import { agentsBase, baseOf, canonical, installedPlugin, type PlanDeps, precheck, registryFor, stagePlan } from "./plans.ts";
import { bundledAcks, pendingUpdates } from "./pending-updates.ts";
import { type AuditedBy, makeAdvisories } from "./advisories.ts";
import type { Audit } from "../control/audit.ts";
import { refreshUpdates } from "./refresh-updates.ts";
import { actorOf, type Asker } from "./registries.ts";
import type { PlanRow } from "./tables.ts";
import type { PluginHostHooks } from "./host/processes.ts";
import { commandNamesOf, type ManifestCommand } from "./command-names.ts";
import type { CommandsOf, ManifestCheck } from "./manifest-check.ts";
import type { PluginSuggestions } from "../reviews/suggestions.ts";
import { type AgentsChange, type AgentsPrior, agentsRecord, agentsSettable } from "./agent-access.ts";
import { egressDefault, installedBy, publisherScopes, removable, verifiedBy, whatItIs } from "./provenance.ts";

/** A version a refresh revoked. */
export type Revoked = RefreshApplied["revocations"][number];

/** What an approval did, for the audit log. */
export interface Installed {
  readonly action: InstallPlan["action"];
  readonly plugin: InstalledRow;
  readonly plan: InstallPlan;
  /** Set for third-party code (spec §3.1). */
  readonly thirdPartyCode?: { readonly accepted: boolean; readonly confined: boolean };
  /** "Agents may call this plugin unasked" changed (8J Task 2): audited `plugin.agents`. */
  readonly agents?: AgentsChange;
}

/** What an approval passes to `place` beyond the plan: the acceptances, and the agent-access answer. */
interface Acceptance {
  readonly copyleft: boolean;
  readonly thirdPartyCode: boolean;
  readonly agentsUnasked?: boolean | undefined;
}

export interface LifecycleDeps extends PlanDeps {
  /** Refreshes one registry (recording it); fails with the refresh's error. */
  readonly refreshOne: (id: string, by: Asker) => Effect.Effect<void, FinError>;
  /**
   * Runs after every change to the installed plugins, under the same lock, whether it
   * succeeded or not (so it reads what really is installed): the content consumers follow
   * the rows (Task 12a).
   */
  readonly changed?: Effect.Effect<void>;
  /** The audit log: revocations are audited in the step that applies them (`advisories.ts`). */
  readonly audit?: Pick<Audit, "appendStrict">;
  /**
   * The code plugins' processes (sp8b Task 5): stopped on disable, revocation, removal and an
   * update; asked whether a code plugin can be enabled here. Without it (8A's tests), code
   * plugins cannot be enabled (`PLUGIN_RUNTIME_UNAVAILABLE`).
   */
  readonly host?: PluginHostHooks;
  /**
   * Why an installed plugin cannot be enabled here (`makeManifestCheck`): asked on every enable,
   * content packs included, with or without a code-plugin host (#300).
   */
  readonly manifestCheck: ManifestCheck;
  /** The placed version's command names (#550), recorded with its row; read for code plugins only. */
  readonly commandsOf: CommandsOf;
  /** Where suggestions live (5E Decision 11): review items. */
  readonly suggestions: PluginSuggestions;
}

const notInstalled = (id: string) => finError("PLUGIN_NOT_INSTALLED", `${id} is not installed`, { id }, "Check the plugin's id in the list of installed plugins.");

/** `plugin.enable {id, projectId}`: the project, and whether this server knows it. */
export interface ProjectEnable {
  readonly projectId: string;
  readonly known: boolean;
}

/**
 * Why `plugin.enable {id, projectId}` cannot end a crash loop in that project (8J Task 1), or
 * `undefined`: it ends one project's loop of an active, enabled plugin, nothing else. A revoked,
 * disabled or server-wide crash-looped plugin is refused with what is true of it; a project
 * with no loop of the plugin is refused `INVALID_REQUEST` (`unknownProject` when this server
 * does not know it either). A loop of a project since deleted still ends.
 */
export function projectEnableRefusal(row: InstalledRow, project: ProjectEnable, looped: boolean): FinError | undefined {
  const { id } = row;
  const p = project.projectId;
  if (row.state === "revoked") return finError("PLUGIN_REVOKED", `${id} ${row.version} was revoked by a signed advisory, in every project`, { id, version: row.version }, "Install a version the advisory does not name.");
  if (row.state === "crashLoop") return finError("PLUGIN_CRASH_LOOP", `${id} is in a crash loop on the whole server, not in one project`, { plugin: id }, `fix the plugin's crash and enable it again (finisherd plugin enable ${id}); this ends its crash loop everywhere`);
  if (!row.enabled || row.state !== "active") return finError("PLUGIN_DISABLED", `${id} is disabled on the whole server, not in one project`, { id }, `enable it (finisherd plugin enable ${id})`);
  if (looped) return undefined;
  return project.known
    ? finError("INVALID_REQUEST", `${id} is not in a crash loop in project ${p}: it already runs there`, { field: "projectId", reason: "noCrashLoop", projectId: p }, "Nothing to enable; `finisherd plugin ls` lists the projects a plugin is looped in.")
    : finError("INVALID_REQUEST", `there is no project ${p} on this server`, { field: "projectId", reason: "unknownProject", projectId: p }, "Check the project's id (`fin project list`).");
}

export function makeLifecycle(deps: LifecycleDeps) {
  const { native, tables, clock } = deps;
  const names = commandNamesOf(tables.store);
  const pending = pendingUpdates(tables);
  const acks = bundledAcks(tables);
  const lock = Semaphore.makeUnsafe(1);
  const locked = <A, E>(self: Effect.Effect<A, E>) => lock.withPermits(1)(deps.changed === undefined ? self : Effect.ensuring(self, deps.changed));
  /** A code plugin's processes stop (none run for content packs). */
  const stopCode = (id: string, opts?: Parameters<PluginHostHooks["stop"]>[1]) => (deps.host === undefined ? Effect.void : deps.host.stop(id, opts));
  const sameTree = (a: { readonly version: string; readonly treeHash: string }, b: { readonly version: string; readonly treeHash: string }) => a.version === b.version && a.treeHash === b.treeHash;
  /** A failed approval removes only the tree its commit created (8H Task 8), never one already there: the installed row's, or one with no row. */
  const rollback = (placed: InstalledPlugin, prev: { readonly dir: string } | undefined) =>
    placed.created !== true || prev?.dir === placed.dir ? Effect.void : Effect.ignore(attempt(() => native.removeTree(placed.id, placed.version, placed.treeHash, placed.dir, false)));
  /**
   * Set when the start sweep could not delete the plans a previous process stored (#580): the
   * plans this process made since. Any other plan is refused at approval instead, so a failed
   * sweep keeps its rule without blocking start, whatever the clock did across the restart.
   */
  let madeHere: Set<string> | undefined;
  const stagedHere = (e: Effect.Effect<InstallPlan, FinError>) => Effect.tap(e, (p) => Effect.sync(() => madeHere?.add(p.planId)));

  const { applyAdvisories, refreshAndRevoke } = makeAdvisories({ native, tables, clock, stopCode, audit: deps.audit ?? { appendStrict: () => undefined } });
  /**
   * What runs first in an approval or an enable (`applyAdvisories`): `required` is the registry
   * of the plugin the step is for, read when the step runs; failing to read it fails the step.
   */
  const appliedFirst = (by: AuditedBy | undefined, required: () => string | undefined) => Effect.suspend(() => applyAdvisories(by, required()));

  /** Refreshes `registry` for a plan and applies its advisories (never an automatic update). */
  const refreshForPlan = (registry: string, by: Asker): Effect.Effect<Revoked[], FinError> =>
    locked(
      Effect.gen(function* () {
        const { refreshed, revoked } = yield* refreshAndRevoke(by, deps.refreshOne(registry, by));
        return Exit.isSuccess(refreshed) ? revoked : yield* Effect.failCause(refreshed.cause);
      }),
    );

  const plan = (req: PluginPlanRequest, by: Asker): Effect.Effect<{ plan: InstallPlan; revoked: Revoked[] }, FinError> =>
    Effect.gen(function* () {
      const installed = tables.installedFull(req.id);
      const refused = precheck(req, by, installed);
      if (refused !== undefined) return yield* Effect.fail(refused);
      const registry = yield* registryFor(deps, req, installed);
      const revoked = yield* refreshForPlan(registry, by);
      return { plan: yield* stagedHere(stagePlan(deps, req, by, registry)), revoked };
    });

  /** Steps 1–4 of an approval (see the file comment); the caller holds the lock. */
  const commit = (req: PluginInstallRequest, by: Asker): Effect.Effect<Installed, FinError> =>
    Effect.gen(function* () {
      const row = tables.plan(req.planId);
      if (row === undefined) return yield* Effect.fail(finError("PLAN_EXPIRED", `no plan ${req.planId}: it expired, was used or was never made`, { reason: "missing" }, "Make a new plan."));
      if (clock() >= row.expiresAt) {
        tables.deletePlan(row.id);
        yield* Effect.ignore(attempt(() => native.discardPlan(row.id)));
        return yield* Effect.fail(finError("PLAN_EXPIRED", `plan ${row.id} expired`, { reason: "expired", expiresAt: row.expiresAt }, "Make a new plan."));
      }
      if (madeHere !== undefined && !madeHere.has(row.id)) {
        // Its slot of `TOO_MANY_PLANS` is freed too, as an expired plan's is.
        tables.deletePlan(row.id);
        yield* Effect.ignore(attempt(() => native.discardPlan(row.id)));
        return yield* Effect.fail(finError("PLAN_EXPIRED", `plan ${row.id} was made before the server started`, { reason: "beforeStart" }, "Make a new plan."));
      }
      // The row's `human` is whether a person was present at the plan (`Asker.present`, #242).
      if (!row.human || !by.present) {
        const who = row.human ? by.kind : row.byKind;
        return yield* Effect.fail(
          finError(
            "HUMAN_ONLY",
            row.human ? `${by.kind} principals cannot install plugins` : `this plan was not made by a person present (a ${row.byKind} principal${row.byKind === "console" || row.byKind === "local" || row.byKind === "device" ? " from an agent's process or a peer that could not be cleared" : ""}); only a plan a person made installs`,
            { tag: "plugin.install", reason: row.human ? "approver" : "planMaker", principal: who, where: "console" },
            "Only you, the owner of this Finisher server, can install plugins, from a plan you made: use the Finisher app or the server's console. If a tool or an agent asked for this, check that you want it before you do it yourself.",
          ),
        );
      }
      if (req.digest !== row.digest) return yield* Effect.fail(finError("PLAN_MISMATCH", "the digest is not this plan's", { reason: "digest" }, "Make a new plan."));
      if (row.registryId !== undefined && tables.rootOf(row.registryId) !== row.rootSha256) {
        return yield* Effect.fail(finError("PLAN_MISMATCH", `registry ${row.registryId} is not the registry the plan was made from`, { reason: "registry" }, "Make a new plan."));
      }
      const accept = { copyleft: req.accept?.copyleft === true, thirdPartyCode: req.accept?.thirdPartyCode === true, agentsUnasked: req.accept?.agentsUnasked };
      return yield* place(row, accept, req.autoUpdate, by);
    });

  /**
   * Steps 2–4 of an approval for a plan row that passed the checks of its maker: re-checks the
   * installed state, places the version in the store and writes the row and grants in one
   * transaction. Bundled installs at start come here too (Task 10), with the same lock and
   * the same rows; the caller holds the lock. `replaced`: a bundled rebuild's row, deleted before
   * its plan is placed, whose agent-access record the new row keeps (8J Task 2).
   */
  const place = (row: PlanRow, accept: Acceptance, autoUpdateReq: boolean | undefined, by: Asker, replaced?: AgentsPrior): Effect.Effect<Installed, FinError> =>
    Effect.gen(function* () {
      const changed = () => finError("PLAN_MISMATCH", `${row.pluginId}'s installed version or grants changed since the plan was made`, { reason: "installed" }, "Make a new plan.");
      if (baseOf(tables, row.pluginId) !== row.base) return yield* Effect.fail(changed());
      const staged = yield* attemptJson<InstallPlan>(() => native.stagedPlan(row.id));
      // "Agents may call this plugin unasked" from the plan and the installed row (8J Decision 4).
      const before = tables.installedOne(row.pluginId);
      const prior: AgentsPrior = replaced ?? { exists: before !== undefined, unasked: before?.agentsUnasked };
      const agents = agentsRecord(staged, accept.agentsUnasked, prior, installedBy.isApp(by));
      if ("code" in agents) return yield* Effect.fail(agents);
      const dirs = tables.installed().flatMap((p) => {
        const full = p.id === row.pluginId || !whatItIs.hasStoreFolder(p) ? undefined : tables.installedFull(p.id);
        return full === undefined ? [] : [full.dir];
      });
      // The root again, right before anything is placed (review, codex): registry add and remove
      // take this lock too (`exclusive`), so it is the root the approval checked.
      if (row.registryId !== undefined && tables.rootOf(row.registryId) !== row.rootSha256) {
        return yield* Effect.fail(finError("PLAN_MISMATCH", `registry ${row.registryId} is not the registry the plan was made from`, { reason: "registry" }, "Make a new plan."));
      }
      const placed = yield* attemptJson<InstalledPlugin>(() => native.commit(row.id, row.digest, JSON.stringify({ copyleft: accept.copyleft, thirdPartyCode: accept.thirdPartyCode }), JSON.stringify({ installedDirs: dirs }))).pipe(
        Effect.tapError((e) => Effect.sync(() => (e.code === "PLAN_EXPIRED" || (e.code === "PLAN_MISMATCH" && (e.details as { reason?: unknown } | undefined)?.reason !== "digest") ? tables.deletePlan(row.id) : undefined))),
      );
      const prev = tables.installedFull(row.pluginId);
      // The plan was checked against the host that made it; the one approving it may be another
      // build (a restart within the plan's life): the placed manifest is checked here too (#300).
      // A code plugin's command names are recorded with its row (#550; developer plugins never come here).
      const checked = { id: placed.id, source: placed.source, dir: placed.dir, kind: placed.kind };
      const commands: ManifestCommand[] = yield* Effect.andThen(deps.manifestCheck(checked), placed.kind === "code" ? deps.commandsOf(checked) : Effect.succeed([])).pipe(
        Effect.tapError(() =>
          Effect.sync(() => tables.deletePlan(row.id)).pipe(Effect.andThen(rollback(placed, prev))),
        ),
      );
      const now = clock();
      // A `disable` advisory that landed after the plan was made still stops this install from
      // enabling anything: the trusted metadata is read again here, under the lock (review M3).
      const advised = placed.registryId == null ? [] : yield* attemptJson<Revoked[]>(() => native.revocations(placed.registryId!, JSON.stringify([{ id: placed.id, version: placed.version }])));
      const revokedNow = advised.length > 0 || staged.warnings?.some((w) => w.code === "advisory" && w.details?.action === "disable") === true;
      const content = placed.kind === "content";
      // The owner's switch survives an update: a pack they turned off stays off, also a bundled
      // one that was revoked meanwhile (its `enabled` is still their choice, review M2).
      const keepOff = content && prev !== undefined && (prev.state === "disabled" || (prev.state === "revoked" && installedBy.byApp(prev) && !prev.enabled));
      // A code plugin installs disabled (8A); an approved update of one keeps what it had: an
      // enabled one stays enabled (the person approved the new version's plan), one in a crash
      // loop stays there until its owner enables it (sp8b Task 5).
      const codeOn = !content && prev !== undefined && prev.kind === "code" && prev.enabled && prev.state !== "revoked" && !revokedNow;
      const enabled = (content && !keepOff && !revokedNow) || codeOn;
      const state: InstalledRow["state"] = revokedNow ? "revoked" : codeOn && prev?.state === "crashLoop" ? "crashLoop" : enabled ? "active" : "disabled";
      const autoUpdate = content && (autoUpdateReq ?? prev?.autoUpdate ?? false);
      // A person's approval acknowledges an advisory's disable (8I Decision 7): a row that ends off
      // is theirs, unless this version is itself revoked and would otherwise be on (or was held).
      const wouldBeOn = content ? !keepOff : prev?.kind === "code" && (prev.enabled || prev.disabledBy === "advisory");
      const disabledBy = revokedNow && wouldBeOn ? ("advisory" as const) : ("person" as const);
      const fields = {
        id: placed.id,
        version: placed.version,
        source: placed.source,
        ...(placed.registryId == null ? {} : { registryId: placed.registryId }),
        ...(placed.targetSha256 == null ? {} : { targetSha256: placed.targetSha256 }),
        ...(row.rootSha256 === undefined || placed.registryId == null ? {} : { rootSha256: row.rootSha256 }),
        treeHash: placed.treeHash,
        dir: placed.dir,
        kind: placed.kind,
        enabled,
        state,
        autoUpdate,
        agentsUnasked: agents.value,
        disabledBy,
      };
      const grants = (placed.permissions ?? []).map(canonical);
      yield* Effect.try({
        try: () =>
          tables.store.tx(() => {
            if (baseOf(tables, row.pluginId) !== row.base) throw changed();
            if (prev === undefined) tables.addPlugin({ ...fields, installedBy: actorOf(by), installedAt: now });
            else tables.replacePlugin(fields, now);
            tables.setGrants(placed.id, placed.version, grants, actorOf(by), now);
            names.record(placed.id, commands, placed.version);
            tables.deletePlan(row.id);
            // Whatever was pending for it is installed or replaced now.
            pending.clear(placed.id);
          }),
        catch: toFinError,
      }).pipe(Effect.tapError(() => rollback(placed, prev)));
      // An installed plugin is no longer a suggestion (5E Decision 11).
      yield* Effect.ignore(Effect.try({ try: () => deps.suggestions.installed(placed.id), catch: toFinError }));
      // The old version's processes drain and stop: new jobs name the new version, so its key (sp8b Task 5).
      // A refill (the installed version planned as an install: its store folder was gone, #192) stops processes started from the old folder too.
      const refill = prev !== undefined && staged.action === "install";
      if (prev !== undefined && prev.kind === "code" && (prev.version !== placed.version || revokedNow || refill)) yield* stopCode(prev.id, { version: prev.version, drain: !revokedNow && !refill });
      // The version it replaced stays until the switch is recorded; its data stays too.
      if (prev !== undefined && prev.dir !== placed.dir && !sameTree(prev, placed)) yield* Effect.ignore(attempt(() => native.removeTree(prev.id, prev.version, prev.treeHash, prev.dir, false)));
      const third = staged.warnings?.find((w) => w.code === "thirdPartyCode");
      return {
        action: staged.action,
        plugin: tables.installedOne(placed.id)!,
        plan: staged,
        ...(third === undefined ? {} : { thirdPartyCode: { accepted: accept.thirdPartyCode, confined: third.details?.confined === true } }),
        ...(agents.change === undefined ? {} : { agents: agents.change }),
      };
    });

  /** A person's refresh: automatic content updates, and the updates that wait because they ask for more. */
  const autoUpdate = (id: string, by: Asker) =>
    refreshUpdates(
      {
        native,
        tables,
        clock,
        pending,
        stage: (pluginId, registry, asker) => stagedHere(stagePlan(deps, { id: pluginId, update: true, registry }, asker, registry, true)),
        commit: (p, asker) => commit({ planId: p.planId, digest: p.digest }, asker),
      },
      id,
      by,
    );

  const changeState = (id: string, enable: boolean, project?: ProjectEnable): Effect.Effect<InstalledRow, FinError> =>
    Effect.gen(function* () {
      const row = tables.installedOne(id);
      if (row === undefined) return yield* Effect.fail(notInstalled(id));
      if (enable && project !== undefined) {
        const refused = projectEnableRefusal(row, project, tables.crashLoops.looped(id, project.projectId));
        if (refused !== undefined) return yield* Effect.fail(refused);
        // One project's crash loop ends, and its count (8J Task 1, Decision 3); nothing else changes.
        tables.crashLoops.clear(id, project.projectId);
        deps.host?.enabled(id, project.projectId);
        return tables.installedOne(id)!;
      }
      if (enable) {
        if (row.state === "revoked") {
          return yield* Effect.fail(finError("PLUGIN_REVOKED", `${id} ${row.version} was revoked by a signed advisory`, { id, version: row.version }, "Install a version the advisory does not name."));
        }
        // There is no sandbox gate (owner decision 1). Without a host a code plugin has no
        // runtime; every plugin's stored manifest is checked against this host (platform, host
        // API and its `requires` ids, Node, `models`: sp8b Task 5, Decision 18, #300).
        if (row.kind === "code" && deps.host === undefined) {
          return yield* Effect.fail(
            finError("PLUGIN_RUNTIME_UNAVAILABLE", `${id} is a code plugin, and this server runs no code plugins`, { id, kind: "code" }, "Keep it installed: a later Finisher update can run it."),
          );
        }
        yield* deps.manifestCheck(tables.installedFull(id)!);
        // The owner's enable also clears a crash loop and its count: the server's, and every
        // project's and library's (8J Task 1).
        tables.store.tx(() => {
          tables.setState(id, true, "active", clock());
          tables.setProblem(id, null);
          tables.crashLoops.clear(id);
        });
        deps.host?.enabled(id);
      } else {
        // A crash-looped plugin keeps its `problem`: only the owner's enable clears it (Decision 15).
        // A person's disable of a revoked row keeps its state and acknowledges the advisory (8I Task 9).
        tables.setState(id, false, row.state === "revoked" ? "revoked" : "disabled", clock(), "person");
        if (row.kind === "code") yield* stopCode(id, { fail: finError(row.state === "revoked" ? "PLUGIN_REVOKED" : "PLUGIN_DISABLED", `${id} is ${row.state === "revoked" ? "revoked" : "disabled"}`, { plugin: id }) });
      }
      return tables.installedOne(id)!;
    });

  /** `plugin.agents.set` (8J Task 2): the person's "agents may call this plugin unasked". */
  const setAgents = (id: string, unasked: boolean): Effect.Effect<InstalledRow, FinError> =>
    Effect.gen(function* () {
      const row = tables.installedOne(id);
      if (row === undefined) return yield* Effect.fail(notInstalled(id));
      // A developer plugin stays ask (8J Task 2 review): its tree changes under the record with no
      // plan to reset it, so no one may set it unasked.
      if (!egressDefault.offered(row)) return yield* Effect.fail(finError("INVALID_REQUEST", `${id} is a developer plugin, so agents are always asked before calling it`, { field: "id", reason: "devPlugin" }, "Install it from a registry to choose."));
      const refused = agentsSettable(row, tables.grants(id));
      if (refused !== undefined) return yield* Effect.fail(refused);
      tables.setAgentsUnasked(id, unasked, clock());
      return tables.installedOne(id)!;
    });

  const remove = (id: string, purgeData: boolean): Effect.Effect<InstalledRow, FinError> =>
    Effect.gen(function* () {
      const row = tables.installedOne(id);
      if (row === undefined) return yield* Effect.fail(notInstalled(id));
      if (removable.disableOnly(row)) return yield* Effect.fail(finError("PLUGIN_BUNDLED", `${id} comes with Finisher and cannot be removed`, { id }, "Disable it instead."));
      if (row.kind === "code") yield* stopCode(id, { fail: finError("PLUGIN_NOT_FOUND", `${id} is not installed`, { plugin: id }) });
      const full = tables.installedFull(id);
      // Its command names stay, none live (#550, owner question (e)): a reinstall cannot shed a deny.
      // Its per-project crash loops go with it (8J Task 1); an update keeps them.
      // The row goes first (8H Task 8 review): a removal that fails after it leaves a folder no row
      // names, which the next start's reconcile removes, never a row without its tree.
      yield* Effect.try({ try: () => tables.store.tx(() => (tables.deletePlugin(id), tables.crashLoops.dropPlugin(id), names.uninstalled(id), pending.clear(id), acks.clear(id))), catch: toFinError });
      // A row whose store directory is already gone (a removal interrupted after it) is removed too.
      yield* attempt(() => native.removeTree(id, row.version, full?.treeHash ?? "", full?.dir ?? "", purgeData)).pipe(Effect.catchIf((e) => e.code === "PLUGIN_NOT_INSTALLED", () => Effect.void));
      return row;
    });

  /**
   * Installs or updates the bundled plugin `entry` from the app's resources `root` without a
   * person's approval: the app update was the approval, and the compiled-in hash the check
   * (Task 10, Decision 24). Same lock, plan row and place as an approval, made by `system:bundled`.
   * A widening is applied; the caller audits it with the plan's diff. Resolves to nothing when
   * the installed row already is this version and tree.
   */
  const installBundled = (root: string, entry: { readonly id: string; readonly version: string; readonly treeHash: string }, opts: { readonly refill?: boolean } = {}): Effect.Effect<Installed | undefined, FinError> =>
    locked(
      Effect.gen(function* () {
        let prev = tables.installedFull(entry.id);
        if (prev !== undefined && publisherScopes.heldElsewhere(prev)) {
          return yield* Effect.fail(finError("PLUGIN_ALREADY_INSTALLED", `${entry.id} is installed from elsewhere`, { id: entry.id }, "Remove it to use the one that comes with Finisher."));
        }
        // `refill` (#192): the installed version and tree, whose store folder is gone, placed again;
        // planned as an install with the row kept, so `place` keeps its switch (a guard stays on).
        const refill = opts.refill === true && prev !== undefined && prev.version === entry.version && prev.treeHash === entry.treeHash;
        // Another start of the same app got here first: nothing to do.
        if (!refill && prev !== undefined && prev.version === entry.version && prev.treeHash === entry.treeHash) return undefined;
        // The same version with other bytes (the app was rebuilt) is replaced, not updated: it
        // is planned as a fresh install over the kept row, and the old row and tree go only once
        // the new one is placed, checked and written (`place`), so a plan or a placement that
        // fails leaves the pack as it was (review M2; 8H Task 8 review). What the owner chose is kept.
        const rebuilt = !refill && prev !== undefined && prev.version === entry.version ? prev : undefined;
        const body = {
          id: entry.id,
          source: installedBy.appPlanSource(root),
          update: prev !== undefined && rebuilt === undefined && !refill,
          // An older app than the installed version (a rollback) installs its own version.
          allowDowngrade: prev !== undefined && rebuilt === undefined && !refill,
          ...(prev === undefined || rebuilt !== undefined || refill ? {} : { installed: installedPlugin(prev, tables.grants(entry.id), names.running(entry.id)) }),
          commandSets: names.sets(entry.id),
          // The record a replacement keeps unless the new version widens what agents reach (8J Task 2).
          ...(prev === undefined ? {} : { agents: agentsBase(tables, prev.id) }),
        };
        const plan = yield* attemptJson<InstallPlan>(() => native.plan(JSON.stringify(body)));
        const row: PlanRow = {
          id: plan.planId,
          digest: plan.digest,
          pluginId: plan.plugin.id,
          version: plan.plugin.version,
          ...installedBy.appPlanRow,
          action: plan.action,
          base: baseOf(tables, entry.id),
          unusable: false,
          createdAt: clock(),
          expiresAt: plan.expiresAt,
        };
        yield* Effect.try({ try: () => tables.addPlan(row), catch: toFinError });
        // `undefined` keeps the owner's automatic-update choice of the installed version.
        const kept: AgentsPrior | undefined = rebuilt === undefined ? undefined : { exists: true, unasked: rebuilt.agentsUnasked };
        const done = yield* place(row, { copyleft: false, thirdPartyCode: false }, rebuilt?.autoUpdate, installedBy.app, kept).pipe(
          Effect.tapError(() =>
            Effect.sync(() => tables.deletePlan(row.id)).pipe(Effect.andThen(Effect.ignore(attempt(() => native.discardPlan(row.id))))),
          ),
        );
        // A rebuilt pack the owner had switched off stays off.
        if (rebuilt !== undefined && !rebuilt.enabled && done.plugin.enabled) {
          tables.setState(entry.id, false, "disabled", clock(), "person");
          return { ...done, plugin: tables.installedOne(entry.id)! };
        }
        return done;
      }),
    );

  /** A bundled plugin whose resources no longer match the app: revoked, disabled. */
  const revokeBundled = (id: string): Effect.Effect<boolean> =>
    locked(
      Effect.sync(() => {
        const row = tables.installedOne(id);
        if (row === undefined || !verifiedBy.compiledHash(row) || row.state === "revoked") return false;
        // Only `state` changes: `enabled` stays the owner's choice, so the restore below puts
        // back what they had (review M2). Nothing is served while the state is `revoked`.
        return tables.setState(id, row.enabled, "revoked", clock());
      }),
    );

  /**
   * A revoked bundled plugin whose resources match the app again: back to what the owner had (on,
   * unless they switched it off). Turning it on is an enable: its installed manifest (the copy
   * that is served) must pass this host's check, or it stays revoked and the refusal is the
   * error (#300).
   */
  const restoreBundled = (id: string): Effect.Effect<"enabled" | "kept" | false, FinError> =>
    locked(
      Effect.gen(function* () {
        const row = tables.installedOne(id);
        if (row === undefined || !verifiedBy.compiledHash(row) || row.state !== "revoked") return false;
        const on = row.kind === "content" && row.enabled;
        // A refusal leaves it revoked and fails the sync's item, so the status names why.
        if (on) yield* deps.manifestCheck(tables.installedFull(id)!);
        if (!tables.setState(id, on, on ? "active" : "disabled", clock())) return false;
        return on ? "enabled" : "kept"; // "kept": the owner had it off, and it stays off
      }),
    );

  return {
    plan,
    installBundled,
    revokeBundled,
    restoreBundled,
    install: (req: PluginInstallRequest, by: Asker) => locked(Effect.andThen(appliedFirst(by, () => tables.plan(req.planId)?.registryId), commit(req, by))),
    /**
     * Runs `self` under the lock of approvals and commits, without their content resync: registry
     * add, remove and forget, so no registry changes between an approval's root check and the
     * placement it checked for (review, codex).
     */
    exclusive: <A, E>(self: Effect.Effect<A, E>): Effect.Effect<A, E> => lock.withPermits(1)(self),
    remove: (id: string, purgeData: boolean) => locked(remove(id, purgeData)),
    /** `project`: ends that project's crash loop alone (8J Task 1; `projectEnableRefusal`). */
    /** `by`: who asked, whom the sweep before it is audited as (the system without one). */
    enable: (id: string, project?: ProjectEnable, by?: AuditedBy) => locked(Effect.andThen(appliedFirst(by, () => tables.installedOne(id)?.registryId), changeState(id, true, project))),
    disable: (id: string) => locked(changeState(id, false)),
    setAgents: (id: string, unasked: boolean) => locked(setAgents(id, unasked)),
    /**
     * Refreshes `id` (`refresh`, the registry's own step, which commits its new trusted metadata)
     * and applies what it brought, in one critical section under the lock of approvals (review,
     * codex): an approval never reads advisories older than ones a refresh committed before its
     * write. A successful refresh revokes for anyone, and updates automatically and records the
     * updates that wait for a person. Nothing in it takes the lock again.
     */
    refreshApplying: <R extends { readonly kind: string }>(id: string, by: Asker, refresh: Effect.Effect<R>): Effect.Effect<{ result: R; revoked: Revoked[]; updated: Installed[]; pending: PendingFound[] }, FinError> =>
      locked(Effect.gen(function* () {
        const { refreshed, revoked } = yield* refreshAndRevoke(by, refresh);
        if (Exit.isFailure(refreshed)) return yield* Effect.failCause(refreshed.cause);
        const result = refreshed.value;
        // A refresh that failed after its commit still applied (and audited) its revocations.
        if (result.kind !== "refreshed") return { result, revoked, updated: [], pending: [] };
        return { result, revoked, ...(yield* autoUpdate(id, by)) };
      })),
    /** At start, before anything is served: the advisories a previous process left unapplied (`applyAdvisories`). */
    applyAdvisories: (): Effect.Effect<Revoked[], FinError> => locked(applyAdvisories()),
    suggest: (req: { readonly id: string; readonly reason: string; readonly projectId: string }, by: Asker): Effect.Effect<{ suggestionId: string }, FinError> =>
      Effect.try({
        try: () => deps.suggestions.suggest({ pluginId: req.id, projectId: req.projectId, reason: req.reason }, by),
        catch: toFinError,
      }),
    /**
     * The maker of plan `planId` gives it up: its row and staged files go, and its slot of
     * `TOO_MANY_PLANS` is free again (review M3). Only the principal who made it may, and a
     * person's plan only a person present (the same key from an agent's process may not, #579);
     * anyone else, and a plan that is gone, gets `PLAN_EXPIRED` alike.
     */
    discard: (planId: string, by: Asker): Effect.Effect<{ discarded: true }, FinError> =>
      Effect.gen(function* () {
        const row = tables.plan(planId);
        if (row === undefined || !samePrincipal({ kind: row.byKind, id: row.byId }, by) || (row.human && !by.present)) {
          return yield* Effect.fail(finError("PLAN_EXPIRED", `no plan ${planId}: it expired, was used or was never made`, { reason: "missing" }, "Make a new plan."));
        }
        tables.deletePlan(row.id);
        yield* Effect.ignore(attempt(() => native.discardPlan(row.id)));
        return { discarded: true as const };
      }),
    /**
     * Deletes expired plans' rows and fin-registry's expired staging; returns how many. At start
     * (`atStart`) every plan goes with its staged files: one a previous process stored may have
     * been recorded as a person's under an older build's rule (#242 review); a plan lives ten
     * minutes, so a restart only asks for a new one. When the database refuses that delete,
     * the sweep fails and those plans are refused at approval instead (#580).
     */
    sweep: ({ atStart = false }: { readonly atStart?: boolean } = {}): Effect.Effect<number, FinError> =>
      Effect.gen(function* () {
        let n = 0;
        if (atStart) {
          // A failure of the database is an error, not a defect: start goes on (`registries.ts`
          // logs it) and plans stored before now are refused at approval (#580).
          const ids = yield* Effect.try({ try: () => tables.deleteAllPlans(), catch: toFinError }).pipe(Effect.tapError(() => Effect.sync(() => (madeHere ??= new Set()))));
          for (const id of ids) {
            yield* Effect.ignore(attempt(() => native.discardPlan(id)));
            n++;
          }
        }
        n += yield* attempt(() => native.sweep());
        return n + (yield* Effect.try({ try: () => tables.deleteExpiredPlans(clock()), catch: toFinError }));
      }),
  };
}

export type Lifecycle = ReturnType<typeof makeLifecycle>;
