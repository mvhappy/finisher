// The job-input materialiser seam (#327, arch D38; plan 2026-11-23-arch-job-inputs.md Task 5):
// a family's materialiser binds a job's inputs from its `prepare`; the grants stay with the job,
// host-only, and never reach the worker; the worker gets the kind's projection of the params;
// `collect` runs before `onSucceeded` and `release` after the job's directory goes (a cancel
// during `prepare` and a crash between `collect` and `onSucceeded` included, #654); a retry that
// reuses a prepared directory reuses its grants. The local materialiser's request is checked
// against a stub of `materialiseMediaInputs`.
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { HostMsg, JobSpawnRequest, PcmParams } from "@finisher/core-types";
import { mediaPcmPlan, validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { INPUT_READS, type JobInputMaterialiser, localJobInputMaterialiser, type Materialised, type MaterialiseJob, type MaterialiseRequest, workerExtra } from "../src/jobs/materialiser.ts";
import { mediaLookKind, registerMediaFamily } from "../src/jobs/kinds/media.look.ts";
import { MEDIA_PCM, mediaPcmKind } from "../src/jobs/kinds/media.pcm.ts";
import { mediaPreviewFramesKind } from "../src/jobs/kinds/media.previewFrames.ts";
import { mediaProxyKind } from "../src/jobs/kinds/media.proxy.ts";
import { mediaRenderKind, renderWorkerParams } from "../src/jobs/kinds/media.render.ts";
import { FakeHost } from "./support/fake-host.ts";
import { closeTestEngines, run, testEngine, until } from "./support/jobs.ts";
import { fakeFp2 } from "./support/media.ts";

afterEach(async () => {
  await closeTestEngines();
});

const READS = ["/srv/project/media/clip.mov", "/srv/cache/ab/abab/proxy.mp4"];

/**
 * A materialiser that records what it is asked, in order; `write`: it writes an empty input list
 * and binding, as a real one does (a media kind maps both files).
 */
function stub(answer: Materialised = { reads: READS, absent: [] }, write = false) {
  const calls: string[] = [];
  const jobs: MaterialiseJob[] = [];
  const m: JobInputMaterialiser = {
    materialise: (job) =>
      Effect.sync(() => {
        calls.push("materialise");
        jobs.push(job);
        if (write) {
          mkdirSync(job.inDir, { recursive: true });
          writeFileSync(join(job.inDir, "inputs.json"), JSON.stringify({ version: 1, inputs: [] }));
          writeFileSync(join(job.inDir, "inputs.local.json"), JSON.stringify({ version: 1, inputs: {} }));
        }
        return answer;
      }),
    collect: () => Effect.sync(() => void calls.push("collect")),
    release: (id) => Effect.sync(() => void calls.push(`release:${id}`)),
  };
  return { m, calls, jobs };
}

/** `s`'s `release`, recording first whether the job's directory under `serverData` is gone. */
function recordGone(s: ReturnType<typeof stub>, serverData: () => string): void {
  const release = s.m.release;
  (s.m as { release: JobInputMaterialiser["release"] }).release = (id) => {
    s.calls.push(`gone:${!existsSync(join(serverData(), "jobs", id))}`);
    return release(id);
  };
}

/** A cold worker of `family` (`test.warm`'s) that answers each `start` (crashing the first `crashFirst` of them). */
function host(crashFirst = 0, family = "test", kind = "test.warm") {
  const starts: Array<Extract<HostMsg, { t: "start" }>> = [];
  const spawns: JobSpawnRequest[] = [];
  const fake = new FakeHost((h, proc, req) => {
    spawns.push(req);
    h.emit({ type: "hello", proc, hello: { v: 1, minor: 0, role: "worker", family, kinds: [{ kind, version: 1 }], warm: false, pid: 1000 + proc } });
  });
  fake.onSend = (h, proc, msg: HostMsg) => {
    if (msg.t !== "start") return;
    starts.push(msg);
    if (starts.length <= crashFirst) return h.exit(proc, { reason: "exited", code: 139 });
    h.emit({ type: "message", proc, msg: { t: "result", job: msg.job.id, value: { value: null, pid: 1000 + proc, served: 1 } } });
    h.exit(proc, { reason: "exited", code: 0 });
  };
  return { fake, starts, spawns };
}

const readGrants = (r: JobSpawnRequest) => (r.grants ?? []).filter((g) => g.mode === "read").map((g) => g.path);

/** Every string anywhere in `v`. */
function strings(v: unknown, out: string[] = []): string[] {
  if (typeof v === "string") out.push(v);
  else if (Array.isArray(v)) for (const x of v) strings(x, out);
  else if (v !== null && typeof v === "object") for (const x of Object.values(v)) strings(x, out);
  return out;
}

describe("the materialiser seam", () => {
  test("start carries no host path beyond the job directory, and grants equal the materialiser's reads", async () => {
    const { fake, starts, spawns } = host();
    const s = stub();
    const t = await testEngine({
      jobHost: fake.factory,
      testKinds: {
        families: { test: { materialiser: s.m } },
        overrides: {
          "test.warm": {
            warm: false,
            prepare: (ctx) => Effect.map(ctx.materialise!({ projectId: "p1" }), () => ({ extra: { planSamples: ["x"] } })),
            // The destination is the host's: the worker gets the rest.
            workerParams: (p: unknown) => ({ value: { kept: (p as { value: { kept: number } }).value.kept } }),
          },
        },
      },
    });
    const v = await t.runJob("test.warm", { value: { kept: 1, dest: "/elsewhere/out" } });
    expect(v.state).toBe("succeeded");
    expect(s.calls[0]).toBe("materialise");
    expect(s.jobs[0]).toMatchObject({ id: v.id, kind: "test.warm", family: "test", placement: "local" });
    const start = starts[0]!;
    expect(start.job.params).toEqual({ value: { kept: 1 } });
    expect(start.job.extra).toEqual({ planSamples: ["x"] });
    const leaked = strings([start.job.params, start.job.extra]).filter((x) => x.startsWith("/"));
    expect(leaked).toEqual([]);
    expect(readGrants(spawns[0]!)).toEqual(expect.arrayContaining(READS));
  });

  test("collect runs before onSucceeded and release after the directory is deleted", async () => {
    const { fake } = host();
    const s = stub();
    const t = await testEngine({
      jobHost: fake.factory,
      testKinds: {
        families: { test: { materialiser: s.m } },
        overrides: {
          "test.warm": {
            warm: false,
            prepare: (ctx) => Effect.map(ctx.materialise!({}), () => ({ extra: {} })),
            onSucceeded: () => Effect.sync(() => void s.calls.push("onSucceeded")),
          },
        },
      },
    });
    recordGone(s, () => t.serverData);
    const v = await t.runJob("test.warm", { value: 1 });
    expect(v.state).toBe("succeeded");
    await until(() => s.calls.find((c) => c.startsWith("release:")));
    expect(s.calls).toEqual(["materialise", "collect", "onSucceeded", "gone:true", `release:${v.id}`]);
  });

  test("a cancel during prepare releases what was bound once the directory is gone", async () => {
    const { fake, starts } = host();
    const s = stub();
    let bound: () => void = () => undefined;
    const binding = new Promise<void>((r) => (bound = r));
    const t = await testEngine({
      jobHost: fake.factory,
      testKinds: {
        families: { test: { materialiser: s.m } },
        overrides: {
          // Bound, then still preparing when the cancel comes.
          "test.warm": { warm: false, prepare: (ctx) => Effect.flatMap(ctx.materialise!({}), () => Effect.andThen(Effect.sync(bound), Effect.never)) },
        },
      },
    });
    recordGone(s, () => t.serverData);
    const v = await t.submit("test.warm", { value: 1 });
    await binding;
    await run(t.engine.cancel(v.id));
    expect((await t.wait(v.id)).state).toBe("cancelled");
    await until(() => s.calls.find((c) => c.startsWith("release:")));
    expect(s.calls).toEqual(["materialise", "gone:true", `release:${v.id}`]);
    expect(starts).toEqual([]);
  });

  test("a crash between collect and onSucceeded: the next start collects again, runs the hook, then releases", async () => {
    const data = realpathSync(mkdtempSync(join(tmpdir(), "fin-materialise-crash-")));
    try {
      const first = host();
      const s1 = stub();
      const t1 = await testEngine({
        serverData: data,
        jobHost: first.fake.factory,
        testKinds: {
          families: { test: { materialiser: s1.m } },
          overrides: {
            // `out/` collected; the hook never ends before the crash.
            "test.warm": { warm: false, prepare: (ctx) => Effect.map(ctx.materialise!({}), () => ({ extra: {} })), onSucceeded: () => Effect.never },
          },
        },
      });
      const v = await t1.submit("test.warm", { value: 1 });
      await until(() => s1.calls.includes("collect") && t1.jobs.row(v.id)?.phase === "hooks");
      await t1.crash();
      expect(s1.calls).toEqual(["materialise", "collect"]);
      const second = host();
      const s2 = stub();
      // The restart's recovery runs the hook while the engine starts.
      recordGone(s2, () => data);
      const t2 = await testEngine({
        serverData: data,
        jobHost: second.fake.factory,
        testKinds: {
          families: { test: { materialiser: s2.m } },
          overrides: { "test.warm": { warm: false, onSucceeded: () => Effect.sync(() => void s2.calls.push("onSucceeded")) } },
        },
      });
      expect((await t2.wait(v.id)).state).toBe("succeeded");
      await until(() => s2.calls.find((c) => c.startsWith("release:")));
      // The directory was kept for the hook; nothing is bound again and no worker starts.
      expect(s2.calls).toEqual(["collect", "onSucceeded", "gone:true", `release:${v.id}`]);
      expect([first.starts.length, second.starts.length]).toEqual([1, 0]);
    } finally {
      await closeTestEngines();
      rmSync(data, { recursive: true, force: true });
    }
  });

  test("a real kind's start: its worker params, and an extra that holds no grant", async () => {
    const data = realpathSync(mkdtempSync(join(tmpdir(), "fin-materialise-start-")));
    try {
      const { fake, starts, spawns } = host(0, "media", MEDIA_PCM);
      const s = stub(undefined, true);
      const t = await testEngine({
        serverData: data,
        jobHost: fake.factory,
        register: (k) => {
          registerMediaFamily(k, { serverData: data, projects: {} as never, materialiser: s.m });
          k.registerKind(mediaPcmKind({ serverData: data, projects: { onBranch: () => Effect.die("unused") }, cache: () => undefined }));
        },
      });
      const fp = fakeFp2("lib");
      const plan = mediaPcmPlan({ fingerprint: fp, recipe: "pcm16m", channels: 1, duration: "1" });
      const file = { library: "L1", input: "library:L1", root: "/Volumes/Library", rel: { components: ["Y2xpcC53YXY="] }, expect: { size: 1, mtimeNs: "1" }, hydrate: true };
      const params: PcmParams = { fingerprint: fp, recipe: "pcm16m", layout: plan.layout, decoderClass: plan.decoderClass, key: plan.key, file };
      // The catalogue's facts are required where the host takes the params.
      const { expect: _e, ...noExpect } = file;
      expect(validateJobParams(MEDIA_PCM, 1, { ...params, file: noExpect })).toMatchObject({ ok: false });
      const v = await t.submit(MEDIA_PCM, params);
      await until(() => starts.length > 0);
      const start = starts[0]!;
      // The kind's projection: the file by its library's input and raw `rel`, no catalogue fact.
      expect(start.job.params).toEqual({ fingerprint: fp, recipe: "pcm16m", layout: plan.layout, decoderClass: plan.decoderClass, key: plan.key, file: { library: "L1", input: "library:L1", rel: file.rel } });
      // The grants are the materialiser's, host-only: on the spawn and the row, never in `start`.
      expect(start.job.extra ?? {}).toEqual({});
      expect(strings([start.job.params, start.job.extra]).filter((x) => x.startsWith("/"))).toEqual([]);
      expect(readGrants(spawns[0]!)).toEqual(expect.arrayContaining(READS));
      expect((t.jobs.row(v.id)?.extra as Record<string, unknown> | undefined)?.[INPUT_READS]).toEqual([...READS].sort());
      await t.wait(v.id);
    } finally {
      await closeTestEngines();
      rmSync(data, { recursive: true, force: true });
    }
  });

  test("a retry reuses the binding of its prepared directory", async () => {
    const { fake, spawns } = host(1);
    const s = stub();
    let prepared = 0;
    const t = await testEngine({
      jobHost: fake.factory,
      testKinds: {
        families: { test: { materialiser: s.m } },
        overrides: {
          "test.warm": {
            warm: false,
            maxAttempts: 2,
            prepare: (ctx) => Effect.map(ctx.materialise!({}), () => (prepared++, { extra: {} })),
          },
        },
      },
    });
    const v = await t.runJob("test.warm", { value: 1 });
    expect([v.state, v.attempts]).toEqual(["succeeded", 2]);
    expect(prepared).toBe(1);
    const workers = spawns.filter((r) => r.role === "worker");
    expect(workers).toHaveLength(2);
    expect(readGrants(workers[1]!)).toEqual(readGrants(workers[0]!));
    expect(readGrants(workers[1]!)).toEqual(expect.arrayContaining(READS));
  });

  test("a family with no materialiser cannot bind", async () => {
    const { fake } = host();
    const t = await testEngine({
      jobHost: fake.factory,
      testKinds: { overrides: { "test.warm": { warm: false, maxAttempts: 1, prepare: (ctx) => Effect.map(ctx.materialise!({}), () => ({ extra: {} })) } } },
    });
    const v = await t.runJob("test.warm", { value: 1 });
    expect(v.state).toBe("failed");
    expect(v.error).toMatchObject({ code: "JOB_FAILED", details: { reason: "noMaterialiser" } });
  });

  test("a worker's extra holds no grant, the materialiser's nor a pre-#327 row's", () => {
    expect(workerExtra({ planSamples: [1], reads: ["/a"], $inputReads: ["/b"] })).toEqual({ planSamples: [1] });
    expect(workerExtra(undefined)).toBeUndefined();
  });
});

describe("the local materialiser", () => {
  test("asks fin-node for the job's roots, legacy strings, font cache, cache root and library files", async () => {
    const asked: Array<{ inDir: string; body: Record<string, unknown> }> = [];
    const m = localJobInputMaterialiser({
      rootsOf: (id) => (id === "p1" ? { project: "/proj", libraries: {}, folders: {} } : undefined),
      libraryRoot: (id) => (id === "L1" ? "/libs/one" : undefined),
      cache: () => ({ root: "/sd/cache/media" }) as never,
      bind: async (inDir, request) => {
        asked.push({ inDir, body: JSON.parse(request) as Record<string, unknown> });
        return JSON.stringify({ reads: ["/libs/one", "/proj/a.mov"], absent: [{ input: "asset:a2", reason: "escapes" }] });
      },
      canonical: async (paths) => [...paths].sort(),
    });
    const job: MaterialiseJob = { id: "j1", kind: "media.look", family: "media", inDir: "/sd/jobs/j1/in", placement: "local" };
    const got = await Effect.runPromise(
      m.materialise(job, {
        projectId: "p1",
        legacy: { a1: "/Users/x/a.mov" },
        fontCache: "/sd/fonts",
        libraries: { L1: { expect: { size: 1 }, hydrate: true, reads: async (root) => [`${root}/sub/file.mov`] }, L2: { expect: {}, hydrate: false } },
      }),
    );
    expect(asked).toEqual([
      {
        inDir: "/sd/jobs/j1/in",
        body: {
          roots: { project: "/proj", libraries: {}, folders: {} },
          legacy: { a1: "/Users/x/a.mov" },
          fontCache: "/sd/fonts",
          cacheRoot: "/sd/cache/media",
          // A library this server has no root for is left unbound (`unmapped`).
          libraries: { L1: { root: "/libs/one", expect: { size: 1 }, hydrate: true } },
        },
      },
    ]);
    // A library file's narrower grant replaces its root's.
    expect(got).toEqual({ reads: ["/libs/one/sub/file.mov", "/proj/a.mov"], absent: [{ input: "asset:a2", reason: "escapes" }] });
    // A library root the params carry (host-only) wins; the kind's roots JSON wins over `rootsOf`.
    await Effect.runPromise(m.materialise(job, { roots: JSON.stringify({ project: "/other", libraries: {}, folders: {} }), libraries: { L9: { root: "/libs/nine", expect: {}, hydrate: false } } }));
    expect(asked[1]!.body).toMatchObject({ roots: { project: "/other" }, libraries: { L9: { root: "/libs/nine" } } });
  });
});

describe("the media kinds' projections", () => {
  const library = { library: "L1", input: "library:L1", root: "/Volumes/Library", rel: { components: [] }, expect: { size: 1, mtimeNs: "1" }, hydrate: false };
  const none = () => undefined;

  test("a library proxy's and a library PCM's worker params carry no root and no catalogue fact", () => {
    const proxy = mediaProxyKind({ serverData: "/sd", projects: { onBranch: () => Effect.die(0) } as never, cache: none, report: none });
    const pcm = mediaPcmKind({ serverData: "/sd", projects: { onBranch: () => Effect.die(0) } as never, cache: none });
    const p = { fingerprint: "fp", key: "k".repeat(64), file: library };
    for (const k of [proxy, pcm] as Array<{ workerParams?: (p: never) => unknown }>) {
      const worker = k.workerParams!(p as never) as { file: Record<string, unknown> };
      // `expect` and `hydrate` are the binding's (`in/inputs.local.json`), which the worker reads (#654).
      expect(worker.file).toEqual({ library: "L1", input: "library:L1", rel: { components: [] } });
      expect(strings(worker).filter((x) => x.startsWith("/"))).toEqual([]);
    }
  });

  test("a look and a preview bind under the roots their prepare resolved under", async () => {
    const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-materialise-roots-")));
    try {
      const resolved = JSON.stringify({ project: "/at-prepare", libraries: {}, folders: {} });
      const projects = {
        prepareMediaJob: () => Effect.succeed({ rev: 1, planSamples: [], legacy: {}, roots: resolved }),
        // The registry's roots now: moved since the prepare.
        rootsOf: () => ({ project: "/moved-since", libraries: {}, folders: {} }),
        dirOf: none,
      };
      const look = mediaLookKind({ serverData: sd, projects });
      const preview = mediaPreviewFramesKind({ serverData: sd, projects, cache: none } as never);
      const params = { projectId: "p1", branch: "main", timeline: "tl1", at: ["0"], outName: "look", outDir: "/elsewhere" };
      for (const [i, k] of [look, preview].entries()) {
        const asked: MaterialiseRequest[] = [];
        const materialise = (r: MaterialiseRequest) => Effect.sync(() => (asked.push(r), { reads: [], absent: [] }));
        const job = { id: `01ROOTS${i}`, params };
        mkdirSync(join(sd, "jobs", job.id), { recursive: true });
        const r = await Effect.runPromise(Effect.result(k.prepare!({ job, attempt: 1, open: () => Promise.reject(new Error("no")), materialise } as never)));
        expect(r._tag).toBe("Success");
        expect(asked.map((a) => a.roots)).toEqual([resolved]);
      }
    } finally {
      rmSync(sd, { recursive: true, force: true });
    }
  });

  test("a look's and a render's worker params carry no destination", () => {
    const look = mediaLookKind({ serverData: "/sd", projects: { prepareMediaJob: () => Effect.die(0), dirOf: none } });
    const p = { timeline: "tl1", at: ["0"], outName: "look", outDir: "/Users/someone/elsewhere", projectId: "p", branch: "main" };
    expect(strings(look.workerParams!(p as never))).not.toContain("/Users/someone/elsewhere");
    const r = { projectId: "p", branch: "main", rev: 1, timeline: "tl1", from: "0", to: "1", out: "/Volumes/Out/x.mp4" };
    expect(renderWorkerParams(r as never)).toEqual({ projectId: "p", branch: "main", rev: 1, timeline: "tl1", from: "0", to: "1" });
  });

  test("a render whose original is bound absent fails ORIGINALS_MISSING before its worker starts", async () => {
    const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-materialise-")));
    try {
      mkdirSync(join(sd, "jobs", "01ABSENT"), { recursive: true });
      const prepared = { rev: 1, planSamples: [], audioPlan: "0".repeat(64), legacy: {}, sizeCap: 1 << 20 };
      const k = mediaRenderKind({ serverData: sd, projects: { onBranch: () => Effect.succeed(prepared), dirOf: none } as never });
      const job = { id: "01ABSENT", params: { projectId: "p1", branch: "main", rev: 1, timeline: "tl1", from: "0", to: "1" } };
      const materialise = () => Effect.succeed({ reads: [], absent: [{ input: "asset:a1", reason: "changed" }, { input: "fonts", reason: null }] });
      const r = await Effect.runPromise(Effect.result(k.prepare!({ job, attempt: 1, open: () => Promise.reject(new Error("no")), materialise } as never)));
      expect(r._tag).toBe("Failure");
      expect((r as { failure: { code: string; details: unknown } }).failure).toMatchObject({ code: "ORIGINALS_MISSING", details: { assets: [{ asset: "a1", reason: "missing" }] } });
    } finally {
      rmSync(sd, { recursive: true, force: true });
    }
  });
});
