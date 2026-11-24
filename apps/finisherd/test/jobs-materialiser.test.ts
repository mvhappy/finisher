// The job-input materialiser seam (#327, arch D38; plan 2026-11-23-arch-job-inputs.md Task 5):
// a family's materialiser binds a job's inputs from its `prepare`; the grants stay with the job,
// host-only, and never reach the worker; the worker gets the kind's projection of the params;
// `collect` runs before `onSucceeded` and `release` after the job's directory goes; a retry that
// reuses a prepared directory reuses its grants. The local materialiser's request is checked
// against a stub of `materialiseMediaInputs`.
import { existsSync } from "node:fs";
import type { HostMsg, JobSpawnRequest } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { type JobInputMaterialiser, localJobInputMaterialiser, type Materialised, type MaterialiseJob, workerExtra } from "../src/jobs/materialiser.ts";
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { mediaLookKind } from "../src/jobs/kinds/media.look.ts";
import { mediaPcmKind } from "../src/jobs/kinds/media.pcm.ts";
import { mediaProxyKind } from "../src/jobs/kinds/media.proxy.ts";
import { mediaRenderKind, renderWorkerParams } from "../src/jobs/kinds/media.render.ts";
import { FakeHost } from "./support/fake-host.ts";
import { closeTestEngines, testEngine, until } from "./support/jobs.ts";

afterEach(async () => {
  await closeTestEngines();
});

const READS = ["/srv/project/media/clip.mov", "/srv/cache/ab/abab/proxy.mp4"];

/** A materialiser that records what it is asked, in order. */
function stub(answer: Materialised = { reads: READS, absent: [] }) {
  const calls: string[] = [];
  const jobs: MaterialiseJob[] = [];
  const m: JobInputMaterialiser = {
    materialise: (job) =>
      Effect.sync(() => {
        calls.push("materialise");
        jobs.push(job);
        return answer;
      }),
    collect: () => Effect.sync(() => void calls.push("collect")),
    release: (id) => Effect.sync(() => void calls.push(`release:${id}`)),
  };
  return { m, calls, jobs };
}

/** A cold `test` worker that answers each `start` (crashing the first `crashFirst` of them). */
function host(crashFirst = 0) {
  const starts: Array<Extract<HostMsg, { t: "start" }>> = [];
  const spawns: JobSpawnRequest[] = [];
  const fake = new FakeHost((h, proc, req) => {
    spawns.push(req);
    h.emit({ type: "hello", proc, hello: { v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind: "test.warm", version: 1 }], warm: false, pid: 1000 + proc } });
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
    let dir = "";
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
    const m = s.m.release;
    (s.m as { release: JobInputMaterialiser["release"] }).release = (id) => {
      dir = `${t.serverData}/jobs/${id}`;
      s.calls.push(`gone:${!existsSync(dir)}`);
      return m(id);
    };
    const v = await t.runJob("test.warm", { value: 1 });
    expect(v.state).toBe("succeeded");
    await until(() => s.calls.find((c) => c.startsWith("release:")));
    expect(s.calls).toEqual(["materialise", "collect", "onSucceeded", "gone:true", `release:${v.id}`]);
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

  test("a library proxy's and a library PCM's worker params carry no root", () => {
    const proxy = mediaProxyKind({ serverData: "/sd", projects: { onBranch: () => Effect.die(0) } as never, cache: none, report: none });
    const pcm = mediaPcmKind({ serverData: "/sd", projects: { onBranch: () => Effect.die(0) } as never, cache: none });
    const p = { fingerprint: "fp", key: "k".repeat(64), file: library };
    for (const k of [proxy, pcm] as Array<{ workerParams?: (p: never) => unknown }>) {
      const worker = k.workerParams!(p as never) as { file: Record<string, unknown> };
      expect(worker.file).toEqual({ library: "L1", input: "library:L1", rel: { components: [] }, expect: { size: 1, mtimeNs: "1" }, hydrate: false });
      expect(strings(worker).filter((x) => x.startsWith("/"))).toEqual([]);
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
