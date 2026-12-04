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
//    schema's. The viewer's state for its latest context answers at once, with no job; another
//    context's is forgotten when this one is asked;
// 4. renders of one surface for one viewer (plugin version, surface, authority, project, branch)
//    run one at a time and start at least `UI_RENDER_GAP_MS` apart, counted from the job's start
//    in the process: an ask while one runs, or within the gap, waits for the next render, whose
//    context is the latest asked; every ask it replaced gets its answer (Decision 6). Another
//    surface or viewer is not held. An idle viewer is forgotten once its gap has passed;
// 5. the caller is answered `PLUGIN_TIMEOUT {name, surface, timeoutS}` at `UI_RENDER_TIMEOUT_S`
//    from the submit and the job is cancelled, but the viewer's next render waits until the
//    engine says the job ended (at most `UI_RENDER_SETTLE_MS`): never two of its processes'
//    renders at once. The state is checked by the `plugin` family before the engine records the
//    job (`documents.ts`: `UI_STATE_INVALID {plugin, surface, problems}` fails the job, a valid
//    one is handed here and never enters a job view); the answer is the document as JSON text
//    (`{documentJson}`: the plugin's own shape, which the output conventions cannot type);
// 6. each render job's outcome reaches `onRender` (the journal's `plugin.ui` row: the surface,
//    hashed by the journal, never the context or the state).
// The kind never reaches the network: no `net.fetch` (`EGRESS_DENIED {reason: surfaceJob}`,
// `host/egress.ts`), no `job.submit` (`host/job-submit.ts`), and its end fires no `JobDone`.
import type { FinError, JobView, Principal } from "@finisher/contracts";
import type { JobRights, Pane, Permission, PluginUiRenderRequest, PluginUiRenderResult, StatusItem, UiContributions, UiRender } from "@finisher/core-types";
import { pluginUiRenderContext } from "@finisher/fin-node";
import { Effect } from "effect";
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
import { makeUiStates, stateKey, surfaceDigest, type UiStateKeyParts, type UiStates, viewerKey } from "./state.ts";

/** The least time between the starts of two renders of one surface for one viewer (Decision 6). */
export const UI_RENDER_GAP_MS = 250;
/** How long a viewer's next render waits for a timed-out render's job to end. */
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
  /** The checked documents the `plugin` family took from the jobs (`PluginHost.uiDocuments`). */
  readonly documents: Pick<UiDocuments, "take">;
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

type Result = { readonly ok: true; readonly state: unknown } | { readonly ok: false; readonly error: FinError };

/** One render to run. */
interface Ask {
  readonly principal: Principal;
  readonly row: InstalledFull;
  readonly surface: Surface;
  readonly rights: JobRights;
  readonly parts: UiStateKeyParts;
  readonly context: Record<string, unknown>;
  readonly key: string;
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

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(Effect.result(e));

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

  /** Waits until the engine says `job` ended (at most `UI_RENDER_SETTLE_MS`); its last view. */
  const settled = async (job: JobView): Promise<JobView> => {
    const got = await run(d.engine.wait([job.id], { timeoutMs: UI_RENDER_SETTLE_MS }));
    return got._tag === "Success" ? (got.success[0] ?? job) : job;
  };

  /** The answer of a job that ended. */
  const outcome = (a: Ask, done: JobView, started: number): Result => {
    if (done.state === "succeeded") {
      const state = d.documents.take(done.id);
      if (state === undefined) {
        report(a, "failed", started, "INTERNAL");
        return { ok: false, error: finError("INTERNAL", "the render's document is gone", { job: done.id }) };
      }
      states.set(a.key, state);
      report(a, "ok", started);
      return { ok: true, state };
    }
    const error =
      done.error?.code === "PLUGIN_TIMEOUT"
        ? timedOut(a.row.id, a.parts.surface)
        : done.error !== undefined
          ? asError(done.error, principalClass(a.principal) === "person")
          : finError("JOB_CANCELLED", `the render of ${a.parts.surface} was cancelled`, { job: done.id });
    report(a, error.code === "UI_STATE_INVALID" ? "invalid" : error.code === "PLUGIN_TIMEOUT" ? "timeout" : "failed", started, error.code);
    return { ok: false, error };
  };

  /**
   * Runs `a`'s job and gives `answer` its result (at `UI_RENDER_TIMEOUT_S` at the latest); ends
   * once the job ended, with when it started in the process (the pace's start).
   */
  const runJob = async (a: Ask, answer: (r: Result) => void): Promise<number> => {
    const started = clock();
    const params: UiRender = { surface: a.parts.surface, context: a.context, project: a.parts.project, branch: a.parts.branch };
    const host: UiJobHost = { ui: { plugin: a.row.id, surface: a.parts.surface, schema: a.surface.state } };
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
    const waited = await run(d.engine.wait([job.id], { timeoutMs: UI_RENDER_TIMEOUT_S * 1000 }));
    const done = waited._tag === "Success" ? waited.success[0] : undefined;
    if (done !== undefined) {
      answer(outcome(a, done, started));
      return done.startedAt ?? started;
    }
    // Timed out (or the wait failed): answered now, the job cancelled; the slot is held until it ended.
    const error = waited._tag === "Failure" && waited.failure.code !== "WAIT_TIMEOUT" ? waited.failure : timedOut(a.row.id, a.parts.surface);
    report(a, error.code === "PLUGIN_TIMEOUT" ? "timeout" : "failed", started, error.code);
    answer({ ok: false, error });
    await run(d.engine.cancel(job.id));
    const ended = await settled(job);
    // A document it answered meanwhile is no one's.
    if (ended.state === "succeeded") d.documents.take(ended.id);
    return ended.startedAt ?? started;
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
    if (states.has(ask.key)) {
      slot.next = undefined;
      answer({ ok: true, state: states.get(ask.key) });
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

  /** `plugin.ui.render` for `principal` (who views the surface). */
  const render = (principal: Principal, req: PluginUiRenderRequest): Effect.Effect<PluginUiRenderResult, FinError> =>
    Effect.gen(function* () {
      const row = d.installed(req.plugin);
      if (row === undefined || !row.enabled || row.state !== "active") return yield* Effect.fail(notFound(req.plugin));
      if (d.offer !== undefined) yield* d.offer(req.projectId, row.id);
      const { surface } = yield* found(req.plugin, req.surface);
      // Host context alone: nothing to render.
      if (surface.state == null || row.kind !== "code") return {};
      const branch = yield* d.projects.resolveBranch(req.projectId, req.branch ?? "main");
      const context = yield* Effect.try({ try: () => pluginUiRenderContext(surface.dependsOn, req.context ?? {}, req.projectId, branch), catch: toFinError });
      const rights = d.host.rightsOf(invokerOf(principal), d.grants(row.id));
      const parts = partsOf(row, surface, rights, req.projectId, branch);
      const key = stateKey(parts, context);
      if (states.has(key)) return { documentJson: JSON.stringify(states.get(key)) };
      // Only the latest context's state is served (fc §5.4): another context's goes.
      states.supersede(key);
      const r = yield* Effect.promise(() => schedule({ principal, row, surface, rights, parts, context, key }));
      return r.ok ? { documentJson: JSON.stringify(r.state) } : yield* Effect.fail(r.error);
    });

  return { render, keyOf, states };
}

export type UiRenderService = ReturnType<typeof makeUiRender>;
