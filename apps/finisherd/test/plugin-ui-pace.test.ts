// `ui.render`'s pace and state cache (plan 8K Task 8, Decision 6; first-class spec §5.4) on a
// test clock: a fake job engine whose jobs the test starts and ends, and timers the test runs, so
// each window is exact. One render at a time per surface and viewer, starts ≥ 250 ms apart from
// the job's actual start; a slot is never forgotten before its window ends; a render that timed
// out holds its slot until the engine says the job ended; a kept state is served only for the
// latest context of its viewer and the surface's current schema.
import type { FinError, JobView } from "@finisher/contracts";
import type { JobRights, UiContributions } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { describe, expect, test } from "vitest";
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
  startedAt?: number;
  state: "running" | "succeeded" | "failed" | "cancelled";
  cancelAsked: boolean;
  result?: unknown;
  error?: { code: string; message: string };
}

/** A job engine whose jobs end when the test says; `wait` times out on the test clock. */
function fakeEngine(clock: Clock, documents: Map<string, unknown>) {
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
        const j: FakeJob = { id: `j${jobs.length + 1}`, submittedAt: clock.now(), context: (spec.params as { context: Record<string, unknown> }).context, state: "running", cancelAsked: false };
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
    // The engine takes the request; the job ends when its process does (the test's `end`).
    cancel: (id) =>
      Effect.sync(() => {
        const j = jobs.find((x) => x.id === id)!;
        j.cancelAsked = true;
        return view(j);
      }),
  };
  return {
    engine,
    jobs,
    start(id: string, at = clock.now()) {
      jobs.find((x) => x.id === id)!.startedAt = at;
    },
    succeed(id: string, state: unknown) {
      const j = jobs.find((x) => x.id === id)!;
      j.startedAt ??= j.submittedAt;
      // The family checked the document and handed it over; the job keeps its size only.
      documents.set(id, state);
      j.result = { bytes: JSON.stringify(state).length };
      j.state = "succeeded";
      settled();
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

function rig(opts: { source?: "registry" | "dev"; schema?: () => object } = {}) {
  const clock = testClock();
  const documents = new Map<string, unknown>();
  const fake = fakeEngine(clock, documents);
  const schema = opts.schema ?? (() => ROWS);
  const ui = makeUiRender({
    host: { rightsOf: () => RIGHTS },
    engine: fake.engine,
    projects: { resolveBranch: () => Effect.succeed("01B") },
    installed: () => row(opts.source),
    grants: () => [],
    readUi: async () => ({ surfaces: { panes: [{ id: "s", title: "t", tree: [], state: schema(), dependsOn: ["selection.count"] }] } }) as unknown as UiContributions,
    documents: { take: (job) => (documents.has(job) ? documents.get(job) : undefined) },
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
  return { clock, fake, ui, ask };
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
    // A cold start: the process takes the job at 100.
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

  test("failed_render_paces_from_the_job_start: a quick failure after a slow start still waits 250 ms from the start", async () => {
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

describe("ui.render state cache", () => {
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
