// Plugin hook handlers (7F plan Task 10, Decisions 19, 20; sp8 spec §3.6; replaces the 8B plan's
// Task 17 finisherd half): the hook engine's plugin layer (`PluginHookSource`).
//
// - **Rows:** every enabled, active code plugin's `contributes.hooks`, read from the installed
//   rows at each resolution (an enable, a disable, a crash loop, a revocation or an update shows at
//   the next event: `digest` is one read of the plugin rows and their states, called at every
//   dispatch). An enabled plugin that is not active (`crashLoop`, `revoked`) keeps its
//   `blockingBefore` handlers, which answer `closed` (`hooks/plugin-closed.ts`): a crash loop an
//   agent can cause never switches a guard off; only a person's disable or removal does. The
//   engine lets an advisory one (`onTimeout: allow`, not `PreMerge`/`PreRender`) lapse with a
//   notice (owner decision OD1); no job runs for either. A lapse rests on the manifest loaded for
//   the plugin's install identity (version, folder, recorded tree hash; #980 review), never the
//   engine's listing alone, and nothing is read from the package at the handler's turn: install
//   verified the tree, and the store is trusted as installed, as the code it runs is (no re-hash
//   before a start, Decision 16, `program.ts`). The row at the turn must still be that install
//   and the manifest must declare the handler `onTimeout: allow`; a changed install or a handler
//   no longer advisory blocks, no loaded manifest or any error while deciding blocks
//   `unreadable`. A plugin in a
//   crash loop in the event's project only (8J Task 1, `plugins/crash-loops.ts`) is active and
//   listed; at the run its `blockingBefore` handlers for that project's events block
//   `crashLoop` with the project named, its others lapse, and every other project's and the
//   server's events run as usual (a server-scoped event never meets a project's loop). A plugin a
//   signed advisory disabled (`disabledBy: advisory`, 8I Task 9) is held as an enabled `revoked`
//   one is, until a person disables it (`person`) or an approved reinstall clears the mark; a
//   `storeMissing` or `person` disable holds nothing (Decision 7). An enabled
//   plugin whose manifest cannot be read (or whose `hooks` list does not decode) stands as
//   `plugin:<id>/.manifest` on every blocking event its grants name, blocking `unreadable` (Decision 8), until the manifest reads again;
//   one whose store folder is gone (deleted before a start, which `store-sync.ts` keeps enabled for
//   a plugin with a blocking grant, or while the server runs: one `existsSync` a plugin at each
//   digest) stands the same way, blocking `storeMissing` ("plugin files missing: reinstall";
//   owner decision OD2, 7F plan Task 15) until it is reinstalled, or a person disables or removes it. A
//   version's manifest is read once (the store is fixed per version; `program.ts` reads it the
//   same way to start the process; install validated it). The engine orders them by plugin id,
//   then manifest order (`config.ts`).
// - **Stops** (8I Task 11b, `customise/hook-stops.ts`, checked at every run before anything
//   else): a person's own per-project off (`plugin.project.set`) stops the plugin's handlers for
//   that project's events, and `managed`'s `forbid.plugins` (or its `forbid.kinds` naming `hooks`,
//   Task 11c: every plugin's) everywhere; a stopped handler neither
//   runs nor blocks, a guard of a plugin that cannot run included. A profile or a project file
//   never stops one. A stop that cannot be read stops nothing.
// - **Who receives an event** (checked at every run, since grants change): the plugin is still
//   enabled and declares `(event, handler)`; a `hooks:observe` grant names the event; a developer
//   plugin (`source: dev`) never gets an `agent` or `mcp` principal's event (sp8b Decision 19);
//   the job's rights reach the event's project, and a server-scoped event (no project) reaches
//   only rights over every project (a person, `local`, `console`, the system): a project's agent
//   never sees the server's. Otherwise the handler does not run (`notReceived`), and no job is
//   submitted. `hooks:modify` grants nothing (Decision 19: no `modify` in v1).
// - **The run:** a `plugin.hook` v1 job (`jobs/kinds/plugin.hook.ts`) owned by the event's
//   principal, `via` the plugin, its rights the principal ∩ the grants (`rights.ts`; an agent's
//   branch reach its session's subtree; `systemInvoker` for system events), on the key's warm
//   process; params `HookRun {handler, request}` (`PluginHookRequest`: the project by id, never its
//   folder, #439; every path string in the payload its file name, #511, and each path inside a
//   longer string too, best effort under the host's folders, the event's project folder and
//   the server's library and linked folders and by shape, #545, #697, `forHandler`; a payload
//   over `PLUGIN_HOOK_PAYLOAD_BYTES` after that sent
//   as `{payloadOmitted, bytes}`, so the job's start fits the envelope's 1 MiB line). Cancelled at
//   the manifest's `timeoutS` counted from the submit (a `timeout` failure), or when the server
//   stops. Its host calls pin no branch: `project.snapshot`/`project.view` are refused (the
//   handler has the event's payload; least privilege), `log` and a granted `net` work.
// - **The answer** is size-checked as a command hook's stdout (at most 64 KiB of JSON as sent,
//   before control characters are stripped: `tooLarge`), then decoded and checked as its reply
//   (`checkReply`: no `modify`);
//   a job error is a failure by its code, never its text (on a blocking event it blocks unless
//   the manifest's `onTimeout` is `allow`: `hooks/engine.ts` `failsClosed`, owner 2026-11-15):
//   `PLUGIN_TIMEOUT` a `timeout`, `PLUGIN_CRASHED` an `exit`, the plugin's own answers (`PLUGIN_PROTOCOL
//   {unknownHook | badReply}`, its own error) `invalid`, anything else (not runnable, refused,
//   cancelled) `unavailable`.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { actsForAgent, type FinError, HOOK_CLASSES, HOOK_LIMITS, type HookEvent, isAgentSession, type JobView } from "@finisher/contracts";
import type { HookContribution, JobRights, Permission, PluginHookRequest } from "@finisher/core-types";
import { pluginRedactPaths } from "@finisher/fin-node";
import { Effect } from "effect";
import type { JobEngine } from "../../jobs/api.ts";
import { HOOK_KIND } from "../../jobs/kinds/plugin.hook.ts";
import type { ConfiguredHook, PluginHookRow } from "../../hooks/config.ts";
import type { HookAt } from "../../hooks/engine.ts";
import { LAPSES_WHEN_ADVISORY, PLUGIN_ALWAYS_CLOSED } from "../../hooks/plugin-closed.ts";
import { checkReply, type HookFailure, type HookFailureKind, type HookRun } from "../../hooks/process.ts";
import type { PluginHookSource } from "../../hooks/wiring.ts";
import type { InstalledFull, PluginTables } from "../tables.ts";
import { agentVisible, installedBy, whatItIs } from "../provenance.ts";
import { hostRoots } from "./log.ts";
import { grantsOf } from "../store-sync.ts";
import { finError } from "../../errors.ts";
import { type PolicyLatch, policyLatch } from "../../policy-latch.ts";
import { MANIFEST_FILE, storeDirOf } from "./program.ts";
import { type Invoker, reaches, type SessionReach, sessionReach } from "./rights.ts";

/** A handler's timeout without one in its manifest, and the most it may give (`DEFAULT_HOOK_TIMEOUT_S`, `MAX_HOOK_TIMEOUT_S`). */
export const DEFAULT_HOOK_TIMEOUT_S = 10;
export const MAX_HOOK_TIMEOUT_S = 60;
/**
 * A request's payload larger than this (JSON bytes) is sent as `{payloadOmitted, bytes}`: a job's
 * params are at most 512 KiB (fin-node's `MAX_PARAMS_BYTES`, so a `start` fits its 1 MiB line).
 */
export const PLUGIN_HOOK_PAYLOAD_BYTES = 384 * 1024;
const HANDLER = /^[a-z][a-z0-9-]{0,63}$/;
/** The synthetic handler of a plugin whose manifest cannot be read (no manifest handler can be named so: `HANDLER`). */
export const UNREADABLE = ".manifest";
const BLOCKING = (Object.keys(HOOK_CLASSES) as HookEvent[]).filter((e) => HOOK_CLASSES[e] === "blockingBefore");

export interface PluginHooksDeps {
  /** Links resolved. */
  readonly serverData: string;
  readonly tables: Pick<PluginTables, "installed" | "installedFull" | "grants">;
  /** `PluginHost.rightsOf`: the invoker ∩ the grants under its class's generation now. */
  readonly rightsOf: (invoker: Invoker, grants: ReadonlyArray<Permission>, sessionRoot?: SessionReach) => JobRights;
  /** The known roots of a payload about a project (`PluginHost.rootsOf`, #697); `hostRoots()` without one. */
  readonly rootsOf?: (projectId: string | undefined) => readonly string[];
  /** Whether the plugin is in a crash loop in a project's scope (`CrashLoops.looped`, 8J Task 1). */
  readonly looped?: (id: string, scope: string) => boolean;
}

/**
 * Why a plugin's handlers do not run for an event of `projectId` (`undefined`: a server-scoped
 * event), or `undefined` when nothing stops them (8I Task 11b, `customise/hook-stops.ts`).
 */
export type HookStop = (pluginId: string, projectId: string | undefined) => string | undefined;

/** The reasons a `HookStop` answers (`customise/hook-stops.ts`), which name who stopped it. */
export const STOPPED = {
  plugin: "managed-settings.json forbids the plugin",
  hooksKind: "managed-settings.json forbids the hooks kind",
  person: "a person switched the plugin off for this project",
} as const;

/** The refusal of a hook job whose handler was stopped after it was queued (`STOPPED`'s reason `why`). */
export function stoppedError(why: string, pluginId: string, projectId: string | undefined): FinError {
  const by = why === STOPPED.person ? "person" : "managed";
  return finError("PLUGIN_NOT_ENABLED_FOR_PROJECT", `${pluginId}'s hook handler does not run: ${why}`, {
    plugin: pluginId,
    ...(projectId === undefined ? {} : { projectId }),
    by,
    ...(why === STOPPED.hooksKind ? { kind: "hooks" } : {}),
  });
}

export interface PluginHooks extends PluginHookSource {
  /** The started job engine (`PluginHost.bind`); until then a handler's run is `unavailable`. */
  bind(engine: Pick<JobEngine, "submit" | "wait" | "cancel">): void;
  /** Stops a plugin's handlers from now on as `stop` says (`customise/wiring.ts`). */
  useStops(stop: HookStop): void;
  /**
   * The stops are installed later (`server.ts`, before the job engine starts): until `useStops`, a
   * hook job's prepare waits and its spawn is refused (`refusedNow`). The answer aborts the wait.
   */
  awaitStops(): () => void;
  /** Why plugin `id`'s hook job for `projectId` may not start a process now (the family's check before a spawn). */
  refusedNow(id: string, projectId: string | undefined): FinError | undefined;
  /**
   * Whether `id`'s installed manifest declares a handler on a blocking-before event (a manifest
   * that cannot be read counts: it stands on every blocking event); a plugin not installed, or
   * not a code plugin, declares none.
   */
  guards(id: string): boolean;
}

const notReceived = (detail: string): HookRun => ({ notRun: "notReceived", detail });
const failure = (kind: HookFailureKind, detail: string, started = false): HookFailure => ({ kind, detail, ...(started ? { started: true as const } : {}) });

/**
 * A manifest's hooks as validated at install; none when it names no `hooks`. A `hooks` list that
 * does not decode (an entry with a bad `onTimeout`, an unknown event, ...: the store was edited)
 * is `undefined`, as an unreadable manifest: its guards must not drop silently (Decision 8).
 */
function hooksOfManifest(raw: unknown): readonly HookContribution[] | undefined {
  const hooks = (raw as { contributes?: { hooks?: unknown } } | null)?.contributes?.hooks;
  if (hooks === undefined) return [];
  if (!Array.isArray(hooks)) return undefined;
  const ok = hooks.every((h: Partial<HookContribution> | null) => {
    if (h === null || typeof h !== "object" || typeof h.event !== "string" || !Object.hasOwn(HOOK_CLASSES, h.event)) return false;
    if (typeof h.handler !== "string" || !HANDLER.test(h.handler)) return false;
    if (h.onTimeout !== undefined && h.onTimeout !== "allow" && h.onTimeout !== "block") return false;
    return h.timeoutS === undefined || (Number.isInteger(h.timeoutS) && h.timeoutS >= 1 && h.timeoutS <= MAX_HOOK_TIMEOUT_S);
  });
  return ok ? (hooks as HookContribution[]) : undefined;
}

const timeoutOfEntry = (c: HookContribution): number => Math.min(MAX_HOOK_TIMEOUT_S, c.timeoutS ?? DEFAULT_HOOK_TIMEOUT_S);

/** The failure a job error comes to, by its code (Decision 3); never the plugin's text. */
export function jobFailure(e: { readonly code: string; readonly details?: unknown }): HookFailure {
  const reason = (e.details as { reason?: unknown } | null | undefined)?.reason;
  const detail = typeof reason === "string" && /^[A-Za-z][A-Za-z0-9]{0,63}$/.test(reason) ? `${e.code} ${reason}` : e.code;
  switch (e.code) {
    case "PLUGIN_TIMEOUT":
    case "JOB_TIMEOUT":
      return failure("timeout", detail);
    case "PLUGIN_CRASHED":
      return failure("exit", detail);
    // The plugin entered a crash loop or was revoked while the job waited: as an inactive plugin's handler.
    case "PLUGIN_CRASH_LOOP": {
      const projectId = (e.details as { projectId?: unknown } | null | undefined)?.projectId;
      return { ...failure("unavailable", detail), closed: "crashLoop", ...(typeof projectId === "string" ? { closedProject: projectId } : {}) };
    }
    case "PLUGIN_REVOKED":
      return { ...failure("unavailable", detail), closed: "revoked" };
    case "PLUGIN_PROTOCOL":
    case "PLUGIN_COMMAND_FAILED":
      return failure("invalid", detail, true);
    default:
      return failure("unavailable", detail);
  }
}

/** Each event payload's redacted JSON and the roots it was redacted under. */
export type RedactionMemo = WeakMap<object, { readonly roots: readonly string[]; readonly json: string }>;

/**
 * `req` as its plugin handler receives it: every string in its payload outside the project is
 * its file name (#511, `fin_core::plugin_paths::redact_value`), and each path inside a longer
 * string too (#545, best effort: under `roots`, the host's folders, the event's project folder
 * and the server's library and linked folders (#697), exactly; elsewhere by a
 * conservative shape scan); once per event payload and roots (`memo`). Then a payload too large
 * for one envelope line is replaced, as a command hook's stdin does, by the redacted size.
 * Throws when the payload cannot be redacted: it is never sent as it was.
 */
export function forHandler(req: PluginHookRequest, memo: RedactionMemo, roots: readonly string[] = hostRoots()): PluginHookRequest {
  const p = req.payload;
  if (p === undefined) return req;
  const keyed = typeof p === "object" && p !== null;
  const kept = keyed ? memo.get(p) : undefined;
  let json = kept?.roots === roots ? kept.json : undefined;
  if (json === undefined) {
    // Lone surrogates (a cut emoji) as U+FFFD: serde refuses them, and that would fail every guard.
    json = pluginRedactPaths(
      JSON.stringify(p, (_k, v: unknown) => (typeof v === "string" ? v.toWellFormed() : v)),
      roots,
    );
    if (keyed) memo.set(p, { roots, json });
  }
  const bytes = Buffer.byteLength(json);
  return bytes > PLUGIN_HOOK_PAYLOAD_BYTES ? { ...req, payload: { payloadOmitted: true, bytes } } : { ...req, payload: JSON.parse(json) as unknown };
}

export function makePluginHooks(d: PluginHooksDeps): PluginHooks {
  let engine: Pick<JobEngine, "submit" | "wait" | "cancel"> | undefined;
  let stops: HookStop | undefined;
  /** Set while the stops are announced and not installed (`awaitStops`). */
  let stopsLatch: PolicyLatch | undefined;
  const stopNow = (id: string, projectId: string | undefined): FinError | undefined => {
    const why = stoppedFor(id, projectId);
    return why === undefined ? undefined : stoppedError(why, id, projectId);
  };
  /**
   * Why `id`'s handlers do not run for an event of `projectId`: a person's per-project off,
   * `managed` (`useStops`). A stop that cannot be read stops nothing: a guard is never lifted
   * because a record failed to read.
   */
  const stoppedFor = (id: string, projectId: string | undefined): string | undefined => {
    try {
      return stops?.(id, projectId);
    } catch {
      return undefined;
    }
  };
  /** Each install's hooks (`keyOf`), read once. */
  const manifests = new Map<string, readonly HookContribution[]>();

  /** Whether `r`'s guards stand: it is enabled, or a signed advisory disabled it (8I Decision 7). */
  const held = (r: { readonly kind: string; readonly enabled: boolean; readonly disabledBy?: string | undefined }): boolean => r.kind === "code" && (r.enabled || r.disabledBy === "advisory");
  /** Enabled (or advisory-held) code plugins, active or not (an inactive one's blocking handlers stand: `hooks/plugin-closed.ts`). */
  const enabled = () => d.tables.installed().filter(held);
  const closedState = (state: InstalledFull["state"]): HookFailure["closed"] => (state === "crashLoop" || state === "revoked" ? state : undefined);
  /**
   * The handlers of `row` that apply now: all of an active plugin's; only the blocking ones of an
   * enabled plugin that is not; and, for a manifest that cannot be read now, one synthetic
   * `UNREADABLE` handler on every blocking event (Decision 8's `<layer>.unreadable` for a plugin).
   */
  const applying = (row: InstalledFull, hooks: readonly HookContribution[] | undefined): readonly HookContribution[] => {
    if (hooks === undefined) return BLOCKING.map((event) => ({ event, handler: UNREADABLE }));
    if (row.state === "active") return hooks;
    return closedState(row.state) === undefined ? [] : hooks.filter((c) => HOOK_CLASSES[c.event as HookEvent] === "blockingBefore");
  };
  /** An install's identity: an update commits a new one (version, folder, tree hash) before the old folder goes. */
  const keyOf = (row: InstalledFull): string => `${row.id}\0${row.version}\0${row.dir}\0${row.treeHash}`;
  /** Versions (`<id>@<version>`) whose manifest could not be read at its last read. */
  const failed = new Set<string>();
  /** Whether `row`'s store folder is gone (a developer plugin's own folder is not the store's; a bad `dir` is `unreadable`'s). */
  const filesGone = (row: InstalledFull): boolean => {
    if (!whatItIs.hasStoreFolder(row)) return false;
    try {
      return !existsSync(storeDirOf(d.serverData, row));
    } catch {
      return false;
    }
  };

  /** A version's hooks; `undefined` while its manifest cannot be read (read again at each digest). */
  const hooksOf = (row: InstalledFull): readonly HookContribution[] | undefined => {
    const key = keyOf(row);
    const kept = manifests.get(key);
    if (kept !== undefined) return kept;
    let hooks: readonly HookContribution[] | undefined;
    try {
      hooks = hooksOfManifest(JSON.parse(readFileSync(join(storeDirOf(d.serverData, row), MANIFEST_FILE), "utf8")));
    } catch {
      hooks = undefined;
    }
    if (hooks === undefined) {
      failed.add(`${row.id}@${row.version}`);
      return undefined;
    }
    failed.delete(`${row.id}@${row.version}`);
    manifests.set(key, hooks);
    return hooks;
  };
  /** `:unreadable` while `r`'s manifest still cannot be read (tried again here, so a recovery re-resolves). */
  const readability = (r: { readonly id: string; readonly version: string }): string => {
    if (!failed.has(`${r.id}@${r.version}`)) return "";
    const full = d.tables.installedFull(r.id);
    return full === undefined || hooksOf(full) === undefined ? ":unreadable" : "";
  };

  /** `row`'s hooks now: none readable while its store folder is gone, though its manifest was read before. */
  const hooksNow = (row: InstalledFull): readonly HookContribution[] | undefined => (filesGone(row) ? undefined : hooksOf(row));

  const rowsOf = (): Array<{ readonly row: InstalledFull; readonly hooks: readonly HookContribution[] }> =>
    enabled()
      .map((r) => d.tables.installedFull(r.id))
      .filter((r): r is InstalledFull => r !== undefined && held(r))
      .map((row) => ({ row, hooks: applying(row, hooksNow(row)) }));

  /** Whether `at`'s event reaches `row`'s handlers under `rights` (see the module docs). */
  const receives = (row: InstalledFull, at: HookAt, rights: JobRights): string | undefined => {
    if (!agentVisible.toAgents(row) && actsForAgent(at.principal)) return "a developer plugin never gets an agent's events";
    if (at.projectId === undefined) return rights.projects === "all" ? undefined : "a server-scoped event reaches only rights over every project";
    return reaches(rights.projects, at.projectId) ? undefined : "the event's project is out of the invoker's reach";
  };

  /**
   * Whether `row` may lapse an advisory handler: exactly the rows whose guards stand (`held`): an
   * enabled one, or one a signed advisory revoked (`disabledBy: advisory`, `lifecycle.ts`
   * `revoke`). A person's disable, also of a revoked plugin, holds nothing and lapses nothing:
   * their choice wins (8I Decision 7).
   */
  const lapsable = (row: InstalledFull | undefined): row is InstalledFull => row !== undefined && held(row);

  /**
   * An inactive plugin's `closed` answer `r` for `h`, as a lapse is granted now (OD1, #980 review),
   * `row` the install `run` decided on: `advisory` only when the engine listed `h` with
   * `onTimeout: allow`, the plugin's row is still that install, and the manifest loaded for it
   * declares `h` so; the folder gone is `storeMissing`; no loaded manifest, or any error here,
   * `unreadable` (never a plain failure an advisory `allow` would let through); else `r` (it
   * blocks). `queued`: `r` is a job's refusal, and a revocation the row records as an advisory's
   * names itself.
   */
  const closedNow = (h: ConfiguredHook, r: HookFailure, row: InstalledFull, queued = false): HookFailure => {
    try {
      const advised = queued && r.closed === "revoked" && d.tables.installedFull(row.id)?.disabledBy === "advisory";
      const named = advised ? { ...r, closedBy: "advisory" as const } : r;
      if (named.closed === undefined || !LAPSES_WHEN_ADVISORY.has(named.closed) || h.onTimeout !== "allow" || PLUGIN_ALWAYS_CLOSED.has(h.event)) return named;
      const now = d.tables.installedFull(row.id);
      if (!lapsable(now) || keyOf(now) !== keyOf(row)) return named;
      if (filesGone(now)) return { ...failure(r.kind, r.detail), closed: "storeMissing", closedInstall: installedBy.facts(now) };
      const hooks = manifests.get(keyOf(now));
      if (hooks === undefined) return { ...failure(r.kind, "the plugin's manifest is not loaded for its install"), closed: "unreadable" };
      return hooks.some((c) => c.event === h.event && c.handler === h.id && c.onTimeout === "allow") ? { ...named, advisory: true } : named;
    } catch {
      return { ...failure(r.kind, "the plugin's lapse could not be decided"), closed: "unreadable" };
    }
  };

  /** Each event payload's redacted JSON, shared by the event's handlers (#511). */
  const redacted: RedactionMemo = new WeakMap();

  const runJob = async (e: NonNullable<typeof engine>, h: ConfiguredHook, row: InstalledFull, timeoutS: number, req: PluginHookRequest, at: HookAt, rights: JobRights, signal?: AbortSignal): Promise<HookRun> => {
    let request: PluginHookRequest;
    try {
      request = forHandler(req, redacted, d.rootsOf?.(at.projectId) ?? hostRoots());
    } catch (x) {
      // Under the handler's `onTimeout`: a guard blocks; the payload is never sent unredacted.
      const code = (x as Partial<FinError> | null)?.code;
      return failure("unavailable", typeof code === "string" ? `payload ${code}` : "payload");
    }
    let job: JobView;
    try {
      job = await Effect.runPromise(
        e.submit(
          { kind: at.principal.kind, id: at.principal.id },
          { kind: HOOK_KIND, params: { handler: h.id, request }, ...(at.projectId === undefined ? {} : { project: at.projectId }), via: { plugin: `${row.id}@${row.version}` }, rights, priority: "interactive", maxAttempts: 1 },
        ),
      );
    } catch (x) {
      return failure("unavailable", (x as Partial<FinError>).code ?? "submit failed");
    }
    const cancel = () => void Effect.runPromise(Effect.ignore(e.cancel(job.id)));
    signal?.addEventListener("abort", cancel, { once: true });
    try {
      if (signal?.aborted === true) cancel();
      const ended = await Effect.runPromise(Effect.result(e.wait([job.id], { timeoutMs: timeoutS * 1000 })));
      if (ended._tag === "Failure") {
        cancel();
        return ended.failure.code === "WAIT_TIMEOUT" ? failure("timeout", `no answer within ${timeoutS} s`) : failure("unavailable", ended.failure.code);
      }
      const done = ended.success[0];
      if (done?.state === "succeeded") {
        // The reply as sent, before decoding and stripping: a command hook's stdout cap.
        const bytes = Buffer.byteLength(JSON.stringify(done.result ?? null) ?? "");
        if (bytes > HOOK_LIMITS.stdoutBytes) return failure("tooLarge", `a reply over ${HOOK_LIMITS.stdoutBytes} bytes`, true);
        const r = checkReply(done.result);
        return "kind" in r ? { ...r, started: true } : r;
      }
      // The host's own stop refused or ended it (its prepare, its spawn, a person's off): not received,
      // whatever the stop says by the time this is read (8I review).
      if (done?.error?.code === "PLUGIN_NOT_ENABLED_FOR_PROJECT") return notReceived(done.error.message);
      if (done?.error !== undefined) return jobFailure(done.error);
      return failure("unavailable", signal?.aborted === true ? "the server is stopping" : `the job ended ${done?.state ?? "unknown"}`);
    } finally {
      signal?.removeEventListener("abort", cancel);
    }
  };

  return {
    bind(e) {
      engine = e;
    },
    useStops(stop) {
      stops = stop;
      stopsLatch?.open();
      stopsLatch = undefined;
    },
    awaitStops() {
      if (stops !== undefined) return () => {};
      const mine = policyLatch("the hook stops");
      stopsLatch = mine;
      return () => {
        mine.abort();
        if (stopsLatch === mine) stopsLatch = undefined;
      };
    },
    refusedNow: (id, projectId) =>
      stops === undefined && stopsLatch !== undefined
        ? finError(
            "WORKER_UNAVAILABLE",
            "a plugin's hook job is refused until the server has installed its hook stops",
            { family: "plugin", reason: "policyPending" },
            "this event's hook does not run; the next event's runs once the server has started",
          )
        : stopNow(id, projectId),
    stopped: (via, projectId) => {
      const id = via.lastIndexOf("@") > 0 ? via.slice(0, via.lastIndexOf("@")) : via;
      const pending = stops === undefined ? stopsLatch : undefined;
      return pending === undefined ? Effect.sync(() => stopNow(id, projectId)) : Effect.andThen(pending.wait(), Effect.sync(() => stopNow(id, projectId)));
    },
    guards(id) {
      const row = d.tables.installedFull(id);
      if (row === undefined || row.kind !== "code") return false;
      const hooks = hooksNow(row);
      return hooks === undefined || hooks.some((c) => HOOK_CLASSES[c.event as HookEvent] === "blockingBefore");
    },
    digest: () =>
      enabled()
        .map((r) => {
          const full = d.tables.installedFull(r.id);
          return `${r.id}@${r.version}:${r.source}:${r.state}:${r.disabledBy ?? ""}${full !== undefined && filesGone(full) ? ":storeMissing" : readability(r)}`;
        })
        .join("\n"),
    rows: (): PluginHookRow[] => rowsOf().flatMap(({ row, hooks }) => hooks.map((c) => ({ plugin: row.id, event: c.event as HookEvent, handler: c.handler, timeoutS: timeoutOfEntry(c), ...(c.onTimeout === undefined ? {} : { onTimeout: c.onTimeout }) }))),
    timeoutOf: (plugin, event, handler) => {
      const at = plugin.lastIndexOf("@");
      const row = at <= 0 ? undefined : d.tables.installedFull(plugin.slice(0, at));
      const c = row === undefined || `${row.id}@${row.version}` !== plugin ? undefined : hooksOf(row)?.find((x) => x.event === event && x.handler === handler);
      return c === undefined ? MAX_HOOK_TIMEOUT_S : timeoutOfEntry(c);
    },
    run: async (h, req, at, signal) => {
      const id = h.plugin;
      const row = id === undefined ? undefined : d.tables.installedFull(id);
      if (row === undefined || !held(row)) return notReceived("the plugin is not enabled");
      // A person's off for the event's project, or `managed` (8I Task 11b): neither runs nor blocks.
      const stopped = stoppedFor(row.id, at.projectId);
      if (stopped !== undefined) return notReceived(stopped);
      // Who disabled a held row (`advisory`), named in its block.
      const by = row.enabled ? {} : { closedBy: "advisory" as const };
      const gone = filesGone(row);
      const hooks = gone ? undefined : hooksOf(row);
      // A crash loop in the event's project alone (8J Task 1): a server-scoped event never meets one.
      const projectLoop = row.state === "active" && at.projectId !== undefined && d.looped?.(row.id, at.projectId) === true;
      const closed = gone ? "storeMissing" : hooks === undefined ? "unreadable" : (closedState(row.state) ?? (projectLoop ? "crashLoop" : undefined));
      if (row.state !== "active" && closed === undefined) return notReceived("the plugin is not enabled");
      const entry = applying(row, hooks).find((c) => c.event === h.event && c.handler === h.id);
      // The engine listed `h` earlier in this dispatch (#192 review): the plugin's files may have
      // gone, come back or changed (an update landing) since. On a blocking-before event none
      // lets the call through: a handler of a plugin that cannot run now stands as its blocker
      // whatever its id, and a listed handler the plugin no longer declares (a stand-in whose
      // plugin reads again, a guard the new version dropped or renamed) fails (closed) once,
      // as what replaces it was not listed.
      const blocking = HOOK_CLASSES[h.event] === "blockingBefore";
      // Observe, awaited and `PostCommand` handlers of a project's loop lapse, as an inactive plugin's do.
      if (closed !== undefined && !blocking) return notReceived(`the plugin is ${closed}`);
      const stale = entry === undefined && blocking && closed === undefined;
      if (entry === undefined && !(blocking && closed !== undefined) && !stale) return notReceived("the plugin does not declare this handler");
      const grants = grantsOf(d.tables.grants(row.id));
      if (!grants.some((g) => g.perm === "hooks:observe" && g.hooks.includes(h.event))) return notReceived("hooks:observe for the event is not granted");
      const rights = d.rightsOf(at.principal, grants, isAgentSession(at.principal) ? sessionReach(at.session) : undefined);
      const refused = receives(row, at, rights);
      if (refused !== undefined) return notReceived(refused);
      // Not active: a handler that would receive the event blocks instead of running (fails closed).
      if (closed !== undefined) {
        const where = projectLoop && closed === "crashLoop" && at.projectId !== undefined ? { closedProject: at.projectId } : {};
        return closedNow(h, { ...failure("unavailable", `the plugin is ${closed}`), closed, ...where, ...by, ...(gone ? { closedInstall: installedBy.facts(row) } : {}) }, row);
      }
      if (stale || entry === undefined) return failure("unavailable", "the plugin's files changed during this event");
      if (engine === undefined) return failure("unavailable", "the job engine is not running");
      const ran = await runJob(engine, h, row, timeoutOfEntry(entry), req, at, rights, signal);
      // Stopped while it waited or ran (8I review): the outcome is not received, never a block,
      // whether the job was refused at dispatch, cancelled by the person's off or answered.
      const late = stoppedFor(row.id, at.projectId);
      if (late !== undefined) return notReceived(late);
      // A failure because the folder went after the check above (before or while the job ran) is
      // the missing folder's, not a single failure an advisory `onTimeout: allow` would pass, nor a
      // refusal (`PLUGIN_CRASH_LOOP`, `PLUGIN_REVOKED`) that would lapse (#980 review).
      if ("kind" in ran && filesGone(row)) return { ...failure(ran.kind, ran.detail, ran.started === true), closed: "storeMissing", closedInstall: installedBy.facts(row) };
      if (!("kind" in ran)) return ran;
      // Revoked while the job ran: an advisory's disable names itself, as at the check above; a
      // refusal queued while the job waited lapses only while the row is still the install it ran.
      return closedNow(h, ran, row, true);
    },
  };
}
