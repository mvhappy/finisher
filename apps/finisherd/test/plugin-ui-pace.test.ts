// `ui.render`'s pace, state cache and documents (plan 8K Task 8, Decision 6; first-class spec
// §5.4) on a test clock: a fake job engine whose jobs the test dispatches and ends (a job's
// `startedAt` is its dispatch, as the real engine's), the `plugin` family's real `workerResult`
// and `UiDocuments`, and timers the test runs, so each window is exact. One render at a time per
// surface and viewer, dispatched ≥ 250 ms apart; a slot is never forgotten before its window
// ends; a render that timed out holds its slot until the engine says the job ended, however long
// and whether or not the cancel was taken; a kept state is served only for the latest context
// asked of its viewer and the surface's current schema; a checked document waits for its render
// and goes on every end.
import type { FinError, JobView } from "@finisher/contracts";
import type { JobRights, UiContributions } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { describe, expect, test } from "vitest";
import { makeUiDocuments, uiWorkerResult } from "../src/plugins/ui/documents.ts";
import { makeUiStates } from "../src/plugins/ui/state.ts";
import { makeUiRender, type UiRenderDeps } from "../src/plugins/ui/render.ts";
import type { InstalledFull } from "../src/plugins/tables.ts";
import { LOCAL } from "../src/principal.ts";

const ID = "@test/paced";
const ROWS = { type: "object", properties: { n: { type: "integer" } }, required: ["n"], additionalProperties: false };

/** Lets every pending promise and Effect step run (no wall clock passes). */
async function flush(): Promise<void> {
  for (let i = 0; i < 30; i++) await new Promise<void>((r) => setImmediate(r));
}

/** A test clock and the timers that run on it. */
function testClock() {
  let now = 0;
  let seq = 0;
  const due = new Map<number, { at: number; fn: () => void }>();
  return {
    now: () => now,
    timers: {
      set: (fn: () => void, ms: number): unknown => {
        const id = ++seq;
        due.set(id, { at: now + Math.max(0, ms), fn });
        return id;
      },
      clear: (h: unknown): void => void due.delete(h as number),
    },
    /** Moves the clock to `to`, running each timer due on the way, in order. */
    async to(to: number): Promise<void> {
      await flush();
      for (;;) {
        const next = [...due.entries()].filter(([, t]) => t.at <= to).sort((a, b) => a[1].at - b[1].at || a[0] - b[0])[0];
        if (next === undefined) break;
        due.delete(next[0]);
        now = Math.max(now, next[1].at);
        next[1].fn();
        await flush();
      }
      now = to;
      await flush();
    },
  };
}

type Clock = ReturnType<typeof testClock>;

interface FakeJob {
  readonly id: string;
  readonly submittedAt: number;
  readonly context: Record<string, unknown>;
  readonly host: unknown;
  startedAt?: number;
  state: "running" | "succeeded" | "failed" | "cancelled";
  cancelAsked: boolean;
  result?: unknown;
  error?: { code: string; message: string };
}

/**
 * A job engine whose jobs end when the test says; `wait` times out on the test clock. A job is
 * dispatched (`startedAt`, the row entering `running`) at its submit unless the test says it
 * waited in the queue (`start`); its result goes through the family's `workerResult`.
 */
function fakeEngine(clock: Clock, docs: ReturnType<typeof makeUiDocuments>, opts: { cancelFails?: boolean; cancelHangs?: boolean; cancelDies?: boolean } = {}) {
  const workerResult = uiWorkerResult(docs);
  const jobs: FakeJob[] = [];
  const waiters: Array<() => void> = [];
  const view = (j: FakeJob): JobView =>
    ({ id: j.id, kind: "plugin.ui", state: j.state, ...(j.startedAt === undefined ? {} : { startedAt: j.startedAt }), ...(j.result === undefined ? {} : { result: j.result }), ...(j.error === undefined ? {} : { error: j.error }) }) as unknown as JobView;
  const settled = () => {
    for (const w of waiters.splice(0)) w();
  };
  const engine: UiRenderDeps["engine"] = {
    submit: (_owner, spec) =>
      Effect.sync(() => {
        const j: FakeJob = { id: `j${jobs.length + 1}`, submittedAt: clock.now(), startedAt: clock.now(), context: (spec.params as { context: Record<string, unknown> }).context, host: spec.host, state: "running", cancelAsked: false };
        jobs.push(j);
        return view(j);
      }),
    wait: (ids, opts) =>
      Effect.callback<ReadonlyArray<JobView>, FinError>((resume) => {
        const j = jobs.find((x) => x.id === ids[0])!;
        let done = false;
        const check = () => {
          if (done || j.state === "running") return false;
          done = true;
          resume(Effect.succeed([view(j)]));
          return true;
        };
        if (check()) return;
        const timer = clock.timers.set(() => {
          if (done) return;
          done = true;
          resume(Effect.fail({ code: "WAIT_TIMEOUT", message: "timed out", details: {} } as unknown as FinError));
        }, opts.timeoutMs);
        const poll = () => {
          if (!check()) waiters.push(poll);
          else clock.timers.clear(timer);
        };
        waiters.push(poll);
      }),
    // The engine takes the request; the job ends when its process does (the test's `cancelled`).
    cancel: (id) =>
      opts.cancelDies === true
        ? Effect.die(new Error("the cancel broke"))
        : opts.cancelHangs === true
        ? Effect.never
        : opts.cancelFails === true
        ? Effect.fail({ code: "INTERNAL", message: "the cancel failed", details: {} } as unknown as FinError)
        : Effect.sync(() => {
            const j = jobs.find((x) => x.id === id)!;
            j.cancelAsked = true;
            return view(j);
          }),
  };
  return {
    engine,
    jobs,
    /** Dispatched at `at` after a wait in the queue. */
    start(id: string, at = clock.now()) {
      jobs.find((x) => x.id === id)!.startedAt = at;
    },
    /** The worker answers `{state}`: the family takes it; the job ends as it says. */
    answer(id: string, state: unknown, then?: { code: string }) {
      const j = jobs.find((x) => x.id === id)!;
      const taken = workerResult({ state }, { ...view(j), host: j.host });
      if ("error" in taken) {
        j.state = "failed";
        j.error = taken.error as { code: string; message: string };
      } else if (then !== undefined) {
        // The worker failed after its answer (a warm run's held-files check): the job fails.
        j.state = "failed";
        j.error = { code: then.code, message: "after the answer" };
      } else {
        j.state = "succeeded";
        j.result = taken.value;
      }
      settled();
    },
    succeed(id: string, state: unknown) {
      this.answer(id, state);
    },
    cancelled(id: string) {
      const j = jobs.find((x) => x.id === id)!;
      j.state = "cancelled";
      j.error = { code: "JOB_CANCELLED", message: "cancelled" };
      settled();
    },
  };
}

const row = (source: "registry" | "dev" = "registry"): InstalledFull =>
  ({ id: ID, version: "1.0.0", kind: "code", enabled: true, state: "active", source, treeHash: "t", dir: "d", installedBy: "console:console", installedAt: 0 }) as unknown as InstalledFull;

const RIGHTS = { principal: { kind: "local", id: "local" }, class: "person", scopes: ["project.read"], projects: "all", libraries: [], grants: [], rightsHash: "a".repeat(32), generation: 0 } as unknown as JobRights;

function rig(opts: { source?: "registry" | "dev"; schema?: () => object; cancelFails?: boolean; cancelHangs?: boolean; cancelDies?: boolean } = {}) {
  const clock = testClock();
  const docs = makeUiDocuments();
  const fake = fakeEngine(clock, docs, { cancelFails: opts.cancelFails ?? false, cancelHangs: opts.cancelHangs ?? false, cancelDies: opts.cancelDies ?? false });
  const logged: string[] = [];
  const schema = opts.schema ?? (() => ROWS);
  const ui = makeUiRender({
    host: { rightsOf: () => RIGHTS },
    engine: fake.engine,
    projects: { resolveBranch: () => Effect.succeed("01B") },
    installed: () => row(opts.source),
    grants: () => [],
    readUi: async () => ({ surfaces: { panes: [{ id: "s", title: "t", tree: [], state: schema(), dependsOn: ["selection.count"] }] } }) as unknown as UiContributions,
    documents: docs,
    log: (m) => void logged.push(m),
    clock: clock.now,
    timers: clock.timers,
  });
  /** Asks for `n`'s render; its answer when it comes. */
  const ask = (n: number) => {
    const out: { exit?: Exit.Exit<unknown, FinError> } = {};
    void Effect.runPromiseExit(ui.render(LOCAL, { projectId: "01P", plugin: ID, surface: "s", context: { "selection.count": n } })).then((e) => {
      out.exit = e;
    });
    return out;
  };
  return { clock, fake, ui, ask, docs, logged };
}

const doc = (e: Exit.Exit<unknown, FinError> | undefined) => (e !== undefined && Exit.isSuccess(e) ? JSON.parse((e.value as { documentJson: string }).documentJson) : e);

describe("ui.render pace", () => {
  test("idle_timer_never_erases_a_newer_window: an older render's idle timer leaves a newer render's 250 ms window in place", async () => {
    const r = rig();
    // A starts at 0 and ends at 20.
    const a = r.ask(1);
    await r.clock.to(0);
    expect(r.fake.jobs).toHaveLength(1);
    await r.clock.to(20);
    r.fake.succeed("j1", { n: 1 });
    await r.clock.to(20);
    expect(doc(a.exit)).toEqual({ n: 1 });
    // B at 250 (a new context): its window opens; it ends at 260.
    await r.clock.to(250);
    const b = r.ask(2);
    await r.clock.to(250);
    expect(r.fake.jobs).toHaveLength(2);
    await r.clock.to(260);
    r.fake.succeed("j2", { n: 2 });
    await r.clock.to(260);
    expect(doc(b.exit)).toEqual({ n: 2 });
    // C at 280: A's idle timer (due at 270) must not have reopened the slot early.
    await r.clock.to(280);
    const c = r.ask(3);
    await r.clock.to(280);
    expect(r.fake.jobs).toHaveLength(2);
    await r.clock.to(499);
    expect(r.fake.jobs).toHaveLength(2);
    await r.clock.to(500);
    expect(r.fake.jobs).toHaveLength(3);
    expect(r.fake.jobs[2]!.submittedAt).toBe(500);
    r.fake.succeed("j3", { n: 3 });
    await r.clock.to(500);
    expect(doc(c.exit)).toEqual({ n: 3 });
  });

  test("timed_out_render_holds_its_slot_until_the_job_ends: the caller is answered at 2 s; the next render waits for the engine's end and paces from the job's start", async () => {
    const r = rig();
    const a = r.ask(1);
    await r.clock.to(0);
    // Queued first: dispatched at 100.
    r.fake.start("j1", 100);
    // B is asked while A runs.
    await r.clock.to(50);
    const b = r.ask(2);
    await r.clock.to(2000);
    // A is answered at 2 s and its job is asked to stop; it is still running.
    expect(a.exit !== undefined && Exit.isFailure(a.exit)).toBe(true);
    expect(JSON.stringify(a.exit)).toContain("PLUGIN_TIMEOUT");
    expect(r.fake.jobs[0]!.cancelAsked).toBe(true);
    await r.clock.to(3000);
    // While A's process still runs, no second render starts.
    expect(r.fake.jobs).toHaveLength(1);
    r.fake.cancelled("j1");
    await r.clock.to(3000);
    expect(r.fake.jobs).toHaveLength(2);
    expect(r.fake.jobs[1]!.context["selection.count"]).toBe(2);
    r.fake.succeed("j2", { n: 2 });
    await r.clock.to(3000);
    expect(doc(b.exit)).toEqual({ n: 2 });
  });

  test("failed_render_paces_from_the_job_start: a quick failure after a late dispatch still waits 250 ms from the dispatch", async () => {
    const r = rig();
    const a = r.ask(1);
    await r.clock.to(0);
    r.fake.start("j1", 200);
    await r.clock.to(210);
    r.fake.cancelled("j1");
    await r.clock.to(210);
    expect(a.exit !== undefined && Exit.isFailure(a.exit)).toBe(true);
    r.ask(2);
    await r.clock.to(449);
    expect(r.fake.jobs).toHaveLength(1);
    await r.clock.to(450);
    expect(r.fake.jobs).toHaveLength(2);
  });
});

describe("ui.render cancellation", () => {
  test("cancel_failure_keeps_the_slot_closed: a timed-out render whose cancel fails holds its viewer until the job ends, however long; said in the log", async () => {
    const r = rig({ cancelFails: true });
    const a = r.ask(1);
    await r.clock.to(50);
    const b = r.ask(2);
    await r.clock.to(2000);
    expect(JSON.stringify(a.exit)).toContain("PLUGIN_TIMEOUT");
    // Long past any fixed wait: the job may still run, so no second render.
    await r.clock.to(120_000);
    expect(r.fake.jobs).toHaveLength(1);
    expect(b.exit).toBeUndefined();
    expect(r.logged.length).toBeGreaterThan(0);
    expect(r.logged[0]).toContain("j1");
    r.fake.cancelled("j1");
    await r.clock.to(120_000);
    expect(r.fake.jobs).toHaveLength(2);
    r.fake.succeed("j2", { n: 2 });
    await r.clock.to(120_000);
    expect(doc(b.exit)).toEqual({ n: 2 });
  });
});

describe("ui.render cancel that never answers", () => {
  test("hung_cancel_still_logged_and_slot_held: a cancel that never answers is waited on beside the job's end, logged each round", async () => {
    const r = rig({ cancelHangs: true });
    const a = r.ask(1);
    await r.clock.to(50);
    const b = r.ask(2);
    await r.clock.to(2000);
    expect(JSON.stringify(a.exit)).toContain("PLUGIN_TIMEOUT");
    await r.clock.to(120_000);
    expect(r.fake.jobs).toHaveLength(1);
    expect(b.exit).toBeUndefined();
    expect(r.logged.length).toBeGreaterThanOrEqual(3);
    expect(r.logged[0]).toContain("j1");
    expect(r.logged[0]).toContain("has not answered");
    r.fake.cancelled("j1");
    await r.clock.to(120_000);
    expect(r.fake.jobs).toHaveLength(2);
    r.fake.succeed("j2", { n: 2 });
    await r.clock.to(120_000);
    expect(doc(b.exit)).toEqual({ n: 2 });
  });
});

describe("ui.render cancel that dies", () => {
  test("cancel_defect_is_a_failed_cancel: a cancel that dies is logged as failed, never an unhandled rejection, and the slot waits for the job", async () => {
    const r = rig({ cancelDies: true });
    const a = r.ask(1);
    await r.clock.to(50);
    const b = r.ask(2);
    await r.clock.to(2000);
    expect(JSON.stringify(a.exit)).toContain("PLUGIN_TIMEOUT");
    await r.clock.to(40_000);
    expect(r.fake.jobs).toHaveLength(1);
    expect(r.logged[0]).toContain("the cancel failed");
    r.fake.cancelled("j1");
    await r.clock.to(40_000);
    r.fake.succeed("j2", { n: 2 });
    await r.clock.to(40_000);
    expect(doc(b.exit)).toEqual({ n: 2 });
  });
});

describe("ui.render documents", () => {
  test("awaited_document_never_evicted: a render's document outlives any number of others put meanwhile", async () => {
    const r = rig();
    const a = r.ask(1);
    await r.clock.to(0);
    r.fake.succeed("j1", { n: 1 });
    // Before the render takes it: other jobs' documents, far past the store's bound.
    for (let i = 0; i < 200; i++) r.docs.put(`other${i}`, { ok: true, state: { n: i } });
    await r.clock.to(0);
    expect(doc(a.exit)).toEqual({ n: 1 });
  });

  test("document_released_on_every_end: a worker failing after its answer, a timeout, and an invalid answer leave no document held", async () => {
    const r = rig();
    // Answered, then the warm run failed: the render fails, its document goes.
    const a = r.ask(1);
    await r.clock.to(0);
    r.fake.answer("j1", { n: 1 }, { code: "PLUGIN_CRASHED" });
    await r.clock.to(0);
    expect(JSON.stringify(a.exit)).toContain("PLUGIN_CRASHED");
    expect(r.docs.size()).toBe(0);
    // Timed out, then answered while being cancelled: no one's.
    await r.clock.to(300);
    const b = r.ask(2);
    await r.clock.to(2300);
    expect(JSON.stringify(b.exit)).toContain("PLUGIN_TIMEOUT");
    r.fake.succeed("j2", { n: 2 });
    await r.clock.to(2300);
    expect(r.docs.size()).toBe(0);
    // Invalid: the problems were the render's to tell.
    await r.clock.to(2600);
    const c = r.ask(3);
    await r.clock.to(2600);
    r.fake.succeed("j3", { n: "three" });
    await r.clock.to(2600);
    expect(JSON.stringify(c.exit)).toContain("UI_STATE_INVALID");
    expect(r.docs.size()).toBe(0);
  });

  test("pending_reservation_does_not_raise_the_bound: a render still waiting for its worker leaves the bound on held outcomes as it is", () => {
    const docs = makeUiDocuments(2);
    docs.expect("pending");
    for (let i = 0; i < 5; i++) docs.put(`x${i}`, { ok: true, state: i });
    expect(docs.size()).toBe(2);
  });

  test("unawaited_document_dropped_at_job_end: a document no render waits for goes when its job ends", () => {
    const docs = makeUiDocuments(4);
    docs.put("x", { ok: true, state: 1 });
    docs.ended("x");
    expect(docs.size()).toBe(0);
    // An awaited one stays past the bound and past its job's end, until taken or released.
    docs.expect("y");
    docs.put("y", { ok: true, state: 2 });
    for (let i = 0; i < 10; i++) docs.put(`z${i}`, { ok: true, state: i });
    docs.ended("y");
    expect(docs.take("y")).toEqual({ ok: true, state: 2 });
    expect(docs.size()).toBeLessThanOrEqual(4);
    docs.expect("w");
    docs.release("w");
    docs.put("w", { ok: true, state: 3 });
    docs.ended("w");
    expect(docs.size()).toBeLessThanOrEqual(4);
    expect(docs.take("w")).toBeUndefined();
  });
});

describe("ui.render state cache", () => {
  test("evicted_marker_never_admits_a_stale_render: a viewer whose latest ask was evicted keeps no render's state", () => {
    const states = makeUiStates(2);
    states.supersede("v1#A");
    states.supersede("v1#B");
    // Other viewers' asks push v1's marker (B) out.
    states.supersede("v2#x");
    states.supersede("v3#x");
    // A, asked before B, ends now: it is not kept.
    states.set("v1#A", { n: "old" });
    expect(states.has("v1#A")).toBe(false);
    expect(states.get("v1#A")).toBeUndefined();
  });

  test("older_render_never_repopulates: A runs, B is asked, A ends; asking A again renders it, and a failed B leaves no A", async () => {
    const r = rig();
    const a = r.ask(1);
    await r.clock.to(50);
    const b = r.ask(2);
    await r.clock.to(100);
    r.fake.succeed("j1", { n: 1 });
    await r.clock.to(100);
    expect(doc(a.exit)).toEqual({ n: 1 });
    // B is the latest asked: A's document is not kept for it.
    await r.clock.to(120);
    const again = r.ask(1);
    await r.clock.to(120);
    expect(again.exit).toBeUndefined();
    // The next render takes the latest context (A again) and answers both.
    await r.clock.to(250);
    expect(r.fake.jobs).toHaveLength(2);
    expect(r.fake.jobs[1]!.context["selection.count"]).toBe(1);
    r.fake.succeed("j2", { n: 11 });
    await r.clock.to(250);
    expect(doc(again.exit)).toEqual({ n: 11 });
    expect(doc(b.exit)).toEqual({ n: 11 });

    // The same order with B failing: C runs, D is asked, C ends, D fails; C is not kept.
    await r.clock.to(600);
    r.ask(5);
    await r.clock.to(650);
    const d = r.ask(6);
    await r.clock.to(700);
    r.fake.succeed("j3", { n: 5 });
    await r.clock.to(850);
    expect(r.fake.jobs).toHaveLength(4);
    r.fake.cancelled("j4");
    await r.clock.to(860);
    expect(d.exit !== undefined && Exit.isFailure(d.exit)).toBe(true);
    await r.clock.to(1200);
    r.ask(5);
    await r.clock.to(1200);
    expect(r.fake.jobs).toHaveLength(5);
  });

  test("only_the_latest_context_is_served: A, B, then A again renders A again (fc §5.4: a changed dependency renders)", async () => {
    const r = rig();
    for (const [i, n, at] of [[1, 1, 0], [2, 2, 300], [3, 1, 600]] as const) {
      await r.clock.to(at);
      const x = r.ask(n);
      await r.clock.to(at);
      expect(r.fake.jobs).toHaveLength(i);
      r.fake.succeed(`j${i}`, { n: n * 10 + i });
      await r.clock.to(at);
      expect(doc(x.exit)).toEqual({ n: n * 10 + i });
    }
    // The same context as the latest: kept, no job.
    await r.clock.to(900);
    const again = r.ask(1);
    await r.clock.to(900);
    expect(r.fake.jobs).toHaveLength(3);
    expect(doc(again.exit)).toEqual({ n: 13 });
  });

  test("schema_change_misses_the_cache: a developer plugin's surface schema edited in place renders again, never the old document", async () => {
    let schema: object = ROWS;
    const r = rig({ source: "dev", schema: () => schema });
    const first = r.ask(1);
    await r.clock.to(0);
    r.fake.succeed("j1", { n: 1 });
    await r.clock.to(0);
    expect(doc(first.exit)).toEqual({ n: 1 });
    // The same context, the schema changed (a string now): the kept document is not this schema's.
    schema = { type: "object", properties: { n: { type: "string" } }, required: ["n"], additionalProperties: false };
    await r.clock.to(300);
    const second = r.ask(1);
    await r.clock.to(300);
    expect(r.fake.jobs).toHaveLength(2);
    r.fake.succeed("j2", { n: "one" });
    await r.clock.to(300);
    expect(doc(second.exit)).toEqual({ n: "one" });
  });
});
