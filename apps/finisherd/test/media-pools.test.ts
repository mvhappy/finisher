// 6B-1 Task 9: the 5C asks of sub-project 6 spec §3.2, met through 5C's interfaces: `hwenc` is
// sized from the capability report's encoder session limit (2 where unknown, plan Decision 18),
// and the batch media kinds take a RAM-scaled memory rule.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { FinError, JobView } from "@finisher/contracts";
import type { MediaCapabilities } from "@finisher/core-types";
import { resolveMemoryRule } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { defaultPools } from "../src/jobs/pools.ts";
import { FAILED_KEEP_MS, REPROBE_AFTER_MS, accept, hwencSize, mediaCapabilities, provisional } from "../src/media/caps.ts";
import { BATCH_MEMORY, BATCH_MEMORY_LARGE, mediaBatchMemory } from "../src/media/memory.ts";
import { closeTestEngines, testEngine } from "./support/jobs.ts";

const OWNER = { kind: "person", id: "p1" } as const;
const MiB = 1024 * 1024;

afterEach(closeTestEngines);

/** An engine that answers `media.capabilities` with `result` (or fails) and records pools. */
function fakeEngine(result: unknown, ok = true) {
  const pools = defaultPools(8);
  const job = { id: "j1" } as JobView;
  const engine = {
    submit: () => Effect.succeed(job),
    wait: () =>
      Effect.succeed([
        ok
          ? ({ ...job, state: "succeeded", result } as unknown as JobView)
          : ({ ...job, state: "failed", error: { code: "WORKER_CRASHED", message: "x", details: {} } } as unknown as JobView),
      ]),
    definePool: (name: string, size: number) => pools.define(name, size),
  };
  return { engine, pools };
}

const encoder = (backend: string, hw: boolean, sessionLimit?: number) => ({ backend, class: "gpu", codec: "h264", hw, intraOnly: true, sessionLimit });

describe("hwenc", () => {
  test("hwenc_resized_from_caps", async () => {
    const { engine, pools } = fakeEngine({ codecs: [], audio: [], encoders: [encoder("mf-hw", true, 3), encoder("svt-av1", false)], gpu: null, worker: {} });
    await Effect.runPromise(mediaCapabilities({ engine })(OWNER));
    expect(pools.size("hwenc")).toBe(3);
  });

  test("a failed ask, then a good one, resizes on the good one", async () => {
    const pools = defaultPools(8);
    let calls = 0;
    const good = { codecs: [], audio: [], encoders: [encoder("videotoolbox", true, 4)], gpu: null, worker: {} };
    const engine = {
      submit: () => Effect.succeed({ id: "j" } as JobView),
      wait: () => {
        calls++;
        const state = calls === 1 ? { state: "failed", error: { code: "WORKER_CRASHED", message: "x", details: {} } } : { state: "succeeded", result: good };
        return Effect.succeed([{ id: "j", ...state } as unknown as JobView]);
      },
      definePool: (name: string, size: number) => pools.define(name, size),
    };
    let clock = 0;
    const caps = mediaCapabilities({ engine, now: () => clock });
    await Effect.runPromise(Effect.flip(caps(OWNER)));
    expect(pools.size("hwenc")).toBe(2);
    // Asked again once the failure is no longer kept (6D re-check O-c).
    clock += FAILED_KEEP_MS;
    await Effect.runPromise(caps(OWNER));
    expect(pools.size("hwenc")).toBe(4);
  });

  test("a failed report leaves 2", async () => {
    const { engine, pools } = fakeEngine(undefined, false);
    const e = await Effect.runPromise(Effect.flip(mediaCapabilities({ engine })(OWNER)));
    expect((e as FinError).code).toBe("WORKER_CRASHED");
    expect(pools.size("hwenc")).toBe(2);
  });

  test("a v1 report, or hardware encoders without a counted limit, keep 2", async () => {
    const { engine, pools } = fakeEngine({ codecs: { video: [] }, gpu: null, worker: {} });
    await Effect.runPromise(mediaCapabilities({ engine })(OWNER));
    expect(pools.size("hwenc")).toBe(2);
    expect(hwencSize({ encoders: [encoder("videotoolbox", true)] })).toBe(2);
    // Several hardware encoders: the smallest counted limit (the pool is shared).
    expect(hwencSize({ encoders: [encoder("mf-hw", true, 4), encoder("mf-ms", true, 1), encoder("svt-av1", false, 9)] })).toBe(1);
    expect(hwencSize({ encoders: [encoder("mf-hw", true, 0)] })).toBe(2);
  });
});

describe("a provisional answer (an encoder's test clip hung)", () => {
  const hung = { backend: "videotoolbox", class: "os", codec: "h264", reason: "hung", code: "ENCODER_HUNG" };
  const starved = { codecs: [], audio: [], encoders: [encoder("svt-av1", false)], excluded: [hung], gpu: null, worker: {} };
  const good = { codecs: [], audio: [], encoders: [encoder("videotoolbox", true, 4), encoder("svt-av1", false)], gpu: null, worker: {} };

  /** An engine answering `answers` in turn (the last one again), with the timers it was asked to set. */
  function scripted(answers: ReadonlyArray<unknown>) {
    const pools = defaultPools(8);
    let asked = 0;
    const engine = {
      submit: () => Effect.succeed({ id: `j${asked}` } as JobView),
      wait: () => Effect.succeed([{ id: "j", state: "succeeded", result: answers[Math.min(asked++, answers.length - 1)] } as unknown as JobView]),
      definePool: (name: string, size: number) => pools.define(name, size),
    };
    const timers: Array<{ ms: number; run: () => void }> = [];
    const schedule = (run: () => void, ms: number) => {
      const t = { ms, run };
      timers.push(t);
      return () => {
        const i = timers.indexOf(t);
        if (i >= 0) timers.splice(i, 1);
      };
    };
    const next = async () => {
      const t = timers.shift();
      expect(t, "a re-probe was scheduled").toBeDefined();
      t!.run();
      await new Promise((r) => setTimeout(r, 0));
      return t!.ms;
    };
    return { engine, pools, timers, schedule, next, asked: () => asked };
  }

  test("an answer with a hung exclusion is provisional; failed or open-failed ones are not", () => {
    expect(provisional(starved)).toBe(true);
    expect(provisional(good)).toBe(false);
    expect(provisional({ ...good, excluded: [{ ...hung, reason: "failed", code: "ENCODE_FAILED" }] })).toBe(false);
    expect(provisional({ codecs: { video: [] } })).toBe(false);
  });

  test("is asked again later, and the new answer replaces it (hwenc too)", async () => {
    const s = scripted([starved, good]);
    let answered = 0;
    const caps = mediaCapabilities({ engine: s.engine, schedule: s.schedule, onAnswer: () => answered++ });
    expect(await Effect.runPromise(caps(OWNER))).toBe(starved);
    expect(pools(s).hwenc).toBe(2);
    // Asking again before the re-probe answers the provisional answer without a job.
    expect(await Effect.runPromise(caps(OWNER))).toBe(starved);
    expect(s.asked()).toBe(1);
    expect(await s.next()).toBe(REPROBE_AFTER_MS[0]);
    expect(s.asked()).toBe(2);
    expect(caps.current()).toBe(good);
    expect(pools(s).hwenc).toBe(4);
    // A final answer is kept for the run: nothing more is scheduled; `onAnswer` saw the first only.
    expect(s.timers).toHaveLength(0);
    expect(await Effect.runPromise(caps(OWNER))).toBe(good);
    expect(s.asked()).toBe(2);
    expect(answered).toBe(1);
  });

  test("is asked again a bounded number of times", async () => {
    const s = scripted([starved]);
    const caps = mediaCapabilities({ engine: s.engine, schedule: s.schedule });
    await Effect.runPromise(caps(OWNER));
    const waited: number[] = [];
    for (let i = 0; i < REPROBE_AFTER_MS.length; i++) waited.push(await s.next());
    expect(waited).toEqual([...REPROBE_AFTER_MS]);
    expect(s.timers).toHaveLength(0);
    expect(s.asked()).toBe(1 + REPROBE_AFTER_MS.length);
    expect(caps.current()).toBe(starved);
  });

  test("a final first answer schedules nothing", async () => {
    const s = scripted([good]);
    await Effect.runPromise(mediaCapabilities({ engine: s.engine, schedule: s.schedule })(OWNER));
    expect(s.timers).toHaveLength(0);
  });

  const pools = (s: { pools: ReturnType<typeof defaultPools> }) => ({ hwenc: s.pools.size("hwenc") });

  // Review round 2, finding 1: a decoder's fixture that timed out leaves no `hung` exclusion;
  // the answer's own `provisional` says so. The file is the worker's wire form: fin-workers'
  // `a_decoder_timeout_answers_provisional` checks its answer serialises to it.
  test("a decoder timeout's answer, as the worker serialises it, is asked again", async () => {
    const wire = JSON.parse(readFileSync(join(import.meta.dirname, "../../../crates/fin-workers/tests/fixtures/caps-decoder-hung.json"), "utf8")) as MediaCapabilities;
    expect(wire.excluded ?? []).toEqual([]);
    expect(wire.dropped).toEqual([{ backend: "videotoolbox", class: "os", codec: "av1", reason: "hung" }]);
    expect(provisional(wire)).toBe(true);
    const s = scripted([wire, good]);
    const caps = mediaCapabilities({ engine: s.engine, schedule: s.schedule });
    expect(await Effect.runPromise(caps(OWNER))).toBe(wire);
    expect(await s.next()).toBe(REPROBE_AFTER_MS[0]);
    expect(caps.current()).toBe(good);
    expect(provisional({ ...wire, provisional: false })).toBe(false);
  });

  test("dispose cancels the pending re-probe (server shutdown)", async () => {
    const s = scripted([starved, good]);
    const caps = mediaCapabilities({ engine: s.engine, schedule: s.schedule });
    await Effect.runPromise(caps(OWNER));
    expect(s.timers).toHaveLength(1);
    caps.dispose();
    expect(s.timers).toHaveLength(0);
    expect(s.asked()).toBe(1);
    // The default timer is cleared too (a real one, never run).
    const real = mediaCapabilities({ engine: scripted([starved]).engine });
    await Effect.runPromise(real(OWNER));
    real.dispose();
  });
});

// Review round 2, finding 2: one probe in flight and one re-probe chain per server run, and an
// answer never replaced by an older or provisional one once a final one is kept.
describe("concurrent asks", () => {
  const hung = { backend: "videotoolbox", class: "os", codec: "h264", reason: "hung", code: "ENCODER_HUNG" };
  const starved = { codecs: [], audio: [], encoders: [], excluded: [hung], provisional: true, gpu: null, worker: {} };
  const good = { codecs: [], audio: [], encoders: [encoder("videotoolbox", true, 4)], gpu: null, worker: {} };

  /** An engine whose jobs answer when the test says (`answer(i, result)`), each job its own. */
  function gated() {
    const pools = defaultPools(8);
    const gates: Array<(r: unknown) => void> = [];
    const owners: string[] = [];
    let resized = 0;
    const engine = {
      submit: (owner: { id: string }) => {
        owners.push(owner.id);
        return Effect.succeed({ id: `j${owners.length - 1}` } as JobView);
      },
      wait: ([id]: ReadonlyArray<string>) =>
        Effect.promise(() => new Promise<unknown>((r) => (gates[Number(id!.slice(1))] = r))).pipe(Effect.map((result) => [{ id, state: "succeeded", result } as unknown as JobView])),
      definePool: (name: string, size: number) => {
        resized++;
        pools.define(name, size);
      },
    };
    const timers: Array<{ ms: number; run: () => void }> = [];
    const schedule = (run: () => void, ms: number) => {
      timers.push({ ms, run });
      return () => undefined;
    };
    const tick = () => new Promise((r) => setTimeout(r, 0));
    return { engine, pools, gates, owners, timers, schedule, tick, resized: () => resized };
  }

  // 7G Task 13 review: every probe is the server's own (`system:media`), whoever asked first.
  test("callers of different owners share one probe, and its answer is applied once", async () => {
    const g = gated();
    let answered = 0;
    const caps = mediaCapabilities({ engine: g.engine, schedule: g.schedule, onAnswer: () => answered++ });
    const asks = [caps(OWNER), caps({ kind: "person", id: "p2" }), caps({ kind: "system", id: "s" } as never)].map((e) => Effect.runPromise(e));
    await g.tick();
    expect(g.owners).toEqual(["media"]);
    g.gates[0]!(starved);
    const answers = await Promise.all(asks);
    expect(answers.every((a) => (a as unknown) === starved)).toBe(true);
    // One answer: `onAnswer` once, one re-probe chain (one timer), `hwenc` left at its default.
    expect(answered).toBe(1);
    expect(g.timers).toHaveLength(1);
    expect(g.resized()).toBe(0);
  });

  test("a provisional answer never replaces a final one, and the chain stops at the final one", async () => {
    const g = gated();
    const caps = mediaCapabilities({ engine: g.engine, schedule: g.schedule });
    const first = Effect.runPromise(caps(OWNER));
    await g.tick();
    g.gates[0]!(starved);
    await first;
    // The re-probe answers final; nothing more is scheduled, and later asks answer it.
    g.timers.shift()!.run();
    await g.tick();
    expect(g.owners).toHaveLength(2);
    g.gates[1]!(good);
    await g.tick();
    expect(caps.current()).toBe(good);
    expect(g.pools.size("hwenc")).toBe(4);
    expect(g.timers).toHaveLength(0);
    // Asking again answers the final answer without a job.
    expect(await Effect.runPromise(caps(OWNER))).toBe(good);
    expect(g.owners).toHaveLength(2);
  });

  test("a re-probe that answers after a newer one is not applied", () => {
    // `accept` is the cache's rule (probes are numbered as they start): a final answer is never
    // replaced, nor a newer one by an older.
    expect(accept({ seq: 2, final: true }, 3)).toBe(false);
    expect(accept({ seq: 2, final: false }, 1)).toBe(false);
    expect(accept({ seq: 2, final: false }, 2)).toBe(false);
    expect(accept({ seq: 2, final: false }, 3)).toBe(true);
    expect(accept(undefined, 1)).toBe(true);
  });

  /** An engine whose every wait the test ends: `timeout` (`WAIT_TIMEOUT`, the job runs on) or with the job's `result`. */
  function waited() {
    const pools = defaultPools(8);
    const owners: string[] = [];
    const waits: Array<{ readonly id: string; readonly end: (r: "timeout" | { readonly result: unknown } | { readonly failed: string }) => void }> = [];
    let resized = 0;
    const engine = {
      submit: (owner: { id: string }) => (owners.push(owner.id), Effect.succeed({ id: `j${owners.length - 1}` } as JobView)),
      wait: ([id]: ReadonlyArray<string>, opts: { readonly timeoutMs: number }) =>
        Effect.callback<ReadonlyArray<JobView>, FinError>((resume) => {
          waits.push({
            id: id!,
            end: (r) =>
              resume(
                r === "timeout"
                  ? Effect.fail(finError("WAIT_TIMEOUT", `the jobs did not finish within ${opts.timeoutMs} ms`, { jobs: [id!], timeoutMs: opts.timeoutMs }))
                  : Effect.succeed(["result" in r ? { id, state: "succeeded", result: r.result } : { id, state: "failed", error: { code: r.failed, message: "x", details: {} } }] as unknown as JobView[]),
              ),
          });
        }),
      definePool: (name: string, size: number) => (resized++, pools.define(name, size)),
    };
    const tick = () => new Promise((r) => setTimeout(r, 0));
    return { engine, pools, owners, waits, tick, resized: () => resized };
  }

  // codex-o review of Task 8 with 6D: a wait that times out leaves the job running; it stays the
  // probe in flight, so a later call (another owner's, past the failure keep) waits on it rather
  // than submitting a second job, and its answer is applied once.
  test("a timed-out wait keeps its job: a later call waits on it, and its answer is applied once", async () => {
    const w = waited();
    let clock = 1_000_000;
    let answered = 0;
    const caps = mediaCapabilities({ engine: w.engine, now: () => clock, schedule: () => () => undefined, onAnswer: () => answered++ });
    const first = Effect.runPromise(Effect.flip(caps(OWNER)));
    await w.tick();
    w.waits[0]!.end("timeout");
    expect((await first).code).toBe("WAIT_TIMEOUT");
    // Within the keep a call fails at once with the timeout; past it, another owner's call waits on the same job.
    clock += FAILED_KEEP_MS - 1;
    expect((await Effect.runPromise(Effect.flip(caps({ kind: "person", id: "p2" })))).code).toBe("WAIT_TIMEOUT");
    clock += 1;
    const second = Effect.runPromise(caps({ kind: "person", id: "p2" }));
    await w.tick();
    expect(w.owners).toEqual(["media"]);
    expect(w.waits.map((x) => x.id)).toEqual(["j0", "j0"]);
    w.waits[1]!.end({ result: good });
    expect(await second).toBe(good);
    expect(caps.current()).toBe(good);
    expect(answered).toBe(1);
    expect(w.resized()).toBe(1);
    expect(w.pools.size("hwenc")).toBe(4);
    expect(await Effect.runPromise(caps(OWNER))).toBe(good);
    expect(w.owners).toEqual(["media"]);
    expect(w.waits).toHaveLength(2);
  });

  test("a timed-out job's late answer is applied though no one waits on it", async () => {
    const w = waited();
    let answered = 0;
    const caps = mediaCapabilities({ engine: w.engine, schedule: () => () => undefined, onAnswer: () => answered++ });
    const first = Effect.runPromise(Effect.flip(caps(OWNER)));
    await w.tick();
    w.waits[0]!.end("timeout");
    expect((await first).code).toBe("WAIT_TIMEOUT");
    await w.tick();
    expect(w.waits.map((x) => x.id)).toEqual(["j0", "j0"]);
    w.waits[1]!.end({ result: good });
    await w.tick();
    expect(caps.current()).toBe(good);
    expect(answered).toBe(1);
    expect(w.pools.size("hwenc")).toBe(4);
    expect(await Effect.runPromise(caps({ kind: "person", id: "p2" }))).toBe(good);
    expect(w.owners).toEqual(["media"]);
  });

  // codex-o re-check (optional): two timeouts, callers of several owners joining, then a
  // provisional answer: one job, its answer applied once, one re-probe scheduled.
  test("repeated timeouts with several joining owners: one job, one answer, one re-probe", async () => {
    const w = waited();
    let clock = 1_000_000;
    let answered = 0;
    const timers: Array<() => void> = [];
    const caps = mediaCapabilities({ engine: w.engine, now: () => clock, schedule: (f) => (timers.push(f), () => undefined), onAnswer: () => answered++ });
    const first = Effect.runPromise(Effect.flip(caps(OWNER)));
    await w.tick();
    w.waits[0]!.end("timeout");
    expect((await first).code).toBe("WAIT_TIMEOUT");
    clock += FAILED_KEEP_MS;
    const joined = ["p2", "p3"].map((id) => Effect.runPromise(Effect.flip(caps({ kind: "person", id }))));
    await w.tick();
    w.waits.at(-1)!.end("timeout");
    for (const j of joined) expect((await j).code).toBe("WAIT_TIMEOUT");
    clock += FAILED_KEEP_MS;
    const late = ["p4", "p5"].map((id) => Effect.runPromise(caps({ kind: "person", id })));
    await w.tick();
    expect(w.owners).toEqual(["media"]);
    expect(new Set(w.waits.map((x) => x.id))).toEqual(new Set(["j0"]));
    const provisionalAnswer = { ...(good as object), provisional: true };
    w.waits.at(-1)!.end({ result: provisionalAnswer });
    for (const l of late) expect(await l).toBe(provisionalAnswer);
    await w.tick();
    expect(answered).toBe(1);
    expect(w.resized()).toBe(1);
    expect(timers).toHaveLength(1);
    expect(w.owners).toEqual(["media"]);
  });

  test("a timed-out job that then fails ends the probe: the next call past the keep submits anew", async () => {
    const w = waited();
    let clock = 1_000_000;
    const caps = mediaCapabilities({ engine: w.engine, now: () => clock, schedule: () => () => undefined });
    const first = Effect.runPromise(Effect.flip(caps(OWNER)));
    await w.tick();
    w.waits[0]!.end("timeout");
    await first;
    await w.tick();
    clock += FAILED_KEEP_MS;
    w.waits[1]!.end({ failed: "WORKER_CRASHED" });
    await w.tick();
    // The job's own failure is now the one kept.
    expect((await Effect.runPromise(Effect.flip(caps(OWNER)))).code).toBe("WORKER_CRASHED");
    clock += FAILED_KEEP_MS;
    const again = Effect.runPromise(caps({ kind: "person", id: "p2" }));
    await w.tick();
    expect(w.owners).toEqual(["media", "media"]);
    w.waits[2]!.end({ result: good });
    expect(await again).toBe(good);
  });
});

describe("batch media memory", () => {
  test("batch_memory_rule_scales", () => {
    // Caps sized to a source at the 16 Mi-sample cap (#224): its frame and audio readers'
    // tables peak near 4 GiB, before any decode or encode.
    expect(mediaBatchMemory({ width: 1920, height: 1080 })).toEqual({ ramFraction: 0.25, capMiB: 6144 });
    expect(mediaBatchMemory({ width: 1080, height: 1920 })).toEqual(BATCH_MEMORY);
    expect(mediaBatchMemory({ width: 3840, height: 2160 })).toEqual({ ramFraction: 0.35, capMiB: 8192 });
    expect(mediaBatchMemory({ width: 1921, height: 1080 })).toEqual(BATCH_MEMORY_LARGE);
    expect(mediaBatchMemory(undefined)).toEqual(BATCH_MEMORY);
    // min(6 GiB, 25 %) on 8 GiB and 64 GiB; min(8 GiB, 35 %) on 8 GiB.
    expect(resolveMemoryRule(BATCH_MEMORY, 8192 * MiB)).toBe(2048 * MiB);
    expect(resolveMemoryRule(BATCH_MEMORY, 65536 * MiB)).toBe(6144 * MiB);
    expect(resolveMemoryRule(BATCH_MEMORY_LARGE, 8192 * MiB)).toBe(Math.floor(0.35 * 8192 * MiB));
  });

  // 5C's `WORKER_OOM` carries `{used?, signal?}`, never `limit` (`src/jobs/host.ts`).
  test("a job over a RAM-scaled limit fails WORKER_OOM (5C's path)", async () => {
    const os = await import("node:os");
    const rule = { ramFraction: (64 * MiB) / os.totalmem(), capMiB: 4096 };
    const t = await testEngine({ timing: { rssSampleMs: 50 }, testKinds: { overrides: { "test.oom": { memory: rule } } } });
    const v = await t.runJob("test.oom", { mib: 256, holdMs: 5000 });
    expect(v.state).toBe("failed");
    expect(v.error?.code).toBe("WORKER_OOM");
    expect(v.error?.details).toHaveProperty("used");
  });
});
