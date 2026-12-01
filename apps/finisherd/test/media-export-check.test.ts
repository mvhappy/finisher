// `media.exportCheck` (#778): a render's commit checks the worker's export in process at most to
// the in-process sample limit (1,048,576 a track), so `finisherd` never expands a worker's tables
// past it; an export over it is checked by a cold `media.exportCheck` worker at the workers' limit
// (16 Mi since #224; 10,000,000 before); past that too it is refused in process as before, with no
// job. On a finished render's commit path (#778 review) the
// check takes a `probe` slot only, at `interactive` priority, within the commit hook's bound less
// the copy's share; a check that outlasts it fails `WAIT_TIMEOUT` and its job is cancelled, as on
// the hook's interruption; without a worker the in-process refusal stands.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { ExportCheckParams, ExportReport, RenderParams } from "@finisher/core-types";
import { checkExportOutput, testHooks, validateJobParams } from "@finisher/fin-node";
import { Effect, Fiber } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { MEDIA_EXPORT_CHECK, mediaExportCheckKind } from "../src/jobs/kinds/media.exportCheck.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { MEDIA_PROBE_MEMORY } from "../src/jobs/kinds/media.probe.ts";
import { checkExport, COMMIT_BASE_S, COMMIT_FLOOR_BYTES_PER_S, EXPORT_CHECK_ROOM_MS, exportCheckBudgetMs, renderHookTimeoutS } from "../src/jobs/kinds/media.render.ts";
import { deadlineIn } from "../src/media/deadline.ts";
import { exportExpect, inProcessLimit, mediaProbeWorker } from "../src/media/probe-worker.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";
import { fastFingerprint } from "./support/media.ts";
import { writeSampleTableMp4 } from "./support/sample-tables.ts";
import { packTemplate } from "./support/pack-templates.ts";

const IN_PROCESS = 1 << 20;
/** The workers' sample limit (`fin_probe::WORKER_MAX_SAMPLES`, 16 Mi since #224). */
const WORKER = 1 << 24;
const hooks = testHooks!;

async function until(cond: () => boolean, ms = 10_000): Promise<void> {
  const end = Date.now() + ms;
  while (!cond()) {
    if (Date.now() > end) throw new Error("timed out waiting");
    await new Promise((r) => setTimeout(r, 20));
  }
}

let work: string;
let small: string;
let smallReport: ExportReport;
let long: string;
let longReport: ExportReport;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-export-check-")));
  // As a render job leaves them: `<server data>/jobs/<id>/out/<outName>`.
  const out = join(work, "sd", "jobs", "j1", "out");
  mkdirSync(out, { recursive: true });
  small = join(out, "small.mp4");
  smallReport = hooks.writeExportFixture(small, 30);
  long = join(out, "long.mp4");
  longReport = hooks.writeExportFixture(long, IN_PROCESS + 1);
}, 120_000);
afterEach(async () => {
  await closeTestEngines();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

async function setup() {
  const serverData = mkdtempSync(join(work, "sd-"));
  const t: TestEngine = await testEngine({
    serverData,
    register: (r) => registerMediaKinds(r, { serverData, projects: { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined } }),
  });
  const jobs = () => t.events.filter((e) => e.type === "state" && e.job.kind === MEDIA_EXPORT_CHECK).map((e) => (e as { job: { id: string; state: string } }).job);
  const submitted = () => new Set(jobs().map((j) => j.id)).size;
  const probes = mediaProbeWorker({ engine: () => t.engine });
  const check = (path: string, report: ExportReport, ms = 60_000) => Effect.runPromise(checkExport(probes, path, report, report.bytes, deadlineIn(ms)));
  const fail = (path: string, report: ExportReport, ms?: number) => Effect.runPromise(Effect.flip(checkExport(probes, path, report, report.bytes, deadlineIn(ms ?? 60_000)))) as Promise<FinError>;
  return { t, jobs, submitted, check, fail };
}

describe("the kind", () => {
  test("cold, a probe slot only at interactive priority, one attempt, media.probe's limits; its params are the report's checked facts", () => {
    const k = mediaExportCheckKind();
    expect(k).toMatchObject({ kind: MEDIA_EXPORT_CHECK, version: 1, family: "media", resources: ["probe"], defaultPriority: "interactive", warm: false, timeoutS: 60, maxAttempts: 1, memory: MEDIA_PROBE_MEMORY });
    expect(k.dedupe).toBeUndefined();
    const ok: ExportCheckParams = { fingerprint: "fp2:ab", expect: exportExpect(smallReport) };
    expect(ok.expect).toEqual({ bytes: smallReport.bytes, videoCodec: "av1", size: { width: 320, height: 180 }, frames: 30, duration: smallReport.duration, audioCodec: "opus", rate: 48_000, channels: 2, samples: smallReport.verify.samples });
    expect(validateJobParams(MEDIA_EXPORT_CHECK, 1, ok)).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_EXPORT_CHECK, 1, { ...ok, path: "/etc/passwd" })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_EXPORT_CHECK, 1, { ...ok, fingerprint: "" })).toMatchObject({ ok: false });
    // No worker-written free text in the job row: the whole report is refused.
    expect(validateJobParams(MEDIA_EXPORT_CHECK, 1, { fingerprint: "fp2:ab", report: smallReport })).toMatchObject({ ok: false });
  });

  test("the check's budget is the commit hook's bound less the copy's share and room, at least 45 s", () => {
    const template = packTemplate("av1-web");
    // Five hours at its ceiling: a bound of thousands of seconds.
    const p = { template, from: "0", to: String(5 * 3600) } as unknown as RenderParams;
    const bytes = 4e9;
    const budget = exportCheckBudgetMs(p, bytes);
    expect(budget).toBe(renderHookTimeoutS(p) * 1000 - Math.ceil(bytes / COMMIT_FLOOR_BYTES_PER_S) * 1000 - EXPORT_CHECK_ROOM_MS);
    expect(budget).toBeGreaterThan(3600_000);
    // A short export keeps at least the base bound less the room; one whose bound the 12 h cap
    // cut (its copy's share past the bound) gets exactly that.
    const short = { ...p, to: "1" } as RenderParams;
    expect(exportCheckBudgetMs(short, 1e6)).toBe(renderHookTimeoutS(short) * 1000 - 1000 - EXPORT_CHECK_ROOM_MS);
    expect(exportCheckBudgetMs(short, 1e6)).toBeGreaterThanOrEqual(COMMIT_BASE_S * 1000 - EXPORT_CHECK_ROOM_MS);
    expect(exportCheckBudgetMs({ ...p, to: String(30 * 24 * 3600) } as RenderParams, 1e12)).toBe(COMMIT_BASE_S * 1000 - EXPORT_CHECK_ROOM_MS);
  });
});

describe("the commit's check", () => {
  test("an export under the in-process limit is checked in process, with no job", async () => {
    const s = await setup();
    await s.check(small, smallReport);
    const e = await s.fail(small, { ...smallReport, frames: 29 });
    expect(e).toMatchObject({ code: "PLAN_MISMATCH", details: { reason: "exportReport", what: "frames" } });
    expect(s.submitted()).toBe(0);
  });

  test("an export over it is refused in process unexpanded and passes a cold worker's check", async () => {
    const refused = await checkExportOutput(long, longReport, longReport.bytes).then(
      () => undefined,
      (e: FinError) => e,
    );
    expect(refused !== undefined && inProcessLimit(refused)).toBe(true);
    expect(refused?.details).toMatchObject({ limit: "maxSamples", max: IN_PROCESS, value: IN_PROCESS + 1, fingerprint: fastFingerprint(long) });
    const s = await setup();
    await s.check(long, longReport);
    expect(s.submitted()).toBe(1);
    // A report that differs is the worker's mismatch.
    const e = await s.fail(long, { ...longReport, verify: { ...longReport.verify, samples: longReport.verify.samples - 1 } });
    expect(e).toMatchObject({ code: "PLAN_MISMATCH", details: { reason: "exportReport", what: "samples" } });
  }, 120_000);

  test("past the worker's limit too it is refused in process as before, with no job", async () => {
    const huge = join(work, "huge.mp4");
    writeSampleTableMp4(huge, WORKER + 1);
    const s = await setup();
    const sized = { ...smallReport, bytes: statSync(huge).size };
    const limit = await s.fail(huge, sized);
    expect(limit).toMatchObject({ code: "PLAN_MISMATCH", details: { what: "container", actual: "MEDIA_LIMIT", limit: "maxSamples", max: WORKER } });
    expect(s.submitted()).toBe(0);
  }, 120_000);

  test("a probe pool busy for a while delays the check, which completes within its budget", async () => {
    const s = await setup();
    s.t.engine.definePool("probe", 0);
    const done = s.check(long, longReport, 60_000);
    setTimeout(() => s.t.engine.definePool("probe", 2), 2_000);
    await done;
    expect(s.submitted()).toBe(1);
  }, 120_000);

  test("a check that outlasts its deadline is WAIT_TIMEOUT and its job is cancelled, as on the hook's interruption; a spent one submits nothing", async () => {
    const s = await setup();
    // No probe slot: the job waits in the queue past the deadline.
    s.t.engine.definePool("probe", 0);
    const e = await s.fail(long, longReport, 500);
    expect(e).toMatchObject({ code: "WAIT_TIMEOUT", details: { file: long } });
    expect((e.details as Record<string, unknown>).path).toBeUndefined();
    expect(e.fix).toMatch(/run the export again/);
    expect(s.submitted()).toBe(1);
    const [timedOut] = await Effect.runPromise(s.t.engine.wait([s.jobs()[0]!.id], { timeoutMs: 10_000 }));
    expect(timedOut?.state).toBe("cancelled");
    // The hook interrupted (a stop, its own bound): the job is cancelled too.
    const fiber = Effect.runFork(checkExport(mediaProbeWorker({ engine: () => s.t.engine }), long, longReport, longReport.bytes, deadlineIn(60_000)));
    await until(() => s.submitted() === 2);
    await Effect.runPromise(Fiber.interrupt(fiber));
    const second = s.jobs().map((j) => j.id).find((id) => id !== s.jobs()[0]!.id)!;
    const [interrupted] = await Effect.runPromise(s.t.engine.wait([second], { timeoutMs: 10_000 }));
    expect(interrupted?.state).toBe("cancelled");
    const spent = await s.fail(long, longReport, 0);
    expect(spent).toMatchObject({ code: "WAIT_TIMEOUT" });
    expect(s.submitted()).toBe(2);
  }, 120_000);

  test("without a worker the in-process refusal stands", async () => {
    const e = await Effect.runPromise(Effect.flip(checkExport(undefined, long, longReport, longReport.bytes, deadlineIn(60_000))));
    expect(inProcessLimit(e)).toBe(true);
  });
});
