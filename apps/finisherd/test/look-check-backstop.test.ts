// #569: a look's check job the engine never dispatches. Measured from the look's own submit, past
// the looks' back-off: a job still queued that no direct waiter (`asset.probe`, the commit gate,
// `media.svgVerdict`) holds is cancelled, its fingerprint backed off and the next look run; a job a
// user paused is never cancelled, but the look stops waiting (backed off, its queue slot freed)
// while a detached waiter keeps its stage held until the job ends (bounded: past the bound it is
// cancelled); a running job is left to the kind's own time limit. For both checks.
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
import { type FakeJob, fakeCheckEngine, sleep, svgPass, templatePass, until } from "./support/fake-check-engine.ts";

let work: string;
beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "fin-look-backstop-"));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

let n = 0;
const BACKOFF_MS = 150;

/** One kind's checks over a fake engine, as the tests drive them. */
interface Kind {
  readonly name: string;
  /** A file of this kind, distinct by `tag`. */
  file(tag: string): string;
  make(opts: { waitMs: number; looks?: LookCheckQueue }): {
    readonly fake: ReturnType<typeof fakeCheckEngine>;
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
  make: ({ waitMs, looks }) => {
    const serverData = mkdtempSync(join(work, "sd-"));
    let staged: (b: string) => string | undefined = () => undefined;
    const fake = fakeCheckEngine((p) => staged(p.blake3) !== undefined);
    const checks = makeSvgChecks({ serverData, engine: () => fake.engine, waitMs, hungBackoffMs: BACKOFF_MS, ...(looks === undefined ? {} : { looks }) });
    staged = checks.staged;
    const stageDir = join(serverData, "tmp", "svg-check");
    return {
      fake,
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
  make: ({ waitMs, looks }) => {
    const serverData = mkdtempSync(join(work, "sd-"));
    let staged: (b: string) => string | undefined = () => undefined;
    const fake = fakeCheckEngine((p) => staged(p.blake3) !== undefined);
    const checks = makeTemplateChecks({ serverData, engine: () => fake.engine, waitMs, backoffMs: BACKOFF_MS, ...(looks === undefined ? {} : { looks }) });
    staged = checks.staged;
    const stageDir = join(serverData, "tmp", "template-check");
    return {
      fake,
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
    // Never dispatched: the look ends at the back-off, its job cancelled and its stage let go.
    await stuck;
    expect([s.fake.calls.cancel, s.fake.jobs[0]?.state]).toEqual([1, "cancelled"]);
    expect(s.staged(await stagedBlake3(a))).toBeUndefined();
    await until(() => s.fake.jobs.length > 1);
    s.pass(s.fake.jobs[1] as FakeJob);
    await next;
    expect(s.stageFiles()).toBe(0);
    expect(await s.backedOff(fa, a)).toBe(true);
  }, 30_000);

  test("a job a probe waits on is never cancelled: the probe gets its verdict", async () => {
    const s = kind.make({ waitMs: 1_000 });
    const path = kind.file("joined");
    const fp = await fingerprintOf(path);
    const look = s.ensure(fp, path);
    await until(() => s.fake.jobs.length > 0);
    // The probe's check joins the look's job (one dedupe identity), late enough that its own wait
    // outlasts the look's first one, after which the look asks for the job.
    await sleep(400);
    const probed = s.direct(fp, path);
    await until(() => s.fake.calls.submit > 1);
    expect(s.fake.jobs).toHaveLength(1);
    // Past the back-off the look asks for the job, sees the probe and leaves it alone.
    await until(() => s.fake.calls.get > 0);
    expect(s.fake.calls.cancel).toBe(0);
    s.pass(s.fake.jobs[0] as FakeJob);
    expect(await probed).toMatchObject({ blake3: await stagedBlake3(path) });
    await look;
    expect(s.fake.calls.cancel).toBe(0);
  }, 30_000);

  test("a paused job is not cancelled: the look moves on, its stage held until the job ends", async () => {
    const s = kind.make({ waitMs: 50 });
    const [a, b] = [kind.file("paused"), kind.file("after-pause")];
    const [fa, fb] = [await fingerprintOf(a), await fingerprintOf(b)];
    const paused = s.ensure(fa, a);
    const next = s.ensure(fb, b);
    await until(() => s.fake.jobs.length > 0);
    const job = s.fake.jobs[0] as FakeJob;
    job.state = "paused";
    await paused;
    expect(s.fake.calls.cancel).toBe(0);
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
    const s = kind.make({ waitMs: 50 });
    const path = kind.file("running");
    const fp = await fingerprintOf(path);
    let ended = false;
    const look = s.ensure(fp, path).then(() => (ended = true));
    await until(() => s.fake.jobs.length > 0);
    const job = s.fake.jobs[0] as FakeJob;
    job.state = "running";
    await sleep(BACKOFF_MS * 3);
    expect([s.fake.calls.cancel, ended]).toEqual([0, false]);
    expect(s.fake.calls.get).toBeGreaterThan(0);
    s.pass(job);
    await look;
    expect(job.state).toBe("succeeded");
  }, 30_000);
});

test("past the detached holds' bound a paused job is cancelled", async () => {
  const looks = makeLookCheckQueue(64, 1);
  const s = svgKind.make({ waitMs: 50, looks });
  const [a, b] = [svgKind.file("held"), svgKind.file("over")];
  const [fa, fb] = [await fingerprintOf(a), await fingerprintOf(b)];
  const first = s.ensure(fa, a);
  await until(() => s.fake.jobs.length > 0);
  (s.fake.jobs[0] as FakeJob).state = "paused";
  await first;
  expect(looks.detached).toBe(1);
  const second = s.ensure(fb, b);
  await until(() => s.fake.jobs.length > 1);
  (s.fake.jobs[1] as FakeJob).state = "paused";
  await second;
  expect([s.fake.calls.cancel, s.fake.jobs[1]?.state, s.fake.jobs[0]?.state]).toEqual([1, "cancelled", "paused"]);
  expect(s.staged(await stagedBlake3(b))).toBeUndefined();
  // The first job ends: its hold is let go.
  (s.fake.jobs[0] as FakeJob).end({ id: "j1", state: "cancelled" } as unknown as JobView);
  await until(() => looks.detached === 0);
  expect(s.stageFiles()).toBe(0);
}, 30_000);
