// `ui.render` (plan 8K Task 8, Decision 6; first-class spec §5.4, §5.13, U7): a surface's state
// document, from a `plugin.ui` job in the plugin's warm process. In order:
// 1. the plugin is installed, enabled and active (`PLUGIN_NOT_FOUND`), offered in the project
//    (8I Task 11a: `PLUGIN_NOT_ENABLED_FOR_PROJECT {by}`, fc §4.6), and the surface is one of
//    its status items or panes (`UI_SURFACE_UNKNOWN`), read from its stored manifest (kept per
//    version and tree hash; a `--plugin-dir` row is read live). A surface without `state` (its
//    content is host context alone), or a plugin with no code, answers `{}` (no document): no
//    process starts and nothing is journaled;
// 2. the branch resolves to its id; the render's `context` is the surface's declared `dependsOn`
//    host-context paths only, `project.id` and `branch.id` the host's (`pluginUiRenderContext`):
//    a live source never enters it (§5.13), so a level or transport tick reruns nothing;
// 3. the job runs under the viewer's own authority (invoker ∩ grants, `rightsOf`), and its state
//    is kept under that authority's key (`state.ts`): a state made for one authority (an
//    agent's) is never another's (a person's). A kept state for the same context answers at
//    once, with no job;
// 4. renders of one surface for one viewer (plugin version, surface, authority, project, branch)
//    run one at a time and start at least `UI_RENDER_GAP_MS` apart: an ask while one runs, or
//    within the gap, waits for the next render, whose context is the latest asked; every ask it
//    replaced gets its answer (Decision 6). Another surface or viewer is not held;
// 5. the job is cancelled at `UI_RENDER_TIMEOUT_S` from its submit (`PLUGIN_TIMEOUT {name,
//    surface, timeoutS}`); its state is checked against the surface's `state` schema and 64 KiB
//    (`UI_STATE_INVALID {plugin, surface, problems}`), never kept when it fails; the answer is
//    the document as JSON text (`{documentJson}`: the plugin's own shape, which the output
//    conventions cannot type as a value);
// 6. each render job's outcome reaches `onRender` (the journal's `plugin.ui` row: the surface,
//    hashed by the journal, never the context or the state).
// The kind never reaches the network (`EGRESS_DENIED {reason: surfaceJob}`, `host/egress.ts`).
import type { FinError, JobView, Principal } from "@finisher/contracts";
import type { JobRights, Pane, Permission, PluginUiRenderRequest, PluginUiRenderResult, StatusItem, UiContributions, UiRender } from "@finisher/core-types";
import { pluginUiRenderContext, pluginUiState } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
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
import { makeUiStates, stateKey, type UiStateKeyParts, type UiStates, viewerKey } from "./state.ts";

/** The least time between the starts of two renders of one surface for one viewer (Decision 6). */
export const UI_RENDER_GAP_MS = 250;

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
  /** Whether the project offers the plugin (8I Task 11a); absent, every plugin is offered. */
  readonly offer?: (projectId: string, pluginId: string) => Effect.Effect<void, FinError>;
  readonly onRender?: (e: UiRenderEvent) => void;
  readonly clock?: () => number;
  /** Default `UI_RENDER_GAP_MS`. */
  readonly gapMs?: number;
  /** How many states are kept (`state.ts`' default). */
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

/** A viewer's renders: whether one runs, when the last started, and the next (the latest ask and every waiter it holds). */
interface Slot {
  busy: boolean;
  lastStart: number;
  timer?: ReturnType<typeof setTimeout> | undefined;
  next?: { ask: Ask; readonly waiters: Array<(r: Result) => void> } | undefined;
}

const invokerOf = (p: Principal): Invoker => ({ kind: p.kind, id: p.id, scopes: p.scopes, projects: p.projects });

const notFound = (id: string): FinError => finError("PLUGIN_NOT_FOUND", `${id} is not installed and enabled`, { plugin: id });

const timedOut = (plugin: string, surface: string): FinError =>
  finError("PLUGIN_TIMEOUT", `${plugin}'s surface ${surface} did not render within ${UI_RENDER_TIMEOUT_S} s`, { name: `${plugin}:${surface}`, surface, timeoutS: UI_RENDER_TIMEOUT_S }, "Its plugin is too slow to show this surface; try again, or turn the plugin off for this project.");

export function makeUiRender(d: UiRenderDeps) {
  const clock = d.clock ?? Date.now;
  const gapMs = d.gapMs ?? UI_RENDER_GAP_MS;
  const states: UiStates = makeUiStates(d.keep);
  const slots = new Map<string, Slot>();
  /** Each code plugin version's `contributes.ui`, read once (not a `--plugin-dir` row's). */
  const uis = new Map<string, Promise<UiContributions | undefined>>();

  const uiOf = (row: InstalledFull): Effect.Effect<UiContributions | undefined, FinError> =>
    Effect.tryPromise({
      try: () => {
        // A developer plugin's files are edited in place under one version: read live.
        if (!whatItIs.hasStoreFolder(row)) return d.readUi(row);
        const k = `${row.id}@${row.version}#${row.treeHash}`;
        let p = uis.get(k);
        if (p === undefined) {
          p = d.readUi(row);
          uis.set(k, p);
          // A read that failed is read again on the next ask.
          p.catch(() => uis.delete(k));
        }
        return p;
      },
      catch: toFinError,
    });

  const surfaceOf = (ui: UiContributions | undefined, id: string): Surface | undefined =>
    [...(ui?.surfaces?.statusItems ?? []), ...(ui?.surfaces?.panes ?? [])].find((s) => s.id === id);

  /** The authority key `rights` name (`host/authority.ts`): its class, rights hash and the class's generation. */
  const authorityOf = (rights: JobRights): string => authorityKey(rights.class, rights.rightsHash, rights.generation);

  /** The key `p`'s render of `parts.surface` with `context` (the render's own context) is kept under. */
  const keyOf = (p: Principal, parts: Omit<UiStateKeyParts, "authority"> & { readonly context: Readonly<Record<string, unknown>> }): string => {
    const rights = d.host.rightsOf(invokerOf(p), d.grants(parts.plugin));
    const { context, ...rest } = parts;
    return stateKey({ ...rest, authority: authorityOf(rights) }, context);
  };

  const report = (a: Ask, outcome: UiRenderEvent["outcome"], started: number, code?: string): void => {
    try {
      d.onRender?.({ plugin: a.row.id, surface: a.parts.surface, outcome, ...(code === undefined ? {} : { code }), micros: Math.max(0, Math.round((clock() - started) * 1000)) });
    } catch {
      // The journal never fails a render.
    }
  };

  /** Runs `a`'s job; its state checked; the job's start (for the pace) and the result. */
  const runJob = (a: Ask): Promise<{ readonly startedAt: number; readonly result: Result }> => {
    const started = clock();
    let startedAt = started;
    const params: UiRender = { surface: a.parts.surface, context: a.context, project: a.parts.project, branch: a.parts.branch };
    const job = Effect.acquireUseRelease(
      d.engine.submit(
        { kind: a.principal.kind as JobView["owner"]["kind"], id: a.principal.id },
        { kind: UI_KIND, params, project: a.parts.project, via: { plugin: `${a.row.id}@${a.row.version}` }, rights: a.rights, priority: "interactive", maxAttempts: 1 },
      ),
      (j) =>
        Effect.gen(function* () {
          const ended = yield* d.engine.wait([j.id], { timeoutMs: UI_RENDER_TIMEOUT_S * 1000 }).pipe(Effect.catchIf((e) => e.code === "WAIT_TIMEOUT", () => Effect.fail(timedOut(a.row.id, a.parts.surface))));
          const done = ended[0];
          if (done === undefined) return yield* Effect.fail(finError("INTERNAL", "the render's job vanished", { job: j.id }));
          if (done.startedAt != null) startedAt = done.startedAt;
          if (done.state === "succeeded") return (done.result as { state?: unknown } | null)?.state ?? null;
          if (done.error?.code === "PLUGIN_TIMEOUT") return yield* Effect.fail(timedOut(a.row.id, a.parts.surface));
          if (done.error !== undefined) return yield* Effect.fail(asError(done.error, principalClass(a.principal) === "person"));
          return yield* Effect.fail(finError("JOB_CANCELLED", `the render of ${a.parts.surface} was cancelled`, { job: j.id }));
        }),
      // Unless it ended: cancelled in the background, so the surface is answered at once.
      (j, exit) => (Exit.isSuccess(exit) ? Effect.void : Effect.sync(() => void Effect.runFork(Effect.ignore(d.engine.cancel(j.id))))),
    );
    const failed = (error: FinError): { startedAt: number; result: Result } => {
      report(a, error.code === "PLUGIN_TIMEOUT" ? "timeout" : "failed", started, error.code);
      return { startedAt, result: { ok: false, error } };
    };
    return Effect.runPromise(Effect.result(job)).then((got): { startedAt: number; result: Result } => {
      if (got._tag === "Failure") return failed(got.failure);
      const state = got.success;
      const checked = pluginUiState(a.surface.state, state);
      if (!checked.ok) {
        report(a, "invalid", started, "UI_STATE_INVALID");
        const error = finError("UI_STATE_INVALID", `${a.row.id}'s surface ${a.parts.surface} answered a state its schema does not allow`, { plugin: a.row.id, surface: a.parts.surface, problems: checked.problems });
        return { startedAt, result: { ok: false, error } };
      }
      states.set(a.key, state);
      report(a, "ok", started);
      return { startedAt, result: { ok: true, state } };
    }).catch((e: unknown) => failed(toFinError(e)));
  };

  /** Runs the slot's next render when it may (one at a time, `gapMs` apart). */
  const pump = (vk: string, slot: Slot): void => {
    if (slot.busy || slot.next === undefined || slot.timer !== undefined) return;
    const { ask, waiters } = slot.next;
    // Answered meanwhile (an earlier render of the same context): no job.
    if (states.has(ask.key)) {
      slot.next = undefined;
      const r: Result = { ok: true, state: states.get(ask.key) };
      for (const w of waiters) w(r);
      return idle(vk, slot);
    }
    const wait = slot.lastStart + gapMs - clock();
    if (wait > 0) {
      slot.timer = setTimeout(() => {
        slot.timer = undefined;
        pump(vk, slot);
      }, wait);
      return;
    }
    slot.next = undefined;
    slot.busy = true;
    slot.lastStart = clock();
    void runJob(ask).then(({ startedAt, result }) => {
      slot.busy = false;
      // Paced from when the job started in the process (a cold spawn is not counted against the gap).
      slot.lastStart = Math.max(slot.lastStart, startedAt);
      for (const w of waiters) w(result);
      if (slot.next === undefined) idle(vk, slot);
      else pump(vk, slot);
    });
  };

  /** An idle slot is dropped once its gap has passed (the map holds only viewers rendering now). */
  const idle = (vk: string, slot: Slot): void => {
    const t = setTimeout(() => {
      if (!slot.busy && slot.next === undefined && slot.timer === undefined && slots.get(vk) === slot) slots.delete(vk);
    }, gapMs);
    t.unref?.();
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
      const surface = surfaceOf(yield* uiOf(row), req.surface);
      if (surface === undefined) return yield* Effect.fail(finError("UI_SURFACE_UNKNOWN", `${req.plugin} has no surface ${req.surface}`, { plugin: req.plugin, surface: req.surface }));
      // Host context alone: nothing to render.
      if (surface.state == null || row.kind !== "code") return {};
      const branch = yield* d.projects.resolveBranch(req.projectId, req.branch ?? "main");
      const context = yield* Effect.try({ try: () => pluginUiRenderContext(surface.dependsOn, req.context ?? {}, req.projectId, branch), catch: toFinError });
      const rights = d.host.rightsOf(invokerOf(principal), d.grants(row.id));
      const parts: UiStateKeyParts = { plugin: row.id, version: row.version, surface: req.surface, authority: authorityOf(rights), project: req.projectId, branch };
      const key = stateKey(parts, context);
      if (states.has(key)) return { documentJson: JSON.stringify(states.get(key)) };
      const r = yield* Effect.promise(() => schedule({ principal, row, surface, rights, parts, context, key }));
      return r.ok ? { documentJson: JSON.stringify(r.state) } : yield* Effect.fail(r.error);
    });

  return { render, keyOf, states };
}

export type UiRenderService = ReturnType<typeof makeUiRender>;
