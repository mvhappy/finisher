// The `media.render` kind (6E plan Task 13; Decisions 1, 12, 15–19): its shape, its reads, the
// commit of the worker's `out/export.mp4` to the destination (rename, copy, no replace, the cap,
// the host's demux check, the mode, idempotent reruns, a cancellable copy, a full disk, the
// temporaries record), `PostRender` once per job, the 5C change (`hookTimeoutS` as a function of
// the params, read by every hook), and whole jobs through a real `fin-workers media` (lavapipe with
// `FIN_GPU=software` on Linux, the OS adapter elsewhere; without one the worker tests skip unless
// `FIN_REQUIRE_GPU=1`): a retry after a crash, cancel, a server stop, pause, dedupe.
import { chmodSync, copyFileSync, existsSync, linkSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, truncateSync, writeFileSync } from "node:fs";
import { hostname, tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import type { FinError, JobView } from "@finisher/contracts";
import { type ExportReport, type FormatTemplate, type RenderParams, type RenderResult, SCHEMA_VERSION } from "@finisher/core-types";
import { CommitCancel, commitJobOutput, Engine, exportCommitBound, exportFileMatches, probe, renderFactsDigest, testHooks, validateJobParams } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { ORIGINAL_FS } from "../src/media/original-fs.ts";
import { finError, toFinError } from "../src/errors.ts";
import { DEFAULT_HOOK_TIMEOUT_S, hookTimeoutOf, runHook } from "../src/jobs/hooks.ts";
import { type KindSpec, makeKindRegistry } from "../src/jobs/kinds.ts";
import { registerMediaFamily } from "../src/jobs/kinds/media.look.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { COMMIT_BASE_S, COMMIT_FLOOR_BYTES_PER_S, commitError, MEDIA_RENDER, mediaRenderKind, RENDER_STALL_S, RENDER_TIMEOUT_S, renderDedupe, renderHookTimeoutS, type RenderKindDeps } from "../src/jobs/kinds/media.render.ts";
import type { RunnerEnv } from "../src/jobs/runner.ts";
import { BATCH_MEMORY, BATCH_MEMORY_LARGE } from "../src/media/memory.ts";
import { EXPORTS_RECORD, exportRecordSettler, MAX_EXPORT_RECORDS, readExportRecord, recordExport, settleExports } from "../src/media/destination.ts";
import { sweepExportTemporaries } from "../src/media/export-sweep.ts";
import { exportPreflightOf } from "../src/media/preflight.ts";
import { RenderHooks } from "../src/media/render-hooks.ts";
import type { ProjectRegistryShape } from "../src/projects.ts";
import { closeTestEngines, hostOf, OWNER, procOf, run, testClock, testEngine, type TestEngine, until, waitThroughBackoff } from "./support/jobs.ts";
import { makeAv1Fixture, testRoots } from "./support/media.ts";
import type { Roots } from "../src/media/roots.ts";
import { inputReadsOf } from "../src/jobs/materialiser.ts";
import { packTemplate } from "./support/pack-templates.ts";

const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";
const hooks = testHooks;
if (hooks === undefined) throw new Error("media-render-kind needs the test-hooks binding (pnpm --filter @finisher/fin-node build:test)");

let work: string;
let clip: string;
let longClip: string;
const engines: Engine[] = [];

beforeAll(() => {
  if (process.platform === "linux") process.env.FIN_GPU ??= "software";
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-render-kind-")));
  clip = join(work, "clip.mp4");
  longClip = join(work, "long.mp4");
  makeAv1Fixture(clip, 15);
  makeAv1Fixture(longClip, 240);
}, 600_000);

afterEach(async () => {
  hooks.commitThrottle(0);
  hooks.commitFail(0);
  hooks.commitNoLinks(false);
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

const av1Web = (): FormatTemplate => {
  const t = packTemplate("av1-web");
  if (t === null) throw new Error("av1-web is in the formats pack");
  return t;
};

interface Project {
  readonly engine: Engine;
  readonly dir: string;
  readonly id: string;
  /** The project folder and the linked folder that holds its clip (arch D40). */
  readonly roots: Roots;
}

/** The linked folder the clip of `project` is named below (it lies outside the project). */
const MEDIA_FOLDER = "01jf000000000000000000med1";

/** A project whose 160×90 timeline `tl1` at 30 fps holds `media` (`seconds` long) on its one video track. */
async function project(serverData: string, media: string, seconds: string): Promise<Project> {
  const dir = join(realpathSync(mkdtempSync(join(work, "proj-"))), "p");
  mkdirSync(dir);
  const engine = await Engine.create(serverData, dir, "Render", "30");
  engines.push(engine);
  const fingerprint = (JSON.parse(await probe(media)) as { fingerprint: string }).fingerprint;
  const video = { width: 160, height: 90, rate: "30" };
  await engine.commit(
    tx("t1", 0, [
      { op: "timeline.set", timeline: "tl1", path: "resolution", value: [160, 90] },
      { op: "asset.add", id: "$a1", location: { root: { kind: "folder", id: MEDIA_FOLDER }, path: basename(media) }, duration: seconds, video, fingerprint },
      { op: "clip.insert", id: "$c1", track: "t1", at: "0", asset: "$a1", sourceIn: "0", duration: seconds },
    ]),
  );
  const roots = testRoots(dir, { [MEDIA_FOLDER]: dirname(media) });
  await engine.setRoots(JSON.stringify(roots));
  return { engine, dir, id: engine.projectId, roots };
}

function projectsOf(...ps: Project[]): Pick<ProjectRegistryShape, "onBranch" | "dirOf"> {
  const of = (id: string) => ps.find((p) => p.id === id);
  return {
    onBranch: <A>(projectId: string, branch: string, f: (engine: Engine, branch: string, roots: string) => Promise<string>) => {
      const p = of(projectId);
      return p === undefined
        ? Effect.fail(toFinError(new Error("unknown project")))
        : Effect.tryPromise({ try: async () => JSON.parse(await f(p.engine, branch, JSON.stringify(p.roots))) as A, catch: toFinError });
    },
    dirOf: (projectId) => of(projectId)?.dir,
  };
}

/** The params `fin render` sends after a passing preflight of `[from, to)` (Task 14's path). */
async function paramsFor(serverData: string, p: Project, over: Partial<RenderParams> = {}, range: { from?: string; to?: string } = {}): Promise<RenderParams> {
  const template = over.template ?? av1Web();
  const pf = await Effect.runPromise(
    exportPreflightOf(
      { serverData, projects: projectsOf(p) },
      { projectId: p.id, branch: "main", timeline: "tl1", from: range.from, to: range.to, template, purpose: over.purpose ?? "export", out: over.out ?? undefined, overwrite: over.overwrite },
    ),
  );
  expect(pf.report.refusals).toEqual([]);
  const r = pf.facts.render;
  return {
    projectId: p.id,
    branch: "main",
    rev: r.rev,
    factsDigest: renderFactsDigest(r),
    timeline: "tl1",
    from: r.range.from,
    to: r.range.to,
    resolution: { width: r.resolution.width, height: r.resolution.height },
    template,
    purpose: "export",
    outName: "export.mp4",
    ...over,
  };
}

/** Skips a rendering test where there is no GPU (unless required). */
function noGpu(v: JobView): boolean {
  if (v.state === "failed" && v.error?.code === "GPU_UNAVAILABLE" && !GPU_REQUIRED) {
    console.warn("media.render: no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
    return true;
  }
  return false;
}

/** Observed `PostRender` calls. */
function observedHooks(): { readonly hooks: RenderHooks; readonly calls: Array<{ event: string; at: unknown; payload: Record<string, unknown> }> } {
  const calls: Array<{ event: string; at: unknown; payload: Record<string, unknown> }> = [];
  const h = new RenderHooks();
  h.bind({ observe: (event, at, payload) => void calls.push({ event, at, payload: payload as Record<string, unknown> }) });
  return { hooks: h, calls };
}

interface Rig {
  readonly serverData: string;
  readonly p: Project;
  readonly t: TestEngine;
  readonly observed: ReturnType<typeof observedHooks>;
}

async function rig(media = clip, seconds = "1/2", engineOpts: Parameters<typeof testEngine>[0] = {}, kind: Partial<RenderKindDeps> = {}): Promise<Rig> {
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  const p = await project(serverData, media, seconds);
  const observed = observedHooks();
  const t = await testEngine({
    serverData,
    ...engineOpts,
    register: (r) => {
      registerMediaFamily(r);
      r.registerKind(mediaRenderKind({ serverData, projects: projectsOf(p), hooks: observed.hooks, ...kind }));
    },
  });
  return { serverData, p, t, observed };
}

// ---- One real export, the fixture of the commit tests ----

interface Fixture {
  readonly file: string;
  readonly report: ExportReport;
  readonly sizeCap: number;
  readonly reads: ReadonlyArray<string>;
  readonly serverData: string;
  readonly p: Project;
  readonly params: RenderParams;
}

let fixture: Fixture | undefined;

/** A real `media.render` of 0.5 s (15 frames at 160×90): its file, report and prepare's extra (once per run). */
async function realExport(): Promise<Fixture | undefined> {
  if (fixture !== undefined) return fixture;
  const r = await rig();
  const params = await paramsFor(r.serverData, r.p);
  const v = await r.t.runJob(MEDIA_RENDER, params, { project: r.p.id });
  if (noGpu(v)) return undefined;
  expect(v.error).toBeUndefined();
  expect(v.state).toBe("succeeded");
  const report = (v.result as RenderResult).report;
  expect(report.file).toEqual({ external: false, path: "workspace/shared/exports/tl1-av1-web.mp4" });
  const at = join(r.p.dir, "workspace", "shared", "exports", "tl1-av1-web.mp4");
  const keep = join(work, `fixture-${Date.now()}.mp4`);
  copyFileSync(at, keep);
  const extra = r.t.jobs.row(v.id)?.extra as { sizeCap: number };
  // The grants the materialiser answered, which the engine keeps beside the extra (#327).
  fixture = { file: keep, report, sizeCap: extra.sizeCap, reads: inputReadsOf(extra), serverData: r.serverData, p: r.p, params };
  return fixture;
}

// ---- The commit, driven through the kind's `onSucceeded` ----

let jobN = 0;

interface Staged {
  readonly id: string;
  readonly jobDir: string;
  readonly out: string;
}

/** A job directory under `serverData/jobs` whose `out/export.mp4` is `src` (0600, as the worker made it). */
function stage(serverData: string, src: string | undefined): Staged {
  const id = `01RENDER${String(++jobN).padStart(6, "0")}`;
  const jobDir = join(serverData, "jobs", id);
  mkdirSync(join(jobDir, "out"), { recursive: true });
  const out = join(jobDir, "out", "export.mp4");
  if (src !== undefined) {
    copyFileSync(src, out);
    chmodSync(out, 0o600);
  }
  return { id, jobDir, out };
}

type Kind = KindSpec<RenderParams, RenderResult>;

function ctxOf(s: Staged, params: RenderParams, report: ExportReport, sizeCap: number, rerun = false) {
  const job = { id: s.id, kind: MEDIA_RENDER, kindVersion: 1, state: "running", owner: OWNER, project: params.projectId, params, attempts: 1 } as unknown as JobView & { params: RenderParams };
  return { job, result: { report }, extra: { sizeCap, reads: [], planSamples: [], audioPlan: "", rev: params.rev }, rerun, items: new Map(), attempt: 1, open: () => Promise.reject(new Error("no files")) };
}

async function commit(kind: Kind, ctx: ReturnType<typeof ctxOf>): Promise<{ ok: true; value: RenderResult } | { ok: false; error: FinError }> {
  const exit = await Effect.runPromiseExit((kind.onSucceeded as NonNullable<Kind["onSucceeded"]>)(ctx as never));
  if (Exit.isSuccess(exit)) return { ok: true, value: exit.value as RenderResult };
  const reason = exit.cause.reasons.find((r) => r._tag === "Fail");
  if (reason === undefined || reason._tag !== "Fail") throw new Error(`a defect: ${String(exit.cause)}`);
  return { ok: false, error: reason.error };
}

const destOf = (f: Fixture, path = "workspace/shared/exports/tl1-av1-web.mp4"): string => join(f.p.dir, path);

/** A commit setup over the fixture's project: a fresh destination (`out` relative to the project). */
function commitRig(f: Fixture, kind: Partial<RenderKindDeps> = {}) {
  const observed = observedHooks();
  const k = mediaRenderKind({ serverData: f.serverData, projects: projectsOf(f.p), hooks: observed.hooks, ...kind }) as Kind;
  const out = `cuts/${++jobN}/final.mp4`;
  const params: RenderParams = { ...f.params, out };
  return { k, observed, params, dest: join(f.p.dir, out) };
}

const leftovers = (dir: string): string[] => (existsSync(dir) ? readdirSync(dir).filter((n) => n.includes(".fin-shm-")) : []);

const publicMode = (): number => {
  const probeFile = join(work, `mode-${++jobN}`);
  writeFileSync(probeFile, "");
  const m = statSync(probeFile).mode & 0o777;
  rmSync(probeFile);
  // Windows takes no mode: the file is as writable as any new one there (#489).
  return process.platform === "win32" ? m : 0o644 & m;
};

describe("the kind", () => {
  test("render_kind_registered_cold_normal", () => {
    const r = makeKindRegistry();
    const projects = { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined, onBranch: () => Effect.die("unused") } as never;
    registerMediaKinds(r, { serverData: "/sd", projects });
    const k = r.kind(MEDIA_RENDER) as Kind;
    expect(k).toMatchObject({
      kind: "media.render",
      version: 1,
      family: "media",
      warm: false,
      defaultPriority: "normal",
      qos: "normal",
      timeoutS: RENDER_TIMEOUT_S,
      stallS: RENDER_STALL_S,
      maxAttempts: 2,
      files: [
        { name: "in/snapshot.json", mode: "read" },
        { name: "in/manifest.json", mode: "read" },
        { name: "in/inputs.json", mode: "read" },
        { name: "in/inputs.local.json", mode: "read" },
        // The checks an export draws SVGs and templates with (6E Task 19, as a look's).
        { name: "in/svg-checks.json", mode: "read" },
        { name: "in/template-checks.json", mode: "read" },
        { name: "out/", mode: "write" },
      ],
    });
    expect(RENDER_TIMEOUT_S).toBe(12 * 3600);
    expect(RENDER_STALL_S).toBe(600);
    expect(k.resumable).toBeUndefined();
    expect(k.rpc).toBeUndefined();
    const p = { template: av1Web(), purpose: "export", from: "0", to: "10" } as unknown as RenderParams;
    // No hardware AV1 export encoder exists (SVT-AV1 is software): the cpu pool, beside the gpu.
    expect(typeof k.resources === "function" ? k.resources(p) : k.resources).toEqual(["gpu", "cpu"]);
    // Memory by the frame rendered (review 1): a fixed template's, else the timeline's resolution
    // the params carry; unknown, the larger rule. 1080 × 1920 is the smaller, 3840 × 2160 the larger.
    const memory = k.memory as (p: RenderParams) => unknown;
    expect(memory(p)).toEqual(BATCH_MEMORY_LARGE);
    expect(memory({ ...p, resolution: { width: 1920, height: 1080 } })).toEqual(BATCH_MEMORY);
    expect(memory({ ...p, resolution: { width: 3840, height: 2160 } })).toEqual(BATCH_MEMORY_LARGE);
    const fixed = (width: number, height: number) => ({ ...p, template: { ...p.template, video: { ...p.template.video, size: { fixed: { width, height } } } } });
    expect(memory(fixed(1080, 1920))).toEqual(BATCH_MEMORY);
    expect(memory(fixed(3840, 2160))).toEqual(BATCH_MEMORY_LARGE);
    // A fixed frame wins over the timeline's (the frame is the template's).
    expect(memory({ ...fixed(1080, 1920), resolution: { width: 3840, height: 2160 } })).toEqual(BATCH_MEMORY);
    // Not registered without the engine reads it needs.
    const bare = makeKindRegistry();
    registerMediaKinds(bare, { serverData: "/sd", projects: { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined } as never });
    expect(bare.kind(MEDIA_RENDER)).toBeUndefined();
  });

  test("render_dedupe_key_names_every_identity_field", () => {
    const p = { projectId: "p1", branch: "main", rev: 3, timeline: "tl1", from: "0", to: "5", template: av1Web(), purpose: "export", outName: "export.mp4", factsDigest: "0".repeat(64) } as RenderParams;
    const key = renderDedupe(p);
    expect(renderDedupe({ ...p })).toBe(key);
    for (const other of [{ rev: 4 }, { to: "6" }, { purpose: "qaRender" }, { out: "x.mp4" }, { overwrite: true }, { template: { ...p.template, version: 2 } }, { pack: { id: "@a/b", version: "1.0.0" } }, { branch: "b2" }, { timeline: "tl2" }]) {
      expect(renderDedupe({ ...p, ...other } as RenderParams), JSON.stringify(other)).not.toBe(key);
    }
    // The digest is not identity: the same export of the same rev coalesces.
    expect(renderDedupe({ ...p, factsDigest: "1".repeat(64) })).toBe(key);
  });

  test("render_params_validated_by_rust", () => {
    const p = { projectId: "p1", branch: "main", rev: 3, timeline: "tl1", from: "0", to: "5", template: av1Web(), purpose: "export", outName: "export.mp4", factsDigest: "0".repeat(64), out: "cuts/a.mp4", overwrite: true };
    expect(validateJobParams(MEDIA_RENDER, 1, p)).toMatchObject({ ok: true });
    // The plan samples and the audio plan are prepare's; a bad digest or an unknown field is refused.
    for (const bad of [{ planSamples: [{ at: "0", blake3: "0".repeat(64) }] }, { audioPlan: "0".repeat(64) }, { factsDigest: "x" }, { surprise: 1 }, { out: "" }]) {
      expect(validateJobParams(MEDIA_RENDER, 1, { ...p, ...bad }), JSON.stringify(bad)).toMatchObject({ ok: false });
    }
  });
});

describe("hookTimeoutS as a function of the params (5C, Coordination)", () => {
  test("hook_timeout_orfn_existing_kinds_unchanged", async () => {
    // Every registered kind with a number keeps it; none answers less than the default by accident.
    const r = makeKindRegistry();
    registerMediaKinds(r, { serverData: "/sd", projects: { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined, onBranch: () => Effect.die("unused") } as never });
    for (const k of r.kinds()) {
      if (typeof k.hookTimeoutS === "function") continue;
      expect(hookTimeoutOf(k, {}, "onSucceeded"), k.kind).toBe(k.hookTimeoutS ?? DEFAULT_HOOK_TIMEOUT_S);
    }
    expect(hookTimeoutOf({}, {}, "onSucceeded")).toBe(DEFAULT_HOOK_TIMEOUT_S);
    expect(hookTimeoutOf({ hookTimeoutS: 7 }, {}, "onSucceeded")).toBe(7);
    expect(hookTimeoutOf({ hookTimeoutS: (p: unknown) => (p as { s: number }).s }, { s: 9 }, "onSucceeded")).toBe(9);
    // A function that throws or answers nonsense gives the default.
    expect(hookTimeoutOf({ hookTimeoutS: () => Number.NaN }, {}, "onSucceeded")).toBe(DEFAULT_HOOK_TIMEOUT_S);
    expect(hookTimeoutOf({ hookTimeoutS: () => -1 }, {}, "onSucceeded")).toBe(DEFAULT_HOOK_TIMEOUT_S);
    expect(
      hookTimeoutOf(
        {
          hookTimeoutS: () => {
            throw new Error("x");
          },
        },
        {},
        "onSucceeded",
      ),
    ).toBe(DEFAULT_HOOK_TIMEOUT_S);
    // Through the engine: `prepare` and `onSucceeded` each run under the value the params give,
    // for a kind with a number and one with a function.
    const sleepy = Effect.sleep("2 seconds");
    const healthyLate = () => sleepy.pipe(Effect.as(true));
    for (const hookTimeoutS of [0.3, (p: object | null) => (p === null ? 60 : 0.3)]) {
      const t = await testEngine({
        testKinds: {
          overrides: {
            "test.files": { prepare: () => sleepy, hookTimeoutS: hookTimeoutS as never },
            "test.echo": { onSucceeded: () => sleepy, hookTimeoutS: hookTimeoutS as never },
            "test.crash": { resourceHealthy: healthyLate, hookTimeoutS: hookTimeoutS as never },
          },
        },
      });
      const prepared = await t.runJob("test.files", {});
      expect(prepared, "prepare").toMatchObject({ state: "failed", error: { code: "JOB_TIMEOUT", details: { hook: "prepare", timeoutS: 0.3 } } });
      const succeeded = await t.runJob("test.echo", { value: 1 });
      expect(succeeded, "onSucceeded").toMatchObject({ state: "failed", error: { code: "JOB_TIMEOUT", details: { hook: "onSucceeded", timeoutS: 0.3 } } });
      // `resourceHealthy` past its bound counts as unhealthy: nothing is poisoned on a doubt.
      const crashed = await t.runJob("test.crash", { items: ["a", "b"], poison: ["b"], how: "abort" }, { maxAttempts: 1 });
      expect(crashed, "resourceHealthy").toMatchObject({ state: "failed", error: { code: "WORKER_CRASHED", details: { resourceHealthy: false } } });
      await t.close();
    }
  }, 60_000);

  test("render_commit_large_copy_within_hook_timeout", () => {
    // An export whose cap passes 3 GiB (av1-web at its 16 Mb/s ceiling for 1100 s): its bound
    // gives a copy at the 10 MB/s floor (a Wi-Fi share) the time it takes, which a fixed 60 s
    // would not.
    const p = { template: av1Web(), from: "0", to: "1100" } as unknown as RenderParams;
    const timeout = renderHookTimeoutS(p);
    const threeGiB = 3 * 1024 ** 3;
    expect(exportCommitBound(p.template, p.from, p.to)).toBeGreaterThan(threeGiB);
    expect(timeout).toBeGreaterThan(COMMIT_BASE_S + threeGiB / COMMIT_FLOOR_BYTES_PER_S);
    expect(threeGiB / COMMIT_FLOOR_BYTES_PER_S).toBeGreaterThan(DEFAULT_HOOK_TIMEOUT_S);
    expect(timeout).toBeGreaterThan(threeGiB / 60e6);
    // A short export keeps about the default; nothing passes the job's own 12 h.
    expect(renderHookTimeoutS({ ...p, to: "1" })).toBeLessThan(COMMIT_BASE_S + 30);
    expect(renderHookTimeoutS({ ...p, to: String(10 * 24 * 3600) })).toBe(RENDER_TIMEOUT_S);
  });

  test("render_hook_bound_counts_the_rate_below_one_fps (Task 13 delayed review)", () => {
    // One frame of 100 s for [0, 1) at 1/100 fps: the file lasts 100 s, not the 2 s a 1 fps
    // count gives. With the params' rate the bound covers it; at 30 fps the rate changes little.
    const slow = { template: av1Web(), from: "0", to: "1", rate: "1/100" } as unknown as RenderParams;
    const perSecond = (16_000_000 + av1Web().audio.bitrate) / 8;
    expect(exportCommitBound(slow.template, slow.from, slow.to, slow.rate)).toBeGreaterThanOrEqual(Math.ceil(perSecond * 100 * 1.5));
    expect(exportCommitBound(slow.template, slow.from, slow.to)).toBeLessThan(perSecond * 100 * 1.5);
    expect(renderHookTimeoutS(slow)).toBeGreaterThan(renderHookTimeoutS({ ...slow, rate: undefined } as unknown as RenderParams));
    for (const [rate, to] of [["1/7", "3"], ["1001/30000", "7"], ["30000/1001", "7"], ["30", "25"]] as const) {
      const frames = Math.ceil(Number(to) * (Number(rate.split("/")[0]) / Number(rate.split("/")[1] ?? 1)));
      const seconds = frames / (Number(rate.split("/")[0]) / Number(rate.split("/")[1] ?? 1));
      expect(exportCommitBound(av1Web(), "0", to, rate), rate).toBeGreaterThanOrEqual(Math.floor(perSecond * seconds * 1.5));
    }
  });

  test("audio_phase_survives_short_stall", async () => {
    // The stall timer resets on progress only (fin-jobhost); a render reports progress from every
    // phase, the audio ones too (Task 9's cadence), so a short `stallS` holds while it does.
    const t = await testEngine({ testKinds: { overrides: { "test.sleep": { stallS: 2 }, "test.stall": { stallS: 2 } } } });
    const reporting = await t.runJob("test.sleep", { ms: 6000, progressEveryMs: 250 }, { maxAttempts: 1 });
    expect(reporting.state).toBe("succeeded");
    const silent = await t.runJob("test.stall", {}, { maxAttempts: 1 });
    expect(silent).toMatchObject({ state: "failed", error: { code: "JOB_STALLED" } });
  }, 60_000);
});

describe("a real export (fin-workers media)", () => {
  test("render_reads_are_originals_and_fonts", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    // The original, resolved; never a cache entry, never the destination or anything in server data.
    expect(f.reads).toContain(realpathSync(clip));
    for (const read of f.reads) {
      expect(read.startsWith(join(f.serverData, "cache")), read).toBe(false);
      expect(read.startsWith(f.serverData) && !read.startsWith(join(f.serverData, "fonts")), read).toBe(false);
      expect(read.startsWith(join(f.p.dir, "workspace")), read).toBe(false);
      expect(read === realpathSync(clip) || read.startsWith(join(f.serverData, "fonts")), read).toBe(true);
    }
    // The report: the encoded frame, the frames, and the committed file's Decision 17 form.
    expect(f.report).toMatchObject({ frames: 15, size: { width: 160, height: 90 }, purpose: "export" });
    expect(statSync(f.file).size).toBe(f.report.bytes);
  });

  test("render_failed_or_cancelled_leaves_no_file", { timeout: 600_000 }, async () => {
    const r = await rig(longClip, "8");
    const dest = join(r.p.dir, "workspace", "shared", "exports", "tl1-av1-web.mp4");
    // Facts that moved since the preflight: prepare refuses, nothing is committed.
    const params = await paramsFor(r.serverData, r.p);
    const moved = await r.t.runJob(MEDIA_RENDER, { ...params, factsDigest: "0".repeat(64) }, { project: r.p.id });
    expect(moved).toMatchObject({ state: "failed", error: { code: "PLAN_MISMATCH" } });
    expect(existsSync(dest)).toBe(false);
    // Cancelled while it renders.
    const v = await r.t.submit(MEDIA_RENDER, params, { project: r.p.id });
    await until(() => r.t.events.some((e) => e.type === "progress" && e.job.id === v.id) || r.t.jobs.get(v.id)?.finishedAt !== undefined, 300_000);
    const early = r.t.jobs.get(v.id);
    if (early?.finishedAt !== undefined && noGpu(early)) return;
    await run(r.t.engine.cancel(v.id));
    const done = await r.t.wait(v.id, 60_000);
    expect(done.state).toBe("cancelled");
    expect(existsSync(dest)).toBe(false);
    expect(leftovers(dirname(dest))).toEqual([]);
    expect(r.observed.calls).toEqual([]);
  });

  test("render_retry_restarts_from_zero", { timeout: 600_000 }, async () => {
    const clock = await testClock();
    try {
      const r = await rig(longClip, "8", { clock: clock.clock });
      const params = await paramsFor(r.serverData, r.p);
      const v = await r.t.submit(MEDIA_RENDER, params, { project: r.p.id });
      // A crash mid-render (the export's file begun): the second attempt starts again in an
      // emptied `out/` (5C) from frame 0. Progress comes before the GPU is asked for, so a host
      // without an adapter ends the job (`GPU_UNAVAILABLE`) before the file appears (#7).
      const out = join(r.serverData, "jobs", v.id, "out");
      await until(() => (existsSync(out) && readdirSync(out).includes("export.mp4")) || r.t.jobs.get(v.id)?.finishedAt !== undefined, 300_000).catch((e: Error) => {
        throw new Error(`${e.message}: the job is ${JSON.stringify(r.t.jobs.get(v.id))}`);
      });
      const begun = r.t.jobs.get(v.id);
      if (begun?.finishedAt !== undefined && noGpu(begun)) return;
      expect(begun?.error).toBeUndefined();
      expect(begun?.finishedAt).toBeUndefined();
      // The worker is writing the file: its process is up now (looked up only here, so a slow
      // spawn on a loaded host does not use up `procOf`'s wait first).
      const proc = await procOf(r.t, v.id);
      hostOf(r.t.engine).killProcForTest?.(proc);
      const done = await waitThroughBackoff(r.t, clock, v.id, [], 600_000);
      expect(done.error).toBeUndefined();
      expect(done).toMatchObject({ state: "succeeded", attempts: 2 });
      expect((done.result as RenderResult).report.frames).toBe(240);
      expect(r.observed.calls.length).toBe(1);
    } finally {
      await clock.close();
    }
  });

  test("render_dedupe_coalesces_identical", { timeout: 600_000 }, async () => {
    const r = await rig(longClip, "8");
    const params = await paramsFor(r.serverData, r.p);
    const a = await r.t.submit(MEDIA_RENDER, params, { project: r.p.id });
    const b = await r.t.submit(MEDIA_RENDER, { ...params }, { project: r.p.id });
    expect(b.id).toBe(a.id);
    const c = await r.t.submit(MEDIA_RENDER, { ...params, out: "elsewhere.mp4" }, { project: r.p.id });
    expect(c.id).not.toBe(a.id);
    await run(r.t.engine.cancel(a.id));
    await run(r.t.engine.cancel(c.id));
  });

  test("render_pause_running_finishes", { timeout: 600_000 }, async () => {
    const r = await rig(longClip, "8");
    const running = await r.t.submit(MEDIA_RENDER, await paramsFor(r.serverData, r.p), { project: r.p.id });
    // One gpu slot: a second export waits in the queue.
    const queued = await r.t.submit(MEDIA_RENDER, await paramsFor(r.serverData, r.p, { out: "second.mp4" }), { project: r.p.id });
    await until(() => r.t.jobs.get(running.id)?.state === "running");
    await run(r.t.engine.pause({ job: queued.id }));
    await run(r.t.engine.pause({ job: running.id }));
    expect(r.t.jobs.get(queued.id)?.state).toBe("paused");
    const done = await r.t.wait(running.id, 600_000);
    if (noGpu(done)) return;
    expect(done.state).toBe("succeeded");
    expect(existsSync(join(r.p.dir, "workspace", "shared", "exports", "tl1-av1-web.mp4"))).toBe(true);
    expect(r.t.jobs.get(queued.id)?.state).toBe("paused");
    await run(r.t.engine.cancel(queued.id));
  });

  test("render_server_restart_interrupts_no_file", { timeout: 600_000 }, async () => {
    const r = await rig(longClip, "8", { keepData: true });
    const params = await paramsFor(r.serverData, r.p);
    const v = await r.t.submit(MEDIA_RENDER, params, { project: r.p.id });
    await until(() => r.t.events.some((e) => e.type === "progress" && e.job.id === v.id) || r.t.jobs.get(v.id)?.finishedAt !== undefined, 300_000);
    const early = r.t.jobs.get(v.id);
    if (early?.finishedAt !== undefined && noGpu(early)) return;
    // A copy a killed server left behind: recorded with a pid that is gone.
    const dest = join(r.p.dir, "workspace", "shared", "exports", "tl1-av1-web.mp4");
    mkdirSync(dirname(dest), { recursive: true });
    const deadPid = 2 ** 22 + 7;
    const temp = join(dirname(dest), `.tl1-av1-web.mp4.fin-shm-${deadPid}-0.tmp`);
    writeFileSync(temp, "partial");
    await recordExport(r.serverData, { job: "01EARLIER", path: dest, host: hostname(), pid: deadPid });
    await r.t.crash();
    // The next start: the sweep (`media/wiring.ts`) and the engine.
    const swept = sweepExportTemporaries(r.serverData);
    const second = await testEngine({
      serverData: r.serverData,
      register: (reg) => {
        registerMediaFamily(reg);
        reg.registerKind(mediaRenderKind({ serverData: r.serverData, projects: projectsOf(r.p), swept }));
      },
    });
    expect(second.jobs.get(v.id)).toMatchObject({ state: "interrupted", error: { code: "JOB_INTERRUPTED" } });
    expect(await swept).toEqual([temp]);
    expect(existsSync(dest)).toBe(false);
    expect(leftovers(dirname(dest))).toEqual([]);
  });

  test("render_commit_interrupted_by_a_stop_commits_on_restart (#863)", { timeout: 600_000 }, async () => {
    // The hook stops mid-copy: its temporary written beside the destination, then the server dies.
    let dest = "";
    let held = false;
    const devOf = async (path: string): Promise<bigint> => {
      if (path !== dirname(dest)) return 1n;
      mkdirSync(path, { recursive: true });
      writeFileSync(join(path, `.${basename(dest)}.fin-shm-${process.pid}-1.tmp`), "half a copy");
      held = true;
      return new Promise<bigint>(() => undefined);
    };
    const r = await rig(clip, "1/2", { keepData: true }, { devOf });
    dest = join(r.p.dir, "workspace", "shared", "exports", "tl1-av1-web.mp4");
    const v = await r.t.submit(MEDIA_RENDER, await paramsFor(r.serverData, r.p), { project: r.p.id });
    await until(() => held || r.t.jobs.get(v.id)?.finishedAt !== undefined, 300_000);
    const early = r.t.jobs.get(v.id);
    if (early?.finishedAt !== undefined && noGpu(early)) return;
    expect({ held, error: early?.error }).toEqual({ held: true, error: undefined });
    await r.t.crash();
    expect(existsSync(join(r.serverData, "jobs", v.id, "out", "export.mp4"))).toBe(true);
    expect(leftovers(dirname(dest))).toHaveLength(1);
    // The next start, before any client opened the project: the rerun opens it from the registry.
    const opened: string[] = [];
    const projects = projectsOf(r.p);
    const ensure = (id: string) => Effect.sync(() => void opened.push(id));
    const later = { onBranch: projects.onBranch, ensure, dirOf: (id: string) => (opened.includes(id) ? projects.dirOf(id) : undefined) };
    const observed = observedHooks();
    // The killed server's pid stands for a dead one.
    const swept = sweepExportTemporaries(r.serverData, () => false);
    const second = await testEngine({
      serverData: r.serverData,
      register: (reg) => {
        registerMediaFamily(reg);
        reg.registerKind(mediaRenderKind({ serverData: r.serverData, projects: later, hooks: observed.hooks, swept }));
      },
    });
    await until(() => second.jobs.get(v.id)?.finishedAt !== undefined, 120_000);
    const done = second.jobs.get(v.id);
    expect(done?.error).toBeUndefined();
    expect(done?.state).toBe("succeeded");
    expect(opened).toEqual([r.p.id]);
    const report = (done?.result as RenderResult).report;
    expect(statSync(dest).size).toBe(report.bytes);
    expect(await exportFileMatches(dest, report.bytes, report.blake3)).toBe(true);
    expect(leftovers(dirname(dest))).toEqual([]);
    // The job's directory goes once it ended (5C), its `out/` committed, not lost.
    await until(() => !existsSync(join(r.serverData, "jobs", v.id)), 30_000);
    expect(observed.calls.map((x) => x.event)).toEqual(["PostRender"]);
  });
});

describe("the commit (onSucceeded)", () => {
  test("render_commit_rename_same_device", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const c = commitRig(f);
    const s = stage(f.serverData, f.file);
    const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap));
    expect(out).toMatchObject({ ok: true });
    const answer = (out as { value: RenderResult }).value;
    expect(answer.report.file).toEqual({ external: false, path: c.params.out });
    expect({ ...answer.report, file: f.report.file }).toEqual(f.report);
    expect(readFileSync(c.dest).equals(readFileSync(f.file))).toBe(true);
    expect(existsSync(s.out)).toBe(false);
    expect(leftovers(dirname(c.dest))).toEqual([]);
    // render_commit_mode_0644: not the worker's 0600.
    expect(statSync(c.dest).mode & 0o777).toBe(publicMode());
    // Recorded for the sweep (with the pinned root and its identity), with PostRender set.
    const pSt = statSync(f.p.dir, { bigint: true });
    expect((await readExportRecord(f.serverData)).find((e) => e.job === s.id)).toEqual({ job: s.id, path: c.dest, root: f.p.dir, rootId: `${pSt.dev}:${pSt.ino}`, host: hostname(), pid: process.pid, postRender: true });
    expect(c.observed.calls).toHaveLength(1);
  });

  test("render_commit_copy_cross_device", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    let n = 0n;
    const c = commitRig(f, { devOf: async () => ++n });
    const s = stage(f.serverData, f.file);
    const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap));
    expect(out).toMatchObject({ ok: true });
    expect(readFileSync(c.dest).equals(readFileSync(f.file))).toBe(true);
    // The copy is a new inode (no link to the job's file), synced and renamed: no temporary.
    expect(lstatSync(c.dest).nlink).toBe(1);
    expect(existsSync(s.out)).toBe(false);
    expect(leftovers(dirname(c.dest))).toEqual([]);
    expect(statSync(c.dest).mode & 0o777).toBe(publicMode());
  });

  test("render_commit_refuses_link_or_oversize", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    if (process.platform !== "win32") {
      const c = commitRig(f);
      const s = stage(f.serverData, undefined);
      symlinkSync(f.file, s.out);
      const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap));
      expect(out).toMatchObject({ ok: false, error: { code: "SHM_REFUSED", details: { reason: "link", file: "out/export.mp4" } } });
      expect(existsSync(c.dest)).toBe(false);
    }
    const c = commitRig(f);
    const s = stage(f.serverData, f.file);
    const out = await commit(c.k, ctxOf(s, c.params, f.report, f.report.bytes - 1));
    expect(out).toMatchObject({ ok: false, error: { code: "SHM_REFUSED", details: { reason: "overCap" } } });
    expect(existsSync(c.dest)).toBe(false);
  });

  test("render_report_mismatch_fails", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    for (const [what, report] of [
      ["frames", { ...f.report, frames: f.report.frames + 1 }],
      ["size", { ...f.report, size: { width: 320, height: 180 } }],
      ["samples", { ...f.report, verify: { ...f.report.verify, samples: f.report.verify.samples + 1 } }],
      ["bytes", { ...f.report, bytes: f.report.bytes + 1 }],
    ] as const) {
      const c = commitRig(f);
      const s = stage(f.serverData, f.file);
      const out = await commit(c.k, ctxOf(s, c.params, report, f.sizeCap));
      expect(out, what).toMatchObject({ ok: false, error: { code: "PLAN_MISMATCH", details: { reason: "exportReport", what } } });
      expect(existsSync(c.dest), what).toBe(false);
      expect(c.observed.calls).toEqual([]);
    }
  });

  test("render_full_disk_typed", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    let n = 0n;
    const c = commitRig(f, { devOf: async () => ++n });
    const s = stage(f.serverData, f.file);
    hooks.commitFail(process.platform === "win32" ? 112 : 28);
    const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap));
    expect(out).toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "space", file: { external: false, path: c.params.out } } } });
    expect(existsSync(c.dest)).toBe(false);
    expect(leftovers(dirname(c.dest))).toEqual([]);
    expect(existsSync(s.out)).toBe(true);
  });

  test("render_commit_rerun_idempotent", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const c = commitRig(f);
    const s = stage(f.serverData, f.file);
    const first = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap));
    expect(first.ok).toBe(true);
    const before = statSync(c.dest);
    const again = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap, true));
    expect(again).toEqual(first);
    const after = statSync(c.dest);
    expect([after.ino, after.mtimeMs, after.size]).toEqual([before.ino, before.mtimeMs, before.size]);
    expect(c.observed.calls.map((x) => x.event)).toEqual(["PostRender"]);
  });

  test("a rerun whose project cannot be opened says the export was not committed (#863)", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const fix = "open the project at its folder, then render again";
    const cases: Array<[string, ReturnType<typeof Effect.fail<FinError>> | typeof Effect.void, Record<string, unknown>]> = [
      // Not in the index, or its folder now holds another project (the reason kept, never the folder).
      ["unknown", Effect.fail(finError("PROJECT_NOT_FOUND", "no project", { projectId: f.p.id })), { code: "PROJECT_NOT_FOUND", details: { projectId: f.p.id }, fix }],
      ["changed", Effect.fail(finError("PROJECT_NOT_FOUND", "replaced", { projectId: f.p.id, dir: f.p.dir, reason: "changed" })), { code: "PROJECT_NOT_FOUND", details: { projectId: f.p.id, reason: "changed" }, fix }],
      // Another failure of the open keeps its code, details and fix.
      ["busy", Effect.fail(finError("ENGINE_BUSY", "busy", { operation: "compact", sinceMs: 1 }, "try again")), { code: "ENGINE_BUSY", details: { operation: "compact", sinceMs: 1 }, fix: "try again" }],
      // Opened, and still no folder.
      ["no folder", Effect.void, { code: "PROJECT_NOT_FOUND", details: { projectId: f.p.id }, fix }],
    ];
    for (const [name, opened, expected] of cases) {
      const c = commitRig(f, { projects: { onBranch: projectsOf(f.p).onBranch, dirOf: () => undefined, ensure: () => opened } });
      const s = stage(f.serverData, f.file);
      const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap, true));
      expect(out, name).toMatchObject({ ok: false, error: expected });
      const error = (out as { error: FinError }).error;
      expect(error.message, name).toContain("the export was not committed");
      expect(error.details, name).not.toHaveProperty("dir");
      expect(existsSync(c.dest), name).toBe(false);
    }
  });

  test("render_commit_crash_between_rename_and_unlink", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const c = commitRig(f);
    // The destination committed and `out/export.mp4` still there (copy_across's window).
    mkdirSync(dirname(c.dest), { recursive: true });
    copyFileSync(f.file, c.dest);
    const before = statSync(c.dest);
    const s = stage(f.serverData, f.file);
    const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap, true));
    expect(out).toMatchObject({ ok: true, value: { report: { file: { external: false, path: c.params.out } } } });
    expect(existsSync(s.out)).toBe(false);
    expect(statSync(c.dest).ino).toBe(before.ino);
    expect(leftovers(dirname(c.dest))).toEqual([]);
  });

  test("render_commit_no_replace_race", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    // Something there before the commit: refused, the stranger's file kept.
    {
      const c = commitRig(f);
      mkdirSync(dirname(c.dest), { recursive: true });
      writeFileSync(c.dest, "a stranger's file");
      const s = stage(f.serverData, f.file);
      const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap));
      expect(out).toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "exists" } } });
      expect(readFileSync(c.dest, "utf8")).toBe("a stranger's file");
    }
    // A file that appears after the kind's own look and before the rename (here: while it asks
    // for the devices): the rename's own refusal, atomic, on both paths.
    for (const cross of [false, true]) {
      let dest = "";
      let n = 0n;
      const c = commitRig(f, {
        devOf: async (path) => {
          if (path === dirname(dest) && !existsSync(dest)) {
            mkdirSync(dirname(dest), { recursive: true });
            writeFileSync(dest, "late stranger");
          }
          return cross ? ++n : 1n;
        },
      });
      dest = c.dest;
      const s = stage(f.serverData, f.file);
      const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap));
      expect(out, `cross ${cross}`).toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "exists" } } });
      expect(readFileSync(c.dest, "utf8")).toBe("late stranger");
      expect(leftovers(dirname(c.dest))).toEqual([]);
      expect(c.observed.calls).toEqual([]);
    }
    // With overwrite, the file there is replaced; on Windows it is refused until plan 6E Batch G (#1057 ruling).
    const c = commitRig(f);
    mkdirSync(dirname(c.dest), { recursive: true });
    writeFileSync(c.dest, "old");
    const s = stage(f.serverData, f.file);
    const out = await commit(c.k, ctxOf(s, { ...c.params, overwrite: true }, f.report, f.sizeCap));
    if (process.platform === "win32") {
      expect(out).toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", message: "an export does not replace a file on Windows yet", details: { reason: "exists" } } });
      expect(readFileSync(c.dest, "utf8")).toBe("old");
      expect(existsSync(s.out)).toBe(true);
    } else {
      expect(out.ok).toBe(true);
      expect(readFileSync(c.dest).equals(readFileSync(f.file))).toBe(true);
    }
  });

  test.skipIf(process.platform === "win32")("render_commit_confined_refuses_outside_the_project (review B1)", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const outside = realpathSync(mkdtempSync(join(work, "outside-")));
    const refused = async (params: RenderParams, what: string) => {
      const c = commitRig(f);
      const s = stage(f.serverData, f.file);
      const out = await commit(c.k, ctxOf(s, params, f.report, f.sizeCap));
      expect(out, what).toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "protected" } } });
      expect(readdirSync(outside), what).toEqual([]);
      expect(existsSync(s.out), what).toBe(true);
      expect(c.observed.calls, what).toEqual([]);
    };
    // A folder that was real at the preflight, swapped for a link out before the commit.
    const c = commitRig(f);
    const folder = dirname(c.dest);
    mkdirSync(folder, { recursive: true });
    rmSync(folder, { recursive: true });
    symlinkSync(outside, folder);
    await refused({ ...c.params, confine: "project" }, "swapped out folder");
    // An absolute `out` outside the project (a library root, say).
    await refused({ ...f.params, out: join(outside, "x.mp4"), confine: "project" }, "library-root out");
    // The default destination's folder made a link out (QA renders' folder, so the other tests' exports stay put).
    const qa = join(f.p.dir, "workspace", "shared", "qa");
    mkdirSync(dirname(qa), { recursive: true });
    symlinkSync(outside, qa);
    try {
      await refused({ ...f.params, purpose: "qaRender", confine: "project" }, "linked default folder");
    } finally {
      rmSync(qa);
    }
    // A folder dangling out of the project (its target missing: the writer would make it).
    const missing = join(outside, "missing");
    const dangling = commitRig(f);
    mkdirSync(dirname(dirname(dangling.dest)), { recursive: true });
    symlinkSync(missing, dirname(dangling.dest));
    await refused({ ...dangling.params, confine: "project" }, "dangling out folder");
    const qaDangling = join(f.p.dir, "workspace", "shared", "qa");
    symlinkSync(missing, qaDangling);
    try {
      await refused({ ...f.params, purpose: "qaRender", confine: "project" }, "dangling default folder");
    } finally {
      rmSync(qaDangling);
    }
    expect(existsSync(missing)).toBe(false);
    // A person's absolute --out outside the project still commits there (Decision 17).
    const person = commitRig(f);
    const s = stage(f.serverData, f.file);
    const out = await commit(person.k, ctxOf(s, { ...f.params, out: join(outside, "final.mp4") }, f.report, f.sizeCap));
    expect(out).toMatchObject({ ok: true, value: { report: { file: { external: true, name: "final.mp4" } } } });
    expect(readFileSync(join(outside, "final.mp4")).equals(readFileSync(f.file))).toBe(true);
  });

  test.skipIf(process.platform === "win32")("render_commit_confined_swap_after_validation_is_refused (review: handle-relative commit)", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const outside = realpathSync(mkdtempSync(join(work, "swap-out-")));
    for (const cross of [false, true]) {
      let n = 0n;
      let folder = "";
      // The folder is real when the kind checks it; it becomes a link out just before the move.
      const c = commitRig(f, {
        devOf: async (path) => {
          if (path === folder && !lstatSync(folder).isSymbolicLink()) {
            rmSync(folder, { recursive: true });
            symlinkSync(outside, folder);
          }
          return cross ? ++n : 1n;
        },
      });
      folder = dirname(c.dest);
      mkdirSync(folder, { recursive: true });
      const s = stage(f.serverData, f.file);
      const out = await commit(c.k, ctxOf(s, { ...c.params, confine: "project" }, f.report, f.sizeCap));
      expect(out, `cross ${cross}`).toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "protected" } } });
      expect(readdirSync(outside), `cross ${cross}`).toEqual([]);
      expect(existsSync(s.out), `cross ${cross}`).toBe(true);
      expect(c.observed.calls).toEqual([]);
    }
    // A confined commit into folders that do not exist yet makes them inside the project.
    const c = commitRig(f);
    const s = stage(f.serverData, f.file);
    const ok = await commit(c.k, ctxOf(s, { ...c.params, confine: "project" }, f.report, f.sizeCap));
    expect(ok).toMatchObject({ ok: true });
    expect(readFileSync(c.dest).equals(readFileSync(f.file))).toBe(true);
  });

  test.skipIf(process.platform === "win32")("render_commit_person_swap_after_checks_refused_in_project (#1057)", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const assetsDir = join(f.p.dir, "assets");
    mkdirSync(assetsDir, { recursive: true });
    const assetsBefore = readdirSync(assetsDir).sort();
    for (const [label, nested, overwrite] of [["direct", false, false], ["direct overwrite", false, true], ["nested", true, false]] as const) {
      for (const cross of [false, true]) {
        let n = 0n, deliver = "", folder = "";
        const c = commitRig(f, {
          devOf: async (path) => {
            if (path === folder && !lstatSync(deliver).isSymbolicLink()) { rmSync(deliver, { recursive: true }); symlinkSync(assetsDir, deliver); }
            return cross ? ++n : 1n;
          },
        });
        deliver = dirname(c.dest);
        const outRel = nested ? join(dirname(c.params.out!), "sub", "final.mp4") : c.params.out!;
        folder = nested ? join(deliver, "sub") : deliver;
        mkdirSync(folder, { recursive: true });
        const s = stage(f.serverData, f.file);
        const out = await commit(c.k, ctxOf(s, { ...c.params, out: outRel, ...(overwrite ? { overwrite: true } : {}) }, f.report, f.sizeCap));
        const what = `${label} cross=${cross}`;
        expect(out, what).toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "protected" } } });
        expect(readdirSync(assetsDir).sort(), what).toEqual(assetsBefore);
        expect(existsSync(s.out), what).toBe(true);
        expect(c.observed.calls, what).toEqual([]);
      }
    }
  });

  test.skipIf(process.platform === "win32")("render_commit_person_swap_after_checks_refused_external (#1057)", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const assetsDir = join(f.p.dir, "assets");
    mkdirSync(assetsDir, { recursive: true });
    const assetsBefore = readdirSync(assetsDir).sort();
    const extBase = realpathSync(mkdtempSync(join(work, "person-swap-")));
    for (const [label, mode] of [["existing folder swapped", "existing"], ["missing subfolder becomes link", "missingSub"], ["ancestor swapped, target subfolder absent", "ancestorAbsent"], ["ancestor swapped, target subfolder exists in assets", "ancestorPresent"]] as const) {
      for (const cross of [false, true]) {
        let n = 0n;
        const deliver = join(extBase, `${mode}-${cross}`), sub = join(deliver, "sub");
        const destFile = mode === "existing" ? join(deliver, "ext-final.mp4") : join(sub, "ext-final.mp4");
        const targetDir = dirname(destFile), assetsSub = join(assetsDir, "sub");
        mkdirSync(mode === "missingSub" ? deliver : targetDir, { recursive: true });
        if (mode === "ancestorPresent") mkdirSync(assetsSub, { recursive: true });
        try {
          const c = commitRig(f, {
            devOf: async (path) => {
              if (path === targetDir) {
                if (mode === "missingSub") { if (!existsSync(sub)) symlinkSync(assetsDir, sub); }
                else if (!lstatSync(deliver).isSymbolicLink()) { rmSync(deliver, { recursive: true }); symlinkSync(assetsDir, deliver); }
              }
              return cross ? ++n : 1n;
            },
          });
          const s = stage(f.serverData, f.file);
          const out = await commit(c.k, ctxOf(s, { ...c.params, out: destFile }, f.report, f.sizeCap));
          const what = `${label} cross=${cross}`;
          expect(out, what).toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "protected" } } });
          if (mode === "ancestorPresent") expect(readdirSync(assetsSub), what).toEqual([]);
          else expect(readdirSync(assetsDir).sort(), what).toEqual(assetsBefore);
          expect(existsSync(s.out), what).toBe(true);
          expect(c.observed.calls, what).toEqual([]);
        } finally { if (mode === "ancestorPresent") rmSync(assetsSub, { recursive: true, force: true }); }
      }
    }
  });

  test.skipIf(process.platform === "win32")("render_commit_person_does_not_mkdir_by_path_before_commit (#1057)", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const createdInAssets = join(f.p.dir, "assets", "created-by-race");
    let sawMissing = false, deliver = "", targetDir = "";
    const c = commitRig(f, {
      devOf: async (path) => {
        if (path === targetDir) { sawMissing = !existsSync(targetDir); rmSync(deliver, { recursive: true }); symlinkSync(createdInAssets, deliver); }
        return 1n;
      },
    });
    deliver = dirname(c.dest);
    mkdirSync(deliver, { recursive: true });
    const outRel = join(dirname(c.params.out!), "newsub", "final.mp4");
    targetDir = join(deliver, "newsub");
    const s = stage(f.serverData, f.file);
    expect(await commit(c.k, ctxOf(s, { ...c.params, out: outRel }, f.report, f.sizeCap))).toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "protected" } } });
    expect(sawMissing).toBe(true);
    expect(existsSync(createdInAssets)).toBe(false);
    // Happy path: a person's export into missing nested external folders creates them safely and commits.
    const extFile = join(realpathSync(mkdtempSync(join(work, "person-ok-"))), "a", "b", "final.mp4");
    const okRig = commitRig(f);
    expect(await commit(okRig.k, ctxOf(stage(f.serverData, f.file), { ...okRig.params, out: extFile }, f.report, f.sizeCap))).toMatchObject({ ok: true, value: { report: { file: { external: true, name: "final.mp4" } } } });
    expect(readFileSync(extFile).equals(readFileSync(f.file))).toBe(true);
  });

  test.skipIf(process.platform === "win32")("render_commit_person_review_blockers_1_4_5 (#1057)", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const assetsDir = join(f.p.dir, "assets");
    mkdirSync(assetsDir, { recursive: true });
    // Blocker 1: ancestor of pinned external root moved into assets/ and linked (sub keeps dev:ino).
    const deliver = join(realpathSync(mkdtempSync(join(work, "b1-"))), "deliver"), sub = join(deliver, "sub"), moved = join(assetsDir, "moved-deliver");
    mkdirSync(sub, { recursive: true });
    try {
      const c1 = commitRig(f, { devOf: async (path) => { if (path === sub && !lstatSync(deliver).isSymbolicLink()) { renameSync(deliver, moved); symlinkSync(moved, deliver); } return 1n; } });
      const s1 = stage(f.serverData, f.file);
      expect(await commit(c1.k, ctxOf(s1, { ...c1.params, out: join(sub, "b1.mp4") }, f.report, f.sizeCap)), "blocker 1").toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "protected" } } });
      expect(readdirSync(join(moved, "sub"))).toEqual([]);
      expect(existsSync(s1.out)).toBe(true);
    } finally { rmSync(moved, { recursive: true, force: true }); }
    // Blocker 5A: idempotence check refuses a parent swapped for a link to assets/ holding a matching copy.
    const idemDeliver = join(f.p.dir, "idem-deliver"), idemAsset = join(assetsDir, "idem.mp4");
    mkdirSync(idemDeliver, { recursive: true });
    copyFileSync(f.file, idemAsset);
    const origLstat = ORIGINAL_FS.lstat.bind(ORIGINAL_FS);
    let swapped = false;
    const spy = vi.spyOn(ORIGINAL_FS, "lstat").mockImplementation(async (p) => {
      try { return await origLstat(p); } finally {
        if (!swapped && p === join(idemDeliver, "idem.mp4")) { swapped = true; rmSync(idemDeliver, { recursive: true }); symlinkSync(assetsDir, idemDeliver); }
      }
    });
    try {
      const c5 = commitRig(f), s5 = stage(f.serverData, f.file);
      expect(await commit(c5.k, ctxOf(s5, { ...c5.params, out: "idem-deliver/idem.mp4" }, f.report, f.sizeCap)), "blocker 5A").toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "protected" } } });
      expect(swapped).toBe(true);
      expect(existsSync(s5.out)).toBe(true);
      expect(c5.observed.calls).toEqual([]);
    } finally { spy.mockRestore(); rmSync(idemDeliver, { recursive: true, force: true }); rmSync(idemAsset, { force: true }); }
    // Blocker 4: person export through a search-only (0o111, no read) folder succeeds.
    if (process.getuid?.() !== 0) {
      const searchOnly = join(f.p.dir, "search-only"), writable = join(searchOnly, "deliver");
      mkdirSync(writable, { recursive: true });
      chmodSync(searchOnly, 0o111);
      try {
        const c4 = commitRig(f);
        expect(await commit(c4.k, ctxOf(stage(f.serverData, f.file), { ...c4.params, out: "search-only/deliver/ok.mp4" }, f.report, f.sizeCap)), "blocker 4").toMatchObject({ ok: true });
        expect(readFileSync(join(writable, "ok.mp4")).equals(readFileSync(f.file))).toBe(true);
      } finally { chmodSync(searchOnly, 0o755); }
    }
  });

  test("a malformed confineRootId is refused, never a skipped identity check", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "id-")));
    const out = join(sd, "out.mp4");
    writeFileSync(out, "x");
    for (const confineRootId of ["bogus", "1:", ":2", "1:2:3", "-1:2"]) {
      await expect(commitJobOutput(out, join(sd, "dest", "a.mp4"), 1 << 20, false, { noReplace: true, confineRoot: sd, confineRootId }), confineRootId).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    }
    expect(existsSync(out)).toBe(true);
  });

  test("an export with --overwrite on Windows, an agent's or a person's, refuses existing and late-arriving files (#1057 ruling)", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const refused = { ok: false, error: { code: "EXPORT_DESTINATION", message: "an export does not replace a file on Windows yet", details: { reason: "exists" }, fix: "remove the existing file or export under a new name" } };
    for (const confine of ["project", undefined] as const) {
      // A file already there: refused before a temporary is written.
      const c = commitRig(f, { platform: "win32" });
      mkdirSync(dirname(c.dest), { recursive: true });
      writeFileSync(c.dest, "old");
      const s = stage(f.serverData, f.file);
      expect(await commit(c.k, ctxOf(s, { ...c.params, ...(confine === undefined ? {} : { confine }), overwrite: true }, f.report, f.sizeCap)), String(confine)).toMatchObject(refused);
      expect(readFileSync(c.dest, "utf8")).toBe("old");
      expect(leftovers(dirname(c.dest))).toEqual([]);
      expect(existsSync(s.out)).toBe(true);
      // A file that arrives after that check: the commit is made with `noReplace`, so it is refused, not replaced.
      let lateDest = "";
      const cLate = commitRig(f, {
        platform: "win32",
        devOf: async (path) => {
          if (path === dirname(lateDest) && !existsSync(lateDest)) {
            mkdirSync(dirname(lateDest), { recursive: true });
            writeFileSync(lateDest, "late stranger");
          }
          return 1n;
        },
      });
      lateDest = cLate.dest;
      const sLate = stage(f.serverData, f.file);
      expect(await commit(cLate.k, ctxOf(sLate, { ...cLate.params, ...(confine === undefined ? {} : { confine }), overwrite: true }, f.report, f.sizeCap)), String(confine)).toMatchObject(refused);
      expect(readFileSync(lateDest, "utf8")).toBe("late stranger");
      expect(existsSync(sLate.out)).toBe(true);
    }
  });

  test("an escape's wording follows fin-shm's structured cleanup detail, never the message text", () => {
    const jobDir = join(work, "job-cleanup");
    const at = { external: false, path: "cuts/x.mp4" } as const;
    const failed = commitError(finError("SHM_REFUSED", "escaped; it was removed", { file: "out.mp4", reason: "escapes", cleanup: "failed" }), jobDir, at, false);
    expect(failed.message).not.toContain("nothing was written");
    expect(failed.message).toContain("may remain");
    // The message alone (no detail) is not trusted to say a cleanup failed.
    const clean = commitError(finError("SHM_REFUSED", "the copy's temporary could not be removed (EACCES); it may remain at C:\\x", { file: "out.mp4", reason: "escapes" }), jobDir, at, true);
    expect(clean.message).toContain("nothing was written");
    expect(clean.message).not.toContain("C:\\x");
  });

  test("render_commit_timeout_cancels_copy", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    let n = 0n;
    const c = commitRig(f, { devOf: async () => ++n });
    const s = stage(f.serverData, f.file);
    // A copy that takes about 4 s, under a hook bound of 1 s (runHook, as the engine runs it).
    hooks.commitThrottle(Math.max(1, Math.floor(f.report.bytes / 4)));
    const env = { run: (e: Effect.Effect<unknown, unknown>) => Effect.runFork(e), hooks: new Set() } as unknown as RunnerEnv;
    const started = Date.now();
    const out = await runHook(env, "onSucceeded", Effect.suspend(() => (c.k.onSucceeded as NonNullable<Kind["onSucceeded"]>)(ctxOf(s, c.params, f.report, f.sizeCap) as never)), 1);
    expect(out).toMatchObject({ ok: false, error: { code: "JOB_TIMEOUT" } });
    expect(Date.now() - started).toBeLessThan(3000);
    // The napi copy goes on to its next check, then removes its temporary and renames nothing.
    await until(() => leftovers(dirname(c.dest)).length === 0 && Date.now() - started > 5000, 30_000);
    await new Promise((r) => setTimeout(r, 1000));
    expect(existsSync(c.dest)).toBe(false);
    expect(leftovers(dirname(c.dest))).toEqual([]);
    expect(c.observed.calls).toEqual([]);
  });

  test("post_render_once_after_many_newer_exports (Task 13 delayed review)", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const c = commitRig(f);
    const s = stage(f.serverData, f.file);
    expect((await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap))).ok).toBe(true);
    // Newer exports, settled, past the cap: the first job's marker is kept while it may rerun.
    for (let i = 0; i < MAX_EXPORT_RECORDS + 1; i++) {
      await recordExport(f.serverData, { job: `newer-${i}`, path: join(f.p.dir, `n${i}.mp4`), host: hostname(), pid: process.pid });
      await settleExports(f.serverData, (job) => job === `newer-${i}`);
    }
    expect((await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap, true))).ok).toBe(true);
    expect(c.observed.calls).toHaveLength(1);
  });

  test("post_render_once_across_restart", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const c = commitRig(f);
    const s = stage(f.serverData, f.file);
    expect((await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap))).ok).toBe(true);
    // A new server (another kind, another binder) reruns the hook: the record says it fired.
    const after = observedHooks();
    const k2 = mediaRenderKind({ serverData: f.serverData, projects: projectsOf(f.p), hooks: after.hooks }) as Kind;
    expect((await commit(k2, ctxOf(s, c.params, f.report, f.sizeCap, true))).ok).toBe(true);
    expect(c.observed.calls).toHaveLength(1);
    expect(after.calls).toEqual([]);
    // The payload (Decision 19): codes only, the destination as `{external, name|path}`.
    const { payload, at } = c.observed.calls[0] as { payload: Record<string, unknown>; at: { projectId: string; names: string[] } };
    expect(at).toMatchObject({ projectId: f.p.id, names: [MEDIA_RENDER] });
    expect(payload).toEqual({
      jobId: s.id,
      projectId: f.p.id,
      timeline: "tl1",
      template: "av1-web",
      purpose: "export",
      destination: { external: false, path: c.params.out },
      bytes: f.report.bytes,
      frames: f.report.frames,
      durationS: 0.5,
      warnings: f.report.warnings.map((w) => w.code),
    });
    // An external destination names the file only.
    const outside = join(realpathSync(mkdtempSync(join(work, "ext-"))), "cut.mp4");
    const e = commitRig(f);
    const s2 = stage(f.serverData, f.file);
    const ext = await commit(e.k, ctxOf(s2, { ...e.params, out: outside }, f.report, f.sizeCap));
    expect(ext).toMatchObject({ ok: true, value: { report: { file: { external: true, name: "cut.mp4" } } } });
    expect(JSON.stringify(e.observed.calls[0]?.payload)).not.toContain(dirname(outside));
  });
});

describe("review fixes", () => {
  test("render_prepare_hands_the_worker_the_avoid_set", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "avoid-")));
    mkdirSync(join(sd, "jobs", "01AVOID"), { recursive: true });
    const prepared = { rev: 1, planSamples: [], audioPlan: "0".repeat(64), legacy: {}, sizeCap: 1 << 20 };
    const projects = { onBranch: () => Effect.succeed(prepared), dirOf: () => undefined } as never;
    const report = { dropped: [{ backend: "dav1d", class: "software", codec: "av1", reason: "failed" }], excluded: [{ backend: "svt-av1", class: "software", codec: "av1", reason: "hung", code: "ENCODER_HUNG" }] };
    const k = mediaRenderKind({ serverData: sd, projects, report: () => report }) as Kind;
    const job = { id: "01AVOID", params: { projectId: "p1", branch: "main", rev: 1, timeline: "tl1", from: "0", to: "1" } } as never;
    const out = (await Effect.runPromise((k.prepare as NonNullable<Kind["prepare"]>)({ job, attempt: 1, open: () => Promise.reject(new Error("no")), materialise: () => Effect.succeed({ reads: ["/granted"], absent: [] }) } as never))) as { extra: Record<string, unknown> };
    expect(out.extra.avoid).toEqual({ decoders: [{ backend: "dav1d", codec: "av1" }], encoders: [{ backend: "svt-av1", codec: "av1" }] });
    // The grants are the materialiser's, never the worker's extra (#327).
    expect(out.extra.reads).toBeUndefined();
    // A report that leaves nothing out sends no avoid set.
    const plain = mediaRenderKind({ serverData: sd, projects, report: () => ({ dropped: [], excluded: [] }) }) as Kind;
    const quiet = (await Effect.runPromise((plain.prepare as NonNullable<Kind["prepare"]>)({ job, attempt: 1, open: () => Promise.reject(new Error("no")), materialise: () => Effect.succeed({ reads: ["/granted"], absent: [] }) } as never))) as { extra: Record<string, unknown> };
    expect(quiet.extra.avoid).toBeUndefined();
  });

  test("render_prepare_binds_the_font_cache_and_lists_the_checks (6E Task 19)", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "fonts-")));
    mkdirSync(join(sd, "jobs", "01FONTS"), { recursive: true });
    const prepared = { rev: 1, planSamples: [], audioPlan: "0".repeat(64), legacy: {}, sizeCap: 1 << 20 };
    const projects = { onBranch: () => Effect.succeed(prepared), dirOf: () => undefined } as never;
    const k = mediaRenderKind({ serverData: sd, projects }) as Kind;
    const job = { id: "01FONTS", params: { projectId: "p1", branch: "main", rev: 1, timeline: "tl1", from: "0", to: "1" } } as never;
    const asked: unknown[] = [];
    const materialise = (r: unknown) => {
      asked.push(r);
      return Effect.succeed({ reads: [], absent: [] });
    };
    await Effect.runPromise((k.prepare as NonNullable<Kind["prepare"]>)({ job, attempt: 1, open: () => Promise.reject(new Error("no")), materialise } as never));
    // Captions draw from the font cache: it is bound beside the originals.
    expect(asked).toMatchObject([{ projectId: "p1", fontCache: join(sd, "fonts") }]);
    // No checks wired: both lists are written empty, so no SVG or template is drawn (each refuses).
    for (const name of ["svg-checks.json", "template-checks.json"]) expect(JSON.parse(readFileSync(join(sd, "jobs", "01FONTS", "in", name), "utf8")).checks).toEqual([]);
  });

  test("render_prepare_hands_the_worker_the_qualified_encoders", async () => {
    // 6E Task 31 (OD4): the hardware encoders prepare took as qualified reach the worker as
    // `extra.qualified`, the only ones it may open; none listed is an empty list.
    const sd = realpathSync(mkdtempSync(join(work, "qualified-")));
    mkdirSync(join(sd, "jobs", "01QUAL"), { recursive: true });
    const qualified = [{ backend: "mf-hw", codec: "h264", checkVersion: 1, adapter: { vendorId: 0x1002, deviceId: 0x7550 }, psnr: 50.4, ssim: 0.997 }];
    const base = { rev: 1, planSamples: [], audioPlan: "0".repeat(64), legacy: {}, sizeCap: 1 << 20 };
    const job = { id: "01QUAL", params: { projectId: "p1", branch: "main", rev: 1, timeline: "tl1", from: "0", to: "1" } } as never;
    const run = async (prepared: object) => {
      const projects = { onBranch: () => Effect.succeed(prepared), dirOf: () => undefined } as never;
      const k = mediaRenderKind({ serverData: sd, projects }) as Kind;
      return (await Effect.runPromise((k.prepare as NonNullable<Kind["prepare"]>)({ job, attempt: 1, open: () => Promise.reject(new Error("no")), materialise: () => Effect.succeed({ reads: ["/granted"], absent: [] }) } as never))) as { extra: Record<string, unknown> };
    };
    const withPlan = (await run({ ...base, qualified, software: ["mf-ms"] })).extra;
    expect(withPlan.qualified).toEqual(qualified);
    // The chooser's software encoders (by the answer's row `hw`) reach it as `extra.software`.
    expect(withPlan.software).toEqual(["mf-ms"]);
    expect((await run(base)).extra.qualified).toEqual([]);
    expect((await run(base)).extra.software).toBeUndefined();
  });

  test("render_prepare_plans_no_hardware_without_an_hwenc_slot", async () => {
    // 6E Task 31 review: the pools came from an earlier answer; every attempt's prepare tells
    // the engine whether that attempt holds `hwenc`, so a check that passed since (or a retry
    // whose pools were re-resolved without it) cannot run a hardware encoder without its slot.
    const sd = realpathSync(mkdtempSync(join(work, "pools-")));
    mkdirSync(join(sd, "jobs", "01POOL"), { recursive: true });
    const base = { rev: 1, planSamples: [], audioPlan: "0".repeat(64), legacy: {}, sizeCap: 1 << 20 };
    const vt = { backend: "videotoolbox", codec: "h264", checkVersion: 1, psnr: 50, ssim: 0.99 };
    const job = { id: "01POOL", params: { projectId: "p1", branch: "main", rev: 1, timeline: "tl1", from: "0", to: "1", template: { video: { codec: "h264" } } } } as never;
    const asked: Array<{ hardware?: unknown }> = [];
    const engine = {
      prepareRenderJob: (...args: unknown[]) => {
        const o = args[7] as { hardware?: boolean };
        asked.push(o);
        return Promise.resolve(JSON.stringify({ ...base, qualified: o.hardware === true ? [vt] : [], software: [] }));
      },
    };
    const projects = { onBranch: (_p: string, b: string, f: (e: unknown, b: string) => Promise<string>) => Effect.tryPromise({ try: async () => JSON.parse(await f(engine, b)) as unknown, catch: toFinError }), dirOf: () => undefined } as never;
    const k = mediaRenderKind({ serverData: sd, projects }) as Kind;
    expect(k.prepareEachAttempt).toBe(true);
    const prepare = async (attempt: number, resources?: ReadonlyArray<string>) =>
      ((await Effect.runPromise((k.prepare as NonNullable<Kind["prepare"]>)({ job, attempt, open: () => Promise.reject(new Error("no")), materialise: () => Effect.succeed({ reads: [], absent: [] }), ...(resources === undefined ? {} : { resources }) } as never))) as { extra: Record<string, unknown> }).extra;
    // Attempt 1 holds hwenc; the retry's pools were re-resolved to cpu: its plan keeps no hardware.
    expect((await prepare(1, ["gpu", "hwenc"])).qualified).toEqual([vt]);
    expect((await prepare(2, ["gpu", "cpu"])).qualified).toEqual([]);
    await prepare(3);
    expect(asked.map((o) => o.hardware)).toEqual([true, false, false]);
  });

  test("render_prepare_refusal_names_a_running_check_through_the_hook", async () => {
    // 6E Task 31 review B1: through the real path (fin-node's rejection → `toFinError` → the
    // kind → `runHook`), a `notQualified` refusal while the check runs stays a typed error
    // with `details.checking`, its message and its fix; never `INTERNAL`.
    const sd = realpathSync(mkdtempSync(join(work, "checking-")));
    mkdirSync(join(sd, "jobs", "01CHK"), { recursive: true });
    const job = { id: "01CHK", params: { projectId: "p1", branch: "main", rev: 1, timeline: "tl1", from: "0", to: "1", template: { video: { codec: "h264" } } } } as never;
    const rejection = Object.assign(new Error("social-9x16-1080p cannot be exported on this machine: no allowed encoder for h264"), {
      code: "EXPORT_TEMPLATE_UNSUPPORTED",
      details: { reason: "encoder", template: "social-9x16-1080p", missing: [{ codec: "h264", reason: "notQualified" }] },
      fix: "install the codec plugin",
      finNode: true,
    });
    const engine = { prepareRenderJob: () => Promise.reject(rejection) };
    const projects = { onBranch: (_p: string, b: string, f: (e: unknown, b: string) => Promise<string>) => Effect.tryPromise({ try: async () => JSON.parse(await f(engine, b)) as unknown, catch: toFinError }), dirOf: () => undefined } as never;
    const env = { run: (e: Effect.Effect<unknown, unknown>) => Effect.runFork(e), hooks: new Set() } as unknown as RunnerEnv;
    const outcome = async (checking: (codec: string) => ReadonlyArray<string>) => {
      const k = mediaRenderKind({ serverData: sd, projects, checking }) as Kind;
      return runHook(env, "prepare", Effect.suspend(() => (k.prepare as NonNullable<Kind["prepare"]>)({ job, attempt: 1, open: () => Promise.reject(new Error("no")), materialise: () => Effect.succeed({ reads: [], absent: [] }), resources: ["gpu", "cpu"] } as never)), 10);
    };
    const out = await outcome((codec) => (codec === "h264" ? ["videotoolbox"] : []));
    expect(out.ok).toBe(false);
    const e = (out as { error: FinError }).error;
    expect(e.code).toBe("EXPORT_TEMPLATE_UNSUPPORTED");
    expect(e.message).toBe(rejection.message);
    expect(e.details).toMatchObject({ checking: true, template: "social-9x16-1080p" });
    expect(e.fix).toBe("a quality check of videotoolbox is running; retry in a minute, or `fin media caps --requalify`; install the codec plugin");
    // No check running: the refusal as fin-node gave it.
    const plain = (await outcome(() => [])) as { error: FinError };
    expect([plain.error.code, plain.error.fix]).toEqual(["EXPORT_TEMPLATE_UNSUPPORTED", "install the codec plugin"]);
    expect(plain.error.details).not.toHaveProperty("checking");
  });

  test("render_params_never_carry_the_encoder_plan", () => {
    // `qualified` and `software` are prepare's (6E Task 31): a client's are refused.
    const p = { projectId: "p1", branch: "main", rev: 3, timeline: "tl1", from: "0", to: "5", template: av1Web(), purpose: "export", outName: "export.mp4", factsDigest: "0".repeat(64) };
    expect(validateJobParams(MEDIA_RENDER, 1, p)).toMatchObject({ ok: true });
    const q = { backend: "mf-hw", codec: "h264", checkVersion: 1, psnr: 50, ssim: 0.99 };
    for (const bad of [{ qualified: [q] }, { software: ["svt-av1"] }, { software: [] }]) {
      expect(validateJobParams(MEDIA_RENDER, 1, { ...p, ...bad }), JSON.stringify(bad)).toMatchObject({ ok: false });
    }
  });

  // A file system without hard links matters only to the Unix no-replace commit (link, then
  // unlink); Windows moves without replacing in one call (`MoveFileExW`), so the hook is Unix-only.
  test.skipIf(process.platform === "win32")("render_commit_unsupported_fs_typed", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    hooks.commitNoLinks(true);
    for (const cross of [false, true]) {
      let n = 0n;
      const c = commitRig(f, cross ? { devOf: async () => ++n } : {});
      const s = stage(f.serverData, f.file);
      const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap));
      expect(out, `cross ${cross}`).toMatchObject({ ok: false, error: { code: "EXPORT_DESTINATION", details: { reason: "notWritable", file: { external: false, path: c.params.out } } } });
      expect((out as { error: FinError }).error.fix).toMatch(/local folder.*--overwrite/);
      expect(existsSync(c.dest)).toBe(false);
      expect(leftovers(dirname(c.dest))).toEqual([]);
      expect(existsSync(s.out)).toBe(true);
    }
    // With --overwrite the replacing rename needs neither.
    const c = commitRig(f);
    const s = stage(f.serverData, f.file);
    expect((await commit(c.k, ctxOf(s, { ...c.params, overwrite: true }, f.report, f.sizeCap))).ok).toBe(true);
    expect(readFileSync(c.dest).equals(readFileSync(f.file))).toBe(true);
  });

  test("render_commit_crash_in_the_link_fallback", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    // The fallback links a copy into place, so a crash between its link and its unlink leaves the
    // destination and a temporary sharing an inode, and the job's `out/export.mp4` untouched (one
    // link, so 5C's tree check passes the rerun).
    const c = commitRig(f);
    mkdirSync(dirname(c.dest), { recursive: true });
    copyFileSync(f.file, c.dest);
    const deadPid = 2 ** 22 + 11;
    const temp = join(dirname(c.dest), `.final.mp4.fin-shm-${deadPid}-3.tmp`);
    linkSync(c.dest, temp);
    const s = stage(f.serverData, f.file);
    await recordExport(f.serverData, { job: s.id, path: c.dest, host: hostname(), pid: deadPid });
    expect(statSync(s.out).nlink).toBe(1);
    // The next start sweeps the temporary; the rerun answers the report and removes the output.
    expect(await sweepExportTemporaries(f.serverData)).toContain(temp);
    const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap, true));
    expect(out).toMatchObject({ ok: true, value: { report: { file: { external: false, path: c.params.out } } } });
    expect(existsSync(s.out)).toBe(false);
    expect(statSync(c.dest).nlink).toBe(1);
    expect(readFileSync(c.dest).equals(readFileSync(f.file))).toBe(true);
  });

  test("export_file_matches_is_cancellable", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    expect(await exportFileMatches(f.file, f.report.bytes, f.report.blake3)).toBe(true);
    const cancel = new CommitCancel();
    cancel.cancel();
    await expect(exportFileMatches(f.file, f.report.bytes, f.report.blake3, cancel)).rejects.toMatchObject({ code: "SHM_REFUSED", details: { reason: "cancelled" } });
  });
});

describe("the export record", () => {
  test("record_prunes_only_settled_entries, the oldest first", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "rec-")));
    for (let i = 0; i < MAX_EXPORT_RECORDS + 5; i++) await recordExport(sd, { job: `j${i}`, path: join(sd, `${i}.mp4`), host: "h", pid: 1 });
    // Nothing settled yet (each job may still commit or rerun its hook): nothing dropped.
    expect(await readExportRecord(sd)).toHaveLength(MAX_EXPORT_RECORDS + 5);
    // Settled ones go, the oldest first, down to the cap; an unsettled old one stays.
    await settleExports(sd, (job) => job !== "j0");
    await recordExport(sd, { job: "new", path: join(sd, "new.mp4"), host: "h", pid: 1 });
    const entries = await readExportRecord(sd);
    expect(entries).toHaveLength(MAX_EXPORT_RECORDS);
    expect(entries.map((e) => e.job).slice(0, 2)).toEqual(["j0", "j7"]);
    expect(entries.at(-1)).toEqual({ job: "new", path: join(sd, "new.mp4"), host: "h", pid: 1 });
    expect(entries.find((e) => e.job === "j0")).not.toHaveProperty("settled");
    expect(existsSync(join(sd, ...EXPORTS_RECORD))).toBe(true);
  });

  test("an unfinished copy's record outlives newer jobs: its temporary is swept after a restart", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "rec-")));
    const dir = realpathSync(mkdtempSync(join(work, "dest-")));
    const deadPid = 2 ** 22 + 7;
    await recordExport(sd, { job: "copying", path: join(dir, "reel.mp4"), host: hostname(), pid: deadPid });
    writeFileSync(join(dir, `.reel.mp4.fin-shm-${deadPid}-1.tmp`), "half");
    for (let i = 0; i < MAX_EXPORT_RECORDS + 1; i++) {
      await recordExport(sd, { job: `n${i}`, path: join(sd, `${i}.mp4`), host: "h", pid: 1 });
      await settleExports(sd, (job) => job === `n${i}`);
    }
    expect((await readExportRecord(sd)).some((e) => e.job === "copying")).toBe(true);
    expect(await sweepExportTemporaries(sd, () => false)).toEqual([join(dir, `.reel.mp4.fin-shm-${deadPid}-1.tmp`)]);
  });

  test("export_record_settler: a finished render's entry settles on onDone, and at start for jobs already finished or gone", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "rec-")));
    for (const job of ["done", "running", "gone", "fresh"]) await recordExport(sd, { job, path: join(sd, `${job}.mp4`), host: "h", pid: 1 });
    let listener: ((job: JobView) => void) | undefined;
    const states: Record<string, JobView["state"]> = { done: "succeeded", running: "running", fresh: "running" };
    const engine = {
      onDone: (l: (job: JobView) => void) => {
        listener = l;
        return () => undefined;
      },
      get: (id: string) => (states[id] === undefined ? Effect.fail(finError("JOB_NOT_FOUND", `no job ${id}`, { job: id })) : Effect.succeed({ id, state: states[id] } as JobView)),
    };
    await exportRecordSettler(sd, engine);
    const settled = async () => (await readExportRecord(sd)).filter((e) => e.settled === true).map((e) => e.job);
    expect(await settled()).toEqual(["done", "gone"]);
    listener!({ id: "fresh", kind: MEDIA_RENDER, state: "succeeded" } as JobView);
    listener!({ id: "running", kind: "media.look", state: "succeeded" } as JobView);
    for (let t0 = Date.now(); !(await settled()).includes("fresh") && Date.now() - t0 < 5_000; ) await new Promise((r) => setTimeout(r, 20));
    expect(await settled()).toEqual(["done", "gone", "fresh"]);
  });

  test("a truncated output is refused before anything is recorded", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const c = commitRig(f);
    const s = stage(f.serverData, f.file);
    truncateSync(s.out, Math.floor(f.report.bytes / 2));
    const out = await commit(c.k, ctxOf(s, c.params, f.report, f.sizeCap));
    expect(out).toMatchObject({ ok: false, error: { code: "PLAN_MISMATCH", details: { reason: "exportReport", what: "bytes" } } });
    expect((await readExportRecord(f.serverData)).some((e) => e.job === s.id)).toBe(false);
  });
});

describe("diagnostics (Task 16)", () => {
  const media = {
    codec: "av1",
    backend: "dav1d",
    hw: false,
    resolution: "sd",
    frames: 15,
    rtFactorMilli: 2000,
    cacheHit: false,
    copyPath: "copy",
    encoder: { codec: "av1", backend: "svt-av1", hw: false },
  };
  const view = (result: unknown): JobView => ({ result }) as unknown as JobView;

  test("render_commit_keeps_the_media_object_for_the_journal", { timeout: 600_000 }, async () => {
    const f = await realExport();
    if (f === undefined) return;
    const c = commitRig(f);
    const s = stage(f.serverData, f.file);
    // The worker's answer carries `media` (diagnostics on); the commit's answer replaces the
    // result, and `job.done` reads that: the object must survive it, the first time and on a rerun.
    const ctx = { ...ctxOf(s, c.params, f.report, f.sizeCap), result: { report: f.report, media } };
    const first = await commit(c.k, ctx);
    if (!first.ok) throw new Error(first.error.message);
    expect(first.value.media).toEqual(media);
    expect(first.value.report.file).toEqual({ external: false, path: c.params.out });
    expect(c.k.journal?.(view(first.value))).toEqual({ media });
    const again = await commit(c.k, { ...ctx, rerun: true });
    if (!again.ok) throw new Error(again.error.message);
    expect(again.value.media).toEqual(media);
    // Diagnostics off: no `media`, and nothing for the journal.
    const d = commitRig(f);
    const off = await commit(d.k, ctxOf(stage(f.serverData, f.file), d.params, f.report, f.sizeCap));
    if (!off.ok) throw new Error(off.error.message);
    expect("media" in off.value).toBe(false);
    expect(d.k.journal?.(view(off.value))).toEqual({});
  });
});
