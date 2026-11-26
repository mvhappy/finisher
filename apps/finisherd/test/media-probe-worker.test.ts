// `media.probe` (readiness audit MEDIAIO-2 part 2, #224): the kind's shape (cold, cpu, one attempt,
// its limits, the file granted alone and never named in a worker's params), and the whole path
// through a real `fin-workers media`: `asset.probe` of a file over the in-process sample limit
// (1,048,576 a track) is refused in process before any table is expanded and answered by a cold
// worker with the fingerprint the in-process probe read; past the worker's limit (16 Mi) it is
// `MEDIA_LIMIT` without a job; without a job engine the in-process refusal stands; a file whose
// content is not the in-process fingerprint's is refused before the worker is granted it.
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobView, Principal, Probe } from "@finisher/contracts";
import type { MediaProbeParams } from "@finisher/core-types";
import { probe as nativeProbe, validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { assetProbe } from "../src/handlers-asset.ts";
import { mediaExportCheckKind } from "../src/jobs/kinds/media.exportCheck.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { MEDIA_PROBE, MEDIA_PROBE_MEMORY, mediaProbeDedupe, mediaProbeKind, PROBE_POOL, probeRequest } from "../src/jobs/kinds/media.probe.ts";
import { defaultPools } from "../src/jobs/pools.ts";
import { inProcessLimit, mediaProbeWorker, probeSource, workerBackedProbe } from "../src/media/probe-worker.ts";
import { makePcmService } from "../src/media/pcm.ts";
import { makeProxyService } from "../src/media/proxy.ts";
import { probeFor } from "../src/probe.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";
import { fastFingerprint } from "./support/media.ts";
import { writeSampleTableMp4 } from "./support/sample-tables.ts";

const IN_PROCESS = 1 << 20;
const WORKER = 1 << 24;
const LOCAL = { kind: "local", id: "local", human: true, projects: "*", scopes: [] } as unknown as Principal;
const projects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_: string, b: string) => Effect.succeed(b), branches: () => Effect.succeed([]) } as unknown as ChainProjects;

let work: string;
let over: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-media-probe-")));
  over = join(work, "over.mp4");
  writeSampleTableMp4(over, IN_PROCESS + 1);
});
afterEach(async () => {
  await closeTestEngines();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

/** A test engine whose media family runs `media.probe`, and `asset.probe` over it. */
async function setup(opts: { mediaProbeWaitMs?: number } = {}) {
  const serverData = mkdtempSync(join(work, "sd-"));
  const t: TestEngine = await testEngine({
    serverData,
    register: (r) => registerMediaKinds(r, { serverData, projects: { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined } }),
  });
  const submitted = () => new Set(t.events.filter((e) => e.type === "state" && e.job.kind === MEDIA_PROBE).map((e) => e.job.id)).size;
  const deps = {
    registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {}, generation: { incarnation: "i", n: 0 } }) },
    projects,
    mediaProbes: mediaProbeWorker({ engine: () => t.engine }),
    ...(opts.mediaProbeWaitMs === undefined ? {} : { mediaProbeWaitMs: opts.mediaProbeWaitMs }),
  };
  const jobs = () => t.events.filter((e) => e.type === "state" && e.job.kind === MEDIA_PROBE).map((e) => (e as { job: { project?: string } }).job);
  const probe = (path: string, as?: "matte") => Effect.runPromise(assetProbe(deps, LOCAL, "p1", path, as));
  const fail = (path: string) => Effect.runPromise(Effect.flip(assetProbe(deps, LOCAL, "p1", path))) as Promise<FinError>;
  return { t, deps, probe, fail, submitted, jobs };
}

describe("the kind", () => {
  test("cold, cpu, one attempt, 60 s, 3.5 GiB resident; its params are fin-media's", () => {
    const k = mediaProbeKind();
    expect(k).toMatchObject({ kind: MEDIA_PROBE, version: 1, family: "media", resources: ["cpu", "probe"], warm: false, timeoutS: 60, maxAttempts: 1, memory: MEDIA_PROBE_MEMORY });
    // Sized to the 16 Mi-sample cap (#224): two tracks at it peak at 2,701 MiB resident, 3,264 MiB
    // of heap with reallocations counted as copies.
    expect(MEDIA_PROBE_MEMORY).toEqual({ fixedMiB: 3584, sampledMiB: 5120, commitMiB: 5120 });
    expect(k.files).toEqual([{ name: "in/inputs.json", mode: "read" }, { name: "in/inputs.local.json", mode: "read" }]);
    const ok: MediaProbeParams = { fingerprint: "fp2:ab", source: "a".repeat(64), hash: true };
    expect(validateJobParams(MEDIA_PROBE, 1, ok)).toMatchObject({ ok: true });
    // A path is never a param: the host binds the file (`host.path`).
    expect(validateJobParams(MEDIA_PROBE, 1, { ...ok, path: "/etc/passwd" })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_PROBE, 1, { fingerprint: "" })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_PROBE, 1, { ...ok, source: "/m/a.mp4" })).toMatchObject({ ok: false });
    // One job per file and content, at most two at once (review S1), with media.exportCheck's
    // (#224: two at the cap fit twice the rule).
    expect(k.resources).toEqual(["cpu", "probe"]);
    expect(mediaExportCheckKind().resources).toEqual(["probe"]);
    expect(PROBE_POOL).toBe(2);
    for (const cores of [1, 8, 64]) expect(defaultPools(cores).size("probe")).toBe(PROBE_POOL);
    expect(mediaProbeDedupe(ok)).toBe(JSON.stringify([MEDIA_PROBE, "fp2:ab", "a".repeat(64), true]));
    expect(mediaProbeDedupe({ ...ok, source: "b".repeat(64) })).not.toBe(mediaProbeDedupe(ok));
    expect(probeSource({ via: "path" }, "/m/a.mp4")).toMatch(/^[0-9a-f]{64}$/);
    expect(probeSource({ via: "path" }, "/m/a.mp4")).not.toBe(probeSource({ via: "path" }, "/m/b.mp4"));
  });

  test("a path is bound as a legacy asset checked by the in-process fingerprint; a library file by its row, granted alone", () => {
    const p: MediaProbeParams = { fingerprint: "fp2:ab", source: "a".repeat(64) };
    expect(probeRequest(p, { path: "/m/a.mp4" })).toEqual({
      inputs: { version: 1, inputs: [{ name: "asset:probe", kind: "file", source: { type: "asset", asset: "probe", legacy: true }, identity: { fingerprint: "fp2:ab" } }] },
      roots: JSON.stringify({ project: "/m", libraries: {}, folders: {} }),
      legacy: { probe: "/m/a.mp4" },
    });
    expect(() => probeRequest(p, undefined)).toThrow();
    const file = { library: "l1", input: "library:l1", root: "/lib", rel: { components: [] }, expect: { size: 1, mtimeNs: "1" }, hydrate: false };
    const lib = probeRequest({ ...p, file }, undefined);
    expect(lib.inputs?.inputs[0]).toMatchObject({ name: "library:l1", source: { type: "library", library: "l1" } });
    expect(lib.libraries?.l1).toMatchObject({ root: "/lib", expect: file.expect, hydrate: false });
    expect(typeof lib.libraries?.l1?.reads).toBe("function");
    // The worker's params carry neither the root nor the catalogue's facts (#327, #654).
    const worker = mediaProbeKind().workerParams!({ ...p, file }) as MediaProbeParams;
    expect(worker.file).toEqual({ library: "l1", input: "library:l1", rel: { components: [] } });
  });
});

describe("in process", () => {
  test("a file over the limit is refused with what the worker needs; without a worker the refusal stands", async () => {
    const e = await Effect.runPromise(Effect.flip(probeFor(LOCAL, projects, "p1", over)));
    expect(inProcessLimit(e)).toBe(true);
    expect(e.details).toMatchObject({ limit: "maxSamples", max: IN_PROCESS, fingerprint: fastFingerprint(over), inProcessLimit: true });
    // A file at the limit is probed in process.
    const at = join(work, "at.mp4");
    writeSampleTableMp4(at, IN_PROCESS);
    const p = JSON.parse(await nativeProbe(at)) as Probe;
    expect(p.media?.video?.frames).toBe(IN_PROCESS);
  });
});

describe("through a real media worker", () => {
  test("a file over the in-process limit is probed by a cold worker with the in-process fingerprint", async () => {
    const s = await setup();
    const answer = await s.probe(over);
    expect(answer.kind).toBe("media");
    expect(answer.fingerprint).toBe(fastFingerprint(over));
    expect(answer.media?.video?.frames).toBe(IN_PROCESS + 1);
    expect(answer.contentHash).toMatch(/^blake3:[0-9a-f]{64}$/);
    expect(s.submitted()).toBe(1);
    // The job is the project's (review S3).
    expect(s.jobs().every((j) => j.project === "p1")).toBe(true);
    // As a matte too: the worker's probe, then `Probe::matte`.
    const matte = await s.probe(over, "matte");
    expect(matte.kind).toBe("matte");
    expect(matte.fingerprint).toBe(answer.fingerprint);
  }, 120_000);

  test("past the worker's limit the in-process probe answers MEDIA_LIMIT and submits nothing", async () => {
    const s = await setup();
    const huge = join(work, "huge.mp4");
    writeSampleTableMp4(huge, WORKER + 1);
    const e = await s.fail(huge);
    expect(e.code).toBe("MEDIA_LIMIT");
    expect(e.details).toMatchObject({ limit: "maxSamples", max: WORKER });
    expect(inProcessLimit(e)).toBe(false);
    expect(s.submitted()).toBe(0);
  }, 120_000);

  test("a file whose content is not the in-process fingerprint's is not granted", async () => {
    const s = await setup();
    const refused = { code: "MEDIA_LIMIT", message: "over", details: { limit: "maxSamples", inProcessLimit: true, fingerprint: "fp2:" + "0".repeat(64) } } as unknown as FinError;
    const e = await Effect.runPromise(Effect.flip(s.deps.mediaProbes.probe({ via: "path" }, over, refused)));
    expect(e.code).toBe("FILE_CHANGED");
    expect(s.submitted()).toBe(1);
  }, 120_000);

  test("concurrent probes of one file share one job (review S1)", async () => {
    const s = await setup();
    const [a, b] = await Promise.all([s.probe(over), s.probe(over)]);
    expect(a.fingerprint).toBe(b.fingerprint);
    expect(s.submitted()).toBe(1);
  }, 120_000);

  test("a deadline the in-process phase spent submits nothing (review S2)", async () => {
    const s = await setup({ mediaProbeWaitMs: 0 });
    const e = await s.fail(over);
    expect(e.code).toBe("WAIT_TIMEOUT");
    expect(s.submitted()).toBe(0);
  }, 120_000);
});

/** A project whose asset `a1` is the file `name` in `work`, as the proxy and PCM services read it. */
function registryOver(name: string, fingerprint: string) {
  const a1 = { kind: "media", fingerprint, location: { root: { kind: "project" }, path: name }, video: { width: 320, height: 180 }, audio: { sampleRate: 48_000, channels: 2 }, duration: String(IN_PROCESS + 1) + "/1000" };
  return {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    snapshot: () => Effect.succeed({ rev: 1, project: { assets: { a1 } }, generation: { incarnation: "i", n: 0 } }),
    dirOf: () => work,
  };
}

describe("planning an asset over the in-process limit (review B1)", () => {
  test("the proxy and PCM services read its probe through the worker", async () => {
    const s = await setup();
    const registry = registryOver("over.mp4", fastFingerprint(over));
    const proxies = makeProxyService({ registry: registry as never, engine: s.t.engine, capabilities: () => Effect.succeed({}), cache: () => undefined });
    const source = await Effect.runPromise(proxies.source("p1", "a1", "main"));
    expect(source).toMatchObject({ fingerprint: fastFingerprint(over) });
    const pcm = makePcmService({ registry: registry as never, engine: s.t.engine, cache: () => undefined });
    const exit = await Effect.runPromiseExit(pcm.planFeed("p1", "main", "a1"));
    // Planned, or refused for its codec: never the in-process limit.
    const refused = exit._tag === "Failure" ? JSON.stringify(exit.cause) : "";
    expect(refused).not.toContain("inProcessLimit");
    expect(s.submitted()).toBeGreaterThanOrEqual(1);
    expect(s.jobs().every((j) => j.project === "p1")).toBe(true);
  }, 120_000);

  test("the fallback takes only the in-process limit's refusal", async () => {
    const calls: string[] = [];
    const worker = { probe: () => Effect.sync(() => (calls.push("worker"), { kind: "media", fingerprint: "fp2:x", size: 1 } as Probe)) };
    const refused = { code: "MEDIA_LIMIT", message: "over", details: { limit: "maxSamples", inProcessLimit: true, fingerprint: "fp2:x" } };
    const over = workerBackedProbe(worker, async () => Promise.reject(Object.assign(new Error("over"), refused, { finNode: true })));
    expect(JSON.parse(await over("/m/a.mp4", "p1"))).toMatchObject({ fingerprint: "fp2:x" });
    const corrupt = workerBackedProbe(worker, async () => Promise.reject(Object.assign(new Error("bad"), { code: "MEDIA_CORRUPT", details: {}, finNode: true })));
    await expect(corrupt("/m/a.mp4")).rejects.toMatchObject({ code: "MEDIA_CORRUPT" });
    expect(calls).toEqual(["worker"]);
  });
});


describe("review of 53ea6edd1", () => {
  test("a probe asked again reads the kept answer; a changed file is probed again (item 1)", async () => {
    const s = await setup();
    const path = join(work, "again.mp4");
    writeSampleTableMp4(path, IN_PROCESS + 1);
    // The frame-feed service's probe: one per request.
    const feedProbe = workerBackedProbe(s.deps.mediaProbes);
    const first = await feedProbe(path, "p1");
    expect(await feedProbe(path, "p1")).toBe(first);
    expect(s.submitted()).toBe(1);
    writeSampleTableMp4(path, IN_PROCESS + 2);
    expect(JSON.parse(await feedProbe(path, "p1")).fingerprint).toBe(fastFingerprint(path));
    expect(s.submitted()).toBe(2);
  }, 120_000);

  test("a worker ended by its memory limit is MEDIA_LIMIT {reason: memory} with a fix (item 2)", async () => {
    const ended = (error: { code: string; message: string; details: unknown }) => ({
      submit: () => Effect.succeed({ id: "j1" } as JobView),
      wait: () => Effect.succeed([{ id: "j1", state: "failed", error } as unknown as JobView]),
    });
    const refused = { code: "MEDIA_LIMIT", message: "over", details: { limit: "maxSamples", inProcessLimit: true, fingerprint: "fp2:x" } } as unknown as FinError;
    const run = (engine: ReturnType<typeof ended>) => Effect.runPromise(Effect.flip(mediaProbeWorker({ engine: () => engine as never }).probe({ via: "path" }, "/m/a.mp4", refused)));
    for (const error of [
      { code: "WORKER_OOM", message: "killed", details: {} },
      { code: "WORKER_CRASHED", message: "the worker exited without an answer", details: { signal: "abrt", stderrTail: "memory allocation of 4294967296 bytes failed" } },
    ]) {
      const e = await run(ended(error));
      expect(e.code).toBe("MEDIA_LIMIT");
      expect(e.details).toMatchObject({ reason: "memory", path: "/m/a.mp4", job: "j1", cause: error.code });
      expect(e.fix).toBeTruthy();
    }
    // Any other crash is passed on as it is.
    const other = await run(ended({ code: "WORKER_CRASHED", message: "killed", details: { killed: "SIGKILL" } }));
    expect(other.code).toBe("WORKER_CRASHED");
  });
});
