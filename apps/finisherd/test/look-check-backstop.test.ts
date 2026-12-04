// #569: a look's check job the engine never dispatches. Measured from the look's own submit, past
// the looks' back-off: a job still queued that no direct waiter (`asset.probe`, the commit gate,
// `media.svgVerdict`) holds is failed (`failQueued`, which leaves a job that just started alone),
// its fingerprint backed off and the next look run; a job a user paused, or one queued under a
// `pause {all}`, is never failed, but the look stops waiting (backed off, its queue slot freed)
// while a detached waiter keeps its stage held until the job ends (bounded: past the bound it is
// failed); a later look joining such a job stops at once, holding nothing more; a running job is
// left to the kind's own time limit. For both checks.
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { JobView } from "@finisher/contracts";
import { probe as fileProbe, stagedBlake3 } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { type LookCheckQueue, makeLookCheckQueue } from "../src/media/look-check-queue.ts";
import { makeSvgChecks } from "../src/media/svg-check.ts";
import { makeTemplateChecks } from "../src/media/template-check.ts";
import { lottieTemplate, writeDotLottie } from "./support/dotlottie.ts";
import { type FakeJob, fakeCheckEngine, heldWaits, sleep, svgPass, templatePass, until } from "./support/fake-check-engine.ts";

let work: string;
beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "fin-look-backstop-"));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

let n = 0;
/** Short backstop / back-off window used by the clock-driven tests (a queued job timing out, or back-off cycles). */
const BACKOFF_MS = 500;
/**
 * The looks' back-off the tests use unless they watch it end: it starts when a look ends and must
 * outlast what a test does before it checks it (the next look's whole run, on a loaded machine),
 * so it is not the backstop's short wait, which production shares (#569).
 */
const HELD_BACKOFF_MS = 60_000;

/** One kind's checks over a fake engine, as the tests drive them. */
interface Kind {
  readonly name: string;
  /** A file of this kind, distinct by `tag`. */
  file(tag: string): string;
  make(opts: { waitMs: number; looks?: LookCheckQueue; backoffMs?: number; held?: boolean }): {
    readonly fake: ReturnType<typeof fakeCheckEngine>;
    /** With `held`: the engine's waits end only with their job or when the test runs one out (the backstop then reads at the first run-out). */
    readonly held: ReturnType<typeof heldWaits>;
    /** A look's check; resolves when the look stops. */
    ensure(fp: string, path: string): Promise<unknown>;
    /** A direct check of `path`'s bytes (a probe's), staged as a probe stages. */
    direct(fp: string, path: string): Promise<unknown>;
    /** Whether the look's fingerprint is backed off: a look of it starts nothing. */
    backedOff(fp: string, path: string): Promise<boolean>;
    staged(blake3: string): string | undefined;
    stageFiles(): number;
    pass(job: FakeJob): void;
  };
}

const svgKind: Kind = {
  name: "svg",
  file: (tag) => {
    const path = join(work, `f${n++}.svg`);
    writeFileSync(path, `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32"><rect id="${tag}" width="4" height="4"/></svg>`);
    return path;
  },
  make: ({ waitMs, looks, backoffMs = HELD_BACKOFF_MS, held: holdWaits = false }) => {
    const serverData = mkdtempSync(join(work, "sd-"));
    let staged: (b: string) => string | undefined = () => undefined;
    const fake = fakeCheckEngine((p) => staged(p.blake3) !== undefined);
    const held = heldWaits(fake);
    const checks = makeSvgChecks({ serverData, engine: () => (holdWaits ? held.engine : fake.engine), waitMs, hungBackoffMs: backoffMs, backstopMs: holdWaits ? 0 : BACKOFF_MS, ...(looks === undefined ? {} : { looks }) });
    staged = checks.staged;
    const stageDir = join(serverData, "tmp", "svg-check");
    return {
      fake,
      held,
      ensure: (fp, path) => checks.ensure(fp, path),
      direct: async (fp, path) => {
        const stage = checks.stagePath() as string;
        await fileProbe(path, stage);
        return Effect.runPromise(checks.check(fp, stage));
      },
      backedOff: async (fp, path) => {
        const before = fake.calls.submit;
        const o = await checks.ensure(fp, path);
        return o.kind === "backedOff" && fake.calls.submit === before;
      },
      staged: checks.staged,
      stageFiles: () => (existsSync(stageDir) ? readdirSync(stageDir).length : 0),
      pass: (job) => fake.pass(job, svgPass(job.params)),
    };
  },
};

const templateKind: Kind = {
  name: "template",
  file: (tag) => {
    const path = join(work, `t${n++}.lottie`);
    writeDotLottie(path, lottieTemplate(tag));
    return path;
  },
  make: ({ waitMs, looks, backoffMs = HELD_BACKOFF_MS, held: holdWaits = false }) => {
    const serverData = mkdtempSync(join(work, "sd-"));
    let staged: (b: string) => string | undefined = () => undefined;
    const fake = fakeCheckEngine((p) => staged(p.blake3) !== undefined);
    const held = heldWaits(fake);
    const checks = makeTemplateChecks({ serverData, engine: () => (holdWaits ? held.engine : fake.engine), waitMs, backoffMs, backstopMs: holdWaits ? 0 : BACKOFF_MS, ...(looks === undefined ? {} : { looks }) });
    staged = checks.staged;
    const stageDir = join(serverData, "tmp", "template-check");
    return {
      fake,
      held,
      ensure: (fp, path) => checks.ensure(fp, path),
      direct: async (fp, path) => {
        const stage = checks.stagePath() as string;
        await fileProbe(path, stage);
        return Effect.runPromise(checks.check(fp, stage));
      },
      backedOff: async (fp, path) => {
        const before = fake.calls.submit;
        await checks.ensure(fp, path);
        return fake.calls.submit === before && (await checks.passing(fp)) === undefined;
      },
      staged: checks.staged,
      stageFiles: () => (existsSync(stageDir) ? readdirSync(stageDir).length : 0),
      pass: (job) => fake.pass(job, templatePass(job.params)),
    };
  },
};

const fingerprintOf = async (path: string) => (JSON.parse(await fileProbe(path)) as { fingerprint: string }).fingerprint;

describe.each([svgKind, templateKind])("the backstop of a look's $name check (#569)", (kind) => {
  test("a job still queued past the back-off is cancelled, its fingerprint backed off, and the next look runs", async () => {
    const s = kind.make({ waitMs: 50 });
    const [a, b] = [kind.file("stuck"), kind.file("next")];
    const [fa, fb] = [await fingerprintOf(a), await fingerprintOf(b)];
    const stuck = s.ensure(fa, a);
    const next = s.ensure(fb, b);
    await until(() => s.fake.jobs.length > 0);
    // Never dispatched: the look ends at the back-off, its job failed and its stage let go.
    await stuck;
    expect([s.fake.calls.failQueued, s.fake.calls.cancel, s.fake.jobs[0]?.state]).toEqual([1, 0, "failed"]);
    expect(s.staged(await stagedBlake3(a))).toBeUndefined();
    await until(() => s.fake.jobs.length > 1);
    s.pass(s.fake.jobs[1] as FakeJob);
    await next;
    expect(s.stageFiles()).toBe(0);
    expect(await s.backedOff(fa, a)).toBe(true);
  }, 30_000);

  test("a job a probe waits on is never cancelled: the probe gets its verdict", async () => {
    // The waits run out when the test says, not by the clock: the order the test is about (the
    // probe joins, then the look's first wait runs out) is the test's, never a race between two
    // timers (#1035). The backstop reads at the look's first run-out wait.
    const s = kind.make({ waitMs: 1_000, held: true });
    const path = kind.file("joined");
    const fp = await fingerprintOf(path);
    const look = s.ensure(fp, path);
    await until(() => s.fake.jobs.length > 0 && s.held.waiting(s.fake.jobs[0] as FakeJob) === 1);
    const job = s.fake.jobs[0] as FakeJob;
    // The probe's check joins the look's job (one dedupe identity) while the look's first wait
    // runs; its own wait outlasts that one, after which the look asks for the job.
    const probed = s.direct(fp, path);
    await until(() => s.fake.calls.submit > 1 && s.held.waiting(job) === 2);
    expect(s.fake.jobs).toHaveLength(1);
    // The look's first wait runs out: it asks for the job, sees the probe and leaves it alone.
    s.held.expireFirst(job);
    await until(() => s.fake.calls.get > 0 && s.held.waiting(job) === 2);
    expect(s.fake.calls.failQueued).toBe(0);
    s.pass(s.fake.jobs[0] as FakeJob);
    expect(await probed).toMatchObject({ blake3: await stagedBlake3(path) });
    await look;
    expect(s.fake.calls.failQueued).toBe(0);
  }, 30_000);

  test("a paused job is not cancelled: the look moves on, its stage held until the job ends", async () => {
    // The look's wait runs out (and the backstop reads the job) only once the test has set its state.
    const s = kind.make({ waitMs: 50, held: true });
    const [a, b] = [kind.file("paused"), kind.file("after-pause")];
    const [fa, fb] = [await fingerprintOf(a), await fingerprintOf(b)];
    const paused = s.ensure(fa, a);
    const next = s.ensure(fb, b);
    await until(() => s.fake.jobs.length > 0 && s.held.waiting(s.fake.jobs[0] as FakeJob) === 1);
    const job = s.fake.jobs[0] as FakeJob;
    job.state = "paused";
    s.held.expireFirst(job);
    await paused;
    expect(s.fake.calls.failQueued).toBe(0);
    // The queue slot is free: the next look runs; the paused job's stage is still held.
    await until(() => s.fake.jobs.length > 1);
    expect(s.staged(await stagedBlake3(a))).toBeDefined();
    s.pass(s.fake.jobs[1] as FakeJob);
    await next;
    expect(s.stageFiles()).toBe(1);
    expect(await s.backedOff(fa, a)).toBe(true);
    // Resumed and run: its input is there, and then let go.
    job.state = "running";
    s.pass(job);
    expect(job.state).toBe("succeeded");
    await until(() => s.stageFiles() === 0);
    expect(s.staged(await stagedBlake3(a))).toBeUndefined();
  }, 30_000);

  test("a running job is left alone", async () => {
    const s = kind.make({ waitMs: 50, held: true });
    const path = kind.file("running");
    const fp = await fingerprintOf(path);
    let ended = false;
    const look = s.ensure(fp, path).then(() => (ended = true));
    await until(() => s.fake.jobs.length > 0 && s.held.waiting(s.fake.jobs[0] as FakeJob) === 1);
    const job = s.fake.jobs[0] as FakeJob;
    job.state = "running";
    s.held.expireFirst(job);
    // The backstop reads the job, sees it running, leaves it alone and starts waiting again;
    // and again on the next read.
    await until(() => s.fake.calls.get > 0 && s.held.waiting(job) === 1);
    expect([s.fake.calls.failQueued, s.fake.calls.cancel, ended]).toEqual([0, 0, false]);
    const reads = s.fake.calls.get;
    s.held.expireFirst(job);
    await until(() => s.fake.calls.get > reads && s.held.waiting(job) === 1);
    expect([s.fake.calls.failQueued, s.fake.calls.cancel, ended]).toEqual([0, 0, false]);
    s.pass(job);
    await look;
    expect(job.state).toBe("succeeded");
  }, 30_000);

  test("a job that starts between the look's read and its failQueued is left running", async () => {
    const s = kind.make({ waitMs: 50, held: true });
    const path = kind.file("raced");
    const fp = await fingerprintOf(path);
    const look = s.ensure(fp, path);
    await until(() => s.fake.jobs.length > 0 && s.held.waiting(s.fake.jobs[0] as FakeJob) === 1);
    const job = s.fake.jobs[0] as FakeJob;
    // The engine dispatched it after the look's `get` read it queued.
    job.state = "running";
    s.fake.flags.staleGet = true;
    s.held.expireFirst(job);
    await until(() => s.fake.calls.failQueued > 0 && s.held.waiting(job) === 1);
    expect(job.state).toBe("running");
    s.pass(job);
    await look;
    expect(job.state).toBe("succeeded");
    expect(s.stageFiles()).toBe(0);
  }, 30_000);

  test("a job queued under a pause of every job is not failed: held like a paused one", async () => {
    const looks = makeLookCheckQueue();
    const s = kind.make({ waitMs: 50, looks, held: true });
    const path = kind.file("paused-all");
    const fp = await fingerprintOf(path);
    const look = s.ensure(fp, path);
    await until(() => s.fake.jobs.length > 0 && s.held.waiting(s.fake.jobs[0] as FakeJob) === 1);
    const job = s.fake.jobs[0] as FakeJob;
    s.fake.pauseAll(true);
    s.held.expireFirst(job);
    await look;
    expect([s.fake.calls.failQueued, job.state, looks.detached, s.stageFiles()]).toEqual([0, "queued", 1, 1]);
    expect(await s.backedOff(fp, path)).toBe(true);
    // `resume {all}`: it runs with its input, then the hold lets go.
    s.fake.pauseAll(false);
    s.pass(job);
    expect(job.state).toBe("succeeded");
    await until(() => looks.detached === 0 && s.stageFiles() === 0);
  }, 30_000);

  test("a later look joining a held paused job stops at once: no second hold, the job never failed", async () => {
    const looks = makeLookCheckQueue();
    // A back-off that ends between the looks below: each one after it joins the paused job.
    const s = kind.make({ waitMs: 50, looks, backoffMs: BACKOFF_MS, held: true });
    const path = kind.file("rejoined");
    const fp = await fingerprintOf(path);
    const first = s.ensure(fp, path);
    await until(() => s.fake.jobs.length > 0 && s.held.waiting(s.fake.jobs[0] as FakeJob) === 1);
    const job = s.fake.jobs[0] as FakeJob;
    job.state = "paused";
    s.held.expireFirst(job);
    await first;
    expect(looks.detached).toBe(1);
    // Cycles of the back-off: each later look joins the paused job and stops without waiting.
    for (let i = 0; i < 3; i += 1) {
      await sleep(BACKOFF_MS + 20);
      const [submits, gets] = [s.fake.calls.submit, s.fake.calls.get];
      await s.ensure(fp, path);
      // Joined, and ended with no backstop asked (a look waiting on it would wait until one).
      expect([s.fake.calls.submit, s.fake.calls.get]).toEqual([submits + 1, gets]);
      expect([looks.detached, s.stageFiles(), s.fake.calls.failQueued, s.fake.jobs.length]).toEqual([1, 1, 0, 1]);
    }
    job.state = "running";
    s.pass(job);
    expect(job.state).toBe("succeeded");
    await until(() => looks.detached === 0 && s.stageFiles() === 0);
  }, 30_000);

  test("a look under a pause of every job submits nothing and holds nothing", async () => {
    const looks = makeLookCheckQueue();
    const s = kind.make({ waitMs: 50, looks });
    const path = kind.file("submitted-paused");
    const fp = await fingerprintOf(path);
    s.fake.pauseAll(true);
    await s.ensure(fp, path);
    // Never submitted (no job left queued for no one), nothing held.
    expect([s.fake.calls.submit, s.fake.calls.wait, s.fake.calls.get, s.fake.calls.failQueued, looks.detached, s.stageFiles()]).toEqual([0, 0, 0, 0, 0, 0]);
    expect(await s.backedOff(fp, path)).toBe(true);
  }, 30_000);
});

test("past the detached holds' bound a paused job is failed", async () => {
  const looks = makeLookCheckQueue(64, 1);
  // Each look's wait runs out (and the backstop reads its job) only once the test has paused the job.
  const s = svgKind.make({ waitMs: 50, looks, held: true });
  const [a, b] = [svgKind.file("held"), svgKind.file("over")];
  const [fa, fb] = [await fingerprintOf(a), await fingerprintOf(b)];
  const first = s.ensure(fa, a);
  await until(() => s.fake.jobs.length > 0 && s.held.waiting(s.fake.jobs[0] as FakeJob) === 1);
  const j1 = s.fake.jobs[0] as FakeJob;
  j1.state = "paused";
  s.held.expireFirst(j1);
  await first;
  expect(looks.detached).toBe(1);
  const second = s.ensure(fb, b);
  await until(() => s.fake.jobs.length > 1 && s.held.waiting(s.fake.jobs[1] as FakeJob) === 1);
  const j2 = s.fake.jobs[1] as FakeJob;
  j2.state = "paused";
  s.held.expireFirst(j2);
  await second;
  expect([s.fake.calls.failQueued, s.fake.jobs[1]?.state, s.fake.jobs[0]?.state]).toEqual([1, "failed", "paused"]);
  expect(s.staged(await stagedBlake3(b))).toBeUndefined();
  // The first job ends: its hold is let go.
  j1.end({ id: "j1", state: "cancelled" } as unknown as JobView);
  await until(() => looks.detached === 0 && s.stageFiles() === 0);
}, 30_000);
