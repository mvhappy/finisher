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
import type { FinError, Principal, Probe } from "@finisher/contracts";
import type { MediaProbeParams } from "@finisher/core-types";
import { probe as nativeProbe, validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { assetProbe } from "../src/handlers-asset.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.look.ts";
import { MEDIA_PROBE, MEDIA_PROBE_MEMORY, mediaProbeKind, probeRequest } from "../src/jobs/kinds/media.probe.ts";
import { inProcessLimit, mediaProbeWorker } from "../src/media/probe-worker.ts";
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
async function setup() {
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
  };
  const probe = (path: string, as?: "matte") => Effect.runPromise(assetProbe(deps, LOCAL, "p1", path, as));
  const fail = (path: string) => Effect.runPromise(Effect.flip(assetProbe(deps, LOCAL, "p1", path))) as Promise<FinError>;
  return { t, deps, probe, fail, submitted };
}

describe("the kind", () => {
  test("cold, cpu, one attempt, 60 s, 3 GiB resident; its params are fin-media's", () => {
    const k = mediaProbeKind();
    expect(k).toMatchObject({ kind: MEDIA_PROBE, version: 1, family: "media", resources: ["cpu"], warm: false, timeoutS: 60, maxAttempts: 1, memory: MEDIA_PROBE_MEMORY });
    expect(MEDIA_PROBE_MEMORY).toEqual({ fixedMiB: 3072, sampledMiB: 4096, commitMiB: 4096 });
    expect(k.files).toEqual([{ name: "in/inputs.json", mode: "read" }, { name: "in/inputs.local.json", mode: "read" }]);
    const ok: MediaProbeParams = { fingerprint: "fp2:ab", hash: true };
    expect(validateJobParams(MEDIA_PROBE, 1, ok)).toMatchObject({ ok: true });
    // A path is never a param: the host binds the file (`host.path`).
    expect(validateJobParams(MEDIA_PROBE, 1, { ...ok, path: "/etc/passwd" })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_PROBE, 1, { fingerprint: "" })).toMatchObject({ ok: false });
  });

  test("a path is bound as a legacy asset checked by the in-process fingerprint; a library file by its row, granted alone", () => {
    const p: MediaProbeParams = { fingerprint: "fp2:ab" };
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
});
