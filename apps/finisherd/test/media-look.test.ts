// `media.look` and `media.capabilities` (6A plan Task 13): the handlers over a real project
// engine and a real job engine with a real `fin-workers media` (lavapipe with
// `FIN_GPU=software` on Linux, the OS adapter elsewhere; without one the rendering tests skip unless `FIN_REQUIRE_GPU=1`).
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import type { FinError, JobView, WireKeys } from "@finisher/contracts";
// v1 until the worker answers v2 (6B-1 Task 8).
import { type LookResult, type MediaCapabilities, SCHEMA_VERSION } from "@finisher/core-types";
import type { Engine } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { toFinError } from "../src/errors.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { FAILED_KEEP_MS, mediaCapabilities } from "../src/media/caps.ts";
import { LOOK_MAX_SIDE, look, type LookRequest, type MediaRpcDeps } from "../src/media/look.ts";
import type { JobEngineOptions } from "../src/jobs/layer.ts";
import { closeTestEngines, OWNER, type TestEngine, testEngine, until } from "./support/jobs.ts";
import { type LookProject, lookProject, makeAv1Fixture } from "./support/media.ts";

const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";
let work: string;
let media: string;
const engines: Engine[] = [];

beforeAll(() => {
  if (process.platform === "linux") process.env.FIN_GPU ??= "software";
  // Resolved, as finisherd resolves its server data (macOS: `/tmp` and `/var` are links, and a
  // worker's outputs refuse a path through a link, SHM_REFUSED).
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-media-rpc-")));
  media = join(work, "clip.mp4");
  makeAv1Fixture(media);
}, 600_000);

afterEach(async () => {
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

const failure = async <A>(e: Effect.Effect<A, FinError>): Promise<FinError> => {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) throw new Error(`expected a failure, got ${JSON.stringify(exit.value)}`);
  const reason = exit.cause.reasons.find((r) => r._tag === "Fail");
  if (reason === undefined || reason._tag !== "Fail") throw new Error("expected a FinError");
  return reason.error;
};

interface Setup {
  readonly p: LookProject;
  readonly t: TestEngine;
  readonly deps: MediaRpcDeps;
  readonly serverData: string;
  look(over?: Partial<LookRequest>): Effect.Effect<unknown, FinError>;
}

/**
 * The sandbox the worker reports here (6B-1 Task 18, #737): `none` unless the host enforces the
 * worker profile; then `landlock` (Linux, Windows) or `worker` (macOS Seatbelt), as
 * `fin-workers` `media/caps.rs` `sandbox` answers.
 */
const workerSandbox = (s: Setup): string =>
  s.t.engine.workers().caps.profiles.worker !== "enforced" ? "none" : process.platform === "darwin" ? "worker" : "landlock";

/** `beforePrepare`: runs as each job's `prepare` starts, after the handler read the head (#688). */
async function setup(engineOpts: Partial<JobEngineOptions> = {}, beforePrepare?: (p: LookProject) => Promise<void>): Promise<Setup> {
  const serverData = mkdtempSync(join(work, "sd-"));
  const p = await lookProject(serverData, mkdtempSync(join(work, "proj-")) + "/p", media);
  engines.push(p.engine);
  const projects = {
    prepareMediaJob: (projectId: string, branch: string, timeline: string, at: ReadonlyArray<string>, inputDir: string, fontCache: string | undefined, paramsJson: string | undefined) =>
      projectId !== p.engine.projectId
        ? Effect.fail(toFinError(new Error("unknown project")))
        : Effect.tryPromise({
            try: async () => (await beforePrepare?.(p), JSON.parse(await p.engine.prepareMediaJob(branch, timeline, [...at], inputDir, { fontCache: fontCache ?? null, paramsJson: paramsJson ?? null }))),
            catch: toFinError,
          }),
    dirOf: (projectId: string) => (projectId === p.engine.projectId ? p.dir : undefined),
    rootsOf: (projectId: string) => (projectId === p.engine.projectId ? p.roots : undefined),
  };
  const t = await testEngine({ serverData, register: (r) => registerMediaKinds(r, { serverData, projects }), ...engineOpts });
  const deps: MediaRpcDeps = {
    engine: t.engine,
    registry: {
      ensure: (id) => (id === p.engine.projectId ? Effect.void : Effect.fail(toFinError(Object.assign(new Error("no such project"), { finNode: true, code: "PROJECT_NOT_FOUND" })))),
      resolveBranch: (_id, ref) => Effect.succeed(ref),
      snapshot: (_id, branch) => Effect.tryPromise({ try: async () => JSON.parse(await p.engine.snapshot(branch)), catch: toFinError }),
    },
  };
  return { p, t, deps, serverData, look: (over = {}) => look(deps, OWNER, { projectId: p.engine.projectId, at: ["0"], ...over }) };
}

/** Whether a failed look is just a machine without an adapter. */
const noGpu = (e: FinError): boolean => {
  if (e.code === "GPU_UNAVAILABLE" && !GPU_REQUIRED) {
    console.warn("media.look: no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
    return true;
  }
  return false;
};

/** `media.look`'s answer: the job's `LookResult`, its `frames` as `stills` (#571), each frame's `file` and `plan` as `path` and `planDigest` (#771), and the `rev` drawn (#688). */
type LookAnswer = Omit<LookResult, "frames"> & { rev: number; stills: ReadonlyArray<WireKeys<LookResult["frames"][number], { readonly file: "path"; readonly plan: "planDigest" }>> };

/** The look's answer, or `undefined` where there is no GPU. */
async function rendered(s: Setup, over: Partial<LookRequest> = {}): Promise<LookAnswer | undefined> {
  const exit = await Effect.runPromiseExit(s.look(over));
  if (Exit.isSuccess(exit)) return exit.value as LookAnswer;
  const e = (exit.cause.reasons.find((r) => r._tag === "Fail") as { error: FinError } | undefined)?.error;
  if (e !== undefined && noGpu(e)) return undefined;
  throw new Error(`look failed: ${JSON.stringify(e ?? exit.cause)}`);
}

/** A clip of `a1` from 4/5 s: another author's commit, the branch's second rev. */
const commitMore = (p: LookProject): Promise<string> =>
  p.engine.commit(
    JSON.stringify({ txId: "t-more", author: "other", branch: "main", baseRev: 1, schemaVersion: SCHEMA_VERSION, ops: [{ op: "clip.insert", id: "$c3", track: "t1", at: "4/5", asset: p.ids.a1, sourceIn: "0", duration: "2/5" }] }),
  );

describe("the rev a look answers (#688: `fin look` marks it as read)", () => {
  const view = (result: unknown): JobView => ({ id: "01job", kind: "media.look", state: "succeeded", result }) as never;
  const drawn = (rev?: number) => ({ frames: [], skipped: [], adapter: {}, stats: {}, ...(rev === undefined ? {} : { rev }) });

  /** The handler over the real project, its job engine a fake that answers `result`, recording what was submitted. */
  async function fake(result: unknown) {
    const s = await setup();
    const specs: Array<{ readonly host?: unknown }> = [];
    const engine = {
      submit: ((_o, spec) => (specs.push(spec), Effect.succeed(view(undefined)))) as MediaRpcDeps["engine"]["submit"],
      wait: (() => Effect.succeed([view(result)])) as MediaRpcDeps["engine"]["wait"],
    };
    const run = (over: Partial<LookRequest> = {}) => Effect.runPromise(look({ ...s.deps, engine }, OWNER, { projectId: s.p.engine.projectId, at: ["0"], ...over })) as Promise<Record<string, unknown>>;
    const head = JSON.parse(await s.p.engine.snapshot("main")) as { rev: number; generation: unknown };
    return { specs, run, head };
  }

  test("a waited look names the rev its job drew, not the head the handler read", async () => {
    const f = await fake(drawn(5));
    expect(f.head.rev).toBe(1);
    expect((await f.run()).rev).toBe(5);
  });

  test("a queued look names the head read when it was submitted; the job is keyed by that head's generation", async () => {
    const f = await fake(drawn(5));
    expect(await f.run({ wait: false })).toEqual({ job: "01job", rev: 1 });
    expect(f.specs.map((s) => s.host)).toEqual([{ generation: f.head.generation }]);
  });

  // The real job: another author commits after the handler read rev 1 and before the job's
  // `prepare` reads the head again, so the stills are of rev 2 and the answer says so.
  test("a commit between the submit and the job's prepare: the answer names the rev drawn", async () => {
    let once = false;
    const s = await setup({}, async (p) => {
      if (once) return;
      once = true;
      await commitMore(p);
    });
    const r = await rendered(s, { size: { width: 40, height: 24 } });
    if (r === undefined) return;
    expect(r.rev).toBe(2);
  });
});

describe("media.look", () => {
  test("renders three times of a project to workspace/shared/look", async () => {
    const s = await setup();
    const r = await rendered(s, { at: ["0", "1/10", "7/10"], size: { width: 80, height: 45 } });
    if (r === undefined) return;
    expect(r.stills.map((f) => f.at)).toEqual(["0", "1/10", "7/10"]);
    // The head the handler read and the job drew (#688: `fin look` marks it as read).
    expect(r.rev).toBe(1);
    const dest = join(s.p.dir, "workspace", "shared", "look");
    for (const f of r.stills) {
      expect(dirname(f.path)).toBe(dest);
      expect([f.width, f.height]).toEqual([80, 45]);
      expect(f.planDigest).toMatch(/^[0-9a-f]{64}$/);
    }
    expect(readdirSync(dest).sort()).toEqual(r.stills.map((f) => basename(f.path)).sort());
    expect(r.adapter.backend).not.toBe("");
    // The second clip's file is missing (a2): its frame is drawn and what it left out is reported.
    expect(r.skipped.map((k) => k.code)).toContain("ORIGINALS_MISSING");
  });

  test("a time past the end is INVALID_RANGE, the end itself is a frame", async () => {
    const s = await setup();
    // The timeline is 4/5 s long.
    const past = await failure(s.look({ at: ["0", "9/10"] }));
    expect(past).toMatchObject({ code: "INVALID_RANGE", details: { field: "at", at: "9/10", duration: "4/5" } });
    expect((await failure(s.look({ at: ["-1"] }))).code).toBe("INVALID_RANGE");
    const end = await Effect.runPromiseExit(s.look({ at: ["4/5"], wait: false }));
    expect(Exit.isSuccess(end)).toBe(true);
  });

  test("an unknown timeline is NOT_FOUND, an unknown project PROJECT_NOT_FOUND", async () => {
    const s = await setup();
    expect(await failure(s.look({ timeline: "tl9" }))).toMatchObject({ code: "NOT_FOUND", details: { id: "tl9", kind: "timeline", known: ["tl1"] } });
    expect((await failure(s.look({ projectId: "nope" }))).code).toBe("PROJECT_NOT_FOUND");
  });

  test("the request is checked before any job: counts, sides and times", async () => {
    const s = await setup();
    const before = s.t.engine.list({}).jobs.length;
    expect((await failure(s.look({ at: [] }))).code).toBe("INVALID_RANGE");
    expect((await failure(s.look({ at: Array.from({ length: 65 }, () => "0") }))).code).toBe("INVALID_RANGE");
    for (const size of [{ width: 0, height: 9 }, { width: LOOK_MAX_SIDE + 1, height: 9 }, { width: 1.5, height: 9 }]) {
      expect(await failure(s.look({ size })), JSON.stringify(size)).toMatchObject({ code: "INVALID_RANGE", details: { field: "size" } });
    }
    for (const at of ["abc", "1.5", "1/0", ""]) expect((await failure(s.look({ at: [at] }))).code, at).toBe("INVALID_TIME");
    expect(s.t.engine.list({}).jobs.length).toBe(before);
  });

  test("times are sent on in lowest terms, so equal looks coalesce", async () => {
    const s = await setup();
    const a = (await Effect.runPromise(s.look({ at: ["2/4", "0/5"], wait: false }))) as { job: string };
    expect(((await Effect.runPromise(s.t.engine.get(a.job))).params as { at: string[] }).at).toEqual(["1/2", "0"]);
    const b = (await Effect.runPromise(s.look({ at: ["1/2", "0"], wait: false }))) as { job: string };
    expect(b.job).toBe(a.job);
    await s.t.wait(a.job);
  });

  test("an out folder inside assets/ is EXPORT_DESTINATION and writes nothing", async () => {
    const s = await setup();
    const e = await Effect.runPromiseExit(s.look({ out: join(s.p.dir, "assets", "looks") }));
    expect(Exit.isFailure(e)).toBe(true);
    const err = (e as Exit.Failure<unknown, FinError>).cause.reasons.map((r) => (r._tag === "Fail" ? r.error : undefined)).find((x) => x !== undefined)!;
    if (noGpu(err)) return;
    expect(err.code).toBe("EXPORT_DESTINATION");
    expect(existsSync(join(s.p.dir, "assets", "looks"))).toBe(false);
  });

  test("wait: false answers {job, rev} (its id, #571 item 4; the head it draws, #688) at once and the job ends with the same result", async () => {
    const s = await setup();
    const answer = (await Effect.runPromise(s.look({ at: ["0", "1/10"], size: { width: 40, height: 24 }, wait: false }))) as { job: string; rev: number };
    expect(answer).toEqual({ job: answer.job, rev: 1 });
    expect(await Effect.runPromise(s.t.engine.get(answer.job))).toMatchObject({ kind: "media.look", family: "media", project: s.p.engine.projectId });
    const done = await s.t.wait(answer.job);
    if (done.state === "failed" && done.error?.code === "GPU_UNAVAILABLE" && !GPU_REQUIRED) return;
    expect(done.state).toBe("succeeded");
    // The same look again, waiting, is the same files (equal looks share their names).
    const again = (await rendered(s, { at: ["0", "1/10"], size: { width: 40, height: 24 } }))!;
    // the stored result keeps the worker's names (#771)
    expect(again.stills.map((f) => f.path)).toEqual((done.result as LookResult).frames.map((f) => f.file));
  });

  test("the job carries the head it read, as ids", async () => {
    const s = await setup();
    const answer = (await Effect.runPromise(s.look({ wait: false }))) as { job: string };
    expect((await Effect.runPromise(s.t.engine.get(answer.job))).params).toMatchObject({ projectId: s.p.engine.projectId, branch: "main", rev: 1, timeline: "tl1", at: ["0"], outName: "look" });
    await s.t.wait(answer.job);
  });
});

/** The decoder the worker opens first for an 8-bit AV1 stream, by the report. */
function av1Decoder(c: MediaCapabilities): { name: string; hw: boolean } {
  const row = c.codecs.find((v) => v.codec === "av1" && v.bitDepth === 8);
  const d = row?.backends.find((b) => b.direction === "decode");
  return { name: d?.name ?? "dav1d", hw: d?.hw ?? false };
}

describe("media.capabilities", () => {
  test("the worker answers codecs, the GPU and its versions; the answer is kept", async () => {
    const s = await setup();
    const caps = mediaCapabilities(s.deps);
    const first = await Effect.runPromise(caps(OWNER)).catch((e: FinError) => {
      if (noGpu(e)) return undefined;
      throw e;
    });
    if (first === undefined) return;
    const c: MediaCapabilities = first;
    // v2 (6B-1 Task 8): rows per codec, profile and bit depth, measured by the probe.
    const av1 = c.codecs.filter((v) => v.codec === "av1");
    expect(av1).toHaveLength(2);
    for (const row of av1) {
      expect(row.decode).not.toBe("none");
      expect(row.encode).toBe("sw");
      expect(row.backends.map((b) => b.name)).toEqual(expect.arrayContaining(["dav1d", "svt-av1"]));
    }
    // No built-in HEVC encoder anywhere: the codec plugin's guidance.
    expect(c.codecs.find((v) => v.codec === "hevc")).toMatchObject({ encode: "none", guidance: expect.arrayContaining([expect.objectContaining({ code: "codecPlugin" })]) });
    if (process.platform === "linux") {
      // Each line names its direction: Finisher has no H.264 decoder or encoder on Linux, so both
      // are the codec plugin's (6B-2 Task 10, OD1).
      expect(c.codecs.find((v) => v.codec === "h264")).toMatchObject({
        decode: "none",
        encode: "none",
        guidance: [
          { code: "codecPlugin", direction: "decode", fix: expect.stringContaining("codec plugin decodes them") },
          { code: "codecPlugin", direction: "encode", fix: expect.stringContaining("codec plugin exports H.264") },
        ],
      });
      // VP9 decodes in software through libvpx (6B-2 Task 9).
      const vp9 = c.codecs.find((v) => v.codec === "vp9");
      expect(vp9).toMatchObject({
        decode: "sw",
        backends: [{ name: "libvpx", class: "software", direction: "decode", hw: false }],
      });
      // No guidance: the worker leaves an empty list off the wire.
      expect(vp9).not.toHaveProperty("guidance");
      expect(c.encoders).toEqual([expect.objectContaining({ backend: "svt-av1", hw: false })]);
    }
    // A macOS VM (a CI runner: kern.hv_vmm_present 1) has no VideoToolbox hardware; only a
    // real Mac is asked for it, as fin-codecs' apple_av1_gate_hw does (#228).
    if (process.platform === "darwin" && !macVm()) {
      expect(c.codecs.find((v) => v.codec === "h264")).toMatchObject({ decode: "hw", encode: "hw" });
      const vt = c.encoders.find((e) => e.backend === "videotoolbox" && e.codec === "h264");
      expect(vt).toMatchObject({ hw: true, class: "os" });
      expect(vt?.sessionLimit).toBeGreaterThanOrEqual(1);
    }
    // The host's worker profile decides it (a Landlock host applies it since #424; #737).
    expect(c.worker).toEqual({ version: expect.stringMatching(/^\d+\.\d+\.\d+/), renderVersion: 5, sandbox: workerSandbox(s), shaderDigest: expect.stringMatching(/^[0-9a-f]{16}$/), qualityCheck: 3 });
    expect(c.gpu === null || typeof c.gpu?.vendor === "number").toBe(true);
    const jobs = s.t.engine.list({}).jobs.filter((j) => j.kind === "media.capabilities").length;
    expect(await Effect.runPromise(caps(OWNER))).toEqual(first);
    expect(s.t.engine.list({}).jobs.filter((j) => j.kind === "media.capabilities").length).toBe(jobs);
  });

  test("a failed ask is kept for a while, then asked again", async () => {
    let calls = 0;
    const failing = {
      submit: () => {
        calls++;
        return Effect.fail(toFinError(Object.assign(new Error("busy"), { finNode: true, code: "JOB_QUEUE_FULL", details: { limit: 1 } })));
      },
      wait: () => Effect.die("unreachable"),
    };
    let clock = 0;
    const caps = mediaCapabilities({ engine: failing, now: () => clock });
    expect((await failure(caps(OWNER))).code).toBe("JOB_QUEUE_FULL");
    // Within the keep (6D re-check O-c) the failure is answered at once.
    expect((await failure(caps(OWNER))).code).toBe("JOB_QUEUE_FULL");
    expect(calls).toBe(1);
    clock += FAILED_KEEP_MS;
    expect((await failure(caps(OWNER))).code).toBe("JOB_QUEUE_FULL");
    expect(calls).toBe(2);
  });
});

describe("media diagnostics (Task 14)", () => {
  test("with diagnostics on, a look's job.done carries media and the worker's stats are forwarded", async () => {
    const s = await setup({ diagnostics: () => true });
    const r = await rendered(s, { at: ["0", "1/10"], size: { width: 80, height: 45 } });
    if (r === undefined) return;
    const done = await until(() => s.t.sink.done.find((d) => d.kind === "media.look"));
    const m = done.extra?.["media"] as Record<string, unknown>;
    // The worker's first AV1 decoder (VideoToolbox on an M3 or later, else dav1d; 6B-1 Task 8).
    const decoder = av1Decoder(await Effect.runPromise(mediaCapabilities(s.deps)(OWNER)));
    expect(m).toMatchObject({ codec: "av1", backend: decoder.name, hw: decoder.hw, resolution: "sd", frames: 2, copyPath: "copy" });
    expect(typeof m["rtFactorMilli"]).toBe("number");
    expect(typeof m["cacheHit"]).toBe("boolean");
    const stats = await until(() => (s.t.sink.forwarded.some((f) => f.kind === "render.stats") ? s.t.sink.forwarded.filter((f) => f.kind === "render.stats") : undefined));
    const phases = stats.map((f) => (f.payload as { phase: string }).phase).sort();
    expect(phases).toEqual(expect.arrayContaining(["composite", "decode", "readback"]));
    expect(stats.every((f) => f.origin.family === "media")).toBe(true);
    // Nothing a user wrote, and no adapter name, is in what the family sent.
    const sent = JSON.stringify([m, stats.map((f) => f.payload)]);
    expect(sent).not.toContain(s.p.dir);
    expect(sent).not.toContain(r.adapter.name);
  });

  test("media.capabilities is forwarded once per server run, with numeric GPU ids", async () => {
    const s = await setup({ diagnostics: () => true });
    const caps = mediaCapabilities(s.deps);
    const first = await Effect.runPromise(caps(OWNER)).catch((e: FinError) => {
      if (noGpu(e)) return undefined;
      throw e;
    });
    if (first === undefined) return;
    const sent = await until(() => (s.t.sink.forwarded.some((f) => f.kind === "media.capabilities") ? s.t.sink.forwarded.filter((f) => f.kind === "media.capabilities") : undefined));
    await Effect.runPromise(caps(OWNER));
    expect(s.t.sink.forwarded.filter((f) => f.kind === "media.capabilities")).toHaveLength(1);
    const event = sent[0]?.payload as { gpu?: Record<string, unknown>; sandbox: string; copyPath: string };
    expect(event).toMatchObject({ sandbox: workerSandbox(s), copyPath: "copy" });
    // v2 (6B-1 Task 19): rows per codec, profile and bit depth; the encoders; the audio rows.
    expect(event).toMatchObject({
      codecs: expect.arrayContaining([expect.objectContaining({ codec: "av1", profile: "main", bitDepth: 10, decode: expect.stringMatching(/^(sw|hw)$/) })]),
      encoders: expect.arrayContaining([expect.objectContaining({ backend: "svt-av1", class: "software", codec: "av1" })]),
      // AAC-LC: Linux's own (6C), AudioToolbox on macOS (6C Task 15), Media Foundation on Windows (#492).
      audio: expect.arrayContaining([expect.objectContaining({ codec: "aac", decode: "sw" })]),
    });
    const gpu = first.gpu;
    if (gpu != null) {
      expect(event.gpu).toMatchObject({ vendorId: gpu.vendor, deviceId: gpu.device, software: gpu.software });
      expect(JSON.stringify(event)).not.toContain(gpu.name);
    }
  });

  test("with diagnostics off nothing media-specific is built or forwarded", async () => {
    const s = await setup();
    const r = await rendered(s, { size: { width: 80, height: 45 } });
    if (r === undefined) return;
    await Effect.runPromise(mediaCapabilities(s.deps)(OWNER));
    const done = await until(() => s.t.sink.done.find((d) => d.kind === "media.look"));
    expect(done.extra ?? {}).not.toHaveProperty("media");
    expect(s.t.sink.forwarded).toEqual([]);
    expect(r.stats.media).toBeUndefined();
  });
});

/** Whether this Mac is a virtual machine (`kern.hv_vmm_present`), whose VideoToolbox has no hardware. */
function macVm(): boolean {
  try {
    return execFileSync("sysctl", ["-n", "kern.hv_vmm_present"], { encoding: "utf8" }).trim() === "1";
  } catch {
    return false;
  }
}
