// `ui.render` (plan 8K Task 8, Decision 6; first-class spec §5.4, §5.13, U7): a surface's state
// document, from a `plugin.ui` job in the plugin's warm process. In order:
// 1. the plugin is installed, enabled and active (`PLUGIN_NOT_FOUND`), offered in the project
//    (8I Task 11a: `PLUGIN_NOT_ENABLED_FOR_PROJECT {by}`, fc §4.6), and the surface is one of
//    its status items or panes (`UI_SURFACE_UNKNOWN`), read from its stored manifest (kept for
//    each plugin's installed version and tree hash only; a `--plugin-dir` row is read live). A
//    surface without `state` (its content is host context alone), or a plugin with no code,
//    answers `{}` (no document): no process starts and nothing is journaled;
// 2. the branch resolves to its id; the render's `context` is the surface's declared `dependsOn`
//    host-context paths only, `project.id` and `branch.id` the host's (`pluginUiRenderContext`):
//    a live source never enters it (§5.13), so a level or transport tick reruns nothing;
// 3. the job runs under the viewer's own authority (invoker ∩ grants, `rightsOf`), and its state
//    is kept under that authority's key and the surface declaration's digest (`state.ts`): a
//    state made for one authority (an agent's) is never another's (a person's), nor another
//    schema's. The viewer's state for the context it asked last answers at once, with no job;
//    asking another context forgets it, and a render that ends after another context was asked
//    is answered but not kept;
// 4. renders of one surface for one viewer (plugin version, surface, authority, project, branch)
//    run one at a time and are dispatched at least `UI_RENDER_GAP_MS` apart (the engine's
//    `startedAt`, when the job enters `running`: a wait in the queue is not counted, the process's
//    spawn is): an ask while one runs, or within the gap, waits for the next render, whose
//    context is the latest asked; every ask it replaced gets its answer (Decision 6). Another
//    surface or viewer is not held. An idle viewer is forgotten once its gap has passed;
// 5. the caller is answered `PLUGIN_TIMEOUT {name, surface, timeoutS}` at `UI_RENDER_TIMEOUT_S`
//    from the submit and the job is cancelled, but the viewer's next render waits until the
//    engine says the job ended, however long (each `UI_RENDER_SETTLE_MS` without its end is
//    logged and the cancel asked again): never two of its renders at once. The state is checked by
//    the `plugin` family before the engine records the job (`documents.ts`: an invalid one fails
//    the job with each problem's reason only, the person's answer carries every problem; a valid
//    one is handed here and never enters a job view); the answer is the document as JSON text
//    (`{documentJson}`: the plugin's own shape, which the output conventions cannot type);
// 6. each render job's outcome reaches `onRender` (the journal's `plugin.ui` row: the surface,
//    hashed by the journal, never the context or the state);
// 7. a state is kept with where it was made (`StateAt`, plan 8K Task 10): where its job read (its
//    pin, `HostCalls.pinAt`), else the head its ask was given (`at`, read before the ask, so at
//    or before every host read of the job; the replaced asks get the latest's; the job's own
//    put before it reads takes it too, `UiJobHost`). A warm process may still hold what an
//    earlier job read at an older snapshot: these are the host's reads only. `renderAt` answers
//    it with the state, a kept one's too, so its actions are minted there (`actions.ts`), never
//    past the head read after the render. An ask given a head is
//    answered from a kept state only if it was made at that head or later in the same history
//    generation (`servable`): one made where nothing says, at an older revision, or before a
//    rewind renders again, so the next render after a commit or rewind has live actions.
// The kind never reaches the network: no `net.fetch` (`EGRESS_DENIED {reason: surfaceJob}`,
// `host/egress.ts`), no `job.submit` (`host/job-submit.ts`), and its end fires no `JobDone`.
import { type FinError, type JobView, type Principal, TERMINAL_JOB_STATES } from "@finisher/contracts";
import type { JobRights, Pane, Permission, PluginUiRenderRequest, PluginUiRenderResult, RevealArg, StatusItem, UiContributions, UiRender } from "@finisher/core-types";
import { pluginUiRenderContext } from "@finisher/fin-node";
import { Effect } from "effect";
import { canonicalJson } from "../../agent/approvals/index.ts";
import { finError, toFinError } from "../../errors.ts";
import type { JobEngine } from "../../jobs/api.ts";
import { UI_KIND, UI_RENDER_TIMEOUT_S } from "../../jobs/kinds/plugin.ui.ts";
import { authorityKey } from "../host/authority.ts";
import { asError } from "../host/command-run.ts";
import { principalClass } from "../host/keys.ts";
import type { Invoker } from "../host/rights.ts";
import { whatItIs } from "../provenance.ts";
import type { InstalledFull } from "../tables.ts";
import type { ReadUi } from "./contributions.ts";
import type { UiDocuments, UiJobHost } from "./documents.ts";
import { type KeptState, makeUiStates, type StateAt, stateKey, surfaceDigest, type UiStateKeyParts, type UiStates, viewerKey } from "./state.ts";

/** A reveal's arguments: name → an id or ids (`fin_plugin_api` `RevealArgs`). */
type RevealArgs = Readonly<Record<string, RevealArg>>;

/** The least time between the starts of two renders of one surface for one viewer (Decision 6). */
export const UI_RENDER_GAP_MS = 250;
/** How long a timed-out render's job may take to end before it is logged and its cancel asked again. */
export const UI_RENDER_SETTLE_MS = 30_000;

/** One render job's outcome, for the journal (never its context or state). */
export interface UiRenderEvent {
  /** `@publisher/name`. */
  readonly plugin: string;
  /** The surface's id (the journal hashes it). */
  readonly surface: string;
  readonly outcome: "ok" | "invalid" | "timeout" | "failed";
  /** The error's code (every outcome but `ok`). */
  readonly code?: string;
  readonly micros: number;
}

/** Timers (tests: a test clock's). */
export interface UiTimers {
  set(fn: () => void, ms: number): unknown;
  clear(handle: unknown): void;
}

const REAL_TIMERS: UiTimers = {
  set: (fn, ms) => setTimeout(fn, ms),
  clear: (h) => clearTimeout(h as ReturnType<typeof setTimeout>),
};

export interface UiRenderDeps {
  readonly host: {
    /** Invoker ∩ grants under its class's generation now (`PluginHost.rightsOf`): the authority a render runs under. */
    rightsOf(invoker: Invoker, grants: ReadonlyArray<Permission>): JobRights;
  };
  readonly engine: Pick<JobEngine, "submit" | "wait" | "cancel">;
  readonly projects: { resolveBranch(projectId: string, branch: string): Effect.Effect<string, FinError> };
  readonly installed: (id: string) => InstalledFull | undefined;
  /** The plugin's granted permissions. */
  readonly grants: (id: string) => ReadonlyArray<Permission>;
  readonly readUi: ReadUi;
  /** The checked outcomes the `plugin` family took from the jobs (`PluginHost.uiDocuments`). */
  readonly documents: Pick<UiDocuments, "expect" | "take" | "release">;
  /** The server log: a timed-out render's job that has not ended. */
  readonly log?: (message: string) => void;
  /** Whether the project offers the plugin (8I Task 11a); absent, every plugin is offered. */
  readonly offer?: (projectId: string, pluginId: string) => Effect.Effect<void, FinError>;
  readonly onRender?: (e: UiRenderEvent) => void;
  readonly clock?: () => number;
  readonly timers?: UiTimers;
  /** Default `UI_RENDER_GAP_MS`. */
  readonly gapMs?: number;
  /** How many viewers' states are kept (`state.ts`' default). */
  readonly keep?: number;
}

/** A surface with a state document: a status item or a pane. */
type Surface = Pick<Pane | StatusItem, "id" | "state" | "dependsOn">;

type Result = { readonly ok: true; readonly state: unknown; readonly at?: StateAt | undefined } | { readonly ok: false; readonly error: FinError };

/** A render's answer and where its state was made (absent: unknown). */
export interface Rendered {
  readonly out: PluginUiRenderResult;
  readonly at?: StateAt | undefined;
}

/** One render to run. */
interface Ask {
  readonly principal: Principal;
  readonly row: InstalledFull;
  readonly surface: Surface;
  readonly rights: JobRights;
  readonly parts: UiStateKeyParts;
  readonly context: Record<string, unknown>;
  /** The ids of the reveal it opens (8K Task 9). */
  readonly args?: RevealArgs | undefined;
  readonly key: string;
  /** When it was asked (`UiStates.supersede`): a state the plugin set after it is newer than its answer. */
  readonly asked: number;
  /** The head read before it was asked: where its job's state is made at the earliest. */
  readonly at?: StateAt | undefined;
}

/** A viewer's renders: whether one runs, when the last started, its timers, and the next (the latest ask and every waiter it holds). */
interface Slot {
  busy: boolean;
  lastStart: number;
  /** The next render's start, held for the gap. */
  pace?: unknown;
  /** The slot's forgetting, at the end of its gap (one at a time). */
  idle?: unknown;
  next?: { ask: Ask; readonly waiters: Array<(r: Result) => void> } | undefined;
}

const invokerOf = (p: Principal): Invoker => ({ kind: p.kind, id: p.id, scopes: p.scopes, projects: p.projects });

const notFound = (id: string): FinError => finError("PLUGIN_NOT_FOUND", `${id} is not installed and enabled`, { plugin: id });

const timedOut = (plugin: string, surface: string): FinError =>
  finError("PLUGIN_TIMEOUT", `${plugin}'s surface ${surface} did not render within ${UI_RENDER_TIMEOUT_S} s`, { name: `${plugin}:${surface}`, surface, timeoutS: UI_RENDER_TIMEOUT_S }, "Its plugin is too slow to show this surface; try again, or turn the plugin off for this project.");

/** A reveal whose plugin was updated or reinstalled since its checks: not opened (8K Task 9). */
export const pluginChanged = (plugin: string, surface: string): FinError =>
  finError("CONFLICT", `${plugin} changed while its surface ${surface} was being revealed; nothing was shown`, { reason: "pluginChanged", name: `plugin:${plugin}/reveal:${surface}`, why: "its installed version or files changed since the reveal was checked" }, "Reveal it again.");

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(Effect.result(e));

/** Whether `kept` may answer an ask given the head `at` (point 7); an ask given none takes any. */
export const servable = (kept: KeptState, at: StateAt | undefined): boolean =>
  at === undefined || (kept.at !== undefined && kept.at.rev >= at.rev && canonicalJson(kept.at.generation ?? null) === canonicalJson(at.generation ?? null));

export function makeUiRender(d: UiRenderDeps) {
  const clock = d.clock ?? Date.now;
  const timers = d.timers ?? REAL_TIMERS;
  const gapMs = d.gapMs ?? UI_RENDER_GAP_MS;
  const states: UiStates = makeUiStates(d.keep);
  const slots = new Map<string, Slot>();
  /** Each code plugin's `contributes.ui`, read once for its installed version and tree hash (not a `--plugin-dir` row's). */
  const uis = new Map<string, { readonly at: string; readonly ui: Promise<UiContributions | undefined> }>();

  const uiOf = (row: InstalledFull): Effect.Effect<UiContributions | undefined, FinError> =>
    Effect.tryPromise({
      try: () => {
        // A developer plugin's files are edited in place under one version: read live.
        if (!whatItIs.hasStoreFolder(row)) return d.readUi(row);
        const at = `${row.version}#${row.treeHash}`;
        const had = uis.get(row.id);
        if (had !== undefined && had.at === at) return had.ui;
        // Another version's (an update, a reinstall) is replaced.
        const ui = d.readUi(row);
        uis.set(row.id, { at, ui });
        // A read that failed is read again on the next ask.
        ui.catch(() => {
          if (uis.get(row.id)?.ui === ui) uis.delete(row.id);
        });
        return ui;
      },
      catch: toFinError,
    });

  const surfaceOf = (ui: UiContributions | undefined, id: string): Surface | undefined =>
    [...(ui?.surfaces?.statusItems ?? []), ...(ui?.surfaces?.panes ?? [])].find((s) => s.id === id);

  /** The authority key `rights` name (`host/authority.ts`): its class, rights hash and the class's generation. */
  const authorityOf = (rights: JobRights): string => authorityKey(rights.class, rights.rightsHash, rights.generation);

  /** The installed row and the surface `plugin` declares, or why not. */
  const found = (plugin: string, id: string): Effect.Effect<{ readonly row: InstalledFull; readonly surface: Surface }, FinError> =>
    Effect.gen(function* () {
      const row = d.installed(plugin);
      if (row === undefined || !row.enabled || row.state !== "active") return yield* Effect.fail(notFound(plugin));
      const surface = surfaceOf(yield* uiOf(row), id);
      if (surface === undefined) return yield* Effect.fail(finError("UI_SURFACE_UNKNOWN", `${plugin} has no surface ${id}`, { plugin, surface: id }));
      return { row, surface };
    });

  const partsOf = (row: InstalledFull, surface: Surface, rights: JobRights, project: string, branch: string): UiStateKeyParts => ({
    plugin: row.id,
    version: row.version,
    surface: surface.id,
    schema: surfaceDigest(surface),
    authority: authorityOf(rights),
    project,
    branch,
  });

  /** The key `p`'s render of `surface` with `context` (the render's own context) is kept under. */
  const keyOf = (p: Principal, q: { readonly plugin: string; readonly surface: string; readonly project: string; readonly branch: string; readonly context: Readonly<Record<string, unknown>> }): Effect.Effect<string, FinError> =>
    Effect.map(found(q.plugin, q.surface), ({ row, surface }) => stateKey(partsOf(row, surface, d.host.rightsOf(invokerOf(p), d.grants(row.id)), q.project, q.branch), q.context));

  const report = (a: Ask, outcome: UiRenderEvent["outcome"], started: number, code?: string): void => {
    try {
      d.onRender?.({ plugin: a.row.id, surface: a.parts.surface, outcome, ...(code === undefined ? {} : { code }), micros: Math.max(0, Math.round((clock() - started) * 1000)) });
    } catch {
      // The journal never fails a render.
    }
  };

  const ended = (v: JobView | undefined): v is JobView => v !== undefined && TERMINAL_JOB_STATES.includes(v.state);
  const sleep = (ms: number): Promise<void> => new Promise((r) => void timers.set(r, ms));

  /**
   * Cancels `job` and waits until the engine says it ended, however long: its viewer's next
   * render waits for it (never two at once). Each `UI_RENDER_SETTLE_MS` without its end is logged
   * and the cancel asked again once its last ask has answered; a job the engine no longer knows
   * has ended. The wait for the job's end never waits on the cancel, which may never answer.
   */
  const settled = async (a: Ask, job: JobView): Promise<JobView> => {
    let asking: Promise<void> | undefined;
    let c: Awaited<ReturnType<typeof run<JobView>>> | undefined;
    for (let round = 1; ; round++) {
      if (asking === undefined) {
        c = undefined;
        // A defect is a failed cancel; anything else that rejects (an interruption) is asked again.
        asking = run(d.engine.cancel(job.id).pipe(Effect.catchDefect((x) => Effect.fail(toFinError(x))))).then(
          (r) => void (c = r),
          () => void (asking = undefined),
        );
      }
      const w = await run(d.engine.wait([job.id], { timeoutMs: UI_RENDER_SETTLE_MS }));
      if (w._tag === "Success" && ended(w.success[0])) return w.success[0];
      if (w._tag === "Failure" && w.failure.code === "JOB_NOT_FOUND") return job;
      if (c?._tag === "Success" && ended(c.success)) return c.success;
      if (c?._tag === "Failure" && c.failure.code === "JOB_NOT_FOUND") return job;
      // Answered: asked again next round.
      if (c !== undefined) asking = undefined;
      const why = c === undefined ? " (the cancel has not answered)" : c._tag === "Failure" ? ` (the cancel failed: ${c.failure.code})` : "";
      try {
        d.log?.(`ui.render: ${a.row.id}'s surface ${a.parts.surface}: job ${job.id} has not ended ${Math.round((round * UI_RENDER_SETTLE_MS) / 1000)} s after its cancel${why}; its viewer's renders wait for it`);
      } catch {
        // The log never ends the wait.
      }
      // A wait that failed at once is not asked again at once.
      if (w._tag === "Failure" && w.failure.code !== "WAIT_TIMEOUT") await sleep(UI_RENDER_SETTLE_MS);
    }
  };

  /** The answer of a job that ended. */
  const outcome = (a: Ask, done: JobView, started: number): Result => {
    const doc = d.documents.take(done.id);
    if (done.state === "succeeded") {
      if (doc === undefined || !doc.ok) {
        report(a, "failed", started, "INTERNAL");
        return { ok: false, error: finError("INTERNAL", "the render's document is gone", { job: done.id }) };
      }
      // Made where its job read, else at the head its ask was given (point 7).
      const at = doc.at ?? a.at;
      // Kept only while its context is still the one its viewer asked last.
      states.set(a.key, doc.state, a.asked, at);
      report(a, "ok", started);
      return { ok: true, state: doc.state, at };
    }
    const error =
      done.error?.code === "UI_STATE_INVALID" && doc !== undefined && !doc.ok
        ? // The person's answer: every problem (the job's error keeps their reasons only).
          finError("UI_STATE_INVALID", done.error.message, { plugin: a.row.id, surface: a.parts.surface, problems: [...doc.problems] })
        : done.error?.code === "PLUGIN_TIMEOUT"
          ? timedOut(a.row.id, a.parts.surface)
          : done.error !== undefined
            ? asError(done.error, principalClass(a.principal) === "person")
            : finError("JOB_CANCELLED", `the render of ${a.parts.surface} was cancelled`, { job: done.id });
    report(a, error.code === "UI_STATE_INVALID" ? "invalid" : error.code === "PLUGIN_TIMEOUT" ? "timeout" : "failed", started, error.code);
    return { ok: false, error };
  };

  /**
   * Runs `a`'s job and gives `answer` its result (at `UI_RENDER_TIMEOUT_S` at the latest); ends
   * once the job ended, with its dispatch time (the pace's start). Its outcome is awaited from
   * the submit and released at the end, whichever way it ends.
   */
  const runJob = async (a: Ask, answer: (r: Result) => void): Promise<number> => {
    const started = clock();
    const params: UiRender = { surface: a.parts.surface, context: a.context, project: a.parts.project, branch: a.parts.branch, ...(a.args === undefined ? {} : { args: a.args }) };
    const host: UiJobHost = { ui: { plugin: a.row.id, surface: a.parts.surface, schema: a.surface.state, ...(a.at === undefined ? {} : { at: a.at }) } };
    const submitted = await run(
      d.engine.submit(
        { kind: a.principal.kind as JobView["owner"]["kind"], id: a.principal.id },
        { kind: UI_KIND, params, project: a.parts.project, via: { plugin: `${a.row.id}@${a.row.version}` }, rights: a.rights, priority: "interactive", maxAttempts: 1, host },
      ),
    );
    if (submitted._tag === "Failure") {
      report(a, "failed", started, submitted.failure.code);
      answer({ ok: false, error: submitted.failure });
      return started;
    }
    const job = submitted.success;
    d.documents.expect(job.id);
    try {
      const waited = await run(d.engine.wait([job.id], { timeoutMs: UI_RENDER_TIMEOUT_S * 1000 }));
      const done = waited._tag === "Success" ? waited.success[0] : undefined;
      if (ended(done)) {
        answer(outcome(a, done, started));
        return done.startedAt ?? started;
      }
      // Timed out (or the wait failed): answered now; the slot is held until the job ended.
      const error = waited._tag === "Failure" && waited.failure.code !== "WAIT_TIMEOUT" ? waited.failure : timedOut(a.row.id, a.parts.surface);
      report(a, error.code === "PLUGIN_TIMEOUT" ? "timeout" : "failed", started, error.code);
      answer({ ok: false, error });
      const last = await settled(a, job);
      return last.startedAt ?? job.startedAt ?? started;
    } finally {
      // An outcome put meanwhile (a document answered while cancelled) is no one's.
      d.documents.release(job.id);
    }
  };

  /** Forgets an idle slot once its gap has passed (the map holds only viewers rendering now). */
  const idle = (vk: string, slot: Slot): void => {
    if (slot.idle !== undefined) timers.clear(slot.idle);
    slot.idle = timers.set(
      () => {
        slot.idle = undefined;
        if (!slot.busy && slot.next === undefined && slot.pace === undefined && slots.get(vk) === slot) slots.delete(vk);
      },
      Math.max(0, slot.lastStart + gapMs - clock()),
    );
  };

  /** Runs the slot's next render when it may (one at a time, `gapMs` apart). */
  const pump = (vk: string, slot: Slot): void => {
    if (slot.busy || slot.next === undefined || slot.pace !== undefined) return;
    if (slot.idle !== undefined) {
      timers.clear(slot.idle);
      slot.idle = undefined;
    }
    const { ask, waiters } = slot.next;
    const answer = (r: Result): void => {
      for (const w of waiters) w(r);
    };
    // Answered meanwhile (an earlier render of the same context): no job.
    const had = states.has(ask.key) ? states.kept(ask.key) : undefined;
    if (had !== undefined && servable(had, ask.at)) {
      slot.next = undefined;
      answer({ ok: true, state: had.state, at: had.at });
      return idle(vk, slot);
    }
    const wait = slot.lastStart + gapMs - clock();
    if (wait > 0) {
      slot.pace = timers.set(() => {
        slot.pace = undefined;
        pump(vk, slot);
      }, wait);
      return;
    }
    slot.next = undefined;
    slot.busy = true;
    slot.lastStart = clock();
    void runJob(ask, answer)
      .catch(() => slot.lastStart)
      .then((startedAt) => {
        slot.busy = false;
        // Paced from when the job started in the process (a cold spawn is not counted against the gap).
        slot.lastStart = Math.max(slot.lastStart, startedAt);
        if (slot.next === undefined) idle(vk, slot);
        else pump(vk, slot);
      });
  };

  const schedule = (ask: Ask): Promise<Result> => {
    const vk = viewerKey(ask.parts);
    let slot = slots.get(vk);
    if (slot === undefined) {
      slot = { busy: false, lastStart: -Infinity };
      slots.set(vk, slot);
    }
    const s = slot;
    return new Promise((resolve) => {
      if (s.next !== undefined) {
        // The latest context wins; the replaced asks get its answer.
        s.next.ask = ask;
        s.next.waiters.push(resolve);
        return;
      }
      s.next = { ask, waiters: [resolve] };
      pump(vk, s);
    });
  };

  /**
   * `plugin.ui.render` for `principal` (who views the surface), with where its state was made. For
   * an opened reveal (8K Task 9): `args`, its checked ids, and `checked`, the plugin version and
   * tree its checks read: any other installed now is refused (`CONFLICT {reason:
   * pluginChanged}`), never rendered. `at`: the head read before this ask (point 7).
   */
  const renderAt = (principal: Principal, req: PluginUiRenderRequest, opts: { readonly args?: RevealArgs; readonly checked?: Pick<InstalledFull, "version" | "treeHash">; readonly at?: StateAt } = {}): Effect.Effect<Rendered, FinError> =>
    Effect.gen(function* () {
      const row = d.installed(req.plugin);
      if (row === undefined || !row.enabled || row.state !== "active") return yield* Effect.fail(notFound(req.plugin));
      if (opts.checked !== undefined && (row.version !== opts.checked.version || row.treeHash !== opts.checked.treeHash)) return yield* Effect.fail(pluginChanged(row.id, req.surface));
      if (d.offer !== undefined) yield* d.offer(req.projectId, row.id);
      const { surface } = yield* found(req.plugin, req.surface);
      // Host context alone: nothing to render; its actions bind the context, read at the head given.
      if (surface.state == null || row.kind !== "code") return { out: {}, ...(opts.at === undefined ? {} : { at: opts.at }) };
      const branch = yield* d.projects.resolveBranch(req.projectId, req.branch ?? "main");
      const context = yield* Effect.try({ try: () => pluginUiRenderContext(surface.dependsOn, req.context ?? {}, req.projectId, branch), catch: toFinError });
      const rights = d.host.rightsOf(invokerOf(principal), d.grants(row.id));
      const parts = partsOf(row, surface, rights, req.projectId, branch);
      // A reveal's ids are part of what it renders: kept apart from the same context without them.
      const key = stateKey(parts, opts.args === undefined ? context : { ...context, "#reveal": opts.args });
      const had = states.has(key) ? states.kept(key) : undefined;
      if (had !== undefined && servable(had, opts.at)) return { out: { documentJson: JSON.stringify(had.state) }, at: had.at };
      // Only the latest context's state is served (fc §5.4): another context's goes.
      const asked = states.supersede(key);
      const r = yield* Effect.promise(() => schedule({ principal, row, surface, rights, parts, context, args: opts.args, key, asked, at: opts.at }));
      return r.ok ? { out: { documentJson: JSON.stringify(r.state) }, at: r.at } : yield* Effect.fail(r.error);
    });

  /** `renderAt`'s answer alone. */
  const render = (principal: Principal, req: PluginUiRenderRequest, opts: Parameters<typeof renderAt>[2] = {}): Effect.Effect<PluginUiRenderResult, FinError> => Effect.map(renderAt(principal, req, opts), (r) => r.out);

  return { render, renderAt, keyOf, states, uiOf, partsOf };
}

export type UiRenderService = ReturnType<typeof makeUiRender>;
