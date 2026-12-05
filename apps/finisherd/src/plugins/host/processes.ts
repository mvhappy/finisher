// The plugin layer's hold on its processes (sp8b plan Task 5): the `plugin` family is
// registered with the job engine before it starts, then bound to it; the lifecycle stops a
// plugin's processes through it (disable, revocation, removal, crash loop: running jobs are
// cancelled and its warm processes get `shutdown`, then a kill after 2 s; an update drains the
// old version's), removes a stopped key's temp directory, checks a code plugin can be enabled
// on this host, and says whether its processes are confined. Only processes the engine started
// are touched.
//
// Authority keys (spec §3.3, Decision 28; `authority.ts`): the host owns the classes' policy
// generations (`control.db`'s `plugin_authority`). A credential minted or ended (an agent
// session tree that starts, gains a child or ends; an MCP credential revoked or expired) bumps
// its class, a device revoked bumps `person`; a bump retires the class's warm processes of
// older generations, then (once they and the class's running jobs are gone) removes their temp
// directories. The start sweeps them. `pluginData` (arch D53, #310, `plugin-data.ts`) is keyed
// by holder and never removed while the server runs: a holder whose last credential ended gets
// no directory, and its data goes at the next start, before any plugin process exists.
//
// Diagnostics (Task 15): the host, never a plugin, records `plugin.stats` each minute
// (`stats.ts`: calls, its jobs' timeouts and crashes, dropped log and stderr, egress) and
// `plugin.command` through `onCommandRun` (`command-journal.ts`); `worker.exit` and
// `plugin.exit` come from the job engine's sink (`jobs/journal-sink.ts`).
//
// Hook handlers (7F Task 10): `register` also registers the `plugin.hook` kind, which carries
// this host's handlers (`hooks.ts`, bound to the engine at `bind`) for the hook engine.
import { pluginRecordsOf } from "../agent-access.ts";
import { type FinError, isJobRights, type JobState, type JobView } from "@finisher/contracts";
import { advisoriesHold } from "../advisories.ts";
import { type Journal, pluginHostFeatures } from "@finisher/fin-node";
import { diagnostics } from "../provenance.ts";
import { Effect, Fiber } from "effect";
import type { CredentialChange } from "../../auth/credentials.ts";
import type { DeviceEvent } from "../../auth/devices.ts";
import type { Audit } from "../../control/audit.ts";
import type { ControlStore } from "../../control/db.ts";
import { finError } from "../../errors.ts";
import type { JobEngine } from "../../jobs/api.ts";
import type { KindRegistry } from "../../jobs/kinds.ts";
import { HOOK_KIND, pluginHookKind } from "../../jobs/kinds/plugin.hook.ts";
import { pluginUiKind } from "../../jobs/kinds/plugin.ui.ts";
import { makeUiDocuments, type UiDocuments, uiWorkerResult } from "../ui/documents.ts";
import type { UiHostCalls } from "../ui/host-calls.ts";
import { makePluginHooks } from "./hooks.ts";
import { RETIRE_GRACE_MS } from "../../jobs/warm-worker.ts";
import type { PluginTables } from "../tables.ts";
import { makeCrashLoop } from "./crash-loop.ts";
import { scopesOfJob } from "../../jobs/job-scope.ts";
import { PLUGIN_FAMILY, registerPluginFamily } from "./family.ts";
import { type Authority, type AuthorityGenerations, authorityOfWarmKey, classSlug, jobAuthority, storedGenerations } from "./authority.ts";
import { endsWithCredential, holderLive, holderOfClass, type HolderView, holderView, type LiveCredentials, migratePluginData, sweepHolderData, sweepReport } from "./plugin-data.ts";
import { pluginDataFor } from "./family.ts";
import { type CallDeps, makeHostCalls, PAGE_BYTES } from "./calls.ts";
import { bareKey, keyTmpDir, pluginWarmKey, principalClass, removeKeyTmp, sessionRoots, sessionRootsStrict } from "./keys.ts";
import { type EgressTestHooks, makeEgress } from "./egress.ts";
import { addLogRootSource, addLogRoots, makePluginLog, scrubLogText, type ServerLog } from "./log.ts";
import { makeProjectRoots, type PluginRootSource } from "./roots.ts";
import { type CommandRunEventLike, type CommandRunExtra, commandRunOf, journalPluginCommand } from "./command-journal.ts";
import { makePluginStats } from "./stats.ts";
import { forgetColdJob } from "./cold.ts";
import { crashLoopError, splitVia } from "./program.ts";
import type { JobRights, Permission, PluginContext } from "@finisher/core-types";
import { type Invoker, rightsFor, type SessionReach } from "./rights.ts";
import type { EnablerReach } from "../../library/stage-enablers.ts";

/**
 * The host API a code plugin must accept to be enabled (sp8b Decision 14): 1.2 consumes hooks
 * (7F Decision 20), 1.3 format templates (6E Task 2b), 1.4 analyzers (8C Task 15a), 1.5 model
 * schema 8 (7G Task 9), 1.6 a format template's `video.encoder` (6E Task 32), in step with
 * `fin_plugin_api::HOST_API` (a test pins them equal). It stays 1.6.0 for the rest of 1.x: an
 * additive step adds a feature id (arch D39, fin-node's `pluginHostFeatures`), never a minor.
 */
export const PLUGIN_HOST_API = "1.6.0";

/** What a job's `PluginContext` is built with (`contextOf`). */
export interface ContextOptions {
  readonly timeoutS: number;
  readonly locale?: string;
  /** A cold kind's handles beside `pkg`, `tmp` and `data` (their roots are set at spawn). */
  readonly handles?: PluginContext["handles"];
  /** The host runtimes the job may load (`onnxruntime` for a plugin with `models`). */
  readonly runtimes?: PluginContext["runtimes"];
}

/** What the lifecycle asks of the plugin processes. */
export interface PluginHostHooks {
  /**
   * Stops `id`'s processes (every version, or `version`'s); `drain` lets running jobs finish;
   * `fail`: its queued and paused jobs fail with it at once (the dispatch check stays the backstop).
   */
  stop(id: string, opts?: { readonly version?: string; readonly drain?: boolean; readonly fail?: FinError; readonly scope?: string }): Effect.Effect<void>;
  /** The owner enabled `id` (for one project's scope: `scope`): its crash count there starts again. */
  enabled(id: string, scope?: string): void;
  /** Whether plugin processes start under 7C's `plugin` profile on this host. */
  confined(): boolean;
}

/** The `<id>@<version>|…` part of a warm key (a confined key is `<project>/<key>`). */
export const keyPlugin = bareKey;

export interface PluginHostDeps {
  /** Links resolved. */
  readonly serverData: string;
  readonly control: ControlStore;
  readonly tables: PluginTables;
  readonly audit?: Audit;
  readonly clock?: () => number;
  /** How long a bump's drain waits (tests); `AUTHORITY_DRAIN_MS` by default. */
  readonly drainMs?: number;
  /** The server log plugins' `log` calls and stderr go to (Task 7); stderr of the host otherwise. */
  readonly log?: ServerLog;
  /** The broker's test hooks (`egress-test-hooks.ts`; refused outside a test-hooks build). */
  readonly egressHooks?: EgressTestHooks;
  /** The diagnostics journal: `plugin.stats` and `plugin.command` (Task 15). */
  readonly journal?: Pick<Journal, "enabled" | "training" | "recordPlugin">;
  /**
   * The credentials, when the server has them before the engine starts: `register` then sweeps
   * the `pluginData` of holders with no live credential before any job, and no directory is
   * made for one (review of #310). `watch`'s replace them.
   */
  readonly credentials?: LiveCredentials;
  /**
   * The server's roots (#697): a project's folder, and the open projects', libraries' and
   * linked folders', which hook payloads, pinned snapshots and the server log lose whole.
   * Absent (tests): the host's folders alone.
   */
  readonly roots?: PluginRootSource;
}

/** 5C's envelope line (Decision 5). */
const MESSAGE_BYTES = 1 << 20;

/** How long a retired authority's temp and data wait for its last job (a command's 60 s ceiling, plus grace). */
export const AUTHORITY_DRAIN_MS = 65_000;

/** What bumps the classes' generations (`watch`). */
export interface AuthoritySources {
  /** `list`: the live credentials (their `pluginData` holders stay; #310). */
  readonly credentials?: { onChange(f: (c: CredentialChange) => void): () => void } & LiveCredentials;
  readonly devices?: { onEvent(f: (e: DeviceEvent) => void): () => void };
}

export function makePluginHost(d: PluginHostDeps) {
  const keys = new Set<string>();
  let engine: JobEngine | undefined;
  const clock = d.clock ?? Date.now;
  const rootSessionOf = sessionRoots(d.control);
  const generations: AuthorityGenerations = storedGenerations(d.control);
  /** Root lookups that throw on a failure: a holder mapping is complete or not used (#310). */
  const rootLookup = sessionRootsStrict(d.control);
  /** The credentials the holders' liveness comes from (construction's, then `watch`'s). */
  let creds: LiveCredentials | undefined = d.credentials;
  /**
   * Their holders, cached until a credential changes, the first live one's clock expiry, or a
   * minute at most (a clock set back revives a credential with no change told; #310 reviews).
   */
  let cachedView: HolderView | undefined;
  let cachedUntil = 0;
  const view = (): HolderView | undefined => {
    if (cachedView !== undefined && clock() < cachedUntil) return cachedView;
    const v = creds === undefined ? undefined : holderView(creds, rootLookup);
    cachedView = v?.sessionsKnown === true ? v : undefined;
    if (cachedView !== undefined) cachedUntil = Math.min(cachedView.validUntil, clock() + 60_000);
    return v;
  };
  d.credentials?.onChange?.(() => void (cachedView = undefined));
  /** `pluginData` holders whose last credential ended: refused, removed at the next start (#310). */
  const endedHolders = new Set<string>();
  /** Destinations the start could not move the old layout into: never used before a later start does. */
  let blockedData: ReadonlySet<string> = new Set();
  let swept = false;
  /**
   * The start's sweep of holders with no live credential: once, and only before the engine is
   * bound, so no plugin process can be using a directory (none survives a restart). It is the
   * only place holder data is removed (design review of #310); it fails closed.
   */
  const sweepOnce = (): void => {
    if (swept || engine !== undefined || creds === undefined) return;
    const v = view();
    if (v === undefined) return;
    swept = true;
    sweepHolderData(d.serverData, v, (m) => serverLog("warning", m), (n, bytes) => serverLog("warning", sweepReport(n, bytes)));
  };
  /**
   * No `pluginData` directory for an ended holder, a `session-`/`cred-` holder known to have no
   * live credential, or an unmoved destination.
   */
  const refuseData = (holder: string, path: string): boolean => {
    if (blockedData.has(path)) return true;
    const live = holderLive(view(), holder);
    // A view that confirms the holder live wins over its mark (a mint whose lookup failed).
    if (live === true) endedHolders.delete(holder);
    return live === false || (live === undefined && endedHolders.has(holder));
  };
  /**
   * The crash-loop scopes (`scopesOfJob`) of the jobs each warm key was computed for: a scope's
   * loop stops the processes that served it, never by the key's project slot (8J Task 1). An
   * entry goes with its key (`forgetKey`, wherever `keys` drops one: a stop, a class's drain),
   * and one whose key never started a process goes at the next stop or drain that covers it.
   */
  const scopesOfKey = new Map<string, Set<string>>();
  const onJobKey = (key: string, job: JobView): void => {
    const set = scopesOfKey.get(key) ?? new Set<string>();
    for (const scope of scopesOfJob(job)) set.add(scope);
    scopesOfKey.set(key, set);
  };
  const forgetKey = (key: string): void => {
    keys.delete(key);
    scopesOfKey.delete(key);
  };
  /** Drops the scopes of keys `covered` names that no longer run: not in `keys`, no live process. */
  const pruneScopes = (covered: (key: string) => boolean, live: ReadonlySet<string>): void => {
    for (const key of [...scopesOfKey.keys()]) if (!keys.has(key) && !live.has(key) && covered(key)) scopesOfKey.delete(key);
  };
  /** Cold processes' keys and plugins by job (their calls and stderr), until the job ends. */
  const cold = new Map<string, { readonly key: string; readonly plugin: string }>();
  let callDeps: CallDeps | undefined;
  const warmKeyOf = (job: JobView): string => pluginWarmKey(job, rootSessionOf, generations);
  const serverLog: ServerLog = d.log ?? ((level, message) => void process.stderr.write(`finisherd: ${level}: ${message}\n`));
  const stats = makePluginStats({
    ...(d.journal === undefined ? {} : { journal: d.journal }),
    egress: () => egress.stats(),
    log: (m) => serverLog("warning", m),
    now: clock,
  });
  const removeLogRoots = addLogRoots([d.serverData]);
  const removeRootSource = d.roots === undefined ? () => {} : addLogRootSource(d.roots.serverDirs, d.roots.onChange);
  /** The known roots of a plugin text about a project (#697). */
  const rootsOf = makeProjectRoots(d.roots?.dirOf);
  const pluginLog = makePluginLog({
    write: serverLog,
    clock,
    bundled: (id) => diagnostics.inClear(d.tables.installedFull(id)),
    dropped: (plugin, what) => stats.dropped(plugin, what),
  });
  // Refusals go to the server log under the plugin's keyed id, scrubbed (never to the journal).
  const egressLog = (plugin: string, message: string): void => serverLog("warning", `[${pluginLog.name(plugin)}] ${scrubLogText(message)}`);
  const egress = makeEgress({ log: egressLog, ...(d.egressHooks === undefined ? {} : { hooks: d.egressHooks }) });
  const calls = makeHostCalls({ deps: () => callDeps, keyNow: warmKeyOf, coldKey: (job) => cold.get(job)?.key, log: pluginLog, egress, stats, rootsOf, ui: () => host.ui });
  const onStderr = (line: string, from: { readonly job?: string; readonly key?: string }): void => {
    const plugin = from.key !== undefined ? (keyPlugin(from.key).split("|")[0] ?? "") : (cold.get(from.job ?? "")?.plugin ?? "");
    pluginLog.stderr(from.key ?? `job:${from.job ?? ""}`, plugin, line);
  };

  /** A job's rights (Tasks 9, 10): `invoker` ∩ `grants` under its class's generation now. */
  const rightsOf = (invoker: Invoker, grants: ReadonlyArray<Permission>, sessionRoot?: SessionReach): JobRights => {
    const cls = principalClass({ kind: invoker.kind, id: invoker.id }, rootSessionOf);
    return rightsFor({ invoker, grants, class: cls, sessionRoot, generation: generations.of(cls) });
  };
  const looped = (id: string, scope: string): boolean => d.tables.crashLoops.looped(id, scope);
  const egressRecords = pluginRecordsOf(d.tables);
  const advisories = advisoriesHold(d.tables);
  const pluginHooks = makePluginHooks({ serverData: d.serverData, tables: d.tables, rightsOf, rootsOf, looped });

  const matcher = (id: string, version?: string) => (plugin: string) => (version === undefined ? plugin.startsWith(`${id}@`) : plugin === `${id}@${version}`);

  const stop: PluginHostHooks["stop"] = (id, opts = {}) =>
    Effect.gen(function* () {
      const e = engine;
      if (e === undefined) return;
      const ofPlugin = matcher(id, opts.version);
      // `scope` (a project's or a library's crash loop): only the jobs of that scope, and the
      // processes whose key served one (`scopesOfKey`).
      const scope = opts.scope;
      const mine = (j: JobView): boolean => j.via !== undefined && ofPlugin(j.via.plugin) && (scope === undefined || scopesOfJob(j).includes(scope));
      const ofKey = (key: string) => ofPlugin(keyPlugin(key).split("|")[0] ?? "") && (scope === undefined || scopesOfKey.get(bareKey(key))?.has(scope) === true);
      const each = (state: ReadonlyArray<JobState>, f: (id: string) => Effect.Effect<unknown, FinError>) =>
        Effect.gen(function* () {
          for (let cursor: string | undefined, page = 0; page < 100; page++) {
            const l = e.list({ state, limit: 500, ...(cursor === undefined ? {} : { cursor }) });
            for (const j of l.jobs) if (j.family === PLUGIN_FAMILY && mine(j)) yield* Effect.ignore(f(j.id));
            if (l.next === undefined) break;
            cursor = l.next;
          }
        });
      // Its queued jobs fail now, before a slot frees and before a running one is cancelled.
      const fail = opts.fail;
      if (fail !== undefined) yield* each(["queued", "paused"], (j) => e.failQueued(j, fail));
      // Its running jobs are cancelled (their processes are killed after the cancel grace).
      if (opts.drain !== true) yield* each(["running"], (j) => e.cancel(j));
      e.retireWarm(PLUGIN_FAMILY, ofKey);
      // Its warm processes exit within the grace (or are killed at its end).
      const live = () => e.workers().warm.filter((w) => w.family === PLUGIN_FAMILY && ofKey(w.key));
      for (let waited = 0; live().length > 0 && waited < RETIRE_GRACE_MS + 1500; waited += 50) yield* Effect.sleep(50);
      // A temp directory goes only once no process can use it. `keys` holds a key from the
      // family's `program()`, which the pool calls in the same turn as it lists the new worker,
      // so a key whose worker is still spawning is in `workers().warm` here and is kept. A
      // cold or drained job still running may use its key's: then nothing is removed now
      // (the next start's sweep does it).
      if (e.list({ state: ["running"], limit: 500 }).jobs.some((j) => j.family === PLUGIN_FAMILY && mine(j))) return;
      const still = new Set(live().map((w) => bareKey(w.key)));
      for (const key of [...keys]) {
        if (!ofKey(key) || still.has(key)) continue;
        forgetKey(key);
        // One attempt, in the same step as the liveness check above (no sleep a re-enable could
        // come through): Windows may still hold it (a closing handle), and then it is a leftover
        // that `keyTmpReady` removes before the key runs again (#497).
        if (!removeKeyTmp(keyTmpDir(d.serverData, key))) serverLog("warning", "a retired plugin key's temporary directory is still in use; it is removed before the key runs again");
      }
      pruneScopes(ofKey, still);
    });

  /** One drain per class at a time (a later bump joins it; `close` interrupts them all). */
  const drains = new Map<string, Fiber.Fiber<void>>();
  let closed = false;
  /** Interrupts every drain (their removals are left to the next start's sweep). */
  const close = (): Effect.Effect<void> =>
    Effect.suspend(() => {
      if (!closed) {
        removeLogRoots();
        removeRootSource();
        stats.stop();
        stats.flush();
      }
      closed = true;
      const all = [...drains.values()];
      drains.clear();
      return Effect.asVoid(Fiber.interruptAll(all));
    });

  /**
   * Waits until no warm process of `cls` older than its generation now is left and no job of
   * the class submitted before it runs (at most `AUTHORITY_DRAIN_MS`), then removes those older
   * generations' temp directories. A
   * bump during the wait moves the target on, so the newest generation's state is never
   * touched. On a timeout nothing is removed: the next start's sweep does it (as `stop` does).
   */
  const drain = (cls: string): Effect.Effect<void> =>
    Effect.gen(function* () {
      const slug = classSlug(cls);
      const older = (key: string, target: number) => {
        const a = authorityOfWarmKey(key);
        return a !== undefined && a.slug === slug && a.generation < target;
      };
      const busy = (e: JobEngine, target: number) =>
        e.workers().warm.some((w) => w.family === PLUGIN_FAMILY && older(w.key, target)) ||
        e.list({ state: ["running"], limit: 500 }).jobs.some((j) => j.family === PLUGIN_FAMILY && principalClass(j.owner, rootSessionOf) === cls && (isJobRights(j.rights) ? j.rights.generation < target : true));
      const e = engine;
      let waited = 0;
      for (;;) {
        const target = generations.of(cls);
        if (e !== undefined && busy(e, target)) {
          if (waited >= (d.drainMs ?? AUTHORITY_DRAIN_MS)) return;
          yield* Effect.sleep(50);
          waited += 50;
          continue;
        }
        // The check and the removal in one synchronous step: no bump can come between them.
        const done = yield* Effect.sync(() => {
          if (generations.of(cls) !== target) return false;
          const still = new Set(e?.workers().warm.map((w) => bareKey(w.key)) ?? []);
          for (const key of [...keys]) {
            if (!older(key, target) || still.has(key)) continue;
            forgetKey(key);
            removeKeyTmp(keyTmpDir(d.serverData, key));
          }
          pruneScopes((key) => older(key, target), still);
          return true;
        });
        if (done) return;
      }
    });

  /**
   * `cls`'s policy generation moves on (spec §3.3): its warm processes of older generations are
   * retired at once (a busy one after its job), then the class's drain (`drain`) removes their
   * temp. Resolves with the new generation once that drain ended.
   */
  const authorityChanged = (cls: string): Effect.Effect<number> =>
    Effect.gen(function* () {
      const generation = generations.bump(cls);
      const slug = classSlug(cls);
      engine?.retireWarm(PLUGIN_FAMILY, (key) => {
        const a = authorityOfWarmKey(key);
        return a !== undefined && a.slug === slug && a.generation < generation;
      });
      if (closed) return generation;
      let f = drains.get(cls);
      if (f === undefined) {
        // It yields first, so it is in `drains` before it can end (and remove itself).
        const started: Fiber.Fiber<void> = Effect.runFork(
          Effect.yieldNow.pipe(
            Effect.andThen(drain(cls)),
            Effect.ensuring(
              Effect.sync(() => {
                if (drains.get(cls) === started) drains.delete(cls);
              }),
            ),
          ),
        );
        drains.set(cls, started);
        f = started;
      }
      // An interrupted drain (`close`) is not this bump's failure.
      yield* Fiber.await(f);
      return generation;
    });

  const crashLoop = makeCrashLoop({
    tables: d.tables,
    clock,
    ...(d.audit === undefined ? {} : { audit: d.audit }),
    stop: (id) => void Effect.runFork(stop(id, { fail: crashLoopError(id) })),
    stopScope: (id, scope) => void Effect.runFork(stop(id, { scope, fail: crashLoopError(id, scope) })),
  });

  /** Checked render documents, out of the jobs' rows (8K Task 8, `plugins/ui/documents.ts`). */
  const uiDocuments = makeUiDocuments();

  const host = {
    /** The checked documents of `plugin.ui` jobs, for `ui.render` to take. */
    uiDocuments: uiDocuments as UiDocuments,
    /** Whether a library stage's enabler reaches its library (set by `handler-ctx.ts`): a stage's job is held at dispatch without it (`program.ts` `stageHeld`). */
    stageReach: undefined as EnablerReach | undefined,
    /** The UI host calls (8K Task 9): set by the UI service (`plugins/ui/rpc.ts`); unset, those calls are `PLUGIN_RUNTIME_UNAVAILABLE`. */
    ui: undefined as UiHostCalls | undefined,
    /**
     * Registers the `plugin` family and the `plugin.hook` and `plugin.ui` kinds (before the engine starts) and
     * empties the keys' temp and moves the `pluginData` layout before #310 (`registerPluginFamily`).
     */
    register(r: KindRegistry): void {
      // Before any job: the layout before #310 moves, then holders with no live credential go.
      blockedData = migratePluginData(d.serverData, (m) => serverLog("warning", m)).blocked;
      sweepOnce();
      registerPluginFamily(r, {
        serverData: d.serverData,
        installed: (id) => d.tables.installedFull(id),
        looped,
        // An agent's job runs only as its call was decided (8J Task 4 review, `program.ts` `egressRefusal`).
        records: (id) => egressRecords.of(id),
        stageReach: () => host.stageReach,
        // A trust root unread at start holds its plugins' jobs until a sweep reads it (review, codex).
        // A hook job of a handler stopped now (or before the stops are installed) starts no process (8I review).
        held: (row, job) => advisories(row) ?? (job.kind === HOOK_KIND ? pluginHooks.refusedNow(row.id, job.project) : undefined),
        onJobKey,
        rootSessionOf,
        generations,
        refuseData,
        onKey: (k, c) => {
          keys.add(k);
          if (c !== undefined) cold.set(c.job, { key: k, plugin: c.plugin });
        },
        onCall: calls.onCall,
        onStderr,
        workerResult: uiWorkerResult(uiDocuments, calls.pinAt),
      });
      r.registerKind(pluginHookKind({ contextOf: (job, o) => host.contextOf(job, o), source: pluginHooks }));
      // 8K Task 8: a surface's render (`plugins/ui/render.ts`).
      r.registerKind(pluginUiKind({ contextOf: (job, o) => host.contextOf(job, o) }));
    },
    /**
     * Bumps the classes' generations from the credentials and devices: a credential minted or
     * ended bumps its class (an agent's is its session tree's root), a device revoked `person`.
     * An end that leaves no live credential of its `pluginData` holder marks the holder ended:
     * it gets no directory again, and the next start removes its data. Returns the unsubscribe.
     */
    watch(src: AuthoritySources): () => void {
      const changed = (cls: string) => void Effect.runFork(authorityChanged(cls));
      const source = src.credentials;
      if (source !== undefined) creds = source;
      sweepOnce();
      const offs = [
        source?.onChange((c) => {
          cachedView = undefined;
          const cls = principalClass({ kind: c.kind, id: c.id }, rootSessionOf);
          const holder = holderOfClass(cls);
          if (c.change === "minted") endedHolders.delete(holder);
          // Only a holder known to have no live credential is marked.
          else if (endsWithCredential(holder) && holderLive(view(), holder) === false) endedHolders.add(holder);
          changed(cls);
        }),
        src.devices?.onEvent((ev) => {
          if (ev.kind === "revoked") changed("person");
        }),
      ];
      return () => {
        for (const off of offs) off?.();
        Effect.runFork(close());
      };
    },
    /** Stops the drains (`watch`'s unsubscribe does it too); call before the engine closes. */
    close,
    /** `cls`'s generation moves on now (`watch` calls it; tests too). */
    authorityChanged,
    /** The generations (tests; Task 7 compares a call's key with the job's live one). */
    generations,
    /** The authority `job` runs under now. */
    authorityOf: (job: JobView): Authority | undefined => jobAuthority(job, principalClass(job.owner, rootSessionOf), generations),
    /** `job`'s warm key now: a worker whose key differs serves a retired authority (Task 7). */
    warmKeyOf,
    /**
     * A command job's rights (Task 9): `invoker` ∩ `grants` under its class's generation now;
     * `sessionRoot` is an agent session's reach (`sessionReach`).
     */
    rightsOf,
    /** The plugins' hook handlers (7F Task 10): the hook engine's plugin layer. */
    pluginHooks,
    /** The known roots of a plugin text about a project: the host's folders and the server's roots (#697). */
    rootsOf,
    /** Serves host calls with `deps` (once the server's credentials, sessions and projects exist). */
    serve(deps: CallDeps): void {
      callDeps = deps;
    },
    /** The branch reach the host's calls check (`serve`'s), for a check before a job starts (#532). */
    reach: (): CallDeps["reach"] | undefined => callDeps?.reach,
    /** The host calls (tests). */
    calls,
    /** The egress broker: its per-plugin counters feed `plugin.stats` (Task 15). */
    egress,
    /** `plugin.stats`' counters (tests flush them). */
    stats,
    /**
     * Task 9's `onRun` hook (once per `plugin.command.run`, every outcome): records
     * `plugin.command` and counts the run in `plugin.stats`' `command` family; never throws.
     * The event carries the validated `args`, the `txId` and the op counts; `extra` overrides
     * them. A name that did not resolve (`PLUGIN_NOT_FOUND`) is journaled but not counted: no
     * plugin ran, and a mistyped id must not take a slot of the stats window.
     */
    onCommandRun(e: CommandRunEventLike, extra?: CommandRunExtra): void {
      const run = commandRunOf(e, extra);
      journalPluginCommand(d.journal, run, (m) => serverLog("warning", m));
      if (run.code !== "PLUGIN_NOT_FOUND") stats.call(run.plugin, "command", run.durationMs * 1000, run.code, 0, 0);
    },
    /**
     * `start.extra`'s `PluginContext` for `job` (Task 9's kind puts it in): the plugin, its
     * grants, its package, the caller's `pluginData` (with `fs pluginData`), the key's temp and the
     * host's feature ids (fin-node's `pluginHostFeatures`: the one set validation uses too).
     */
    contextOf(job: JobView, opts: ContextOptions): PluginContext {
      const { id, version } = splitVia(job.via?.plugin ?? "");
      const row = d.tables.installedFull(id);
      if (row === undefined || row.version !== version) throw finError("PLUGIN_NOT_FOUND", `${id}@${version} is not installed`, { plugin: id, version });
      const data = pluginDataFor({ serverData: d.serverData, rootSessionOf, refuseData }, job);
      return {
        hostApi: PLUGIN_HOST_API,
        plugin: { id, version },
        grants: isJobRights(job.rights) ? (job.rights.grants as PluginContext["grants"]) : [],
        // Handles, not paths (arch D46, #312); their roots reach the process at spawn (Task 7 part B).
        handles: {
          pkg: { kind: "dir", access: "read" },
          tmp: { kind: "dir", access: "readWrite" },
          ...(data === undefined ? {} : { data: { kind: "dir", access: data.write ? "readWrite" : "read" } }),
          // A cold kind's own (8C Task 15, `cold.ts`): `in`, `out`, `model:<id>`, `runtime:<name>`.
          ...opts.handles,
        },
        locale: opts.locale ?? "en",
        limits: { timeoutS: opts.timeoutS, messageBytes: MESSAGE_BYTES, pageBytes: PAGE_BYTES },
        ...(opts.runtimes === undefined || Object.keys(opts.runtimes).length === 0 ? {} : { runtimes: opts.runtimes }),
        features: pluginHostFeatures(),
      };
    },
    /** The `data` handle's directory for `job` (Task 7), created on first use; only with `fs pluginData`. */
    dataDirOf: (job: JobView) => pluginDataFor({ serverData: d.serverData, rootSessionOf, refuseData }, job),
    /**
     * Binds the started engine: stops go to it, its job ends feed the crash loop; the classes'
     * generations are raised to their queued jobs'.
     */
    bind(e: JobEngine): void {
      engine = e;
      pluginHooks.bind(e);
      e.onDone((job) => {
        calls.release(job.id);
        uiDocuments.ended(job.id);
        cold.delete(job.id);
        forgetColdJob(job.id);
        crashLoop.onDone(job);
        if (job.family === PLUGIN_FAMILY && job.via !== undefined) stats.jobEnded(job.via.plugin, job.error?.code);
      });
      if (!closed) stats.start();
      // A generation bump the store could not record must not be handed out again after a
      // restart: a job still queued under it raises its class back to it.
      for (let cursor: string | undefined, page = 0; page < 100; page++) {
        const l = e.list({ state: ["queued", "paused", "running"], limit: 500, ...(cursor === undefined ? {} : { cursor }) });
        for (const j of l.jobs) if (j.family === PLUGIN_FAMILY && isJobRights(j.rights)) generations.raise(principalClass(j.owner, rootSessionOf), j.rights.generation);
        if (l.next === undefined) break;
        cursor = l.next;
      }
    },
    /** The warm keys whose crash-loop scopes the host remembers (tests: the map never outgrows its keys). */
    scopedKeys: (): readonly string[] => [...scopesOfKey.keys()],
    hooks: { stop, enabled: (id: string, scope?: string) => crashLoop.clear(id, scope), confined: () => engine?.workers().caps.profiles.plugin === "enforced" } satisfies PluginHostHooks,
  };
  return host;
}

export type PluginHost = ReturnType<typeof makePluginHost>;
