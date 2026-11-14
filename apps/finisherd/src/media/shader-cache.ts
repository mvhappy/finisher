// The GPU shader cache `finisherd` warms and shares, read-only, with its media workers (spec 6
// §26.7 answer 8, residual 16). Under Landlock a media worker cannot write a shader cache, so
// before this each confined cold worker compiled its pipelines again (~190 ms a look on
// lavapipe). Linux and Mesa only; other OSes and drivers get nothing added.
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
// - **When.** Once per server run, at the first spawn of a media process, as a background job
//   (never blocking a start or a look); a failure is not retried until the next run. Until it
//   publishes, workers read the generation an earlier run published. Each run warms again, so a
//   new driver, Mesa or `RENDER_VERSION` is picked up at the next start.
// - **Grants.** Each database file is a `read` grant (the spawner maps `gpu-shader-cache/` as a
//   cache: read-only, `fin_sandbox::spawner::grants::CACHE_DIRS`), nothing else of the
//   directory; the Landlock profile refuses a granted path with a link on it.
import { constants, lstatSync, readFileSync, realpathSync } from "node:fs";
import { chmod, copyFile, lstat, mkdir, open, readdir, rename, rm, writeFile } from "node:fs/promises";
import { join, relative, sep } from "node:path";
import { randomBytes } from "node:crypto";
import type { FinError, JobOwner } from "@finisher/contracts";
import { Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import { type KindSpec, NO_EXTRAS, type SpawnExtras } from "../jobs/kinds.ts";
import type { JobEngine } from "../jobs/api.ts";
import { jobDirs } from "../jobs/files.ts";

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

export interface ShaderCacheOptions {
  readonly serverData: string;
  /** Submit the warm-up at the first media spawn (off: the published cache is still used). */
  readonly warm: boolean;
  readonly platform?: NodeJS.Platform;
  /** A refused warm output (a link, a foreign file). */
  readonly log?: (message: string) => void;
}

/** The generation in use: its directory name and its databases' names (`db0`, …). */
export interface ShaderCacheCurrent {
  readonly generation: string;
  readonly dbs: ReadonlyArray<string>;
}

const fail = (message: string, details: Record<string, unknown> = {}): FinError => finError("JOB_FAILED", `the shader cache warm-up: ${message}`, details);

export class ShaderCache {
  readonly #serverData: string;
  readonly #warm: boolean;
  readonly #linux: boolean;
  readonly #log: (message: string) => void;
  #root: string | undefined;
  #current: ShaderCacheCurrent | undefined;
  #engine: Pick<JobEngine, "submit"> | undefined;
  #kicked = false;

  constructor(o: ShaderCacheOptions) {
    this.#serverData = o.serverData;
    this.#warm = o.warm;
    this.#linux = (o.platform ?? process.platform) === "linux";
    this.#log = o.log ?? (() => {});
    this.#current = this.#linux ? this.#load() : undefined;
  }

  /** The job engine the warm-up is submitted to (bound once it runs). */
  bind(engine: Pick<JobEngine, "submit">): void {
    this.#engine = engine;
  }

  current(): ShaderCacheCurrent | undefined {
    return this.#current;
  }

  /**
   * A media process's additions, from its private temp: Mesa's variables and the databases'
   * files as read grants (nothing off Linux, before a cache exists, or for a temp too deep for
   * the names). The first call of a run submits the warm-up.
   */
  spawn(tmp: string): SpawnExtras {
    if (!this.#linux) return NO_EXTRAS;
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
      },
      reads: dbs.flatMap((d) => [`${d}.foz`, `${d}_idx.foz`]),
    };
  }

  /** The warm job's variables: Mesa's single-file cache in its own `out/`. */
  warmEnv(jobDir: string): Record<string, string> {
    return { MESA_DISK_CACHE_SINGLE_FILE: "1", MESA_SHADER_CACHE_DIR: join(jobDir, "out", OUT_CACHE) };
  }

  /**
   * Publishes what the warm job at `jobDir` left: every database checked, copied into a new
   * generation, then made current and every other entry of the cache removed. Idempotent (a
   * rerun publishes the same databases again). No database (a driver without Mesa's cache):
   * the cache is emptied. Throws `JOB_FAILED` and changes nothing for a link, a file that is not
   * a Fossilize database, a database without its index, or a cap passed.
   */
  async publish(jobDir: string): Promise<{ readonly dbs: number }> {
    const found = await this.#found(join(jobDir, "out", OUT_CACHE));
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
          await copyFile(from, join(staging, to), constants.COPYFILE_EXCL);
          await chmod(join(staging, to), 0o444);
        }
        dbs.push(`db${i}`);
      }
      await rename(staging, join(root, generation));
    }
    const current: ShaderCacheCurrent = { generation, dbs };
    const tmp = join(root, `.${CURRENT}.${generation}`);
    await writeFile(tmp, JSON.stringify({ version: 1, ...current }));
    await rename(tmp, join(root, CURRENT));
    this.#current = dbs.length === 0 ? undefined : current;
    for (const e of await readdir(root)) {
      if (e !== CURRENT && e !== generation) await rm(join(root, e), { recursive: true, force: true });
    }
    return { dbs: dbs.length };
  }

  #kick(): void {
    if (this.#kicked || !this.#warm || this.#engine === undefined) return;
    this.#kicked = true;
    const engine = this.#engine;
    // After the spawn that asked (never inside the engine's own spawn path).
    setImmediate(() => void Effect.runPromise(Effect.ignore(engine.submit(OWNER, { kind: MEDIA_SHADER_CACHE, params: {}, priority: "background" }))));
  }

  async #ensureRoot(): Promise<string> {
    if (this.#root !== undefined) return this.#root;
    const want = join(this.#serverData, SHADER_CACHE_DIR);
    await mkdir(want, { recursive: true, mode: 0o755 });
    if ((await lstat(want)).isSymbolicLink()) throw fail(`${SHADER_CACHE_DIR}/ is a link`);
    this.#root = realpathSync(want);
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

  /** `current.json` when it and every file it names are as `publish` writes them, else `undefined`. */
  #load(): ShaderCacheCurrent | undefined {
    try {
      const want = join(this.#serverData, SHADER_CACHE_DIR);
      if (!lstatSync(want).isDirectory()) return undefined;
      const root = realpathSync(want);
      this.#root = root;
      const v = JSON.parse(readFileSync(join(root, CURRENT), "utf8").slice(0, 64 << 10)) as { version?: unknown; generation?: unknown; dbs?: unknown };
      if (v.version !== 1 || typeof v.generation !== "string" || !GENERATION.test(v.generation) || !Array.isArray(v.dbs)) return undefined;
      const dbs = v.dbs.filter((d): d is string => typeof d === "string" && DB_NAME.test(d));
      if (dbs.length !== v.dbs.length || dbs.length === 0 || dbs.length > MAX_DBS) return undefined;
      const gen = join(root, v.generation);
      if (!lstatSync(gen).isDirectory()) return undefined;
      for (const d of dbs) for (const f of [`${d}.foz`, `${d}_idx.foz`]) if (!lstatSync(join(gen, f)).isFile()) return undefined;
      return { generation: v.generation, dbs };
    } catch {
      return undefined;
    }
  }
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
 * output is published by `finisherd` (`ShaderCache.publish`). Never submitted by a client.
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
    onSucceeded: (ctx) => Effect.tryPromise({ try: () => cache.publish(jobDirs(jobsRoot, ctx.job.id).job), catch: toFinError }).pipe(Effect.asVoid),
  };
}
