// `media.svgCheck` (6D Decision 13, owner decision 2026-11-15): the kind's shape (cold, cpu, one
// attempt, its time and memory limits, identity by the staged bytes' BLAKE3), and the whole path
// through a real test-hooks `fin-workers media`: `asset.probe` stages the bytes its pre-pass read, submits the
// check and waits; the verdict is kept by the staged bytes' BLAKE3 (a second probe, or a restarted
// server over the same data, submits nothing; an SVG that only shares another's fingerprint is
// checked on its own). A crash, a hang and an exhausted memory limit, made by the
// test-hooks marker comments, end only that worker and become `SVG_INVALID {reason: crashed}`,
// `SVG_INVALID {reason: hung}` and `SVG_UNSAFE {reason: memory}`; a server with no media checks
// answers `SVG_UNCHECKED`. A look lists only passing verdicts in `in/svg-checks.json` and starts
// checks for the SVGs it meets without one.
import { execFileSync } from "node:child_process";
import { constants, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobView, Principal } from "@finisher/contracts";
import type { SvgChecks as SvgChecksFile } from "@finisher/core-types";
import { mediaVersions, stagedBlake3, validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { exitCodeOf } from "@finisher/contracts/errors";
import { finError } from "../src/errors.ts";
import { assetProbe } from "../src/handlers-asset.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { FONT_COPY_FLAGS, MEDIA_SVG_CHECK, mediaSvgCheckKind, SVG_CHECK_MEMORY, SVG_CHECK_TIMEOUT_S } from "../src/jobs/kinds/media.svgCheck.ts";
import { hostMemoryRule, type MemoryRule } from "../src/jobs/kinds.ts";
import { makeSvgChecks, type SvgChecks, writeLookSvgChecks } from "../src/media/svg-check.ts";
import { memoryPolicy, SAMPLED_KEEP_PEAK_BYTES, verdictOf } from "../src/media/svg-check-verdict.ts";
import { svgTwins } from "./support/fingerprint-twins.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";
import { writeBoundManifest } from "./support/bound-manifest.ts";
import { lottieTemplate, writeDotLottie } from "./support/dotlottie.ts";
import { type FakeJob, fakeCheckEngine, sleep, svgPass, templatePass, until } from "./support/fake-check-engine.ts";
import { type LookCheckQueue, makeLookCheckQueue } from "../src/media/look-check-queue.ts";
import { makeTemplateChecks } from "../src/media/template-check.ts";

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
async function setup(opts: { timeoutS?: number; memory?: MemoryRule; rssSampleMs?: number; serverData?: string; hungBackoffMs?: number; keep?: number } = {}) {
  const serverData = opts.serverData ?? mkdtempSync(join(work, "sd-"));
  let engine: TestEngine | undefined;
  const checks = makeSvgChecks({
    serverData,
    engine: () => engine?.engine,
    ...(opts.hungBackoffMs === undefined ? {} : { hungBackoffMs: opts.hungBackoffMs }),
    ...(opts.keep === undefined ? {} : { keep: opts.keep }),
  });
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
  const deps = { registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {}, generation: { incarnation: "i", n: 0 } }) }, projects, svgChecks: checks };
  const probe = (path: string) => Effect.runPromise(assetProbe(deps, LOCAL, "p1", path));
  const fail = (path: string) => Effect.runPromise(Effect.flip(assetProbe(deps, LOCAL, "p1", path))) as Promise<FinError>;
  return { t, checks, serverData, probe, fail, submitted };
}

describe("the kind", () => {
  test("cold, cpu, one attempt, 10 s and 512 MiB (a 1 GiB backstop where memory is only sampled), one check per content (v2)", () => {
    const k = mediaSvgCheckKind({ staged: () => undefined });
    expect(k).toMatchObject({
      kind: MEDIA_SVG_CHECK,
      version: 2,
      family: "media",
      resources: ["cpu"],
      warm: false,
      defaultPriority: "normal",
      timeoutS: 10,
      maxAttempts: 1,
      memory: { fixedMiB: 512, sampledMiB: 1024, commitMiB: 1024 },
    });
    expect(typeof k.files === "function" && k.files({ fingerprint: "fp1:a", blake3: "b".repeat(64) })).toEqual([{ name: "in/svg.svg", mode: "read" }]);
    expect(SVG_CHECK_TIMEOUT_S).toBe(10);
    expect(SVG_CHECK_MEMORY).toEqual({ fixedMiB: 512, sampledMiB: 1024, commitMiB: 1024 });
    // The kernel's limit where it has one (a Windows job object's on commit charge, #462); else
    // the sampler's backstop, above the worst accepted mapping.
    expect(hostMemoryRule(SVG_CHECK_MEMORY, true, "linux")).toEqual({ fixedMiB: 512 });
    expect(hostMemoryRule(SVG_CHECK_MEMORY, true, "win32")).toEqual({ fixedMiB: 1024 });
    expect(hostMemoryRule(SVG_CHECK_MEMORY, false, "linux")).toEqual({ fixedMiB: 1024 });
    expect(hostMemoryRule(SVG_CHECK_MEMORY, false, "win32")).toEqual({ fixedMiB: 1024 });
    expect(hostMemoryRule({ fixedMiB: 256 }, true, "win32")).toEqual({ fixedMiB: 256 });
    expect(hostMemoryRule({ ramFraction: 0.5, capMiB: 4096 }, false)).toEqual({ ramFraction: 0.5, capMiB: 4096 });
    // By the staged bytes' BLAKE3, never the fingerprint (6D Decision 29, owner 2026-11-17).
    const blake3 = "b".repeat(64);
    expect(k.dedupe?.({ fingerprint: "fp1:a", blake3 })).toBe(JSON.stringify([MEDIA_SVG_CHECK, blake3]));
    expect(validateJobParams(MEDIA_SVG_CHECK, 2, { fingerprint: "fp1:a", blake3 })).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_SVG_CHECK, 2, { fingerprint: "fp1:a" })).toMatchObject({ ok: false });
    // No path or anything else a submitter could point elsewhere.
    expect(validateJobParams(MEDIA_SVG_CHECK, 2, { fingerprint: "fp1:a", blake3, path: "/etc/passwd" })).toMatchObject({ ok: false });
    // v1 is gone (no shim).
    expect(validateJobParams(MEDIA_SVG_CHECK, 1, { fingerprint: "fp1:a" })).toMatchObject({ ok: false });
  });

  test("the font copy's open is read-only, never waits on a FIFO and never takes a terminal (#600)", () => {
    // As fin-probe's `open.rs` for a user-supplied path: a tty swapped in never becomes the
    // daemon's controlling terminal. (Windows defines none of these flags.)
    for (const flag of [constants.O_NONBLOCK, constants.O_NOCTTY]) if (flag !== undefined) expect(FONT_COPY_FLAGS & flag).toBe(flag);
    expect(FONT_COPY_FLAGS & (constants.O_WRONLY | constants.O_RDWR)).toBe(0);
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
    expect(reason(verdictOf(job("failed", { code: "WORKER_CRASHED", details: { signal: "segv" } }), "f"))).toEqual(["SVG_INVALID", "crashed", true]);
    expect(reason(verdictOf(job("failed", { code: "WORKER_CRASHED", details: { signal: "abrt", stderrTail: "memory allocation of 67108864 bytes failed\n" } }), "f"))).toEqual(["SVG_UNSAFE", "memory", true]);
    expect(reason(verdictOf(job("failed", { code: "WORKER_OOM" }), "f"))).toEqual(["SVG_UNSAFE", "memory", true]);
    // A sampler's kill (no cgroups or job object) depends on when it sampled: not kept, backed off.
    const sampled = verdictOf(job("failed", { code: "WORKER_OOM", details: { sampled: true } }), "f");
    expect([reason(sampled), sampled.backoff]).toEqual([["SVG_UNSAFE", "memory", false], true]);
    for (const code of ["WORKER_HUNG", "JOB_TIMEOUT", "JOB_STALLED"]) expect(reason(verdictOf(job("failed", { code }), "f"))).toEqual(["SVG_INVALID", "hung", false]);
    expect(reason(verdictOf(job("failed", { code: "SVG_UNSAFE", details: { reason: "a <script> element" } }), "f"))).toEqual(["SVG_UNSAFE", "a <script> element", true]);
    const u = verdictOf(job("failed", { code: "WORKER_UNAVAILABLE" }), "f");
    expect("unchecked" in u && [u.unchecked.code, (u.unchecked.details as { reason: string }).reason]).toEqual(["SVG_UNCHECKED", "workerUnavailable"]);
    const c = verdictOf(job("cancelled"), "f");
    expect("unchecked" in c && (c.unchecked.details as { reason: string }).reason).toBe("cancelled");
  });

  // Second review of 455bb558, B: where memory is only sampled a brief peak past the limit can
  // pass between two samples, so a pass is kept only when the worker's own peak is at most half
  // the sampler's limit; past it (or unknown) it answers this check, is not kept, and looks back off.
  test("a pass of other bytes than the key's BLAKE3 is SVG_UNCHECKED {failed}, not kept (6D Decision 29)", () => {
    const ok = Object.assign(job("succeeded"), { result: { fingerprint: "f", blake3: "a".repeat(64), size: { width: 1, height: 1 }, fonts: [], raster: { width: 1, height: 1 }, millis: 1 } }) as JobView;
    expect("verdict" in verdictOf(ok, "f", "cgroup", "a".repeat(64))).toBe(true);
    const other = verdictOf(ok, "f", "cgroup", "b".repeat(64));
    expect("unchecked" in other ? [other.unchecked.code, (other.unchecked.details as { reason: string }).reason] : other).toEqual(["SVG_UNCHECKED", "failed"]);
  });

  test("where memory is only sampled, a pass is kept only up to half the sampler's limit", () => {
    expect(SAMPLED_KEEP_PEAK_BYTES).toBe(512 * 1024 * 1024);
    const passed = (peakRssBytes?: number) =>
      ({ id: "j1", state: "succeeded", result: { fingerprint: "f", blake3: "b", size: { w: 1, h: 1 }, fonts: [], raster: { w: 1, h: 1 }, millis: 1, ...(peakRssBytes === undefined ? {} : { peakRssBytes }) } }) as unknown as JobView;
    const kept = (j: JobView, policy?: string) => {
      const v = verdictOf(j, "f", policy);
      return "verdict" in v ? [v.verdict.ok, v.keep, v.backoff === true] : v;
    };
    expect(kept(passed(SAMPLED_KEEP_PEAK_BYTES), "sampled")).toEqual([true, true, false]);
    expect(kept(passed(SAMPLED_KEEP_PEAK_BYTES + 1), "sampled")).toEqual([true, false, true]);
    expect(kept(passed(), "sampled")).toEqual([true, false, true]);
    for (const policy of ["cgroup", "jobObjectCommit", "addressSpace", undefined]) {
      expect(kept(passed(4 * SAMPLED_KEEP_PEAK_BYTES), policy)).toEqual([true, true, false]);
      expect(kept(passed(), policy)).toEqual([true, true, false]);
    }
  });

  // Task 14 review of 34c18953 S1: an SVG can abort or overflow its stack (`abrt`, `segv`), never
  // SIGKILL itself; a kill from outside, a disk fault or an abandoned process says nothing about the file.
  test("only a content fault is kept as crashed; an end from outside is SVG_UNCHECKED, not kept", () => {
    for (const details of [{ signal: "kill" }, { signal: "kill", killed: "memory" }, { exitCode: 1 }, { exitCode: 137 }, { exitCode: 0xc000013a }, { signal: "bus", resourceFault: true }, { resourceFault: true }, { abandoned: true }, { protocol: "badFrame" }, { signal: "term" }]) {
      const v = verdictOf(job("failed", { code: "WORKER_CRASHED", details }), "f");
      expect("unchecked" in v && [v.unchecked.code, (v.unchecked.details as { reason: string }).reason, v.backoff], JSON.stringify(details)).toEqual(["SVG_UNCHECKED", "interrupted", true]);
    }
  });

  // Task 14 re-review of fd583fd4 S3: Windows reports no signal, only the NTSTATUS exit code.
  test("a Windows abort, stack overflow or access violation is a content crash", () => {
    for (const exitCode of [0xc0000409, 0xc00000fd, 0xc0000005, 0xc0000409 - 2 ** 32]) {
      expect(reason(verdictOf(job("failed", { code: "WORKER_CRASHED", details: { exitCode } }), "f")), String(exitCode)).toEqual(["SVG_INVALID", "crashed", true]);
    }
    const oom = { exitCode: 0xc0000409, stderrTail: "memory allocation of 1073741824 bytes failed\r\n" };
    expect(reason(verdictOf(job("failed", { code: "WORKER_CRASHED", details: oom }), "f"))).toEqual(["SVG_UNSAFE", "memory", true]);
    // Killed or abandoned from outside, whatever the code.
    const outside = verdictOf(job("failed", { code: "WORKER_CRASHED", details: { exitCode: 0xc0000409, killed: "memory" } }), "f");
    expect("unchecked" in outside).toBe(true);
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
    // The longer side at 4096, the aspect kept (64 × 32).
    expect(pass?.raster).toEqual({ width: 4096, height: 2048 });
    expect(again.submitted()).toBe(0);
  }, 60_000);

  test("a plain SVG passes, its size from the check, and answers no fonts", async () => {
    const s = await setup();
    const p = await s.probe(write(svg('<rect width="4" height="4" fill="#f00"/>')));
    expect(p.kind).toBe("svg");
    // fin-node parses no SVG: the size is the check's answer.
    expect(p.image).toEqual({ width: 64, height: 32 });
    expect(p.svgFonts).toBeUndefined();
  }, 60_000);

  test("what the worker refuses is the probe's error", async () => {
    const s = await setup();
    // The pre-pass runs only in the worker (fin-node parses no SVG): one job, its refusal kept.
    const path = write(svg("<script>x</script>"));
    expect((await s.fail(path)).code).toBe("SVG_UNSAFE");
    expect(s.submitted()).toBe(1);
    expect((await s.fail(path)).code).toBe("SVG_UNSAFE");
    expect(s.submitted()).toBe(1);
    // Not an SVG after all (no size in px): the check says so.
    expect((await s.fail(write('<svg xmlns="http://www.w3.org/2000/svg" width="10%" height="4"/>'))).code).toBe("SVG_INVALID");
    // Markup whose first element is not an `<svg>` is no SVG at all, an inline icon or not: never checked (S4).
    expect((await s.fail(write("<html><body/></html>"))).code).toBe("UNSUPPORTED_CONTAINER");
    expect((await s.fail(write("<html><body><svg/></body></html>"))).code).toBe("UNSUPPORTED_CONTAINER");
    // An embedded image's bytes are seen only by the conversion, in the worker.
    const e = await s.fail(write(svg('<image width="4" height="2" href="data:image/png;base64,bm90IGEgcG5n"/>')));
    expect(e.code).toBe("SVG_UNSAFE");
    expect(s.submitted()).toBe(3);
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

  test("the sampler's limit is SVG_UNSAFE {reason: memory}, not kept (S2)", async (ctx) => {
    const s = await setup({ memory: { fixedMiB: 96 }, rssSampleMs: 50, timeoutS: 20 });
    // Where the kernel enforces the limit (a Windows job object, delegated cgroups) no sampler decides.
    if (s.t.engine.workers().caps.cgroupMemory) ctx.skip();
    const path = write(svg("<!--fin-test:svgCheck:grow-->"));
    const e = await s.fail(path);
    expect([e.code, (e.details as { reason: string; cause: string }).reason, (e.details as { cause: string }).cause], JSON.stringify(e)).toEqual(["SVG_UNSAFE", "memory", "WORKER_OOM"]);
    // When the sampler looked decides it: an add checks again, a look backs off.
    expect((await s.fail(path)).code).toBe("SVG_UNSAFE");
    expect(s.submitted()).toBe(2);
    await s.checks.ensure(await fingerprintOf(path), path);
    expect(s.submitted()).toBe(2);
  }, 60_000);

  // S2: on a host that only samples memory, the address-space limit is the policy and the sampler
  // a backstop above every accepted input, so a brief peak past 512 MiB is no longer a coin toss.
  test("a brief peak past 512 MiB passes where memory is sampled, every time", async () => {
    const s = await setup({ rssSampleMs: 50 });
    const p = await s.probe(write(svg("<!--fin-test:svgCheck:peak600-->")));
    expect(p.kind).toBe("svg");
  }, 60_000);

  test("byte-identical near-cap files get the same kept verdict", async () => {
    const s = await setup();
    const body = svg("<!--fin-test:svgCheck:peak600-->");
    // Only the mtime differs (so each is its own fingerprint), as the review's `fp4/ink_*`.
    const paths = Array.from({ length: 8 }, (_, i) => {
      const path = write(body);
      utimesSync(path, 1_700_000_000 + i, 1_700_000_000 + i);
      return path;
    });
    for (const path of paths) await s.probe(path).catch(() => undefined);
    const dir = join(s.serverData, "media", "svg-checks");
    const kept = (existsSync(dir) ? readdirSync(dir) : []).map((f) => {
      const v = (JSON.parse(readFileSync(join(dir, f), "utf8")) as { verdict: { ok: boolean; error?: { code: string; details: { reason: string } } } }).verdict;
      return v.ok ? "accepted" : `${v.error?.code} ${v.error?.details.reason}`;
    });
    // Where memory is only sampled (macOS) a 600 MiB peak is past half the sampler's limit: each
    // check passes and none is kept, the same for all 8 (second review of 455bb558, B). Elsewhere
    // the 8 are one verdict: it is the bytes' (6D Decision 29), checked once.
    const sampledOnly = memoryPolicy(s.t.engine.workers().caps) === "sampled";
    expect(kept).toEqual(sampledOnly ? [] : ["accepted"]);
    expect(s.submitted()).toBe(sampledOnly ? 8 : 1);
  }, 120_000);

  test.runIf(process.platform === "linux")("the worker's address-space limit is SVG_UNSAFE {reason: memory}", async () => {
    const s = await setup();
    const e = await s.fail(write(svg("<!--fin-test:svgCheck:burst-->")));
    expect([e.code, (e.details as { reason: string }).reason, (e.details as { cause: string }).cause], JSON.stringify(e)).toEqual(["SVG_UNSAFE", "memory", "WORKER_CRASHED"]);
  }, 60_000);

  // Owner decision 2026-11-17: the verdict is the whole file's (its BLAKE3), not the fingerprint's.
  test("a file sharing another's fingerprint is checked on its own (keyed by content)", async () => {
    const s = await setup();
    const paths: [string, string] = [join(work, `f${n++}.svg`), join(work, `f${n++}.svg`)];
    svgTwins(paths);
    const [a, b] = paths;
    expect(await fingerprintOf(a)).toBe(await fingerprintOf(b));
    expect((await s.probe(a)).kind).toBe("svg");
    expect(s.submitted()).toBe(1);
    const e = await s.fail(b);
    expect(e.code, JSON.stringify(e)).toBe("SVG_UNSAFE");
    expect(s.submitted()).toBe(2);
    // Each verdict is kept for its own bytes; at once, twins are two checks.
    await s.probe(a);
    expect(s.submitted()).toBe(2);
    const t = await setup();
    const [pa, eb] = await Promise.all([t.probe(a), t.fail(b)]);
    expect([pa.kind, eb.code]).toEqual(["svg", "SVG_UNSAFE"]);
    expect(t.submitted()).toBe(2);
  }, 60_000);

  test("without media checks an SVG is SVG_UNCHECKED", async () => {
    const deps = { registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {}, generation: { incarnation: "i", n: 0 } }) }, projects };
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
    writeBoundManifest(inDir, { assets: [asset("a1", "svg", "fp-pass"), asset("a2", "svg", "fp-new"), asset("a3", "media", "fp-clip"), asset("a4", "svg", "fp-pass")], fonts: {} });
    const ensured: string[] = [];
    const checks: Pick<SvgChecks, "lookPass" | "ensure"> = {
      lookPass: async (fp) => (fp === "fp-pass" ? { checked: { fingerprint: fp, blake3: "b".repeat(64), raster: { width: 4096, height: 4096 } } } : undefined),
      ensure: async (fp, path) => (ensured.push(`${fp} ${path}`), { kind: "verdict" as const }),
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

const fingerprintOf = async (path: string) => (JSON.parse(await (await import("@finisher/fin-node")).probe(path)) as { fingerprint: string }).fingerprint;

// Task 14 review of 34c18953 S2 and S3: the look-time path (`ensure`), through a real worker.
describe("a look's background check (ensure)", () => {
  test("stages, checks and keeps the verdict; two looks at once make one job", async () => {
    const s = await setup();
    const path = write(svg('<rect width="4" height="4" fill="#0f0"/>'));
    const fp = await fingerprintOf(path);
    await Promise.all([s.checks.ensure(fp, path), s.checks.ensure(fp, path)]);
    expect(s.submitted()).toBe(1);
    const pass = await s.checks.passing(fp);
    // The longer side at 4096, the aspect kept (64 × 32).
    expect(pass?.raster).toEqual({ width: 4096, height: 2048 });
    expect(pass?.blake3).toMatch(/^[0-9a-f]{64}$/);
    // Kept: a later look starts nothing.
    await s.checks.ensure(fp, path);
    expect(s.submitted()).toBe(1);
    expect(readdirSync(join(s.serverData, "tmp", "svg-check"))).toEqual([]);
  }, 60_000);

  test("a refusal is kept: looks do not check it again", async () => {
    const s = await setup();
    const path = write(svg("<g onclick='x()'/>"));
    const fp = await fingerprintOf(path);
    await s.checks.ensure(fp, path);
    await s.checks.ensure(fp, path);
    expect(s.submitted()).toBe(1);
    expect(await s.checks.passing(fp)).toBeUndefined();
    expect((await s.fail(path)).code).toBe("SVG_UNSAFE");
    expect(s.submitted()).toBe(1);
  }, 60_000);

  test("an interrupted check backs off for looks too (S3)", async () => {
    const serverData = mkdtempSync(join(work, "sd-"));
    let submits = 0;
    const checks = makeSvgChecks({
      serverData,
      hungBackoffMs: 300,
      engine: () => ({
        submit: () => Effect.sync(() => ({ id: `j${++submits}` }) as JobView),
        wait: () => Effect.succeed([{ id: "j", state: "failed", error: { code: "WORKER_CRASHED", message: "killed", details: { signal: "kill" } } } as unknown as JobView]),
      }),
    });
    const path = write(svg('<rect width="4" height="4"/>'));
    const fp = await fingerprintOf(path);
    await checks.ensure(fp, path);
    await checks.ensure(fp, path);
    expect(submits).toBe(1);
    await new Promise((r) => setTimeout(r, 400));
    await checks.ensure(fp, path);
    expect(submits).toBe(2);
  });

  // Landing review of b8cbee63, S2: a FIFO (size 0) at a look's SVG path is never opened, so its
  // read cannot block a libuv thread and wedge the look staging every later SVG waits behind.
  test.skipIf(process.platform === "win32")("a FIFO in an SVG's place stalls nothing", async () => {
    const s = await setup();
    const fifo = join(work, `fifo${n++}.svg`);
    execFileSync("mkfifo", [fifo]);
    await s.checks.ensure("fp1:fifo", fifo);
    const path = write(svg('<rect width="3" height="4"/>'));
    const fp = await fingerprintOf(path);
    await s.checks.ensure(fp, path);
    expect(await s.checks.passing(fp)).toBeDefined();
    // The hash itself refuses a handle that is not a regular file, without blocking on it.
    await expect(stagedBlake3(fifo)).rejects.toMatchObject({ code: "IO_ERROR" });
  }, 30_000);

  // D4 (Batch Q review of CLI-3): a second run after a lost staging shares the first's deadline,
  // so `asset.probe` is held at most the budget table's wait, not twice it.
  test("a second run of a check gets what is left of one deadline", async () => {
    const waits: number[] = [];
    let runs = 0;
    const checks = makeSvgChecks({
      serverData: mkdtempSync(join(work, "sd-")),
      waitMs: 600,
      engine: () => ({
        submit: () => Effect.sync(() => ({ id: `j${++runs}` }) as JobView),
        wait: (_ids, opts) => {
          waits.push(opts.timeoutMs);
          const lost = { id: `j${runs}`, state: "failed", error: { code: "JOB_INPUT_INVALID", message: "staging gone", details: {} } } as unknown as JobView;
          return Effect.as(Effect.sleep(runs === 1 ? 400 : 0), [lost]);
        },
      }),
    });
    // A real staged file: the check keys it by its BLAKE3 before it runs anything.
    const stage = write(svg("<g/>"));
    await Effect.runPromiseExit(checks.check("ab".repeat(32), stage));
    expect(runs).toBe(2);
    expect(waits[0]).toBeLessThanOrEqual(600);
    expect(waits[1]).toBeLessThanOrEqual(600 - 400 + 20);
  });

  // Optional item of the re-review of fd583fd4: a look meeting many unchecked SVGs stages them
  // one at a time, so whole-file copies never take every libuv pool thread at once.
  test("looks stage one SVG at a time", async () => {
    const serverData = mkdtempSync(join(work, "sd-"));
    let running = 0;
    let most = 0;
    const checks = makeSvgChecks({
      serverData,
      engine: () => ({
        submit: () => Effect.succeed({ id: "j1" } as JobView),
        wait: () => Effect.succeed([{ id: "j1", state: "failed", error: { code: "SVG_UNSAFE", message: "no", details: { reason: "x" } } } as unknown as JobView]),
      }),
      stage: async (path, stage) => {
        running += 1;
        most = Math.max(most, running);
        await new Promise((r) => setTimeout(r, 30));
        running -= 1;
        return (await import("@finisher/fin-node")).probe(path, stage);
      },
    });
    const files = Array.from({ length: 4 }, (_, i) => write(svg(`<rect width="${i + 1}" height="4"/>`)));
    await Promise.all(files.map(async (f) => checks.ensure(await fingerprintOf(f), f)));
    expect(most).toBe(1);
  });

  test("a hang backs off for a while: looks do not re-run it, a re-add does", async () => {
    const s = await setup({ timeoutS: 1, hungBackoffMs: 1500 });
    const path = write(svg("<!--fin-test:svgCheck:hang-->"));
    const fp = await fingerprintOf(path);
    await s.checks.ensure(fp, path);
    expect(s.submitted()).toBe(1);
    await s.checks.ensure(fp, path);
    expect(s.submitted()).toBe(1);
    // An explicit add checks again (a loaded machine may have been to blame).
    expect((await s.fail(path)).code).toBe("SVG_INVALID");
    expect(s.submitted()).toBe(2);
    // After the back-off, a look checks again.
    await new Promise((r) => setTimeout(r, 1600));
    await s.checks.ensure(fp, path);
    expect(s.submitted()).toBe(3);
  }, 60_000);
});

// Re-review of 13c4f520 S2 and O1: looks reach a verdict through the fingerprint index. A refused
// file sharing a passing one's fingerprint is never listed, and never stops the pass being listed.
describe("fingerprint twins in looks (svg-check-index)", () => {
  const twins = () => {
    const paths: [string, string] = [join(work, `f${n++}.svg`), join(work, `f${n++}.svg`)];
    svgTwins(paths);
    return paths;
  };
  /** The BLAKE3s a look over one SVG asset (`original` its file) lists. */
  const listed = async (checks: SvgChecks, fingerprint: string, original: string) => {
    const inDir = mkdtempSync(join(work, "in-"));
    const asset = { asset: "a1", kind: "svg", fingerprint, original: { path: original, size: 1, mtimeNs: "0" }, proxies: [] };
    writeBoundManifest(inDir, { assets: [asset], fonts: {} });
    await writeLookSvgChecks(inDir, checks);
    return (JSON.parse(readFileSync(join(inDir, "svg-checks.json"), "utf8")) as SvgChecksFile).checks.map((c) => c.blake3);
  };

  test("A passes, then B is refused: looks list A's bytes, never B's, and start nothing", async () => {
    const [a, b] = twins();
    const fp = await fingerprintOf(a);
    const [hashA, hashB] = await Promise.all([stagedBlake3(a), stagedBlake3(b)]);
    expect(hashA).not.toBe(hashB);
    const s = await setup();
    expect((await s.probe(a)).kind).toBe("svg");
    expect((await s.fail(b)).code).toBe("SVG_UNSAFE");
    expect(s.submitted()).toBe(2);
    expect((await s.checks.passing(fp))?.blake3).toBe(hashA);
    // A look whose file is either twin lists A's pass (the worker refuses B's bytes, `otherBytes`).
    expect(await listed(s.checks, fp, a)).toEqual([hashA]);
    expect(await listed(s.checks, fp, b)).toEqual([hashA]);
    await s.checks.ensure(fp, a);
    await s.checks.ensure(fp, b);
    expect(s.submitted()).toBe(2);
    // The same after a restart over the same data.
    await closeTestEngines();
    const r = await setup({ serverData: s.serverData });
    expect((await r.checks.passing(fp))?.blake3).toBe(hashA);
    expect(await listed(r.checks, fp, b)).toEqual([hashA]);
    expect(r.submitted()).toBe(0);
  }, 60_000);

  test("B is refused first: a look over A still checks it, then lists it", async () => {
    const [a, b] = twins();
    const fp = await fingerprintOf(a);
    const hashA = await stagedBlake3(a);
    const s = await setup();
    expect((await s.fail(b)).code).toBe("SVG_UNSAFE");
    expect(await s.checks.passing(fp)).toBeUndefined();
    // A look over B's file lists nothing and starts nothing: its bytes have a kept refusal.
    expect(await listed(s.checks, fp, b)).toEqual([]);
    await s.checks.ensure(fp, b);
    expect(s.submitted()).toBe(1);
    // A look over A's file checks A (B's refusal is not A's verdict) and the next look lists it.
    await s.checks.ensure(fp, a);
    expect(s.submitted()).toBe(2);
    expect((await s.checks.passing(fp))?.blake3).toBe(hashA);
    expect(await listed(s.checks, fp, a)).toEqual([hashA]);
    // A later refusal of B does not take A's place.
    await closeTestEngines();
    const r = await setup({ serverData: s.serverData });
    expect((await r.fail(b)).code).toBe("SVG_UNSAFE");
    expect((await r.checks.passing(fp))?.blake3).toBe(hashA);
  }, 60_000);

  // `media.svgVerdict` (6F Task 10) asks with the bytes it hashed: a pass of other bytes sharing
  // the fingerprint never stops their check, and their own kept verdict starts nothing.
  test("ensure given a BLAKE3 checks those bytes past a twin's pass", async () => {
    const [a, b] = twins();
    const fp = await fingerprintOf(a);
    const [hashA, hashB] = await Promise.all([stagedBlake3(a), stagedBlake3(b)]);
    const s = await setup();
    expect((await s.probe(a)).kind).toBe("svg");
    expect(s.submitted()).toBe(1);
    expect(await s.checks.verdict(hashB)).toBeUndefined();
    const ended = await s.checks.ensure(fp, b, hashB);
    expect(ended).toMatchObject({ kind: "verdict", verdict: { ok: false, error: { code: "SVG_UNSAFE" } } });
    expect(s.submitted()).toBe(2);
    expect((await s.checks.verdict(hashB))?.ok).toBe(false);
    expect((await s.checks.verdict(hashA))?.ok).toBe(true);
    // Kept verdicts answer without a check; the looks' pass is still A's.
    expect(await s.checks.ensure(fp, b, hashB)).toMatchObject({ kind: "verdict", verdict: { ok: false } });
    expect(await s.checks.ensure(fp, a, hashA)).toMatchObject({ kind: "verdict", verdict: { ok: true, result: { blake3: hashA } } });
    expect(s.submitted()).toBe(2);
    expect((await s.checks.passing(fp))?.blake3).toBe(hashA);
  }, 60_000);

  test("probed at once, A is listed and B never", async () => {
    const [a, b] = twins();
    const fp = await fingerprintOf(a);
    const hashA = await stagedBlake3(a);
    const s = await setup();
    const [pa, eb] = await Promise.all([s.probe(a), s.fail(b)]);
    expect([pa.kind, eb.code]).toEqual(["svg", "SVG_UNSAFE"]);
    expect(await listed(s.checks, fp, b)).toEqual([hashA]);
  }, 60_000);
});

describe("the verdict store", () => {
  test("the key names the kind's and the pre-pass's versions", async () => {
    const s = await setup();
    await s.probe(write(svg('<rect width="4" height="4" fill="#00f"/>')));
    const dir = join(s.serverData, "media", "svg-checks");
    const [file] = readdirSync(dir);
    const key = JSON.parse((JSON.parse(readFileSync(join(dir, file as string), "utf8")) as { key: string }).key) as unknown[];
    // The bytes' BLAKE3, not the fingerprint (6D Decision 29).
    expect(key[0]).toMatch(/^[0-9a-f]{64}$/);
    const v = mediaVersions();
    // The host's memory policy too: the test engine has no cgroups (follow-up review of 6b3cffbb).
    const policy = process.platform === "linux" ? "addressSpace" : process.platform === "win32" ? "jobObjectCommit" : "sampled";
    expect(key.slice(1)).toEqual([v.renderVersion, v.svgStack, MEDIA_SVG_CHECK, 2, v.svgPrepass, policy]);
    // 4: the follow-up review of 6b3cffbb's rules (bare `@`, prefixed `style` and `id`, the cost model).
    expect(v.svgPrepass).toBeGreaterThanOrEqual(5);
  }, 60_000);

  test("the memory policy is the host's: cgroups, a job object, the address space, or a sampler", () => {
    expect(memoryPolicy({ cgroupMemory: true }, "linux")).toBe("cgroup");
    expect(memoryPolicy({ cgroupMemory: true }, "win32")).toBe("jobObjectCommit");
    expect(memoryPolicy({ cgroupMemory: false }, "linux")).toBe("addressSpace");
    expect(memoryPolicy({ cgroupMemory: false }, "darwin")).toBe("sampled");
  }, 60_000);

  test("stale stages are swept at start and the store is pruned to its bound", async () => {
    const serverData = mkdtempSync(join(work, "sd-"));
    mkdirSync(join(serverData, "tmp", "svg-check"), { recursive: true });
    writeFileSync(join(serverData, "tmp", "svg-check", "left-by-a-crash.svg"), "<svg/>");
    const s = await setup({ serverData, keep: 2 });
    expect(existsSync(join(serverData, "tmp", "svg-check", "left-by-a-crash.svg"))).toBe(false);
    for (const c of ["#100", "#200", "#300", "#400"]) await s.probe(write(svg(`<rect width="4" height="4" fill="${c}"/>`)));
    await s.checks.settled();
    expect(readdirSync(join(serverData, "media", "svg-checks")).length).toBeLessThanOrEqual(2);
  }, 60_000);

  test("without server data there is no store and no staging: every SVG is SVG_UNCHECKED", async () => {
    const checks = makeSvgChecks({});
    expect(checks.stagePath()).toBeUndefined();
    const deps = { registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {}, generation: { incarnation: "i", n: 0 } }) }, projects, svgChecks: checks };
    const e = (await Effect.runPromise(Effect.flip(assetProbe(deps, LOCAL, "p1", write(svg("")))))) as FinError;
    expect([e.code, (e.details as { reason: string }).reason]).toEqual(["SVG_UNCHECKED", "workerUnavailable"]);
  });
});

// Task 14 review of 34c18953 (optional): a second probe that joins a deduped job whose first owner
// stopped waiting (and released its staging) gets the job's verdict, not `SVG_UNCHECKED {failed}`.
describe("a deduped check's staging", () => {
  test("a joined check uses its own staged bytes when the first owner is gone", async () => {
    const serverData = mkdtempSync(join(work, "sd-"));
    const gate = () => {
      let open: () => void = () => {};
      const p = new Promise<void>((r) => {
        open = r;
      });
      return { p, open: () => open() };
    };
    const aWaits = gate();
    const bWaits = gate();
    const timeoutA = gate();
    const release = gate();
    let calls = 0;
    const views: JobView[] = [];
    const checks: SvgChecks = makeSvgChecks({
      serverData,
      engine: () => ({
        // One job for the fingerprint (the kind's `dedupe`): both owners wait on it.
        submit: () => Effect.succeed({ id: "j1" } as JobView),
        wait: () =>
          Effect.suspend(() => {
            calls += 1;
            if (calls === 1) {
              aWaits.open();
              return Effect.flatMap(Effect.promise(() => timeoutA.p), () => Effect.fail(finError("WAIT_TIMEOUT", "gave up", {})));
            }
            bWaits.open();
            return Effect.promise(async () => {
              await release.p;
              // The kind's `prepare` reads the staging when the job starts, after the first owner left.
              const staged = checks.staged(blake3);
              const v = (staged === undefined
                ? { id: "j1", state: "failed", error: { code: "JOB_INPUT_INVALID", message: "the SVG to check is no longer staged", details: {} } }
                : { id: "j1", state: "succeeded", result: { fingerprint: "fp1:x", blake3, size: { width: 1, height: 1 }, fonts: [], raster: { width: 1, height: 1 }, millis: 1 } }) as unknown as JobView;
              views.push(v);
              return [v];
            });
          }),
      }),
    });
    const a = checks.stagePath() as string;
    const b = checks.stagePath() as string;
    writeFileSync(a, "<svg/>");
    writeFileSync(b, "<svg/>");
    const blake3 = await stagedBlake3(a);
    const pa = Effect.runPromise(Effect.flip(checks.check("fp1:x", a)));
    await aWaits.p;
    const pb = Effect.runPromise(checks.check("fp1:x", b));
    await bWaits.p;
    timeoutA.open();
    const ea = await pa;
    expect([ea.code, (ea.details as { reason: string }).reason]).toEqual(["SVG_UNCHECKED", "timeout"]);
    release.open();
    expect((await pb).blake3).toBe(blake3);
    expect(views.map((v) => v.state)).toEqual(["succeeded"]);
  });
});

// #568: looks' SVG checks run whole, one at a time per server, in the queue the template checks
// share; `asset.probe` and `media.svgVerdict` never wait behind them.
describe("looks: one look-started check at a time (#568)", () => {
  /** The checks over a fake engine; stagings counted, with the stage files there at each. */
  const fakeLooks = (opts: { waitMs?: number; queueMax?: number; looks?: LookCheckQueue } = {}) => {
    const serverData = mkdtempSync(join(work, "sd-"));
    const stageDir = join(serverData, "tmp", "svg-check");
    let checks: SvgChecks | undefined;
    const fake = fakeCheckEngine((p) => checks?.staged(p.blake3) !== undefined);
    const stages = { calls: 0, peakFiles: 0 };
    checks = makeSvgChecks({
      serverData,
      engine: () => fake.engine,
      waitMs: opts.waitMs ?? 100,
      ...(opts.queueMax === undefined ? {} : { queueMax: opts.queueMax }),
      ...(opts.looks === undefined ? {} : { looks: opts.looks }),
      stage: async (path, stage) => {
        stages.calls += 1;
        const out = await (await import("@finisher/fin-node")).probe(path, stage);
        stages.peakFiles = Math.max(stages.peakFiles, readdirSync(stageDir).length);
        return out;
      },
    });
    const stageFiles = () => (existsSync(stageDir) ? readdirSync(stageDir).length : 0);
    return { ...fake, checks, stages, stageFiles, serverData };
  };
  const svgs = async (k: number, tag: string) => {
    const paths = Array.from({ length: k }, (_, i) => write(svg(`<rect width="${i + 1}" height="3" id="${tag}"/>`)));
    return { paths, fps: await Promise.all(paths.map(fingerprintOf)) };
  };

  test("N look SVGs: one job at a time, in order, one stage file at a time, all listed", async () => {
    const s = fakeLooks();
    const { paths, fps } = await svgs(3, "order");
    const ensures = paths.map((p, i) => s.checks.ensure(fps[i] as string, p));
    for (let i = 0; i < 3; i += 1) {
      await until(() => s.jobs.length > i);
      // Room for the others to start too, if anything let them (past several of the look's waits).
      await sleep(250);
      expect(s.jobs).toHaveLength(i + 1);
      s.pass(s.jobs[i] as FakeJob, svgPass((s.jobs[i] as FakeJob).params));
    }
    expect((await Promise.all(ensures)).map((o) => o.kind)).toEqual(["verdict", "verdict", "verdict"]);
    expect(s.jobs.map((j) => j.params.fingerprint)).toEqual(fps);
    expect(s.stages.peakFiles).toBe(1);
    for (const fp of fps) expect(await s.checks.passing(fp)).toBeDefined();
  }, 30_000);

  test("past the cap a look is notStarted: nothing staged, nothing backed off", async () => {
    const s = fakeLooks({ queueMax: 2 });
    const { paths, fps } = await svgs(3, "cap");
    const ensures = [s.checks.ensure(fps[0] as string, paths[0] as string), s.checks.ensure(fps[1] as string, paths[1] as string)];
    await until(() => s.jobs.length > 0);
    expect(await s.checks.ensure(fps[2] as string, paths[2] as string)).toEqual({ kind: "notStarted" });
    expect([s.stages.calls, s.stageFiles()]).toEqual([1, 1]);
    s.pass(s.jobs[0] as FakeJob, svgPass((s.jobs[0] as FakeJob).params));
    await until(() => s.jobs.length > 1);
    s.pass(s.jobs[1] as FakeJob, svgPass((s.jobs[1] as FakeJob).params));
    await Promise.all(ensures);
    // Not backed off: the next look checks it.
    const third = s.checks.ensure(fps[2] as string, paths[2] as string);
    await until(() => s.jobs.length > 2);
    s.pass(s.jobs[2] as FakeJob, svgPass((s.jobs[2] as FakeJob).params));
    expect((await third).kind).toBe("verdict");
    expect(s.stageFiles()).toBe(0);
  }, 30_000);

  test("writeLookSvgChecks tries no other file of a fingerprint once a look is notStarted", async () => {
    const inDir = mkdtempSync(join(work, "in-"));
    const asset = (id: string) => ({ asset: id, kind: "svg", fingerprint: "fp-full", original: { path: `/p/${id}`, size: 1, mtimeNs: "0" }, proxies: [] });
    writeBoundManifest(inDir, { assets: [asset("a1"), asset("a2")], fonts: {} });
    const ensured: string[] = [];
    await writeLookSvgChecks(inDir, { lookPass: async () => undefined, ensure: async (_fp, path) => (ensured.push(path), { kind: "notStarted" as const }) });
    await until(() => ensured.length > 0);
    await sleep(50);
    expect(ensured).toEqual(["/p/a1"]);
  });

  test("a call joining a queued look gets the same promise: one submit", async () => {
    const s = fakeLooks();
    const { paths, fps } = await svgs(2, "join");
    const head = s.checks.ensure(fps[0] as string, paths[0] as string);
    const queued = s.checks.ensure(fps[1] as string, paths[1] as string);
    await until(() => s.jobs.length > 0);
    expect(s.checks.ensure(fps[1] as string, paths[1] as string)).toBe(queued);
    // The queued look has read nothing yet: only the head was staged.
    await sleep(200);
    expect(s.stages.calls).toBe(1);
    s.pass(s.jobs[0] as FakeJob, svgPass((s.jobs[0] as FakeJob).params));
    await until(() => s.jobs.length > 1);
    s.pass(s.jobs[1] as FakeJob, svgPass((s.jobs[1] as FakeJob).params));
    await Promise.all([head, queued]);
    expect(s.calls.submit).toBe(2);
  }, 30_000);

  test("media.svgVerdict's ensure and asset.probe's check complete while a look is parked", async () => {
    const s = fakeLooks();
    const { paths, fps } = await svgs(3, "parked");
    const look = s.checks.ensure(fps[0] as string, paths[0] as string);
    await until(() => s.jobs.length > 0);
    // The svgVerdict's bytes (ensure given their BLAKE3) and a probe's stage: their own jobs, now.
    const verdict = s.checks.ensure(fps[1] as string, paths[1] as string, await stagedBlake3(paths[1] as string));
    await until(() => s.jobs.length > 1);
    s.pass(s.jobs[1] as FakeJob, svgPass((s.jobs[1] as FakeJob).params));
    expect(await verdict).toMatchObject({ kind: "verdict", verdict: { ok: true } });
    const stage = s.checks.stagePath() as string;
    await (await import("@finisher/fin-node")).probe(paths[2] as string, stage);
    const probed = Effect.runPromise(s.checks.check(fps[2] as string, stage));
    await until(() => s.jobs.length > 2);
    s.pass(s.jobs[2] as FakeJob, svgPass((s.jobs[2] as FakeJob).params));
    expect((await probed).blake3).toBe(await stagedBlake3(paths[2] as string));
    // The look is still parked on its job.
    expect(s.jobs[0]?.state).toBe("queued");
    s.pass(s.jobs[0] as FakeJob, svgPass((s.jobs[0] as FakeJob).params));
    expect((await look).kind).toBe("verdict");
  }, 30_000);

  test("a look's stage and font files stay held past its wait until the job ends", async () => {
    const s = fakeLooks({ waitMs: 50 });
    const path = write(svg('<text font-family="Test Sans">held</text>'));
    const fp = await fingerprintOf(path);
    const blake3 = await stagedBlake3(path);
    // The faceless pass first: a faced look checks the bytes it names.
    const plain = s.checks.ensure(fp, path);
    await until(() => s.jobs.length > 0);
    s.pass(s.jobs[0] as FakeJob, svgPass((s.jobs[0] as FakeJob).params));
    await plain;
    const sha256 = "c".repeat(64);
    const faced = s.checks.ensure(fp, path, undefined, [{ sha256, face: 0, path: "/fonts/held.ttf" }]);
    await until(() => s.jobs.length > 1);
    await sleep(400);
    expect([s.checks.staged(blake3) !== undefined, s.checks.font(sha256), s.stageFiles()]).toEqual([true, "/fonts/held.ttf", 1]);
    s.pass(s.jobs[1] as FakeJob, svgPass((s.jobs[1] as FakeJob).params));
    expect(await faced).toMatchObject({ kind: "verdict", verdict: { ok: true } });
    expect([s.checks.staged(blake3), s.checks.font(sha256), s.stageFiles()]).toEqual([undefined, undefined, 0]);
  }, 30_000);

  test("one queue per server: a template look and an SVG look run one after the other", async () => {
    const looks = makeLookCheckQueue();
    const s = fakeLooks({ looks });
    const templates = makeTemplateChecks({ serverData: s.serverData, engine: () => s.engine, waitMs: 100, looks });
    const lottie = join(work, `t${n++}.lottie`);
    writeDotLottie(lottie, lottieTemplate("shared-queue"));
    const template = templates.ensure(await fingerprintOf(lottie), lottie);
    await until(() => s.jobs.length > 0);
    const { paths, fps } = await svgs(1, "after-template");
    const look = s.checks.ensure(fps[0] as string, paths[0] as string);
    await sleep(300);
    expect(s.jobs).toHaveLength(1);
    // The template's input is the template checks' (not the fake's `staged`): ended by hand.
    const head = s.jobs[0] as FakeJob;
    head.end({ id: head.id, state: "succeeded", result: templatePass(head.params) } as unknown as JobView);
    await template;
    expect(await templates.passing(await fingerprintOf(lottie))).toBeDefined();
    await until(() => s.jobs.length > 1);
    s.pass(s.jobs[1] as FakeJob, svgPass((s.jobs[1] as FakeJob).params));
    expect((await look).kind).toBe("verdict");
  }, 30_000);
});
