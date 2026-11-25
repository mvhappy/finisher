// The hook engine (7F plan Task 4; Decisions 1, 3, 4, 5, 8, 18, 21; spec §9.1): which hooks run
// for an event, in what order, and what their replies come to.
//
// - **Order** (Decision 4): managed, user, project, local, plugin; file order within a layer
//   (`HookConfig.hooks`). `match` filters by the names the source gives (`HookAt.names`: the
//   call's command names, a job kind, `status.<s>`/`budget.<kind>`, an approval kind; a hook
//   with a `match` and no names does not run); `principals` filters `PreCommand`/`PostCommand`
//   (`agent` by default: only an agent's calls; `all`: everyone's).
// - **The chain** runs sequentially. By the event's class (Decision 1): `blockingBefore` stops
//   at the first block and answers it (`HookOutcome.blocked`: the caller refuses the action,
//   `HOOK_BLOCKED`, audited `hook.block`); `blockingAfter` (`PostCommand`) stops at the first
//   block, audited `{after: true}`, its reason a notice and handed to `SessionNotices.deliver`
//   (the command stands); `awaited` and `observe` ignore a block with an `ignoredBlock` notice,
//   counted, and go on. `context` texts join with a blank line, at most 64 KiB in all; a later
//   one that does not fit is dropped with a `contextDropped` notice. Each text (and each block
//   reason) has its host paths replaced by `<path>` as a failure's notice does (`#scrub`), and is
//   kept per hook (`contextTexts`) so the session labels it with its source.
// - **A plugin that is not active** (enabled, `crashLoop` or `revoked`): its `blockingBefore`
//   handlers answer `closed` and block with the state as reason (`plugin-closed.ts`).
// - **Failures** (Decision 3, owner 2026-11-15): a timeout or any other failure follows the
//   hook's `onTimeout` (a plugin handler's from its manifest); absent, `block` for `PreMerge`,
//   for `PreRender` in every layer, and for a plugin handler on every `blockingBefore` event,
//   else `allow` (`failsClosed`); a plugin handler's `allow` never loosens `PreMerge` or
//   `PreRender` (`PLUGIN_ALWAYS_CLOSED`). `block` answers `reason: "timeout" | "failed"` with the
//   failure (`HookBlock.failure`: its error names the hook and why, `plugin-closed.ts`).
//   A timeout writes a `HOOK_TIMEOUT` notice, any other failure a `failed` notice with the
//   failure's kind, detail and the start of its stderr (at most 512 bytes, `process.ts`,
//   control characters stripped: a person reads it in the session), server data, the home and
//   every other absolute path in both replaced by `<path>` (`stripRoots`): no host path
//   reaches a session. A hook that no longer
//   applies when its process would start (`HookNotRun`, the `applies` re-check) is skipped,
//   not a failure. An unreadable layer's synthetic hook (Decision 8) blocks with `reason:
//   "unreadable"`. An event in a project this server does not know fails each command hook
//   (`unavailable`).
// - **Off the caller's path** (`observe`: `PostCommand` and the observe-only events): one FIFO
//   per server, one event at a time, at most `HOOK_LIMITS.queue` waiting (the next is dropped
//   and counted). An event with no hook when it is observed is not queued (it takes no slot);
//   a queued event's hooks are resolved again when it is taken off the queue, so a
//   configuration change while it waits applies to it. Its outcome (context, a `PostCommand` block) goes to
//   `SessionNotices.deliver` (Task 6 steers or holds it).
// - **Freshness and cost** (Decision 5): every dispatch `stat`s each configuration file that
//   applies (managed, user, the local layer's, and the project's only while its trust record
//   holds a `hooksHash` other than `none`) and compares their `(ino, size, mtime, ctime)`, the
//   trusted hash, the project's folder and the plugins' digest with the per-project
//   `EventIndex` it keeps: unchanged, an event costs that and one `Map.get`, never a read, a
//   parse or a process. Anything changed re-resolves through `HookConfig` (which reads only
//   what changed). Not kept: a file changed within `RACY_MS` (re-resolved at every dispatch until
//   it is older), and a trusted project file whose hooks do not apply as trusted (a bound script
//   changed: re-checked at each dispatch until it is restored or re-trusted). A project script
//   edited while the index is kept is caught by the re-check before its process starts.
// - **The `fin` credential** (Task 5, Decision 11): a `fin: true` command hook's run takes its
//   credential from `credentials` (minted on first use, one per hook and project); every
//   resolution tells `credentials.retain` what applies now, so a hook that changed or is gone has
//   its credential ended at the next dispatch that sees it. **Recursion guard:** an event whose
//   principal is a hook credential (`isHook`) runs no hook (`fire` answers `{ran: 0}`, `observe`
//   queues nothing).
// - **The plugin layer** (Task 10, Decisions 19, 20): a plugin handler runs through
//   `PluginHookPort` as a `plugin.hook` job (`plugins/host/hooks.ts`), named
//   `plugin:<id>/<handler>` in `HOOK_BLOCKED`, notices and `contextHooks`; its `hook.block` row
//   keeps `hookId: <handler>` with `layer: plugin` and `pluginId`. It has no `spec`: `principals`
//   is `agent`, no `match`, the manifest's `timeoutS` and `onTimeout` (absent: blocking events
//   fail closed). A handler that does not receive the event (`notReceived`) is
//   skipped like a hook that no longer applies. It reads `forPlugin(req)`: the project by id,
//   never its folder (#439); a command hook always gets `project.dir` (it does not run without).
// - **Sandbox warning:** a hook that runs unconfined (`direct`) is logged once per server start
//   (`server.status` lists the `hook` profile's warning all along).
// - **Closing** (`close`, at server stop): the queue is dropped, running processes are killed
//   (their group, as at a deadline) and waited for, so their temps are removed; afterwards
//   nothing starts and each hook a dispatch finds is an `unavailable` failure under its
//   `onTimeout` (`failsClosed`: `PreMerge`, `PreRender` and a plugin's blocking handlers
//   block). `buildHooks` sweeps temps a crash left.
// - **Stats** (Decision 21): per event `runs` (hooks that started: a process, or a plugin
//   handler that answered; not a slot timeout, a missing program or a refused start), `blocks` (every block reply,
//   ignored ones included, and failures resolved to a block), `timeouts`, `failures`; `dropped`;
//   `unreadable` layers.
import { realpathSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { type FinError, HOOK_CLASSES, HOOK_LIMITS, type HookEvent, type HookLayer, isAgentSession, type Session } from "@finisher/contracts";
import type { HookRequest, HookSession, PluginHookRequest } from "@finisher/core-types";
import { Effect } from "effect";
import { RACY_MS } from "../agent/file-cache.ts";
import { globMatch } from "../agent/glob.ts";
import type { AuditInput } from "../control/audit.ts";
import { finError } from "../errors.ts";
import type { Invoker } from "../plugins/host/rights.ts";
import { stripRoots } from "../plugins/scrub.ts";
import type { ConfiguredHook, HookConfig } from "./config.ts";
import type { HookCredentialPort } from "./credential.ts";
import { failureBlockedError, type HookBlockFailure, PLUGIN_ALWAYS_CLOSED, type PluginBlockState, pluginBlockedError } from "./plugin-closed.ts";
import { type HookFailure, type HookFailureKind, type HookProcessDeps, type HookRun, HookSlots, isCommandHook, isNotRun, runCommandHook } from "./process.ts";

/**
 * Where an event happens and whose it is. No `projectId`: a server-scoped event (a call or a job
 * that names no project): only the managed, user and plugin layers apply, the request carries
 * no `project`, and a `fin` hook fails `unavailable` (its credential is a project's).
 */
export interface HookAt {
  readonly projectId?: string;
  readonly session?: Session;
  /**
   * The caller (a block is audited as theirs; `principals` filters on its kind): a principal, or
   * an invoker of no principal kind (`systemInvoker` for a system job's `JobDone`, Task 8).
   */
  readonly principal: Invoker;
  /** What a hook's `match` is tested against (Decision 6); none: hooks with a `match` do not run. */
  readonly names?: readonly string[];
}

export interface HookBlock {
  readonly hook: string;
  readonly reason: string;
  readonly layer: HookLayer;
  /** A plugin's handler that stands as a blocker because the plugin is not active (`reason` is its state). */
  readonly plugin?: { readonly id: string; readonly state: PluginBlockState; readonly install?: { readonly version: string; readonly bundled: boolean } };
  /** A failure resolved to a block (`reason` is `timeout` or `failed`): what failed. */
  readonly failure?: HookBlockFailure;
}

export interface HookOutcome {
  readonly blocked?: HookBlock;
  readonly context?: string;
  /** The hooks whose context is in `context`, in order. */
  readonly contextHooks?: readonly string[];
  /** Each of those hooks' own text, parallel to `contextHooks` (`context` joins them). */
  readonly contextTexts?: readonly string[];
  /** Hooks that started (`HookStats.runs`). */
  readonly ran: number;
}

/** What the engine writes into the session of an event (Task 6 turns them into `notice` nodes). */
export type HookNotice =
  | { readonly code: "HOOK_TIMEOUT"; readonly hook: string; readonly event: HookEvent; readonly layer: HookLayer; readonly timeoutS: number }
  | { readonly hook: HookNoticeOf<{ readonly failed: HookFailureKind; readonly detail: string; readonly stderr?: string }> }
  | { readonly hook: HookNoticeOf<{ readonly ignoredBlock: string }> }
  | { readonly hook: HookNoticeOf<{ readonly blocked: string }> }
  | { readonly hook: HookNoticeOf<{ readonly contextDropped: number }> };
type HookNoticeOf<T> = { readonly event: HookEvent; readonly id: string; readonly layer: HookLayer } & T;

/** The session side (Task 6 fills it; a no-op until then). */
export interface SessionNotices {
  notice(at: HookAt, notice: HookNotice): void;
  /** An outcome of an event run off the caller's path that carries context or a `PostCommand` block. */
  deliver(at: HookAt, event: HookEvent, outcome: HookOutcome): void;
}

/**
 * The plugin layer (Task 10, `plugins/host/hooks.ts`): one handler's run for a request, as a
 * `plugin.hook` job; `signal` aborts when the server stops (the job is cancelled).
 */
export interface PluginHookPort {
  run(h: ConfiguredHook, req: PluginHookRequest, at: HookAt, signal?: AbortSignal): Promise<HookRun>;
  /** Changes whenever the enabled plugins' hook rows do (called at every dispatch: cheap). */
  digest(): string;
}

/** How a hook is named in `HOOK_BLOCKED {hook}`, notices and `contextHooks`: a plugin handler's is `plugin:<id>/<handler>`. */
export const hookName = (h: Pick<ConfiguredHook, "id" | "plugin">): string => (h.plugin === undefined ? h.id : `plugin:${h.plugin}/${h.id}`);

export interface HookCounters {
  runs: number;
  blocks: number;
  timeouts: number;
  failures: number;
}

export interface HookStats {
  readonly events: Readonly<Record<HookEvent, Readonly<HookCounters>>>;
  readonly dropped: number;
  readonly unreadable: readonly HookLayer[];
}

export interface HookEngine {
  /** Blocking and awaited events: the caller waits for the outcome. */
  fire(event: HookEvent, at: HookAt, payload: unknown): Effect.Effect<HookOutcome>;
  /** `PostCommand` and observe-only events: queued; hooks resolved when it runs. */
  observe(event: HookEvent, at: HookAt, payload: unknown): void;
  stats(): HookStats;
}

/** A file's identity as the index keys it. */
export interface FileKey {
  readonly ino: number;
  readonly size: number;
  readonly mtimeMs: number;
  readonly ctimeMs: number;
}

export interface HookEngineDeps {
  readonly config: HookConfig;
  readonly serverData: string;
  readonly audit: { append(e: AuditInput): void };
  readonly notices?: SessionNotices;
  readonly plugins?: PluginHookPort;
  /** `fin` hooks' credentials and the recursion guard (absent: a `fin` hook fails `unavailable`). */
  readonly credentials?: HookCredentialPort;
  /** The process's other deps (the sandbox status, launcher, ACL broker; tests). */
  readonly process?: Partial<Omit<HookProcessDeps, "serverData" | "slots" | "recheck" | "onStart" | "credential">>;
  /** The server's process slots (default: `HOOK_LIMITS.processes`). */
  readonly slots?: HookSlots;
  /** A configuration file's key, `undefined` when there is none (tests count calls). */
  readonly stat?: (path: string) => FileKey | undefined;
  readonly log?: (message: string) => void;
}

/** The engine as `buildHooks` holds it: also waits for the queue (tests) and closes. */
export interface HookEngineImpl extends HookEngine {
  /** Resolves once the observe queue is empty and nothing runs. */
  settled(): Promise<void>;
  /** Drops what waits, stops taking events, and waits (at most 2 s) for the one running. */
  close(): Promise<void>;
}

const LAYERS: readonly HookLayer[] = ["managed", "user", "project", "local", "plugin"];
const EVENTS = Object.keys(HOOK_CLASSES) as HookEvent[];
/** Bytes of a failure's stderr a notice carries (`process.ts` keeps no more). */
const STDERR_BYTES = 512;
const CONTROL = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f]/g;
/** Kept indexes at most (past it the memo starts again). */
const MEMO_MAX = 1024;

/** `HOOK_BLOCKED {hook, reason}` (exit 7) for a block that refuses the action. */
export function hookBlockedError(event: HookEvent, b: HookBlock): FinError {
  if (b.plugin !== undefined) return pluginBlockedError(event, b, b.plugin);
  if (b.failure !== undefined) return failureBlockedError(event, b, b.failure);
  return finError("HOOK_BLOCKED", `the ${event} hook ${b.hook} blocked this: ${b.reason}`, { hook: b.hook, reason: b.reason, event, layer: b.layer }, "see the hook's reason; a person changes or removes the hook");
}

/**
 * Whether a failure answers `block` (Decision 3, owner 2026-11-15): the hook's `onTimeout`, else
 * `block` for `PreMerge`, for `PreRender` in every layer, and for a plugin handler on every
 * `blockingBefore` event (an agent must not get a call through by crashing a plugin's guard).
 * A plugin handler's `onTimeout: allow` never loosens `PreMerge` or `PreRender` (first-class
 * spec §14 item 16; coordinator decision 2026-11-17 on audit PLUG-5).
 */
const failsClosed = (h: ConfiguredHook, event: HookEvent) =>
  (h.plugin !== undefined && PLUGIN_ALWAYS_CLOSED.has(event)) ||
  (h.spec?.onTimeout ?? h.onTimeout ?? (event === "PreMerge" || event === "PreRender" || (h.plugin !== undefined && HOOK_CLASSES[event] === "blockingBefore") ? "block" : "allow")) === "block";

/** A hook's timeout in seconds, as configured (a plugin handler's from its manifest). */
const timeoutOf = (h: ConfiguredHook): number => h.spec?.timeoutS ?? h.timeoutS ?? HOOK_LIMITS.timeoutS.default;

/** `t` with `dir` and the paths below it (either separator) relative to it: a lint hook's file names stay useful. */
const relativeTo = (t: string, dir: string): string => {
  let out = t;
  for (const d of new Set([dir, dir.replaceAll("\\", "/")])) {
    if (d.length < 2) continue;
    const e = d.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    // A separator after it: `/`, and on Windows a `\` that does not escape a quote (`\"` in JSON text).
    const sep = process.platform === "win32" ? `(?:/|\\\\(?!["']))` : "/";
    out = out.replace(new RegExp(`${e}${sep}`, "g"), "").replace(new RegExp(`${e}(?![\\w.@~+-])`, "g"), ".");
  }
  return out;
};

/**
 * A plugin handler's request (fin-plugin-api's `From<HookRequest>`): the command hook's with
 * `project.dir` dropped, built field by field (a spread would carry `dir` through structural typing).
 */
export const forPlugin = (req: HookRequest): PluginHookRequest => ({
  event: req.event,
  v: req.v,
  ...(req.session === undefined ? {} : { session: req.session }),
  ...(req.project === undefined ? {} : { project: { id: req.project.id } }),
  payload: req.payload,
});

const sessionOf = (s: Session): HookSession => ({ id: s.id, role: s.role, mode: s.mode, harness: s.harness, ...(s.rootBranch === undefined ? {} : { rootBranch: s.rootBranch }) });

const defaultStat = (p: string): FileKey | undefined => statSync(p, { throwIfNoEntry: false });

interface Memo {
  readonly key: string;
  readonly index: ReadonlyMap<HookEvent, readonly ConfiguredHook[]>;
}

interface Queued {
  readonly event: HookEvent;
  readonly at: HookAt;
  readonly payload: unknown;
}

class Engine implements HookEngineImpl {
  readonly #d: HookEngineDeps;
  readonly #slots: HookSlots;
  readonly #stat: (path: string) => FileKey | undefined;
  readonly #memo = new Map<string, Memo>();
  readonly #unreadable = new Map<string, readonly HookLayer[]>();
  readonly #counters = Object.fromEntries(EVENTS.map((e) => [e, { runs: 0, blocks: 0, timeouts: 0, failures: 0 }])) as Record<HookEvent, HookCounters>;
  readonly #queue: Queued[] = [];
  /** Aborted by `close`: running processes are killed, none starts after it. */
  readonly #stopping = new AbortController();
  /** Hook runs under way (`close` waits for them, so their temps are removed). */
  readonly #running = new Set<Promise<unknown>>();
  #draining: Promise<void> | undefined;
  #dropped = 0;
  #warned = false;
  #closed = false;

  constructor(d: HookEngineDeps) {
    this.#d = d;
    this.#slots = d.slots ?? new HookSlots();
    this.#stat = d.stat ?? defaultStat;
  }

  fire(event: HookEvent, at: HookAt, payload: unknown): Effect.Effect<HookOutcome> {
    return Effect.suspend(() => {
      if (this.#d.credentials?.isHook(at.principal) === true) return Effect.succeed({ ran: 0 });
      const hooks = this.#applying(event, at);
      return hooks.length === 0 ? Effect.succeed({ ran: 0 }) : Effect.promise(() => this.#chain(event, at, payload, hooks));
    });
  }

  observe(event: HookEvent, at: HookAt, payload: unknown): void {
    if (this.#closed || this.#d.credentials?.isHook(at.principal) === true) return;
    // No hook for it now: it takes no queue slot (a hook added meanwhile does not see it).
    if (this.#applying(event, at).length === 0) return;
    if (this.#draining !== undefined) {
      if (this.#queue.length >= HOOK_LIMITS.queue) this.#dropped += 1;
      else this.#queue.push({ event, at, payload });
      return;
    }
    this.#draining = this.#drain({ event, at, payload });
  }

  async #drain(first: Queued): Promise<void> {
    // Never settles within `observe`: `#draining` is set before this clears it.
    await null;
    for (let item: Queued | undefined = first; item !== undefined && !this.#closed; item = this.#queue.shift()) {
      try {
        // Resolved now, not when it was queued (Decision 4).
        const hooks = this.#applying(item.event, item.at);
        if (hooks.length === 0) continue;
        const out = await this.#chain(item.event, item.at, item.payload, hooks);
        if (out.context !== undefined || out.blocked !== undefined) this.#d.notices?.deliver(item.at, item.event, out);
      } catch (e) {
        this.#d.log?.(`hooks: ${item.event} failed: ${e instanceof Error ? e.message : String(e)}`);
      }
    }
    this.#draining = undefined;
  }

  async settled(): Promise<void> {
    while (this.#draining !== undefined) await this.#draining;
  }

  async close(): Promise<void> {
    this.#closed = true;
    this.#queue.length = 0;
    // Kills the running processes (their group, as at a deadline); their temps are removed as they end.
    this.#stopping.abort();
    await Promise.allSettled([...this.#running]);
    const draining = this.#draining;
    if (draining !== undefined) await Promise.race([draining, new Promise((r) => setTimeout(r, 2_000).unref())]);
  }

  stats(): HookStats {
    // The server layers as they are now; each project's local layer as its last dispatch saw it.
    this.#index(undefined);
    const seen = new Set<HookLayer>(this.#unreadable.get("") ?? []);
    for (const [slot, layers] of this.#unreadable) if (slot !== "" && layers.includes("local")) seen.add("local");
    return {
      events: Object.fromEntries(EVENTS.map((e) => [e, { ...this.#counters[e] }])) as Record<HookEvent, HookCounters>,
      dropped: this.#dropped,
      unreadable: LAYERS.filter((l) => seen.has(l)),
    };
  }

  /** The hooks that run for `event` at `at`, from the kept index (Decision 5). */
  #applying(event: HookEvent, at: HookAt): readonly ConfiguredHook[] {
    const all = this.#index(at.projectId).get(event);
    if (all === undefined) return [];
    const commands = event === "PreCommand" || event === "PostCommand";
    return all.filter((h) => {
      if (commands && !isAgentSession(at.principal) && h.spec?.principals !== "all") return false;
      const match = h.spec?.match;
      return match === undefined || (at.names ?? []).some((n) => globMatch(match, n));
    });
  }

  /** The event index of a project (or of the server layers alone), re-resolved when a key changed. */
  #index(projectId: string | undefined): ReadonlyMap<HookEvent, readonly ConfiguredHook[]> {
    const slot = projectId ?? "";
    const src = this.#d.config.sources(projectId);
    const now = Date.now();
    let racy = false;
    const parts: string[] = [src.trusted ?? "", src.dir ?? "", this.#d.plugins?.digest() ?? ""];
    for (const p of src.paths) {
      let st: FileKey | undefined;
      try {
        st = this.#stat(p);
      } catch (e) {
        parts.push(`error:${String((e as { code?: unknown }).code ?? e)}`);
        continue;
      }
      if (st === undefined) {
        parts.push("absent");
        continue;
      }
      parts.push(`${st.ino}:${st.size}:${st.mtimeMs}:${st.ctimeMs}`);
      if (Math.max(st.mtimeMs, st.ctimeMs) >= now - RACY_MS) racy = true;
    }
    const key = parts.join("\0");
    const kept = this.#memo.get(slot);
    if (kept?.key === key) return kept.index;
    const resolved = this.#d.config.resolve(projectId);
    // The plugin rows changed between the key's digest and the resolution (a store folder went): not kept under that key (#192 review).
    if ((this.#d.plugins?.digest() ?? "") !== parts[2]) racy = true;
    this.#d.credentials?.retain(projectId, resolved.hooks);
    const index = new Map<HookEvent, ConfiguredHook[]>();
    for (const h of resolved.hooks) {
      const list = index.get(h.event);
      if (list === undefined) index.set(h.event, [h]);
      else list.push(h);
    }
    if (this.#unreadable.size >= MEMO_MAX) this.#unreadable.clear();
    this.#unreadable.set(slot, [...new Set(resolved.hooks.filter((h) => h.unreadable === true).map((h) => h.layer))]);
    if (racy || resolved.projectChanged) {
      this.#memo.delete(slot);
    } else {
      if (this.#memo.size >= MEMO_MAX) this.#memo.clear();
      this.#memo.set(slot, { key, index });
    }
    return index;
  }

  /** Runs `hooks` for one event in order (see the module docs). */
  async #chain(event: HookEvent, at: HookAt, payload: unknown, hooks: readonly ConfiguredHook[]): Promise<HookOutcome> {
    const cls = HOOK_CLASSES[event];
    const counters = this.#counters[event];
    const dir = at.projectId === undefined ? undefined : this.#d.config.dirOf(at.projectId);
    // No folder when the project is not open here: a command hook then does not run (`#start`).
    const project = at.projectId === undefined ? {} : { project: { id: at.projectId, ...(dir === undefined ? {} : { dir }) } };
    const req: HookRequest = { event, v: 1, ...(at.session === undefined ? {} : { session: sessionOf(at.session) }), ...project, payload };
    const texts: string[] = [];
    const ids: string[] = [];
    let bytes = 0;
    let ran = 0;
    const outcome = (blocked?: HookBlock): HookOutcome => ({
      ran,
      ...(blocked === undefined ? {} : { blocked }),
      ...(texts.length === 0 ? {} : { context: texts.join("\n\n"), contextHooks: [...ids], contextTexts: [...texts] }),
    });
    for (const h of hooks) {
      const tag = { event, id: hookName(h), layer: h.layer };
      let reason: string;
      let plugin: HookBlock["plugin"];
      let failure: HookBlockFailure | undefined;
      if (h.unreadable === true) {
        reason = "unreadable";
      } else {
        const r = await this.#run(h, req, at, dir);
        if (r === undefined || isNotRun(r)) continue;
        if (!("kind" in r) || r.started === true) {
          ran += 1;
          counters.runs += 1;
        }
        if ("kind" in r && r.closed !== undefined && cls === "blockingBefore" && h.plugin !== undefined) {
          // A plugin that is not active: its blocking handler stands as a blocker (`plugin-closed.ts`).
          reason = r.closed;
          plugin = { id: h.plugin, state: r.closed, ...(r.closedInstall === undefined ? {} : { install: r.closedInstall }) };
        } else if ("kind" in r) {
          this.#failed(h, at, r, tag, dir);
          if (!failsClosed(h, event)) continue;
          reason = r.kind === "timeout" ? "timeout" : "failed";
          failure = { kind: r.kind, ...(r.kind === "timeout" ? { timeoutS: timeoutOf(h) } : {}), ...(h.plugin === undefined ? {} : { plugin: { id: h.plugin, handler: h.id } }) };
        } else if (r.reply === "context") {
          // No host path reaches the model (as a failure's notice, `#failed`).
          const text = this.#scrub(r.text, dir);
          const size = Buffer.byteLength(text);
          const sep = texts.length === 0 ? 0 : 2;
          if (bytes + sep + size > HOOK_LIMITS.contextBytes) {
            this.#d.notices?.notice(at, { hook: { ...tag, contextDropped: size } });
            continue;
          }
          bytes += sep + size;
          texts.push(text);
          ids.push(tag.id);
          continue;
        } else if (r.reply === "block") {
          reason = this.#scrub(r.reason, dir);
        } else {
          continue;
        }
      }
      counters.blocks += 1;
      if (cls === "awaited" || cls === "observe") {
        this.#d.notices?.notice(at, { hook: { ...tag, ignoredBlock: reason } });
        continue;
      }
      this.#audit(h, at, event, cls === "blockingAfter");
      if (cls === "blockingAfter") this.#d.notices?.notice(at, { hook: { ...tag, blocked: reason } });
      return outcome({ hook: tag.id, reason, layer: h.layer, ...(plugin === undefined ? {} : { plugin }), ...(failure === undefined ? {} : { failure }) });
    }
    return outcome();
  }

  /**
   * One hook's run: its process, or the plugin layer's handler (none without the port: skipped).
   * A run that rejects is an `unavailable` failure (Decision 3), never a defect of the caller.
   */
  async #run(h: ConfiguredHook, req: HookRequest, at: HookAt, dir: string | undefined): Promise<HookRun | undefined> {
    // After `close`: nothing starts; the failure follows `onTimeout` (`PreMerge` blocks).
    if (this.#closed) return { kind: "unavailable", detail: "the server is stopping" } satisfies HookFailure;
    const run = this.#start(h, req, at, dir);
    this.#running.add(run);
    try {
      return await run;
    } catch (e) {
      return { kind: "unavailable", detail: e instanceof Error ? e.message : String(e) } satisfies HookFailure;
    } finally {
      this.#running.delete(run);
    }
  }

  #start(h: ConfiguredHook, req: HookRequest, at: HookAt, dir: string | undefined): Promise<HookRun | undefined> {
    if (!isCommandHook(h)) return this.#d.plugins?.run(h, forPlugin(req), at, this.#stopping.signal) ?? Promise.resolve(undefined);
    const projectId = at.projectId;
    if (projectId === undefined && h.spec?.fin === true) return Promise.resolve({ kind: "unavailable", detail: "a fin hook needs the event's project for its credential" } satisfies HookFailure);
    if (projectId !== undefined && dir === undefined) return Promise.resolve({ kind: "unavailable", detail: "the project is not open on this server" } satisfies HookFailure);
    return Effect.runPromise(
      runCommandHook(h, req, {
        ...this.#d.process,
        serverData: this.#d.serverData,
        slots: this.#slots,
        signal: this.#stopping.signal,
        ...(h.spec?.fin === true && this.#d.credentials !== undefined && projectId !== undefined ? { credential: () => this.#d.credentials!.forRun(h, projectId) } : {}),
        recheck: () => this.#d.config.applies(at.projectId, h),
        onStart: ({ warning }) => {
          if (warning === undefined || this.#warned) return;
          this.#warned = true;
          this.#d.log?.(`hooks: ${warning.code}: ${warning.message} (logged once per server start; server.status lists it)`);
        },
      }),
    );
  }

  #failed(h: ConfiguredHook, at: HookAt, r: HookFailure, tag: { event: HookEvent; id: string; layer: HookLayer }, dir?: string): void {
    const counters = this.#counters[tag.event];
    if (r.kind === "timeout") {
      counters.timeouts += 1;
      this.#d.notices?.notice(at, { code: "HOOK_TIMEOUT", hook: tag.id, event: tag.event, layer: h.layer, timeoutS: timeoutOf(h) });
      return;
    }
    counters.failures += 1;
    // No host path reaches the session (arch §21.1 `scrubbed`): server data, the home and every other absolute path are `<path>`.
    const scrub = (t: string) => this.#scrub(t, dir);
    const stderr = r.stderr === undefined ? "" : Buffer.from(scrub(r.stderr.replace(CONTROL, ""))).subarray(0, STDERR_BYTES).toString("utf8").replace(/�$/, "");
    this.#d.notices?.notice(at, { hook: { ...tag, failed: r.kind, detail: scrub(r.detail), ...(stderr === "" ? {} : { stderr }) } });
  }

  /** `t` with paths in the project's folder (`dir`) made relative to it, then server data, the home and every other absolute path as `<path>`. */
  #scrub(t: string, dir?: string): string {
    return stripRoots(dir === undefined ? t : relativeTo(t, dir), this.#roots());
  }

  /** The folders a notice never names: server data (as given and resolved) and the home. */
  #roots(): string[] {
    let real = this.#d.serverData;
    try {
      real = realpathSync(this.#d.serverData);
    } catch {
      // Not there (yet): as given.
    }
    return [this.#d.serverData, real, homedir()];
  }

  /** `hook.block` as the caller's: never the reason (the session's notice holds it); a plugin handler's names its plugin. */
  #audit(h: ConfiguredHook, at: HookAt, event: HookEvent, after: boolean): void {
    try {
      this.#append(h, at, event, after);
    } catch (e) {
      this.#d.log?.(`hooks: hook.block not audited: ${e instanceof Error ? e.message : String(e)}`);
    }
  }

  #append(h: ConfiguredHook, at: HookAt, event: HookEvent, after: boolean): void {
    this.#d.audit.append({
      kind: "hook.block",
      principal: { kind: at.principal.kind, id: at.principal.id },
      outcome: "denied",
      code: "HOOK_BLOCKED",
      details: { event, hookId: h.id, layer: h.layer, ...(h.plugin === undefined ? {} : { pluginId: h.plugin }), ...(at.projectId === undefined ? {} : { projectId: at.projectId }), ...(at.session === undefined ? {} : { session: at.session.id }), ...(after ? { after: true } : {}) },
    });
  }
}

export function makeHookEngine(d: HookEngineDeps): HookEngineImpl {
  return new Engine(d);
}
