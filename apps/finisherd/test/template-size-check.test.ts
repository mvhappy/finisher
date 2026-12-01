// Template checks by size class (#238, `media/template-size-check.ts`): the verdict key with a side
// (the base key unchanged), what `passing` lists (the largest class passed, the smallest refused),
// the looks' `ensure(fp, path, side)` through the one queue (FIFO with the base checks, joined and
// backed off per (fingerprint, side), the base first, nothing when a kept verdict covers the
// class), `noteTemplateSizeSkips`, the export's `checkSized` (direct, waited for), and the kind's
// limits by class. The engine is a fake whose jobs the tests end; the files and their probes are
// real.
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobView } from "@finisher/contracts";
import { probe as fileProbe, stagedBlake3, validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { mediaTemplateSizeCheckKind, TEMPLATE_SIZE_CHECK_TIMEOUT_S } from "../src/jobs/kinds/media.templateSizeCheck.ts";
import type { CheckEngine } from "../src/media/look-check-wait.ts";
import { makeTemplateChecks, templateVerdictOf } from "../src/media/template-check.ts";
import { MEDIA_TEMPLATE_SIZE_CHECK, noteTemplateSizeSkips, templateCheckKey, templateSizeMemory } from "../src/media/template-size-check.ts";
import { writeBoundManifest } from "./support/bound-manifest.ts";
import { lottieTemplate, writeDotLottie } from "./support/dotlottie.ts";
import { type FakeJob, fakeCheckEngine, templatePass } from "./support/fake-check-engine.ts";
import { deadline } from "./support/hang-guard.ts";

let work: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-template-size-")));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

let n = 0;
/** A template file (each its own bytes) and its fingerprint and BLAKE3. */
async function template() {
  const path = join(work, `t${n}.lottie`);
  writeDotLottie(path, lottieTemplate(`t${n++}`));
  const fp = (JSON.parse(await fileProbe(path)) as { fingerprint: string }).fingerprint;
  return { path, fp, blake3: await stagedBlake3(path) };
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** Polls `f` until it holds; past 2 s (strict) or the test's timeout (`hang-guard.ts`) it fails. */
async function until(f: () => boolean, what: string) {
  const end = deadline(2_000);
  while (!f()) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await sleep(5);
  }
}

interface Sub {
  readonly id: string;
  readonly kind: string;
  readonly params: { readonly blake3: string; readonly side?: number; readonly fingerprint: string };
  end(view: Partial<JobView>): void;
}

/** A fake engine: every submit is a job the test ends (`end`), in submit order. */
function setup(opts: { backoffMs?: number; hash?: (path: string) => Promise<string> } = {}) {
  const jobs: Sub[] = [];
  const engine: CheckEngine = {
    submit: (_owner, spec) =>
      Effect.sync(() => {
        const id = `j${jobs.length}`;
        let resolve!: (v: JobView) => void;
        const done = new Promise<JobView>((r) => (resolve = r));
        ends.set(id, done);
        jobs.push({ id, kind: spec.kind, params: spec.params as Sub["params"], end: (v) => resolve({ id, kind: spec.kind, ...v } as JobView) });
        return { id, kind: spec.kind, state: "queued" } as unknown as JobView;
      }),
    wait: (ids) => Effect.promise(() => ends.get(ids[0] as string) as Promise<JobView>).pipe(Effect.map((v) => [v])),
  };
  const ends = new Map<string, Promise<JobView>>();
  const serverData = mkdtempSync(join(work, "sd-"));
  const checks = makeTemplateChecks({ serverData, engine: () => engine, waitMs: 0, ...(opts.backoffMs === undefined ? {} : { backoffMs: opts.backoffMs }), ...(opts.hash === undefined ? {} : { hash: opts.hash }) });
  const pass = (j: Sub) => j.end({ state: "succeeded", result: { blake3: j.params.blake3, frames: j.params.side === undefined ? 4 : 2, millis: 1, ...(j.params.side === undefined ? {} : { side: j.params.side }) } });
  const fail = (j: Sub, code: string, details: object = {}) => j.end({ state: "failed", error: { code, message: code, details } });
  const job = async (i: number) => {
    await until(() => jobs.length > i, `job ${i}`);
    return jobs[i] as Sub;
  };
  /** Whether `p` is still pending after a moment (queued behind another check). */
  const pending = async (p: Promise<unknown>) => (await Promise.race([p.then(() => false), sleep(60).then(() => true)])) as boolean;
  return { jobs, checks, job, pass, fail, pending };
}

/** Ends the base check of `t` (job `i`) with a pass, after `ensure(t)` started it. */
async function basePass(s: ReturnType<typeof setup>, t: { fp: string; path: string }, i: number) {
  const p = s.checks.ensure(t.fp, t.path);
  s.pass(await s.job(i));
  await p;
}

describe("the verdict key", () => {
  test("holds the side; the base key is byte for byte today's", () => {
    const v = { renderVersion: 7, templateStack: "thorvg 1.1.3" };
    expect(templateCheckKey("b3", v, "cgroup")).toBe('["b3",7,"thorvg 1.1.3","media.templateCheck",2,2,"cgroup"]');
    expect(templateCheckKey("b3", v, "cgroup", 2048)).toBe('["b3",7,"thorvg 1.1.3","media.templateSizeCheck",1,2,"cgroup",2048]');
  });
});

describe("passing", () => {
  test("lists the largest class passed and the smallest refused", async () => {
    const s = setup();
    const t = await template();
    await basePass(s, t, 0);
    expect(await s.checks.passing(t.fp)).toEqual({ fingerprint: t.fp, blake3: t.blake3 });
    let p = s.checks.ensure(t.fp, t.path, 1024);
    s.pass(await s.job(1));
    await p;
    p = s.checks.ensure(t.fp, t.path, 8192);
    s.fail(await s.job(2), "MEDIA_LIMIT");
    await p;
    p = s.checks.ensure(t.fp, t.path, 4096);
    s.fail(await s.job(3), "WORKER_CRASHED", { signal: "abrt", stderrTail: "" });
    await p;
    expect(s.jobs.map((j) => j.params.side)).toEqual([undefined, 1024, 8192, 4096]);
    expect(await s.checks.passing(t.fp)).toEqual({ fingerprint: t.fp, blake3: t.blake3, side: 1024, refused: { side: 4096, reason: "crashed" } });
  });
});

describe("ensure at a class", () => {
  test("runs FIFO with the base checks", async () => {
    const s = setup();
    const [a, b] = [await template(), await template()];
    await basePass(s, b, 0);
    const first = s.checks.ensure(a.fp, a.path);
    const second = s.checks.ensure(b.fp, b.path, 2048);
    const j1 = await s.job(1);
    expect([j1.params.fingerprint, j1.params.side]).toEqual([a.fp, undefined]);
    expect(await s.pending(second)).toBe(true);
    expect(s.jobs).toHaveLength(2);
    s.pass(j1);
    await first;
    const j2 = await s.job(2);
    expect([j2.kind, j2.params.fingerprint, j2.params.side]).toEqual(["media.templateSizeCheck", b.fp, 2048]);
    s.pass(j2);
    await second;
  });

  test("the same (fingerprint, side) joins; another side queues", async () => {
    const s = setup();
    const t = await template();
    await basePass(s, t, 0);
    const one = s.checks.ensure(t.fp, t.path, 1024);
    expect(s.checks.ensure(t.fp, t.path, 1024)).toBe(one);
    const other = s.checks.ensure(t.fp, t.path, 2048);
    expect(other).not.toBe(one);
    s.pass(await s.job(1));
    await one;
    const j = await s.job(2);
    expect(j.params.side).toBe(2048);
    s.pass(j);
    await other;
    expect(s.jobs).toHaveLength(3);
  });

  test("a pass at 4096 starts nothing for 2048", async () => {
    const s = setup();
    const t = await template();
    await basePass(s, t, 0);
    const p = s.checks.ensure(t.fp, t.path, 4096);
    s.pass(await s.job(1));
    await p;
    await s.checks.ensure(t.fp, t.path, 2048);
    await s.checks.ensure(t.fp, t.path, 1024);
    expect(s.jobs).toHaveLength(2);
  });

  test("a refusal at 2048 starts nothing for 4096, and backs it off", async () => {
    const s = setup();
    const [t, blocker] = [await template(), await template()];
    await basePass(s, t, 0);
    const p = s.checks.ensure(t.fp, t.path, 2048);
    s.fail(await s.job(1), "TEMPLATE_INVALID", { reason: "renderFailed" });
    await p;
    await s.checks.ensure(t.fp, t.path, 4096);
    expect(s.jobs).toHaveLength(2);
    // Backed off: with the queue busy, a later ensure at 4096 does not even wait its turn.
    const busy = s.checks.ensure(blocker.fp, blocker.path);
    await s.job(2);
    expect(await s.pending(s.checks.ensure(t.fp, t.path, 4096))).toBe(false);
    s.pass(s.jobs[2] as Sub);
    await busy;
  });

  test("with no base verdict the base runs first; a base refusal stops", async () => {
    const s = setup();
    const [t, bad] = [await template(), await template()];
    let p = s.checks.ensure(t.fp, t.path, 2048);
    const base = await s.job(0);
    expect(base.kind).toBe("media.templateCheck");
    s.pass(base);
    const sized = await s.job(1);
    expect([sized.kind, sized.params.side]).toEqual(["media.templateSizeCheck", 2048]);
    s.pass(sized);
    await p;
    p = s.checks.ensure(bad.fp, bad.path, 2048);
    s.fail(await s.job(2), "TEMPLATE_INVALID", { reason: "loadFailed" });
    await p;
    expect(s.jobs).toHaveLength(3);
  });

  test("a hang backs off that (fingerprint, side) only", async () => {
    const s = setup();
    const [t, blocker] = [await template(), await template()];
    await basePass(s, t, 0);
    const p = s.checks.ensure(t.fp, t.path, 1024);
    s.fail(await s.job(1), "WORKER_HUNG");
    await p;
    expect(await s.checks.passing(t.fp)).toEqual({ fingerprint: t.fp, blake3: t.blake3 });
    const busy = s.checks.ensure(blocker.fp, blocker.path);
    await s.job(2);
    expect(await s.pending(s.checks.ensure(t.fp, t.path, 1024))).toBe(false);
    const other = s.checks.ensure(t.fp, t.path, 2048);
    expect(await s.pending(other)).toBe(true);
    s.pass(s.jobs[2] as Sub);
    await busy;
    s.pass(await s.job(3));
    await other;
  });

  test("JOB_INPUT_INVALID backs nothing off", async () => {
    const s = setup();
    const t = await template();
    await basePass(s, t, 0);
    const p = s.checks.ensure(t.fp, t.path, 1024);
    // The check runs once more with its bytes after a lost input, then gives up.
    s.fail(await s.job(1), "JOB_INPUT_INVALID");
    s.fail(await s.job(2), "JOB_INPUT_INVALID");
    await p;
    const again = s.checks.ensure(t.fp, t.path, 1024);
    s.pass(await s.job(3));
    await again;
    expect((await s.checks.passing(t.fp))?.side).toBe(1024);
  });
});

/**
 * `fake`'s engine whose waits end at their job's end, or when the test runs one out
 * (`expireFirst`: the job's oldest wait still running fails `WAIT_TIMEOUT`), never by the clock.
 */
function heldWaits(fake: ReturnType<typeof fakeCheckEngine>) {
  const waits: { readonly id: string; readonly expire: () => void }[] = [];
  const engine: CheckEngine = {
    ...fake.engine,
    wait: (ids) =>
      Effect.flatMap(
        Effect.promise(() => {
          const job = fake.jobs.find((j) => j.id === ids[0]) as FakeJob;
          let w!: (typeof waits)[number];
          return new Promise<JobView | undefined>((resolve) => {
            w = { id: job.id, expire: () => resolve(undefined) };
            waits.push(w);
            void job.done.then(resolve);
          }).finally(() => waits.splice(waits.indexOf(w), 1));
        }),
        (done) => (done === undefined ? Effect.fail(finError("WAIT_TIMEOUT", "the test ran the wait out")) : Effect.succeed([done])),
      ),
  };
  return {
    engine,
    /** How many waits on `job` are running. */
    waiting: (job: FakeJob) => waits.filter((w) => w.id === job.id).length,
    expireFirst: (job: FakeJob) => waits.find((w) => w.id === job.id)?.expire(),
  };
}

describe("the backstop of a look's sized check (#569)", () => {
  test("an export's direct checkSized joining a look's queued sized job keeps the backstop off it", async () => {
    const t = await template();
    let staged: (b: string) => string | undefined = () => undefined;
    const fake = fakeCheckEngine((p) => staged(p.blake3) !== undefined);
    // The waits run out when the test says (`held`), not by the clock: the order the test is
    // about (the export joins, then the look's first wait runs out) is the test's, never a race
    // between two timers (#1037). The backstop reads at the look's first run-out wait.
    const held = heldWaits(fake);
    const checks = makeTemplateChecks({ serverData: mkdtempSync(join(work, "sd-")), engine: () => held.engine, waitMs: 1_000, backoffMs: 300, backstopMs: 0 });
    staged = checks.staged;
    const base = checks.ensure(t.fp, t.path);
    await until(() => fake.jobs.length > 0, "the base job");
    fake.pass(fake.jobs[0] as FakeJob, templatePass((fake.jobs[0] as FakeJob).params));
    await base;
    const look = checks.ensure(t.fp, t.path, 2048);
    await until(() => fake.jobs.length > 1 && held.waiting(fake.jobs[1] as FakeJob) === 1, "the look's wait on its sized job");
    const job = fake.jobs[1] as FakeJob;
    // The export's check of the same bytes at the same class joins the queued job while the
    // look's first wait runs; its own wait outlasts that one.
    const stage = checks.stagePath() as string;
    await fileProbe(t.path, stage);
    const exported = Effect.runPromise(checks.checkSized(t.fp, stage, 2048));
    await until(() => fake.calls.submit > 2 && held.waiting(job) === 2, "the export's wait on the joined job");
    expect(fake.jobs).toHaveLength(2);
    // The look's first wait runs out: it asks for the job, sees the export waiting and leaves it
    // alone (it waits on).
    held.expireFirst(job);
    await until(() => fake.calls.get > 0 && held.waiting(job) === 2, "the backstop's read and the look's next wait");
    expect(fake.calls.failQueued).toBe(0);
    fake.pass(job, { ...templatePass(job.params), side: 2048 });
    await exported;
    await look;
    expect(fake.calls.failQueued).toBe(0);
    expect((await checks.passing(t.fp))?.side).toBe(2048);
  }, 30_000);


  test("a queued job is failed and its class backed off; a paused one keeps its stage until it ends", async () => {
    const t = await template();
    let staged: (b: string) => string | undefined = () => undefined;
    const fake = fakeCheckEngine((p) => staged(p.blake3) !== undefined);
    const checks = makeTemplateChecks({ serverData: mkdtempSync(join(work, "sd-")), engine: () => fake.engine, waitMs: 50, backoffMs: 500 });
    staged = checks.staged;
    const jobAt = async (i: number) => {
      await until(() => fake.jobs.length > i, `job ${i}`);
      return fake.jobs[i] as FakeJob;
    };
    const base = checks.ensure(t.fp, t.path);
    const b = await jobAt(0);
    fake.pass(b, templatePass(b.params));
    await base;
    // Never dispatched: failed at the back-off, its stage let go, the class (only) backed off.
    await checks.ensure(t.fp, t.path, 2048);
    expect([fake.calls.failQueued, fake.jobs[1]?.state, checks.staged(t.blake3)]).toEqual([1, "failed", undefined]);
    const submits = fake.calls.submit;
    await checks.ensure(t.fp, t.path, 2048);
    expect(fake.calls.submit).toBe(submits);
    // A user's pause: the look moves on, the stage held by a detached waiter until the job ends.
    const paused = checks.ensure(t.fp, t.path, 4096);
    const job = await jobAt(2);
    job.state = "paused";
    await paused;
    expect([fake.calls.failQueued, checks.staged(t.blake3) !== undefined]).toEqual([1, true]);
    job.state = "running";
    fake.pass(job, { ...templatePass(job.params), side: 4096 });
    await until(() => checks.staged(t.blake3) === undefined, "the paused job's stage let go");
  }, 30_000);
});

describe("refused (#238 re-check N2)", () => {
  test("a kept base refusal of a fingerprint's bytes is noted; a later pass is what looks list", async () => {
    const t = await template();
    const s = setup();
    expect(await s.checks.refused(t.fp)).toBe(false);
    const p = s.checks.ensure(t.fp, t.path);
    s.fail(await s.job(0), "TEMPLATE_INVALID", { reason: "loadFailed" });
    await p;
    expect([await s.checks.refused(t.fp), await s.checks.passing(t.fp)]).toEqual([true, undefined]);
    // A hang is not kept: no refusal noted.
    const h = await template();
    const q = s.checks.ensure(h.fp, h.path);
    s.fail(await s.job(1), "WORKER_HUNG");
    await q;
    expect(await s.checks.refused(h.fp)).toBe(false);
  });
});

describe("a look's sized check of other bytes (#238 review O1)", () => {
  test("a file that is not the listed pass's bytes starts no sized check, and is backed off", async () => {
    const t = await template();
    let other = false;
    const s = setup({ hash: async (path) => (other ? "0".repeat(64) : stagedBlake3(path)) });
    await basePass(s, t, 0);
    other = true;
    await s.checks.ensure(t.fp, t.path, 1024);
    await s.checks.ensure(t.fp, t.path, 1024);
    expect(s.jobs).toHaveLength(1);
    expect((await s.checks.passing(t.fp))?.side).toBeUndefined();
  });
});

describe("noteTemplateSizeSkips", () => {
  test("starts the class of a template of the look's own manifest only", async () => {
    const inDir = join(work, `in-${n++}`);
    mkdirSync(inDir);
    const original = { path: "/lib/title.lottie", size: 1, mtimeNs: "1" };
    const asset = (fingerprint: string, kind = "lottieTemplate") => ({ asset: fingerprint, kind, fingerprint, original });
    writeBoundManifest(inDir, { assets: [asset("fp1"), asset("fp2", "image")] });
    const skip = (details: object, code = "TEMPLATE_UNCHECKED") => ({ code, details });
    const calls: unknown[] = [];
    await noteTemplateSizeSkips(
      inDir,
      [
        skip({ reason: "sizeUnchecked", side: 1024, fingerprint: "fp1" }),
        skip({ reason: "sizeUnchecked", side: 1024, fingerprint: "fp1" }),
        skip({ reason: "sizeUnchecked", side: 3000, fingerprint: "fp1" }),
        skip({ reason: "sizeUnchecked", side: 256, fingerprint: "fp1" }),
        skip({ reason: "sizeUnchecked", side: 2048, fingerprint: "fp9" }),
        skip({ reason: "sizeUnchecked", side: 2048, fingerprint: "fp2" }),
        skip({ reason: "noVerdict", side: 2048, fingerprint: "fp1" }),
        skip({ reason: "sizeUnchecked", side: 2048, fingerprint: "fp1" }, "TEMPLATE_INVALID"),
      ],
      { ensure: async (...a) => void calls.push(a) },
    );
    expect(calls).toEqual([["fp1", "/lib/title.lottie", 1024]]);
  });
});

describe("checkSized", () => {
  test("waits for its check and never queues behind looks", async () => {
    const s = setup();
    const [t, blocker] = [await template(), await template()];
    const busy = s.checks.ensure(blocker.fp, blocker.path);
    await s.job(0);
    const stage = join(work, `stage-${n++}.lottie`);
    await fileProbe(t.path, stage);
    let done = false;
    const sized = Effect.runPromise(s.checks.checkSized(t.fp, stage, 2048, "a1")).then(() => (done = true));
    s.pass(await s.job(1));
    const j = await s.job(2);
    expect([j.kind, j.params.side]).toEqual(["media.templateSizeCheck", 2048]);
    expect(await s.pending(sized)).toBe(true);
    s.fail(j, "MEDIA_LIMIT");
    const e = (await sized.catch((x: FinError) => x)) as FinError;
    expect(done).toBe(false);
    expect([e.code, (e.details as { reason?: string; side?: number; asset?: string }).reason, (e.details as { side?: number }).side]).toEqual(["TEMPLATE_INVALID", "memory", 2048]);
    // The kept refusal answers at once at 2048 and above.
    await expect(Effect.runPromise(s.checks.checkSized(t.fp, stage, 8192))).rejects.toMatchObject({ code: "TEMPLATE_INVALID" });
    expect(s.jobs).toHaveLength(3);
    s.pass(s.jobs[0] as Sub);
    await busy;
  });
});

describe("the kind's limits", () => {
  test("memory and timeout follow the class", () => {
    const kind = mediaTemplateSizeCheckKind({ staged: () => undefined });
    expect(kind.timeoutS).toBe(TEMPLATE_SIZE_CHECK_TIMEOUT_S);
    expect(TEMPLATE_SIZE_CHECK_TIMEOUT_S).toBe(60);
    expect(kind.maxAttempts).toBe(1);
    expect(kind.warm).toBe(false);
    const memory = kind.memory as (p: { side: number }) => unknown;
    expect([1024, 2048, 4096, 8192].map((side) => memory({ side }))).toEqual([
      { fixedMiB: 512, sampledMiB: 1024, commitMiB: 1024 },
      { fixedMiB: 512, sampledMiB: 1024, commitMiB: 1024 },
      { fixedMiB: 1024, sampledMiB: 1536, commitMiB: 2048 },
      { fixedMiB: 2048, sampledMiB: 3072, commitMiB: 4096 },
    ]);
    expect(templateSizeMemory(4096)).toEqual({ fixedMiB: 1024, sampledMiB: 1536, commitMiB: 2048 });
    // Never less commit charge than the base check (#462): a Windows host would otherwise keep a refusal the base passes.
    for (const side of [1024, 2048, 4096, 8192]) expect(templateSizeMemory(side).commitMiB).toBeGreaterThanOrEqual(1024);
    const dedupe = kind.dedupe as (p: unknown) => string;
    expect(dedupe({ blake3: "b3", side: 2048 })).toBe('["media.templateSizeCheck","b3",2048]');
  });

  test("fin-node's params take each size class and refuse any other side", () => {
    const params = (side: number) => ({ fingerprint: "fp", blake3: "b3", side });
    for (const side of [1024, 2048, 4096, 8192]) expect(validateJobParams(MEDIA_TEMPLATE_SIZE_CHECK, 1, params(side))).toMatchObject({ ok: true });
    for (const side of [0, 256, 512, 1000, 3000, 16384]) expect(validateJobParams(MEDIA_TEMPLATE_SIZE_CHECK, 1, params(side))).toMatchObject({ ok: false });
    expect(JSON.stringify(validateJobParams(MEDIA_TEMPLATE_SIZE_CHECK, 1, params(3000)))).toContain("params.side");
    // The base check's params are unchanged: a side is no field of it.
    expect(validateJobParams("media.templateCheck", 2, params(1024))).toMatchObject({ ok: false });
  });

  test("a sampled pass over half its class's limit is not kept", () => {
    const MiB = 1024 * 1024;
    const job = (peak: number) => ({ id: "j", state: "succeeded", result: { blake3: "b3", side: 4096, frames: 2, millis: 1, peakRssBytes: peak } }) as unknown as JobView;
    const keep = (peak: number, side?: number) => {
      const v = templateVerdictOf(job(peak), "fp", "sampled", "b3", side);
      return "keep" in v && v.keep;
    };
    expect(keep(700 * MiB, 4096)).toBe(true);
    expect(keep(769 * MiB, 4096)).toBe(false);
    expect(keep(1500 * MiB, 8192)).toBe(true);
    expect(keep(700 * MiB)).toBe(false);
  });
});
