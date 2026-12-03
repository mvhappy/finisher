// The GPU shader cache `finisherd` warms and shares, read-only, with its media workers (spec 6
// §26.7 answer 8, residual 16). Under Landlock a media worker cannot write a shader cache, so
// before this each confined cold worker compiled its pipelines again (~190 ms a look on
// lavapipe). On Linux, Mesa's databases; on macOS, Finisher's own Metal shader archive (7C Task
// 21, `shader-cache-metal.ts`), with the same warm job, checks and generations; other OSes and
// drivers get nothing added.
//
// - **Mesa's mode.** Mesa 25 opens `<cache>/index` read-write in every cache mode, so a cache
//   directory a worker may only read disables itself. What reads a read-only database is the
//   combined mode: `MESA_DISK_CACHE_COMBINE_RW_WITH_RO_FOZ=1` with Mesa's own read-write cache in
//   the worker's private temp (`MESA_SHADER_CACHE_DIR`, thrown away with the job) and the shared
//   Fossilize databases named by `MESA_DISK_CACHE_READ_ONLY_FOZ_DBS`, opened `O_RDONLY`. Mesa
//   resolves those names below its own directory in the temp, so each is `../` repeated past
//   the root, then the database's absolute path. Mesa keys every entry by its driver's build,
//   so a database of another driver or version only misses.
// - **Who writes.** `finisherd` alone writes `<serverData>/gpu-shader-cache/`. The warm-up is a
//   `media.shaderCache` job (`fin-workers`: `Compositor::warm` on a fresh adapter) with Mesa's
//   single-file cache pointed at its own job's `out/`; on success `finisherd` checks what it
//   left (regular files only, never a link; Fossilize headers; pairs of database and index;
//   sizes capped) and copies it into a new generation directory, files read-only, then
//   switches `current.json` to it and removes every older generation. A worker spawned before
//   the switch keeps the files it opened (or misses, and compiles: a look that races the warm
//   runs cold).
// - **When.** Checked once per server run, at the first spawn of a media process, in the
//   background (never blocking a start or a look). `current.json` keeps the key the published
//   cache was warmed for: the worker's build (`fin-workers` version, `RENDER_VERSION` and the
//   compositor's pipeline set: `shaderDigest`, a digest of its WGSL and pipeline code, so a
//   shader change re-warms without a `RENDER_VERSION` bump) and the adapter with its driver's
//   identity (a digest of the driver's name and full version text, so a Mesa update shows). The server learns the current key from the `media.capabilities`
//   answer it keeps for the run (asked here if nothing asked yet: one warm-worker job, which a
//   server with libraries runs at start anyway), and submits the warm-up only when the key
//   differs or the generation is damaged. No adapter: no warm-up, said once. No answer: no
//   warm-up this run (the published cache stays; Mesa keys its entries by its own build, so a
//   stale database only misses). A failure is not retried until the next run. Until a warm-up
//   publishes, workers read the generation an earlier run published.
// - **Empty output.** A Mesa driver always leaves a database, so an empty or missing `out/cache`
//   from one is a failed warm-up: the current generation is kept (and logged). A driver that
//   is not Mesa's keeps none: the cache is emptied, with its key, so it is not warmed again.
// - **Off.** `FIN_SHADER_CACHE=off`: nothing is added to a spawn and nothing is warmed.
// - **A comma.** Mesa splits its database list on commas, so a server data path with one gets
//   no cache (logged once).
// - **Grants.** Each database file is a `read` grant (the spawner maps `gpu-shader-cache/` as a
//   cache: read-only, `fin_sandbox::spawner::grants::CACHE_DIRS`), nothing else of the
//   directory; the Landlock profile refuses a granted path with a link on it.
import { constants, lstatSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { lstat, mkdir, mkdtemp, open, readdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { join, relative, sep } from "node:path";
import { createHash, randomBytes } from "node:crypto";
import type { FinError, JobOwner } from "@finisher/contracts";
import type { GpuAdapter, ShaderCacheResult, WorkerInfo } from "@finisher/core-types";
import { Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import { readBytesOnce } from "../agent/file-cache.ts";
import { type KindSpec, NO_EXTRAS, type SpawnExtras } from "../jobs/kinds.ts";
import type { MediaKindRegister } from "../jobs/kinds/media.look.ts";
import type { JobEngine } from "../jobs/api.ts";
import { jobDirs } from "../jobs/files.ts";
import { realPathNative } from "../real-path.ts";
import { foundMetalArchive, macosBuild, METAL_ARCHIVE, METAL_ARCHIVE_CAP, METAL_ARCHIVE_ENV, type MetalRecorder, recordMetalArchive } from "./shader-cache-metal.ts";

/** `<serverData>/gpu-shader-cache/`. */
export const SHADER_CACHE_DIR = "gpu-shader-cache";
export const MEDIA_SHADER_CACHE = "media.shaderCache";
/** Who submits the warm-up (`MEDIA_SYSTEM_OWNER`, kept here to avoid importing the proxy service). */
const OWNER: JobOwner = { kind: "system", id: "media" };
const CURRENT = "current.json";
/** The warm job's Mesa cache, below its `out/`. */
const OUT_CACHE = "cache";
/** Fossilize's stream magic (Mesa's `fossilize_db.c`). */
const MAGIC = Buffer.concat([Buffer.from([0x81]), Buffer.from("FOSSILIZEDB")]);
/** One database file, and all of a generation. */
export const DB_CAP = 64 << 20;
export const TOTAL_CAP = 128 << 20;
/** Mesa loads at most 8 databases, its own read-write one included. */
const MAX_DBS = 7;
/** How deep the warm job's output is searched, and how many entries it may hold. */
const MAX_DEPTH = 6;
const MAX_ENTRIES = 64;
/** `../` repeats before a database's absolute path: enough to reach the root from Mesa's directory in a temp at most [`MAX_TMP_DEPTH`] deep. */
const UP = 64;
const MAX_TMP_DEPTH = UP - 16;
const GENERATION = /^g-[0-9a-z]+-[0-9a-f]{8}$/;
const DB_NAME = /^db[0-9]$/;
/**
 * A media worker's own read-write Mesa cache, in its private temp and thrown away with the job
 * (Mesa's size syntax; its default is 1 GiB). The warm job's single-file cache, which Mesa does
 * not size-limit, is bounded by the publish caps instead.
 */
const WORKER_RW_MAX_SIZE = "32M";

/** The worker's build the published cache was warmed by. */
interface ShaderCacheBuild {
  readonly workerVersion: string;
  readonly renderVersion: number;
  readonly shaderDigest: string;
}

/** What the published cache was warmed for (`current.json`'s own format): the worker's build and the adapter and its driver (on macOS with the OS build, which carries the Metal driver). */
export interface ShaderCacheKey extends ShaderCacheBuild {
  readonly adapter: { readonly backend: string; readonly vendor: number; readonly device: number; readonly name: string; readonly driverId: string };
  readonly osBuild?: string;
}

/** The part of a `media.capabilities` answer the check reads. */
export interface ShaderCacheProbe {
  readonly gpu?: Pick<GpuAdapter, "backend" | "vendor" | "device" | "name" | "driverId"> | null;
  readonly worker: Pick<WorkerInfo, "version" | "renderVersion" | "shaderDigest">;
}

/** This run's check: none yet (or off), warmed (Linux: the job submitted; macOS: the archive recorded and published, or that failing), already current, or why not. */
export type ShaderCacheCheck = "submitted" | "recorded" | "recordFailed" | "current" | "noAdapter" | "noProbe" | "comma";

export interface ShaderCacheOptions {
  readonly serverData: string;
  /** `false` (`FIN_SHADER_CACHE=off`): no cache at all, neither read nor warmed. Default `true`. */
  readonly enabled?: boolean;
  /** Check (and warm when the key changed) at the first media spawn. */
  readonly warm: boolean;
  readonly platform?: NodeJS.Platform;
  /** macOS: the OS build the key holds (default: this machine's, `macosBuild`; given as `undefined`, unknown). */
  readonly osBuild?: string | undefined;
  /** macOS: what records the Metal archive (default `recordMetalArchive`; tests inject one). */
  readonly recordMetal?: MetalRecorder;
  /** A refused warm output (a link, a foreign file). */
  readonly log?: (message: string) => void;
}

/** The generation in use: its directory name and its databases' names (`db0`, …), or on macOS its Metal archive's name. */
export interface ShaderCacheCurrent {
  readonly generation: string;
  readonly dbs: ReadonlyArray<string>;
  readonly metal?: typeof METAL_ARCHIVE;
  /** The Metal archive's SHA-256 (hex), checked when a new server reads the generation. */
  readonly sha256?: string;
}

const sameKey = (a: ShaderCacheKey | undefined, b: ShaderCacheKey | undefined): boolean => a !== undefined && b !== undefined && keyText(a) === keyText(b);
const keyText = (k: ShaderCacheKey): string => JSON.stringify([k.workerVersion, k.renderVersion, k.shaderDigest, k.adapter.backend, k.adapter.vendor, k.adapter.device, k.adapter.name, k.adapter.driverId, k.osBuild ?? null]);

/** The key of an adapter and a build (and an OS build, macOS), `undefined` for an adapter without a driver identity or a build without a shader digest. */
function keyOf(gpu: ShaderCacheProbe["gpu"], build: { readonly workerVersion?: unknown; readonly renderVersion?: unknown; readonly shaderDigest?: unknown }, osBuild: unknown): ShaderCacheKey | undefined {
  const { workerVersion, renderVersion, shaderDigest } = build;
  if (gpu == null || typeof gpu.driverId !== "string" || typeof workerVersion !== "string" || typeof renderVersion !== "number" || typeof shaderDigest !== "string") return undefined;
  return { workerVersion, renderVersion, shaderDigest, adapter: { backend: gpu.backend, vendor: gpu.vendor, device: gpu.device, name: gpu.name, driverId: gpu.driverId }, ...(typeof osBuild === "string" ? { osBuild } : {}) };
}

function parseKey(v: unknown): ShaderCacheKey | undefined {
  const k = v as { workerVersion?: unknown; renderVersion?: unknown; shaderDigest?: unknown; adapter?: Record<string, unknown>; osBuild?: unknown } | null | undefined;
  const a = k?.adapter;
  if (typeof a !== "object" || a === null) return undefined;
  if (typeof a.backend !== "string" || typeof a.vendor !== "number" || typeof a.device !== "number" || typeof a.name !== "string" || typeof a.driverId !== "string") return undefined;
  return keyOf(a as ShaderCacheProbe["gpu"], k ?? {}, k?.osBuild);
}

const fail = (message: string, details: Record<string, unknown> = {}): FinError => finError("JOB_FAILED", `the shader cache warm-up: ${message}`, details);

export class ShaderCache {
  readonly #serverData: string;
  readonly #warm: boolean;
  /** Linux or macOS, and not off. */
  readonly #on: boolean;
  /** macOS: Metal's archive instead of Mesa's databases. */
  readonly #metal: boolean;
  /** macOS: this machine's OS build, part of the key. */
  readonly #osBuild: string | undefined;
  readonly #recordMetal: MetalRecorder;
  readonly #log: (message: string) => void;
  #root: string | undefined;
  #current: ShaderCacheCurrent | undefined;
  /** The key `current.json` holds, when it and its generation are whole (a cleared cache included). */
  #key: ShaderCacheKey | undefined;
  #engine: Pick<JobEngine, "submit"> | undefined;
  #probe: ((owner: JobOwner) => Effect.Effect<ShaderCacheProbe, FinError>) | undefined;
  #check: Promise<ShaderCacheCheck> | undefined;
  #comma = false;
  /** macOS: this run's check found the published archive's key out of date, so it is not handed out. */
  #stale = false;

  constructor(o: ShaderCacheOptions) {
    this.#serverData = o.serverData;
    this.#warm = o.warm;
    const platform = o.platform ?? process.platform;
    this.#metal = platform === "darwin";
    this.#on = (platform === "linux" || this.#metal) && o.enabled !== false;
    this.#osBuild = this.#metal ? ("osBuild" in o ? o.osBuild : macosBuild()) : undefined;
    this.#recordMetal = o.recordMetal ?? recordMetalArchive;
    this.#log = o.log ?? (() => {});
    if (this.#on) this.#load();
  }

  /** The job engine the warm-up is submitted to and the run's capability answer (bound once the engine runs). */
  bind(engine: Pick<JobEngine, "submit">, probe: (owner: JobOwner) => Effect.Effect<ShaderCacheProbe, FinError>): void {
    this.#engine = engine;
    this.#probe = probe;
  }

  current(): ShaderCacheCurrent | undefined {
    return this.#current;
  }

  /** This run's check, once the first spawn started it (`undefined` before, or never: off, not warming). */
  checked(): Promise<ShaderCacheCheck | undefined> {
    return this.#check ?? Promise.resolve(undefined);
  }

  /**
   * A media process's additions, from its private temp: Mesa's variables and the databases'
   * files as read grants (nothing off Linux, before a cache exists, or for a temp too deep for
   * the names). The first call of a run submits the warm-up.
   */
  spawn(tmp: string): SpawnExtras {
    if (this.#on && this.#metal) return this.#spawnMetal();
    if (!this.#on || this.#hasComma()) return NO_EXTRAS;
    this.#kick();
    const c = this.#current;
    const root = this.#root;
    if (c === undefined || root === undefined || c.dbs.length === 0 || tmp.split(sep).length > MAX_TMP_DEPTH) return NO_EXTRAS;
    const dbs = c.dbs.map((d) => join(root, c.generation, d));
    return {
      env: {
        MESA_SHADER_CACHE_DIR: tmp,
        MESA_DISK_CACHE_COMBINE_RW_WITH_RO_FOZ: "1",
        MESA_DISK_CACHE_READ_ONLY_FOZ_DBS: dbs.map((d) => "../".repeat(UP) + d.slice(1)).join(","),
        MESA_SHADER_CACHE_MAX_SIZE: WORKER_RW_MAX_SIZE,
      },
      reads: dbs.flatMap((d) => [`${d}.foz`, `${d}_idx.foz`]),
    };
  }

  /**
   * macOS: the archive's path and a read grant on it, only when the published key was recorded
   * on this OS build (known) and this run's check has not found its key out of date. Until the
   * check answers, an archive of this OS build is handed out: one from another shader set or
   * adapter only misses (its functions are named by a digest of their source, and Metal checks
   * each binary against the device), so it costs a compile, never a wrong pipeline.
   */
  #spawnMetal(): SpawnExtras {
    this.#kick();
    const c = this.#current;
    const root = this.#root;
    if (c?.metal === undefined || root === undefined || this.#stale || this.#osBuild === undefined || this.#key?.osBuild !== this.#osBuild) return NO_EXTRAS;
    const path = join(root, c.generation, c.metal);
    return { env: { [METAL_ARCHIVE_ENV]: path }, reads: [path] };
  }

  /** The warm job's variables: Mesa's single-file cache in its own `out/`. */
  warmEnv(jobDir: string): Record<string, string> {
    return { MESA_DISK_CACHE_SINGLE_FILE: "1", MESA_SHADER_CACHE_DIR: join(jobDir, "out", OUT_CACHE) };
  }

  /**
   * Publishes what the warm job at `jobDir` left (`result`: its answer): every database checked,
   * copied into a new generation, then made current with the answer's key and every other entry
   * of the cache removed. Idempotent (a rerun publishes the same databases again). No database:
   * from a Mesa driver (or an answer that does not say) the current generation is kept and
   * `kept` set; from another driver the cache is emptied. Throws `JOB_FAILED` and changes
   * nothing for a link, a file that is not a Fossilize database, a database without its index,
   * or a cap passed.
   */
  async publish(jobDir: string, result: unknown): Promise<{ readonly dbs: number; readonly metal?: true; readonly kept?: true }> {
    // macOS: a job runs confined, and its output never becomes the archive every worker loads;
    // only the trusted recorder's does (`#recordAndPublish`).
    if (this.#metal) {
      this.#log("a media.shaderCache job's output is not published on macOS; the Metal archive comes from finisherd's own recording");
      return { dbs: 0, kept: true };
    }
    const found = await this.#found(join(jobDir, "out", OUT_CACHE));
    const r = result as Partial<ShaderCacheResult> | null | undefined;
    if (found.length === 0 && r?.mesa !== false) {
      this.#log("the GPU shader cache warm-up on a Mesa driver left no database; the current cache is kept");
      return { dbs: 0, kept: true };
    }
    const key = r?.adapter === undefined ? undefined : keyOf(r.adapter, r, undefined);
    const root = await this.#ensureRoot();
    const generation = `g-${Date.now().toString(36)}-${randomBytes(4).toString("hex")}`;
    const dbs: string[] = [];
    if (found.length > 0) {
      const staging = join(root, `.${generation}`);
      await mkdir(staging);
      for (const [i, db] of found.entries()) {
        for (const [from, to] of [
          [`${db}.foz`, `db${i}.foz`],
          [`${db}_idx.foz`, `db${i}_idx.foz`],
        ] as const) {
          await copyReadOnly(from, join(staging, to));
        }
        dbs.push(`db${i}`);
      }
      await rename(staging, join(root, generation));
    }
    await this.#switch(root, { generation, dbs }, key);
    return { dbs: dbs.length };
  }

  /** [`publish`] on macOS: the one archive recorded into `dir`, or the current generation kept when there is none. */
  async #publishMetal(dir: string, result: unknown): Promise<{ readonly dbs: number; readonly metal?: true; readonly kept?: true }> {
    const found = await foundMetalArchive(dir, (why, path) => this.#refuse(why, path, dir));
    if (found === undefined) {
      this.#log("the GPU shader cache warm-up left no Metal archive; the current cache is kept");
      return { dbs: 0, kept: true };
    }
    const r = result as Partial<ShaderCacheResult> | null | undefined;
    const key = r?.adapter === undefined ? undefined : keyOf(r.adapter, r, this.#osBuild);
    const root = await this.#ensureRoot();
    const generation = `g-${Date.now().toString(36)}-${randomBytes(4).toString("hex")}`;
    const staging = join(root, `.${generation}`);
    await mkdir(staging);
    await copyReadOnly(found, join(staging, METAL_ARCHIVE), METAL_ARCHIVE_CAP);
    const sha256 = await sha256Of(join(staging, METAL_ARCHIVE));
    await rename(staging, join(root, generation));
    await this.#switch(root, { generation, dbs: [], metal: METAL_ARCHIVE, sha256 }, key);
    return { dbs: 0, metal: true };
  }

  /** Makes `current` the generation in use with `key`, then removes every other entry of the cache. */
  async #switch(root: string, current: ShaderCacheCurrent, key: ShaderCacheKey | undefined): Promise<void> {
    const tmp = join(root, `.${CURRENT}.${current.generation}`);
    await writeFile(tmp, JSON.stringify({ version: 1, ...current, ...(key === undefined ? {} : { key }) }));
    await rename(tmp, join(root, CURRENT));
    this.#current = current.dbs.length === 0 && current.metal === undefined ? undefined : current;
    this.#key = key;
    this.#stale = false;
    for (const e of await readdir(root)) {
      if (e !== CURRENT && e !== current.generation) await rm(join(root, e), { recursive: true, force: true });
    }
  }

  #hasComma(): boolean {
    if (this.#comma) return true;
    if (!this.#serverData.includes(",") && !(this.#root ?? "").includes(",")) return false;
    this.#comma = true;
    this.#log(`the GPU shader cache is off: the server data path has a comma, which Mesa's database list cannot hold`);
    this.#check = Promise.resolve("comma");
    return true;
  }

  #kick(): void {
    if (this.#check !== undefined || !this.#warm || this.#engine === undefined || this.#probe === undefined) return;
    const engine = this.#engine;
    const probe = this.#probe;
    // After the spawn that asked (never inside the engine's own spawn path; the probe may be that spawn).
    this.#check = new Promise<void>((resolve) => setImmediate(resolve)).then(() =>
      Effect.runPromise(
        Effect.gen({ self: this }, function* () {
          const answer = yield* Effect.result(probe(OWNER));
          if (answer._tag === "Failure") {
            this.#log(`the GPU shader cache was not checked: no capability answer (${answer.failure.message})`);
            return "noProbe" as const;
          }
          const { gpu, worker } = answer.success;
          if (gpu == null) {
            this.#log("the GPU shader cache is not warmed: there is no GPU adapter");
            return "noAdapter" as const;
          }
          // `#key` is set only for a whole `current.json` (a damaged generation has none).
          const want = keyOf(gpu, { workerVersion: worker.version, renderVersion: worker.renderVersion, shaderDigest: worker.shaderDigest }, this.#osBuild);
          if (sameKey(this.#key, want)) return "current" as const;
          if (this.#metal) {
            this.#stale = true;
            return yield* Effect.promise(() => this.#recordAndPublish(answer.success, want));
          }
          yield* Effect.ignore(engine.submit(OWNER, { kind: MEDIA_SHADER_CACHE, params: {}, priority: "background" }));
          return "submitted" as const;
        }),
      ).catch((e: unknown) => {
        this.#log(`the GPU shader cache check failed: ${String(e)}`);
        return "noProbe" as const;
      }),
    );
  }

  /** macOS: records the archive into a new directory of the cache and publishes it (`shader-cache-metal.ts`); a failure keeps the current generation. */
  async #recordAndPublish(answer: unknown, want: ShaderCacheKey | undefined): Promise<"recorded" | "recordFailed"> {
    let dir: string | undefined;
    try {
      dir = await mkdtemp(join(await this.#ensureRoot(), ".rec-"));
      const result = await this.#recordMetal(join(dir, METAL_ARCHIVE), answer);
      // Published only for the key the check asked for (the recorder could have drawn on another
      // adapter or build); otherwise the out-of-date archive stays withheld.
      const r = result as Partial<ShaderCacheResult> | null | undefined;
      const got = r?.adapter === undefined ? undefined : keyOf(r.adapter, r, this.#osBuild);
      if (!sameKey(got, want)) {
        this.#log("the Metal shader archive was not published: the recording's adapter or build is not the one the check asked for");
        return "recordFailed";
      }
      const published = await this.#publishMetal(dir, result);
      return published.kept === true ? "recordFailed" : "recorded";
    } catch (e) {
      this.#log(`the Metal shader archive was not recorded: ${e instanceof Error ? e.message : String(e)}`);
      return "recordFailed";
    } finally {
      if (dir !== undefined) await rm(dir, { recursive: true, force: true });
    }
  }

  async #ensureRoot(): Promise<string> {
    if (this.#root !== undefined) return this.#root;
    const want = join(this.#serverData, SHADER_CACHE_DIR);
    await mkdir(want, { recursive: true, mode: 0o755 });
    if ((await lstat(want)).isSymbolicLink()) throw fail(`${SHADER_CACHE_DIR}/ is a link`);
    this.#root = realPathNative(want);
    return this.#root;
  }

  /** The databases (paths without `.foz`) below `dir`, checked; `[]` when it does not exist. */
  async #found(dir: string): Promise<string[]> {
    const top = await lstat(dir).catch(() => undefined);
    if (top === undefined) return [];
    const files = new Map<string, number>();
    let entries = 0;
    const walk = async (d: string, depth: number): Promise<void> => {
      const st = await lstat(d);
      if (!st.isDirectory()) throw this.#refuse("not a directory", d, dir);
      if (depth > MAX_DEPTH) throw this.#refuse("too deep", d, dir);
      for (const name of await readdir(d)) {
        if (++entries > MAX_ENTRIES) throw this.#refuse("too many entries", d, dir);
        const p = join(d, name);
        const s = await lstat(p);
        if (s.isDirectory()) await walk(p, depth + 1);
        else if (!s.isFile()) throw this.#refuse("a link or a special file", p, dir);
        else if (name.endsWith(".foz")) files.set(p, s.size);
      }
    };
    await walk(dir, 0);
    const dbs = [...files.keys()].filter((p) => !p.endsWith("_idx.foz")).sort();
    let total = 0;
    for (const db of dbs) {
      const stem = db.slice(0, -".foz".length);
      const idx = `${stem}_idx.foz`;
      if (!files.has(idx)) throw this.#refuse("a database without its index", db, dir);
      for (const f of [db, idx]) {
        const size = files.get(f) ?? 0;
        total += size;
        if (size > DB_CAP || total > TOTAL_CAP) throw this.#refuse("over the size cap", f, dir);
        if (!(await isFossilize(f))) throw this.#refuse("not a Fossilize database", f, dir);
      }
    }
    if (dbs.length > MAX_DBS) throw this.#refuse(`more than ${MAX_DBS} databases`, dir, dir);
    const orphan = [...files.keys()].find((f) => f.endsWith("_idx.foz") && !files.has(`${f.slice(0, -"_idx.foz".length)}.foz`));
    if (orphan !== undefined) throw this.#refuse("an index without its database", orphan, dir);
    return dbs.map((d) => d.slice(0, -".foz".length));
  }

  #refuse(why: string, path: string, dir: string): FinError {
    const file = relative(dir, path);
    this.#log(`the GPU shader cache warm-up left ${why} (${file}); nothing was published`);
    return fail(why, { file });
  }

  /**
   * Reads `current.json`: the generation when it and every file it names are as `publish`
   * writes them, and its key when the file is whole (a cleared cache, `dbs: []`, included).
   */
  #load(): void {
    try {
      const want = join(this.#serverData, SHADER_CACHE_DIR);
      if (!lstatSync(want).isDirectory()) return;
      const root = realPathNative(want);
      this.#root = root;
      if (this.#metal) sweepRecordings(root);
      const v = JSON.parse(readFileSync(join(root, CURRENT), "utf8").slice(0, 64 << 10)) as { version?: unknown; generation?: unknown; dbs?: unknown; metal?: unknown; sha256?: unknown; key?: unknown };
      if (v.version !== 1 || typeof v.generation !== "string" || !GENERATION.test(v.generation) || !Array.isArray(v.dbs)) return;
      const dbs = v.dbs.filter((d): d is string => typeof d === "string" && DB_NAME.test(d));
      if (dbs.length !== v.dbs.length || dbs.length > MAX_DBS) return;
      if (v.metal !== undefined) {
        // Whole or nothing: the generation a real directory, the archive a regular file whose
        // bytes are the ones published (a truncated or replaced archive is recorded again).
        if (!this.#metal || v.metal !== METAL_ARCHIVE || dbs.length > 0 || typeof v.sha256 !== "string") return;
        const gen = join(root, v.generation);
        const file = join(gen, METAL_ARCHIVE);
        if (!lstatSync(gen).isDirectory()) return;
        const read = readBytesOnce(file, METAL_ARCHIVE_CAP);
        if (!("bytes" in read)) return;
        if (createHash("sha256").update(read.bytes).digest("hex") !== v.sha256) return;
        this.#current = { generation: v.generation, dbs, metal: METAL_ARCHIVE, sha256: v.sha256 };
      } else if (dbs.length > 0) {
        const gen = join(root, v.generation);
        if (!lstatSync(gen).isDirectory()) return;
        for (const d of dbs) for (const f of [`${d}.foz`, `${d}_idx.foz`]) if (!lstatSync(join(gen, f)).isFile()) return;
        this.#current = { generation: v.generation, dbs };
      }
      this.#key = parseKey(v.key);
    } catch {
      return;
    }
  }
}

/**
 * Copies a checked database file to a new file `to` at mode 0444. The source is opened without
 * following a link and checked from the opened handle (a regular file within the cap), so a
 * file swapped after the check is refused, never followed.
 */
async function copyReadOnly(from: string, to: string, cap = DB_CAP): Promise<void> {
  const h = await open(from, constants.O_RDONLY | constants.O_NOFOLLOW);
  try {
    const st = await h.stat();
    if (!st.isFile() || st.size > cap) throw fail("a database changed after it was checked", { file: from });
    await writeFile(to, await h.readFile(), { flag: "wx", mode: 0o444 });
  } finally {
    await h.close();
  }
}

/** The SHA-256 of a file, hex. */
async function sha256Of(path: string): Promise<string> {
  return createHash("sha256").update(await readFile(path)).digest("hex");
}

/** Removes the recordings a server that stopped mid-recording left (`.rec-*`). */
function sweepRecordings(root: string): void {
  for (const e of readdirSync(root)) if (e.startsWith(".rec-")) rmSync(join(root, e), { recursive: true, force: true });
}

async function isFossilize(path: string): Promise<boolean> {
  const h = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW);
  try {
    const b = Buffer.alloc(MAGIC.length);
    const { bytesRead } = await h.read(b, 0, b.length, 0);
    return bytesRead === MAGIC.length && b.equals(MAGIC);
  } finally {
    await h.close();
  }
}

/**
 * `media.shaderCache` v1: the warm-up, on the `media` family, cold, in the background. Its
 * process gets Mesa's single-file cache in its `out/` instead of the family's additions; the
 * output is published by `finisherd` (`ShaderCache.publish`). Never submitted by a client. It
 * takes NO params by design: its output is native code every confined media worker loads, so
 * nothing a caller passes may shape it.
 */
export function mediaShaderCacheKind(cache: ShaderCache, jobsRoot: string): KindSpec<Record<string, never>, unknown> {
  return {
    kind: MEDIA_SHADER_CACHE,
    version: 1,
    family: "media",
    scopes: ["server.read"],
    resources: [],
    warm: false,
    defaultPriority: "background",
    qos: "background",
    // A software adapter compiles every pipeline here (seconds on lavapipe; more in a debug build).
    timeoutS: 600,
    maxAttempts: 1,
    files: [{ name: "out/", mode: "write" }],
    dedupe: () => MEDIA_SHADER_CACHE,
    spawnEnv: (dirs) => cache.warmEnv(dirs.job),
    onSucceeded: (ctx) => Effect.tryPromise({ try: () => cache.publish(jobDirs(jobsRoot, ctx.job.id).job, ctx.result), catch: toFinError }).pipe(Effect.asVoid),
  };
}

/** Registers `media.shaderCache` given `shaderCache` (spec 6 §26.7 answer 8; #230 plan Task 8). */
export const registerShaderCacheKind: MediaKindRegister = (registry, deps) => {
  if (deps.shaderCache !== undefined) registry.registerKind(mediaShaderCacheKind(deps.shaderCache, deps.jobsRoot ?? join(deps.serverData, "jobs")));
};
