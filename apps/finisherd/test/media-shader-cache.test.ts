// The shared GPU shader cache (spec 6 §26.7 answer 8): `finisherd` warms it with a
// `media.shaderCache` job, which fills a Mesa Fossilize database in its own `out/`, and only
// `finisherd` writes `<serverData>/gpu-shader-cache/` (it copies the validated database there).
// Media workers get the database files as read grants and Mesa's environment pointing at them
// (Mesa's own read-write cache in their private temp: a read-only cache directory disables
// itself on Mesa 25, which opens its `index` read-write in every mode). Unit rows: the
// environment, the publish (idempotent, a link or a foreign file refused, the old generation
// dropped), a new server reading the last one, other OSes untouched. The end-to-end row runs a
// real look under the Landlock profile (skipped without Landlock or a GPU unless
// `FIN_REQUIRE_LANDLOCK=1` / `FIN_REQUIRE_GPU=1`); what a confined worker cannot do there is
// `crates/fin-workers/tests/media_sandbox.rs`'s.
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import type { JobView } from "@finisher/contracts";
import type { JobSpawnRequest } from "@finisher/core-types";
import { Engine } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { toFinError } from "../src/errors.ts";
import { makeKindRegistry } from "../src/jobs/kinds.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.look.ts";
import { MEDIA_SHADER_CACHE, SHADER_CACHE_DIR, ShaderCache } from "../src/media/shader-cache.ts";
import type { ProjectRegistryShape } from "../src/projects.ts";
import { recordingHost } from "./support/fake-host.ts";
import { closeTestEngines, testEngine, until } from "./support/jobs.ts";
import { lookProject, makeAv1Fixture } from "./support/media.ts";

const LINUX = process.platform === "linux";
const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";
const MAGIC = Buffer.concat([Buffer.from([0x81]), Buffer.from("FOSSILIZEDB"), Buffer.from([0, 0, 0, 6])]);
const UP = "../".repeat(64);

let work: string;
const engines: Engine[] = [];
const savedReady = process.env.FIN_TEST_SANDBOX_READY;

beforeAll(() => {
  process.env.FIN_GPU ??= "software";
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-shader-cache-")));
});

afterEach(async () => {
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
  if (savedReady === undefined) delete process.env.FIN_TEST_SANDBOX_READY;
  else process.env.FIN_TEST_SANDBOX_READY = savedReady;
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

const serverData = () => realpathSync(mkdtempSync(join(work, "sd-")));

/** A warm job's `out/` as Mesa's single-file cache leaves it: the database, its index, Mesa's own `index`. */
function warmOutput(sd: string, id: string, body = "entries"): string {
  const job = join(sd, "jobs", id);
  const db = join(job, "out", "cache", "mesa_shader_cache_sf", "0d23d1bbc14a6152709e02aca3d41f6ec38fc7b9", "llvmpipe");
  mkdirSync(db, { recursive: true });
  writeFileSync(join(db, "foz_cache.foz"), Buffer.concat([MAGIC, Buffer.from(body)]));
  writeFileSync(join(db, "foz_cache_idx.foz"), Buffer.concat([MAGIC, Buffer.from("idx")]));
  writeFileSync(join(db, "index"), Buffer.alloc(64));
  return job;
}

/** Every file below `dir`, relative, with its bytes and modification time. */
function files(dir: string): Array<[string, string, number]> {
  const out: Array<[string, string, number]> = [];
  const walk = (d: string) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name);
      if (e.isDirectory()) walk(p);
      else out.push([relative(dir, p), readFileSync(p).toString("hex"), statSync(p).mtimeMs]);
    }
  };
  walk(dir);
  return out.sort();
}

describe("the environment and the grants", () => {
  test("nothing_is_added_before_a_cache_exists_or_off_linux", async () => {
    const sd = serverData();
    expect(new ShaderCache({ serverData: sd, warm: false }).spawn("/srv/jobs/j1/tmp")).toEqual({ env: {}, reads: [] });
    // A published cache on another OS: Mesa is a Linux driver here; nothing is added.
    const linux = new ShaderCache({ serverData: sd, warm: false, platform: "linux" });
    await linux.publish(warmOutput(sd, "j0"));
    for (const platform of ["darwin", "win32"] as const) {
      expect(new ShaderCache({ serverData: sd, warm: false, platform }).spawn("/srv/jobs/j1/tmp")).toEqual({ env: {}, reads: [] });
    }
  });

  test("a_media_worker_reads_the_database_read_only_with_mesa_s_own_cache_in_its_temp", async () => {
    const sd = serverData();
    const cache = new ShaderCache({ serverData: sd, warm: false, platform: "linux" });
    expect(await cache.publish(warmOutput(sd, "j0"))).toEqual({ dbs: 1 });
    const gen = cache.current()!.generation;
    const db = join(sd, SHADER_CACHE_DIR, gen, "db0");
    const tmp = join(sd, "jobs", "j1", "tmp");
    expect(cache.spawn(tmp)).toEqual({
      env: {
        MESA_SHADER_CACHE_DIR: tmp,
        MESA_DISK_CACHE_COMBINE_RW_WITH_RO_FOZ: "1",
        // Relative to Mesa's directory in `tmp`, up to the root and down to the database.
        MESA_DISK_CACHE_READ_ONLY_FOZ_DBS: UP + db.slice(1),
      },
      reads: [`${db}.foz`, `${db}_idx.foz`],
    });
    // The warm job's own: Mesa's single-file cache in its `out/`, nothing of the shared cache.
    expect(cache.warmEnv(join(sd, "jobs", "w1"))).toEqual({ MESA_DISK_CACHE_SINGLE_FILE: "1", MESA_SHADER_CACHE_DIR: join(sd, "jobs", "w1", "out", "cache") });
  });

  test("the_media_family_adds_them_and_the_warm_kind_is_registered", () => {
    const sd = serverData();
    const cache = new ShaderCache({ serverData: sd, warm: false, platform: "linux" });
    const r = makeKindRegistry();
    registerMediaKinds(r, { serverData: sd, projects: { prepareMediaJob: () => Effect.die(0), dirOf: () => undefined }, shaderCache: cache });
    expect(r.family("media")?.spawnExtras?.("/t")).toEqual({ env: {}, reads: [] });
    const k = r.kind(MEDIA_SHADER_CACHE);
    expect(k).toMatchObject({ family: "media", warm: false, defaultPriority: "background", qos: "background", maxAttempts: 1, files: [{ name: "out/", mode: "write" }] });
    expect(k?.spawnEnv?.({ job: "/sd/jobs/w", tmp: "/sd/jobs/w/tmp" })).toEqual(cache.warmEnv("/sd/jobs/w"));
  });
});

describe("publishing", () => {
  test("it_is_idempotent_keeps_one_generation_and_a_new_server_reads_it", async () => {
    const sd = serverData();
    const cache = new ShaderCache({ serverData: sd, warm: false, platform: "linux" });
    await cache.publish(warmOutput(sd, "j0", "first"));
    const first = cache.current()!.generation;
    await cache.publish(warmOutput(sd, "j1", "second"));
    await cache.publish(warmOutput(sd, "j1", "second"));
    const now = cache.current()!;
    expect(now.generation).not.toBe(first);
    const root = join(sd, SHADER_CACHE_DIR);
    expect(readdirSync(root).sort()).toEqual(["current.json", now.generation].sort());
    const db = readFileSync(join(root, now.generation, "db0.foz"));
    expect(db.subarray(MAGIC.length).toString()).toBe("second");
    // Read-only on disk too (a second fence beside the sandbox's).
    expect(statSync(join(root, now.generation, "db0.foz")).mode & 0o222).toBe(0);
    // A new server over the same data uses it until its own warm publishes.
    const next = new ShaderCache({ serverData: sd, warm: false, platform: "linux" });
    expect(next.current()).toEqual(now);
    expect(next.spawn("/t").reads).toEqual([join(root, now.generation, "db0.foz"), join(root, now.generation, "db0_idx.foz")]);
  });

  test("a_driver_without_a_mesa_cache_publishes_none", async () => {
    const sd = serverData();
    const cache = new ShaderCache({ serverData: sd, warm: false, platform: "linux" });
    await cache.publish(warmOutput(sd, "j0"));
    const empty = join(sd, "jobs", "j1");
    mkdirSync(join(empty, "out"), { recursive: true });
    expect(await cache.publish(empty)).toEqual({ dbs: 0 });
    expect(cache.spawn("/t")).toEqual({ env: {}, reads: [] });
    expect(readdirSync(join(sd, SHADER_CACHE_DIR))).toEqual(["current.json"]);
  });

  test("a_link_or_a_file_that_is_no_fossilize_database_is_refused_and_nothing_changes", async () => {
    const sd = serverData();
    const cache = new ShaderCache({ serverData: sd, warm: false, platform: "linux" });
    await cache.publish(warmOutput(sd, "j0"));
    const before = files(join(sd, SHADER_CACHE_DIR));
    const secret = join(work, "secret");
    writeFileSync(secret, "secret");
    const linked = warmOutput(sd, "j1");
    const db = join(linked, "out", "cache", "mesa_shader_cache_sf", "0d23d1bbc14a6152709e02aca3d41f6ec38fc7b9", "llvmpipe");
    rmSync(join(db, "foz_cache.foz"));
    symlinkSync(secret, join(db, "foz_cache.foz"));
    await expect(cache.publish(linked)).rejects.toMatchObject({ code: "JOB_FAILED" });
    const foreign = warmOutput(sd, "j2");
    writeFileSync(join(foreign, "out", "cache", "mesa_shader_cache_sf", "0d23d1bbc14a6152709e02aca3d41f6ec38fc7b9", "llvmpipe", "foz_cache_idx.foz"), "not a database");
    await expect(cache.publish(foreign)).rejects.toMatchObject({ code: "JOB_FAILED" });
    // A database without its index.
    const lone = warmOutput(sd, "j3");
    rmSync(join(lone, "out", "cache", "mesa_shader_cache_sf", "0d23d1bbc14a6152709e02aca3d41f6ec38fc7b9", "llvmpipe", "foz_cache_idx.foz"));
    await expect(cache.publish(lone)).rejects.toMatchObject({ code: "JOB_FAILED" });
    expect(files(join(sd, SHADER_CACHE_DIR))).toEqual(before);
  });

  test("a_damaged_current_file_or_a_missing_database_means_no_cache", async () => {
    const sd = serverData();
    const cache = new ShaderCache({ serverData: sd, warm: false, platform: "linux" });
    await cache.publish(warmOutput(sd, "j0"));
    const gen = cache.current()!.generation;
    rmSync(join(sd, SHADER_CACHE_DIR, gen, "db0_idx.foz"), { force: true });
    expect(new ShaderCache({ serverData: sd, warm: false, platform: "linux" }).spawn("/t")).toEqual({ env: {}, reads: [] });
    writeFileSync(join(sd, SHADER_CACHE_DIR, "current.json"), JSON.stringify({ version: 1, generation: "../../auth", dbs: ["db0"] }));
    expect(new ShaderCache({ serverData: sd, warm: false, platform: "linux" }).current()).toBeUndefined();
  });
});

const fozIn = (dir: string): string[] => {
  const out: string[] = [];
  const walk = (d: string) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      if (e.isDirectory()) walk(join(d, e.name));
      else if (e.name.endsWith(".foz")) out.push(join(d, e.name));
    }
  };
  walk(dir);
  return out;
};

describe.runIf(LINUX)("end to end", () => {
  test("the_first_media_worker_warms_the_cache_and_later_confined_looks_read_it", async () => {
    process.env.FIN_TEST_SANDBOX_READY = "worker";
    const sd = serverData();
    const media = join(work, "clip.mp4");
    makeAv1Fixture(media);
    const dir = join(realpathSync(mkdtempSync(join(work, "proj-"))), "p");
    mkdirSync(join(dir, "sources"), { recursive: true });
    const p = await lookProject(sd, dir, media);
    engines.push(p.engine);
    const pid = p.engine.projectId;
    const run = <A>(f: () => Promise<string>) => Effect.tryPromise({ try: async () => JSON.parse(await f()) as A, catch: toFinError });
    const projects: Pick<ProjectRegistryShape, "prepareMediaJob" | "dirOf"> = {
      prepareMediaJob: (id, branch, timeline, at, inputDir, fontCache, paramsJson) =>
        id === pid ? run(() => p.engine.prepareMediaJob(branch, timeline, [...at], inputDir, { fontCache: fontCache ?? null, paramsJson: paramsJson ?? null })) : Effect.fail(toFinError(new Error("unknown project"))),
      dirOf: (id) => (id === pid ? dir : undefined),
    };
    const lookParams = { timeline: "tl1", at: ["0"], size: { width: 80, height: 45 }, outName: "look", projectId: pid, branch: "main", rev: 1 };
    const server = async (reqs: JobSpawnRequest[], warm: boolean) => {
      const cache = new ShaderCache({ serverData: sd, warm, platform: "linux" });
      const t = await testEngine({ serverData: sd, keepData: true, jobHost: recordingHost(reqs), register: (r) => registerMediaKinds(r, { serverData: sd, projects, shaderCache: cache }) });
      cache.bind(t.engine);
      return { cache, t };
    };
    const reqs: JobSpawnRequest[] = [];
    const a = await server(reqs, true);
    const caps = a.t.engine.workers().caps;
    if (!(caps.profiles.worker === "enforced" && caps.perJobGrants)) {
      expect(process.env.FIN_REQUIRE_LANDLOCK === "1", `FIN_REQUIRE_LANDLOCK=1 but the worker profile is ${caps.profiles.worker}`).toBe(false);
      console.warn("shader cache end to end: skipped, the worker profile is not enforced here");
      return;
    }
    const look = await a.t.runJob("media.look", lookParams, { project: pid });
    if (look.state === "failed" && look.error?.code === "GPU_UNAVAILABLE" && !GPU_REQUIRED) {
      console.warn("shader cache end to end: no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
      return;
    }
    expect(look.state, JSON.stringify(look.error)).toBe("succeeded");
    // The look's spawn warmed the cache, once, in the background.
    const warm = await until(() => a.t.engine.list({ kind: MEDIA_SHADER_CACHE }).jobs.find((j: JobView) => j.state === "succeeded" || j.state === "failed"), 120_000);
    expect(warm.state, JSON.stringify(warm.error)).toBe("succeeded");
    expect(warm.priority).toBe("background");
    expect(a.t.engine.list({ kind: MEDIA_SHADER_CACHE }).jobs).toHaveLength(1);
    const warmSpawn = reqs.find((r) => r.cwd.endsWith(warm.id))!;
    expect(warmSpawn.env ?? {}).toMatchObject({ MESA_DISK_CACHE_SINGLE_FILE: "1", MESA_SHADER_CACHE_DIR: join(sd, "jobs", warm.id, "out", "cache") });
    expect(warmSpawn.env?.MESA_DISK_CACHE_READ_ONLY_FOZ_DBS).toBeUndefined();
    expect((warmSpawn.grants ?? []).filter((g) => g.path.includes(SHADER_CACHE_DIR))).toEqual([]);
    const current = a.cache.current();
    if (current === undefined || current.dbs.length === 0) {
      // A driver without Mesa's cache (lavapipe always has one).
      expect(warm.result).not.toMatchObject({ adapter: { name: expect.stringContaining("llvmpipe") } });
      return;
    }
    const root = join(sd, SHADER_CACHE_DIR);
    expect(fozIn(root)).toHaveLength(2);
    const before = files(root);
    await a.t.close();

    // The next server's media workers read it: Mesa's environment and the files as read grants
    // (that server does not warm again here, so the files must stay exactly as published).
    const reqs2: JobSpawnRequest[] = [];
    const b = await server(reqs2, false);
    const again = await b.t.runJob("media.look", lookParams, { project: pid });
    expect(again.state, JSON.stringify(again.error)).toBe("succeeded");
    const spawn = reqs2.find((r) => r.family === "media" && r.env?.MESA_DISK_CACHE_READ_ONLY_FOZ_DBS !== undefined)!;
    const env = spawn.env ?? {};
    expect(env.MESA_DISK_CACHE_COMBINE_RW_WITH_RO_FOZ).toBe("1");
    expect(env.MESA_SHADER_CACHE_DIR).toBe(env.TMPDIR);
    const reads = (spawn.grants ?? []).filter((g) => g.path.startsWith(root));
    expect(reads.map((g) => g.mode)).toEqual(["read", "read"]);
    // The confined worker wrote nothing there, and nothing else did.
    expect(files(root)).toEqual(before);
    // (The job store is shared: the first server's warm job is the only one.)
    expect(b.t.engine.list({ kind: MEDIA_SHADER_CACHE }).jobs.map((j: JobView) => j.id)).toEqual([warm.id]);
  }, 300_000);
});
