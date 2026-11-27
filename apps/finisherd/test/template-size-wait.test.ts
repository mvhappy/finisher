// #238: a look's wait for a template's size class (`media/template-size-wait.ts`): the `media`
// family's host call `media.templateSizeCheck` trusts only what `prepare` listed for the job, answers
// at once when the kept verdicts decide the class, else starts the class's check from the listed
// original and waits within half the job's limit and half its stall limit, answering the verdicts it
// then holds for the worker's bytes and writing them into the job's `in/template-checks.json`
// (never through a link, never after the call was interrupted).
import { lstatSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { TemplateChecked } from "@finisher/core-types";
import { probe, stagedBlake3 } from "@finisher/fin-node";
import { Effect, Fiber } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { CallCtx } from "../src/jobs/kinds.ts";
import { writeLookTemplateChecks } from "../src/media/template-check.ts";
import { makeLookTemplateJobs, TEMPLATE_SIZE_CALL, templateJobEnded, templateSizeOnCall, templateSizeWaitMs } from "../src/media/template-size-wait.ts";
import { writeBoundManifest } from "./support/bound-manifest.ts";
import { lottieTemplate, writeDotLottie } from "./support/dotlottie.ts";

let work: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-size-wait-")));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const B3 = "b".repeat(64);
const ORIGINAL = { path: "/lib/title.lottie", size: 1, mtimeNs: "1" };
const LOOK = { "media.look": { timeoutS: 60, stallS: 30 } };

/** Fake checks: `passing` answers `pass` (which `ensure` may move); `ensure` calls are kept. */
function checks(pass: TemplateChecked | undefined, onEnsure?: (side: number) => Promise<void>) {
  const state = { pass, ensured: [] as unknown[] };
  return {
    state,
    checks: {
      passing: async (fp: string) => (fp === "fp1" ? state.pass : undefined),
      ensure: async (fp: string, path: string, side?: number) => {
        state.ensured.push([fp, path, side]);
        await onEnsure?.(side ?? 0);
      },
    },
  };
}

/**
 * Job `j1`'s directory with a bound manifest naming the templates `fp0` and `fp1`, its
 * `in/template-checks.json` written by `writeLookTemplateChecks` as `prepare` writes it, and
 * the listing recorded in `jobs`.
 */
async function prepared(c: ReturnType<typeof checks>) {
  const jobDir = join(mkdtempSync(join(work, "jobs-")), "j1");
  mkdirSync(join(jobDir, "in"), { recursive: true });
  writeBoundManifest(join(jobDir, "in"), {
    assets: [
      { asset: "g0", kind: "lottieTemplate", fingerprint: "fp0", original: { ...ORIGINAL, path: "/lib/zero.lottie" } },
      { asset: "g1", kind: "lottieTemplate", fingerprint: "fp1", original: ORIGINAL },
    ],
  });
  const jobs = makeLookTemplateJobs();
  const zero: TemplateChecked = { fingerprint: "fp0", blake3: "a".repeat(64) };
  const listing = { passing: async (fp: string) => (fp === "fp0" ? zero : c.checks.passing(fp)), ensure: async () => {} };
  await writeLookTemplateChecks(join(jobDir, "in"), listing, (l) => jobs.listed("j1", l));
  return { jobDir, jobs };
}

const ctxOf = (jobDir: string, kind = "media.look", startedAt = Date.now()): CallCtx =>
  ({ job: { id: "j1", kind, startedAt } as never, role: "worker", owner: { kind: "system", id: "t" }, jobDir }) as CallCtx;
const ask = (params: object) => ({ fingerprint: "fp1", blake3: B3, side: 1024, ...params });
const run = (call: ReturnType<typeof templateSizeOnCall>, c: CallCtx, params: unknown, method = TEMPLATE_SIZE_CALL) => Effect.runPromise(call(c, method, params) as Effect.Effect<unknown>);
const listedFile = (jobDir: string) => JSON.parse(readFileSync(join(jobDir, "in", "template-checks.json"), "utf8"));

describe("the media family's media.templateSizeCheck call", () => {
  test("a class the kept verdicts decide answers at once, starting nothing", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3, side: 2048, refused: { side: 8192, reason: "memory" } });
    const { jobDir, jobs } = await prepared(c);
    const call = templateSizeOnCall({ checks: c.checks, jobs, kinds: LOOK });
    for (const side of [1024, 8192]) expect(await run(call, ctxOf(jobDir), ask({ side }))).toEqual({ checked: c.state.pass });
    expect(c.state.ensured).toEqual([]);
  });

  test("an undecided class is checked from the listed original, waited for and written down", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3 }, async (side) => {
      c.state.pass = { fingerprint: "fp1", blake3: B3, side };
    });
    const { jobDir, jobs } = await prepared(c);
    const call = templateSizeOnCall({ checks: c.checks, jobs, kinds: LOOK });
    expect(await run(call, ctxOf(jobDir), ask({ side: 2048 }))).toEqual({ checked: { fingerprint: "fp1", blake3: B3, side: 2048 } });
    expect(c.state.ensured).toEqual([["fp1", "/lib/title.lottie", 2048]]);
    // The job's list now says what the look drew with (a replay asks no host); the other entry stays.
    expect(listedFile(jobDir)).toEqual({ version: 1, checks: [{ fingerprint: "fp0", blake3: "a".repeat(64) }, { fingerprint: "fp1", blake3: B3, side: 2048 }] });
  });

  test("what the worker writes into the job directory changes nothing the host reads (#238 review F1)", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3 }, async (side) => {
      c.state.pass = { fingerprint: "fp1", blake3: B3, side };
    });
    const { jobDir, jobs } = await prepared(c);
    // A worker rewrites its manifest and binding to point the template elsewhere, and plants a huge list.
    writeBoundManifest(join(jobDir, "in"), { assets: [{ asset: "g1", kind: "lottieTemplate", fingerprint: "fp1", original: { ...ORIGINAL, path: "/etc/passwd" } }] });
    writeFileSync(join(jobDir, "in", "template-checks.json"), "[".repeat(1 << 20));
    const call = templateSizeOnCall({ checks: c.checks, jobs, kinds: LOOK });
    expect(await run(call, ctxOf(jobDir), ask({}))).toMatchObject({ checked: { side: 1024 } });
    expect(c.state.ensured).toEqual([["fp1", "/lib/title.lottie", 1024]]);
    expect(listedFile(jobDir).checks).toHaveLength(2);
    // A fingerprint the host did not list (no pass at prepare) is not asked about.
    const none = checks(undefined);
    const p = await prepared(none);
    const unlisted = templateSizeOnCall({ checks: c.checks, jobs: p.jobs, kinds: LOOK });
    expect(await run(unlisted, ctxOf(p.jobDir), ask({}))).toEqual({});
  });

  test("an `in` that is a link is refused: nothing is written through it (#238 review F1)", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3, side: 1024 });
    const { jobDir, jobs } = await prepared(c);
    const elsewhere = mkdtempSync(join(work, "elsewhere-"));
    rmSync(join(jobDir, "in"), { recursive: true });
    symlinkSync(elsewhere, join(jobDir, "in"));
    const call = templateSizeOnCall({ checks: c.checks, jobs, kinds: LOOK });
    expect(await run(call, ctxOf(jobDir), ask({}))).toMatchObject({ checked: { side: 1024 } });
    expect(lstatSync(join(jobDir, "in")).isSymbolicLink()).toBe(true);
    expect(() => readFileSync(join(elsewhere, "template-checks.json"))).toThrow();
  });

  test("an interrupted call writes nothing (#238 review F6)", async () => {
    let release!: () => void;
    const c = checks({ fingerprint: "fp1", blake3: B3 }, async (side) => {
      await new Promise<void>((r) => (release = r));
      c.state.pass = { fingerprint: "fp1", blake3: B3, side };
    });
    const { jobDir, jobs } = await prepared(c);
    const before = readFileSync(join(jobDir, "in", "template-checks.json"), "utf8");
    const call = templateSizeOnCall({ checks: c.checks, jobs, kinds: LOOK });
    const fiber = Effect.runFork(call(ctxOf(jobDir), TEMPLATE_SIZE_CALL, ask({})) as Effect.Effect<unknown>);
    for (let i = 0; i < 200 && c.state.ensured.length === 0; i++) await new Promise((r) => setTimeout(r, 5));
    await Effect.runPromise(Fiber.interrupt(fiber));
    release();
    await new Promise((r) => setTimeout(r, 50));
    expect(readFileSync(join(jobDir, "in", "template-checks.json"), "utf8")).toBe(before);
  });

  test("a check past the wait is not waited for: the verdicts held then are answered", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3 }, () => new Promise(() => {}));
    const { jobDir, jobs } = await prepared(c);
    const call = templateSizeOnCall({ checks: c.checks, jobs, kinds: { "media.previewFrames": { timeoutS: 0.4, stallS: 10 } } });
    const t0 = Date.now();
    expect(await run(call, ctxOf(jobDir, "media.previewFrames"), ask({}))).toEqual({ checked: { fingerprint: "fp1", blake3: B3 } });
    expect(Date.now() - t0).toBeLessThan(5_000);
    expect(c.state.ensured).toHaveLength(1);
  });

  test("other bytes, or no listing for the job, answer nothing", async () => {
    const other = checks({ fingerprint: "fp1", blake3: "c".repeat(64) });
    const p = await prepared(other);
    const call = templateSizeOnCall({ checks: other.checks, jobs: p.jobs, kinds: LOOK });
    expect(await run(call, ctxOf(p.jobDir), ask({}))).toEqual({});
    const c = checks({ fingerprint: "fp1", blake3: B3 });
    const ended = await prepared(c);
    ended.jobs.ended("j1");
    const call2 = templateSizeOnCall({ checks: c.checks, jobs: ended.jobs, kinds: LOOK });
    expect(await run(call2, ctxOf(ended.jobDir), ask({}))).toEqual({});
    expect(c.state.ensured).toEqual([]);
  });

  test("a malformed call, another method or another kind's is refused", async () => {
    const c = checks(undefined);
    const { jobDir, jobs } = await prepared(c);
    const call = templateSizeOnCall({ checks: c.checks, jobs, kinds: LOOK });
    for (const params of [ask({ side: 3000 }), ask({ blake3: "x" }), ask({ fingerprint: "" }), null]) {
      await expect(run(call, ctxOf(jobDir), params)).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    }
    await expect(run(call, ctxOf(jobDir), ask({}), "media.other")).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    await expect(run(call, ctxOf(jobDir, "media.render"), ask({}))).rejects.toMatchObject({ code: "INVALID_REQUEST" });
  });

  test("an export's question is checked directly from the listed original (6E Task 19), never through the looks' queue", async () => {
    const file = join(work, "export-title.lottie");
    writeDotLottie(file, lottieTemplate("export-title"));
    const fp = (JSON.parse(await probe(file)) as { fingerprint: string }).fingerprint;
    const blake3 = await stagedBlake3(file);
    const jobDir = join(mkdtempSync(join(work, "jobs-")), "j1");
    mkdirSync(join(jobDir, "in"), { recursive: true });
    const st = lstatSync(file);
    writeBoundManifest(join(jobDir, "in"), { assets: [{ asset: "g1", kind: "lottieTemplate", fingerprint: fp, original: { path: file, size: st.size, mtimeNs: String(BigInt(Math.trunc(st.mtimeMs)) * 1_000_000n) } }] });
    const jobs = makeLookTemplateJobs();
    const state: { pass: TemplateChecked; sized: unknown[]; ensured: unknown[] } = { pass: { fingerprint: fp, blake3 }, sized: [], ensured: [] };
    const checks = {
      passing: async (f: string) => (f === fp ? state.pass : undefined),
      ensure: async (...a: unknown[]) => void state.ensured.push(a),
      stagePath: () => join(work, `stage-${state.sized.length}.lottie`),
      discard: async (stage: string) => rmSync(stage, { force: true }),
      checkSized: (f: string, stage: string, side: number) =>
        Effect.sync(() => {
          state.sized.push([f, readFileSync(stage).equals(readFileSync(file)), side]);
          state.pass = { fingerprint: fp, blake3, side };
        }),
    };
    await writeLookTemplateChecks(join(jobDir, "in"), checks, (l) => jobs.listed("j1", l));
    const call = templateSizeOnCall({ checks, jobs, kinds: { ...LOOK, "media.render": { timeoutS: 43_200, stallS: 600, run: "direct" } } });
    expect(await run(call, ctxOf(jobDir, "media.render"), { fingerprint: fp, blake3, side: 2048 })).toEqual({ checked: { fingerprint: fp, blake3, side: 2048 } });
    // The staged copy is the original's bytes; the looks' queue is never asked.
    expect(state.sized).toEqual([[fp, true, 2048]]);
    expect(state.ensured).toEqual([]);
  });

  test("a job's end drops its listing (an export's too, 6E Task 19), and an export refused for an unchecked class asks for that check, unwaited", () => {
    const jobs = makeLookTemplateJobs();
    const ensured: unknown[] = [];
    const checks = { ensure: async (...a: unknown[]) => void ensured.push(a) };
    const listing = { checks: [{ fingerprint: "fp1", blake3: B3 }], originals: new Map([["fp1", "/lib/title.lottie"]]) };
    const skip = { code: "TEMPLATE_UNCHECKED", details: { reason: "sizeUnchecked", side: 2048, fingerprint: "fp1", asset: "g1" } };
    const job = (id: string, kind: string, error?: object) => ({ id, kind, state: error === undefined ? "succeeded" : "failed", ...(error === undefined ? {} : { error }) }) as never;
    for (const [id, kind] of [["j1", "media.look"], ["j2", "media.previewFrames"], ["j3", "media.render"], ["j4", "media.other"]] as const) jobs.listed(id, listing);
    templateJobEnded(jobs, checks, job("j1", "media.look"));
    templateJobEnded(jobs, checks, job("j2", "media.previewFrames"));
    templateJobEnded(jobs, checks, job("j4", "media.other"));
    expect([jobs.of("j1"), jobs.of("j2"), jobs.of("j4")]).toEqual([undefined, undefined, listing]);
    // The export's refusal: the first skip's details on top, every refusing skip in `items`.
    templateJobEnded(jobs, checks, job("j3", "media.render", { code: "TEMPLATE_UNCHECKED", message: "m", details: { ...skip.details, items: [{ item: "gr1", kind: "graphic", ...skip }, { item: "gr2", kind: "graphic", ...skip }] } }));
    expect(jobs.of("j3")).toBeUndefined();
    expect(ensured).toEqual([["fp1", "/lib/title.lottie", 2048]]);
  });

  test("the wait is half the job's limit less what it used, and at most half its stall limit (#238 review F2)", () => {
    const look = { timeoutS: 60, stallS: 30 };
    expect(templateSizeWaitMs(look, 1_000, 1_000)).toBe(15_000);
    expect(templateSizeWaitMs(look, 1_000, 21_000)).toBe(10_000);
    expect(templateSizeWaitMs(look, 1_000, 50_000)).toBe(0);
    expect(templateSizeWaitMs({ timeoutS: 10, stallS: 10 }, undefined, 5)).toBe(5_000);
    expect(templateSizeWaitMs({ timeoutS: 600, stallS: 4 }, 0, 0)).toBe(2_000);
  });
});
