// `media.svgCheck` (6D Decision 13, owner decision 2026-11-15): the kind's shape (cold, cpu, one
// attempt, its time and memory limits, identity by fingerprint), and the whole path through a real
// test-hooks `fin-workers media`: `asset.probe` stages the bytes its pre-pass read, submits the
// check and waits; the verdict is kept by fingerprint (a second probe, or a restarted server over
// the same data, submits nothing). A crash, a hang and an exhausted memory limit, made by the
// test-hooks marker comments, end only that worker and become `SVG_INVALID {reason: crashed}`,
// `SVG_INVALID {reason: hung}` and `SVG_UNSAFE {reason: memory}`; a server with no media checks
// answers `SVG_UNCHECKED`. A look lists only passing verdicts in `in/svg-checks.json` and starts
// checks for the SVGs it meets without one.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobView, Principal } from "@finisher/contracts";
import type { SvgChecks as SvgChecksFile } from "@finisher/core-types";
import { validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { exitCodeOf } from "../src/console/exit-codes.ts";
import { assetProbe } from "../src/handlers-asset.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.look.ts";
import { MEDIA_SVG_CHECK, mediaSvgCheckKind, SVG_CHECK_MEMORY, SVG_CHECK_TIMEOUT_S } from "../src/jobs/kinds/media.svgCheck.ts";
import type { MemoryRule } from "../src/jobs/kinds.ts";
import { makeSvgChecks, type SvgChecks, verdictOf, writeLookSvgChecks } from "../src/media/svg-check.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";

let work: string;
beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "fin-svg-check-"));
});
afterEach(async () => {
  await closeTestEngines();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const LOCAL = { kind: "local", id: "local", human: true, projects: "*", scopes: [] } as unknown as Principal;
const projects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_: string, b: string) => Effect.succeed(b), branches: () => Effect.succeed([]) } as unknown as ChainProjects;
const svg = (body: string) => `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32">${body}</svg>`;
let n = 0;
const write = (text: string) => {
  const path = join(work, `f${n++}.svg`);
  writeFileSync(path, text);
  return path;
};

/** A test engine whose media family runs `media.svgCheck`, and the server's checks over it. */
async function setup(opts: { timeoutS?: number; memory?: MemoryRule; rssSampleMs?: number; serverData?: string } = {}) {
  const serverData = opts.serverData ?? mkdtempSync(join(work, "sd-"));
  let engine: TestEngine | undefined;
  const checks = makeSvgChecks({ serverData, engine: () => engine?.engine });
  const t = await testEngine({
    serverData,
    keepData: true,
    ...(opts.rssSampleMs === undefined ? {} : { timing: { rssSampleMs: opts.rssSampleMs } }),
    register: (r) =>
      registerMediaKinds(r, {
        serverData,
        projects: { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined },
        svgChecks: checks,
        svgCheckLimits: { ...(opts.timeoutS === undefined ? {} : { timeoutS: opts.timeoutS }), ...(opts.memory === undefined ? {} : { memory: opts.memory }) },
      }),
  });
  engine = t;
  // Checks submitted: distinct jobs of the kind the engine published a state for.
  const submitted = () => new Set(t.events.filter((e) => e.type === "state" && e.job.kind === MEDIA_SVG_CHECK).map((e) => e.job.id)).size;
  const deps = { registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {} }) }, projects, svgChecks: checks };
  const probe = (path: string) => Effect.runPromise(assetProbe(deps, LOCAL, "p1", path));
  const fail = (path: string) => Effect.runPromise(Effect.flip(assetProbe(deps, LOCAL, "p1", path))) as Promise<FinError>;
  return { t, checks, serverData, probe, fail, submitted };
}

describe("the kind", () => {
  test("cold, cpu, one attempt, 5 s and 1 GiB, one check per fingerprint", () => {
    const k = mediaSvgCheckKind({ staged: () => undefined });
    expect(k).toMatchObject({
      kind: MEDIA_SVG_CHECK,
      version: 1,
      family: "media",
      resources: ["cpu"],
      warm: false,
      defaultPriority: "normal",
      timeoutS: 5,
      maxAttempts: 1,
      files: [{ name: "in/svg.svg", mode: "read" }],
      memory: { fixedMiB: 1024 },
    });
    expect(SVG_CHECK_TIMEOUT_S).toBe(5);
    expect(SVG_CHECK_MEMORY).toEqual({ fixedMiB: 1024 });
    expect(k.dedupe?.({ fingerprint: "fp1:a" })).toBe(JSON.stringify([MEDIA_SVG_CHECK, "fp1:a"]));
    expect(validateJobParams(MEDIA_SVG_CHECK, 1, { fingerprint: "fp1:a" })).toMatchObject({ ok: true });
    // No path or anything else a submitter could point elsewhere.
    expect(validateJobParams(MEDIA_SVG_CHECK, 1, { fingerprint: "fp1:a", path: "/etc/passwd" })).toMatchObject({ ok: false });
  });

  test("SVG_UNCHECKED is exit 5 (unavailable), the verdicts exit 3", () => {
    expect(exitCodeOf("SVG_UNCHECKED")).toBe(5);
    expect(exitCodeOf("SVG_INVALID")).toBe(3);
    expect(exitCodeOf("SVG_UNSAFE")).toBe(3);
  });
});

describe("verdictOf", () => {
  const job = (state: JobView["state"], error?: { code: string; details?: unknown }) =>
    ({ id: "j1", state, ...(error === undefined ? {} : { error: { message: "m", details: {}, ...error } }) }) as unknown as JobView;
  const reason = (v: ReturnType<typeof verdictOf>) => ("verdict" in v && !v.verdict.ok ? [v.verdict.error.code, (v.verdict.error.details as { reason: string }).reason, v.keep] : v);
  test("each end of the worker is a verdict", () => {
    expect(reason(verdictOf(job("failed", { code: "WORKER_CRASHED", details: { signal: "abrt", stderrTail: "thread 'svg-convert' has overflowed its stack" } }), "f"))).toEqual(["SVG_INVALID", "crashed", true]);
    expect(reason(verdictOf(job("failed", { code: "WORKER_CRASHED", details: { stderrTail: "memory allocation of 67108864 bytes failed\n" } }), "f"))).toEqual(["SVG_UNSAFE", "memory", true]);
    expect(reason(verdictOf(job("failed", { code: "WORKER_OOM" }), "f"))).toEqual(["SVG_UNSAFE", "memory", true]);
    for (const code of ["WORKER_HUNG", "JOB_TIMEOUT", "JOB_STALLED"]) expect(reason(verdictOf(job("failed", { code }), "f"))).toEqual(["SVG_INVALID", "hung", false]);
    expect(reason(verdictOf(job("failed", { code: "SVG_UNSAFE", details: { reason: "a <script> element" } }), "f"))).toEqual(["SVG_UNSAFE", "a <script> element", true]);
    const u = verdictOf(job("failed", { code: "WORKER_UNAVAILABLE" }), "f");
    expect("unchecked" in u && [u.unchecked.code, (u.unchecked.details as { reason: string }).reason]).toEqual(["SVG_UNCHECKED", "workerUnavailable"]);
    const c = verdictOf(job("cancelled"), "f");
    expect("unchecked" in c && (c.unchecked.details as { reason: string }).reason).toBe("cancelled");
  });
});

describe("the check in a real worker", () => {
  test("probe → job → cached verdict", async () => {
    const s = await setup();
    const path = write(svg('<text font-family="Inter, sans-serif">Hi</text><rect width="4" height="4"/>'));
    // The project pins nothing: the check's families are what the font rule sees.
    const e = await s.fail(path);
    expect(e.code, JSON.stringify(e)).toBe("FONT_UNPINNED");
    expect(e.details).toEqual({ families: ["Inter"] });
    expect(s.submitted()).toBe(1);
    // A re-add is instant: the verdict is kept, no job is submitted.
    expect((await s.fail(path)).code).toBe("FONT_UNPINNED");
    expect(s.submitted()).toBe(1);
    // No staged bytes are left behind.
    expect(() => readFileSync(join(s.serverData, "tmp", "svg-check"))).toThrow();
    // A restarted server over the same data reads the verdict from disk.
    await closeTestEngines();
    const again = await setup({ serverData: s.serverData });
    const pass = await again.checks.passing(JSON.parse(await (await import("@finisher/fin-node")).probe(path)).fingerprint);
    expect(pass?.raster).toEqual({ width: 4096, height: 4096 });
    expect(again.submitted()).toBe(0);
  }, 60_000);

  test("a plain SVG passes and answers no fonts", async () => {
    const s = await setup();
    const p = await s.probe(write(svg('<rect width="4" height="4" fill="#f00"/>')));
    expect(p.kind).toBe("svg");
    expect(p.svgFonts).toBeUndefined();
  }, 60_000);

  test("what the worker refuses is the probe's error", async () => {
    const s = await setup();
    // The pre-pass refuses in-process: no job.
    expect((await s.fail(write(svg("<script>x</script>")))).code).toBe("SVG_UNSAFE");
    expect(s.submitted()).toBe(0);
    // An embedded image's bytes are seen only by the conversion, in the worker.
    const e = await s.fail(write(svg('<image width="4" height="2" href="data:image/png;base64,bm90IGEgcG5n"/>')));
    expect(e.code).toBe("SVG_UNSAFE");
    expect(s.submitted()).toBe(1);
  }, 60_000);

  test("a crash is SVG_INVALID {reason: crashed}", async () => {
    const s = await setup();
    const e = await s.fail(write(svg("<!--fin-test:svgCheck:crash-->")));
    expect([e.code, (e.details as { reason: string }).reason], JSON.stringify(e)).toEqual(["SVG_INVALID", "crashed"]);
    expect(exitCodeOf(e.code)).toBe(3);
  }, 60_000);

  test("a hang is SVG_INVALID {reason: hung}, checked again on a re-add", async () => {
    const s = await setup({ timeoutS: 1 });
    const path = write(svg("<!--fin-test:svgCheck:hang-->"));
    const e = await s.fail(path);
    expect([e.code, (e.details as { reason: string }).reason], JSON.stringify(e)).toEqual(["SVG_INVALID", "hung"]);
    expect((await s.fail(path)).code).toBe("SVG_INVALID");
    expect(s.submitted()).toBe(2);
  }, 60_000);

  test("the host's memory limit is SVG_UNSAFE {reason: memory}", async () => {
    const s = await setup({ memory: { fixedMiB: 96 }, rssSampleMs: 50, timeoutS: 20 });
    const e = await s.fail(write(svg("<!--fin-test:svgCheck:grow-->")));
    expect([e.code, (e.details as { reason: string; cause: string }).reason, (e.details as { cause: string }).cause], JSON.stringify(e)).toEqual(["SVG_UNSAFE", "memory", "WORKER_OOM"]);
  }, 60_000);

  test.runIf(process.platform === "linux")("the worker's address-space limit is SVG_UNSAFE {reason: memory}", async () => {
    const s = await setup();
    const e = await s.fail(write(svg("<!--fin-test:svgCheck:burst-->")));
    expect([e.code, (e.details as { reason: string }).reason, (e.details as { cause: string }).cause], JSON.stringify(e)).toEqual(["SVG_UNSAFE", "memory", "WORKER_CRASHED"]);
  }, 60_000);

  test("without media checks an SVG is SVG_UNCHECKED", async () => {
    const deps = { registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {} }) }, projects };
    const e = (await Effect.runPromise(Effect.flip(assetProbe(deps, LOCAL, "p1", write(svg("")))))) as FinError;
    expect([e.code, (e.details as { reason: string }).reason]).toEqual(["SVG_UNCHECKED", "workerUnavailable"]);
    expect(exitCodeOf("SVG_UNCHECKED")).toBe(5);
  });
});

describe("a look's svg-checks.json", () => {
  test("lists passing verdicts and starts checks for the rest", async () => {
    const inDir = mkdtempSync(join(work, "in-"));
    mkdirSync(inDir, { recursive: true });
    const asset = (id: string, kind: string, fingerprint: string) => ({ asset: id, kind, fingerprint, original: { path: `/p/${id}`, size: 1, mtimeNs: "0" }, proxies: [] });
    writeFileSync(join(inDir, "manifest.json"), JSON.stringify({ version: 1, assets: [asset("a1", "svg", "fp-pass"), asset("a2", "svg", "fp-new"), asset("a3", "media", "fp-clip"), asset("a4", "svg", "fp-pass")], fonts: {}, pcm: [] }));
    const ensured: string[] = [];
    const checks: Pick<SvgChecks, "passing" | "ensure"> = {
      passing: async (fp) => (fp === "fp-pass" ? { fingerprint: fp, blake3: "b".repeat(64), raster: { width: 4096, height: 4096 } } : undefined),
      ensure: (fp, path) => void ensured.push(`${fp} ${path}`),
    };
    await writeLookSvgChecks(inDir, checks);
    const file = JSON.parse(readFileSync(join(inDir, "svg-checks.json"), "utf8")) as SvgChecksFile;
    expect(file).toEqual({ version: 1, checks: [{ fingerprint: "fp-pass", blake3: "b".repeat(64), raster: { width: 4096, height: 4096 } }] });
    expect(ensured).toEqual(["fp-new /p/a2"]);
    // A server with no checks lists none: no SVG is drawn.
    await writeLookSvgChecks(inDir, undefined);
    expect(JSON.parse(readFileSync(join(inDir, "svg-checks.json"), "utf8"))).toEqual({ version: 1, checks: [] });
  });
});
