// Filling an asset's whole-file hash (arch D40, plan arch-schema9 Task 11; Task 13 point 2).
//
// - **Fill.** `asset.probe` hashes a file of at most 256 MiB itself (`contentHash` in the add).
//   Every other project asset without a `contentHash` (a larger file, one added without a server
//   probe) gets one `media.hash` job (`jobs/kinds/media.hash.ts`: background priority, a read
//   budget of its own), started when a commit adds the asset and when the project is opened.
//   Before the job the file's sampled fingerprint is checked against the record: a file that
//   is not the one the record names is left alone (6E's refresh owns changed files). The job's
//   hash is committed as `asset.hash` by the system author `system:media`; an `ASSET_CHANGED`
//   (the record moved on meanwhile) commits nothing.
// - **Point 2: a changed stat with an equal `fp2`.** Each hash read or confirmed leaves a mark
//   (`hash-marks.ts`: the record's fingerprint and hash, the file's size, mtime and identity).
//   At open, a hashed asset whose file's stat moved while its sampled fingerprint did not is
//   hashed again: the same hash means untouched (the mark moves); another hash means the file
//   changed where the samples do not look, and the refresh commits `asset.update` whose
//   `fingerprint` and `contentHash` are both that `blake3:` value (Task 13 point 2: every cache
//   key moves with the fingerprint), the asset's location and probe fields as they were. A
//   hashed asset with no mark is taken as unchanged and marked (the residual the spec records).
// - **`hashNow`** (`asset.hash` RPC, `fin asset hash <id> [--wait]`): the same, for one asset,
//   now; it answers the job to wait on, or the hash already recorded.
// - `legacy` assets (schema 8's path) are not hashed: `legacy-relink.ts` converts them first.
import { stat } from "node:fs/promises";
import { open } from "node:fs/promises";
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { LibraryHashParams, VolumeIdentity } from "@finisher/core-types";
import { Effect } from "effect";
import { ulid } from "../control/ulid.ts";
import { finError, toFinError } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_HASH, type MediaHashHost } from "../jobs/kinds/media.hash.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { fingerprintMatches } from "./asset-url.ts";
import { type FileStat, type HashMarkStore, MemoryHashMarks, sameStat } from "./hash-marks.ts";
import { asLocation, assetPath, type Roots, rootsOfProject } from "./roots.ts";

/** Who the fill's records are by: a system author keeps its own undo stack (arch D44). */
export const HASH_AUTHOR = "system:media";
/** The fill's jobs' owner. */
export const HASH_OWNER: JobOwner = { kind: "system", id: "media" };
/** A file's read budget when no library gives one: 64 MiB/s. */
export const HASH_READ_BPS = 64 * 1024 * 1024;

/** A library root's job fields (the library registry's row). */
export interface HashLibrary {
  readonly root: string;
  readonly volume: VolumeIdentity;
  readonly hydrate: boolean;
  readonly readBps?: number | undefined;
}

export interface HashFillDeps {
  readonly registry: Pick<ProjectRegistryShape, "snapshot" | "commit" | "dirOf"> & { readonly rootsOf?: ((projectId: string) => Roots | undefined) | undefined };
  /** Submits the job (the engine's `submit`); absent: nothing is hashed in the background. */
  readonly engine?: Pick<JobEngine, "submit">;
  readonly marks?: HashMarkStore;
  /** A library root by id. */
  readonly library?: (id: string) => HashLibrary | undefined;
  /** The volume identity of a folder that is not a library's (fin-node's `libraryCanonicalRoot`). */
  readonly volumeOf?: (root: string) => Promise<VolumeIdentity>;
  readonly log?: (message: string) => void;
}

/** What `hashNow` answers. */
export type HashNowAnswer =
  | { readonly asset: string; readonly contentHash: string; readonly unchanged: true }
  | { readonly asset: string; readonly job: string };

interface AssetJson {
  readonly kind?: string;
  readonly location?: unknown;
  readonly fingerprint?: string;
  readonly contentHash?: string;
  readonly [k: string]: unknown;
}

interface Snap {
  readonly rev: number;
  readonly project: { readonly schemaVersion?: number; readonly assets?: Record<string, AssetJson> };
}

/** A file's stat, `undefined` when it is not a regular file now. */
async function statOf(path: string): Promise<FileStat | undefined> {
  try {
    const s = await stat(path, { bigint: true });
    return s.isFile() ? { size: Number(s.size), mtimeNs: String(s.mtimeNs), dev: String(s.dev), ino: String(s.ino) } : undefined;
  } catch {
    return undefined;
  }
}

/** Whether `path` holds the content `fingerprint` names, by its samples (`fp2`/`fp1`); a `blake3:` value is left to the job (`undefined`). */
async function sampledMatch(path: string, fingerprint: string, s: FileStat): Promise<boolean | undefined> {
  if (fingerprint.startsWith("blake3:")) return undefined;
  const fh = await open(path, "r").catch(() => undefined);
  if (fh === undefined) return false;
  try {
    return await fingerprintMatches(fingerprint, fh, BigInt(s.size), BigInt(s.mtimeNs), { maxWholeBytes: 0 });
  } catch {
    return false;
  } finally {
    await fh.close();
  }
}

/** The fields of an asset the refresh's `asset.update` carries over unchanged (its probe's). */
const PROBE_FIELDS = ["duration", "video", "audio", "image", "lottie", "font", "lut"] as const;

export class HashFill {
  readonly #deps: HashFillDeps;
  readonly #marks: HashMarkStore;
  readonly #log: (message: string) => void;
  /** Jobs in flight, by project, asset and fingerprint. */
  readonly #inflight = new Map<string, string>();

  constructor(deps: HashFillDeps) {
    this.#deps = deps;
    this.#marks = deps.marks ?? new MemoryHashMarks();
    this.#log = deps.log ?? (() => undefined);
  }

  /** A job ended (the engine's `onDone`): its asset may be asked for again. */
  jobDone(job: Pick<JobView, "id" | "kind">): void {
    if (job.kind !== MEDIA_HASH) return;
    for (const [k, id] of this.#inflight) if (id === job.id) this.#inflight.delete(k);
  }

  /**
   * The project was opened, or a commit added `assets` (all of the branch's when absent): each
   * asset without a hash gets a job, and each hashed one whose file's stat moved is re-read
   * (module docs). Never fails: a refusal is logged.
   */
  async used(projectId: string, branch: string, assets?: ReadonlyArray<string>): Promise<void> {
    try {
      const snap = await this.#snapshot(projectId, branch);
      const all = snap.project.assets ?? {};
      for (const id of assets ?? Object.keys(all)) {
        const a = Object.hasOwn(all, id) ? all[id] : undefined;
        if (a !== undefined) await this.#consider(projectId, branch, id, a).catch((e: unknown) => this.#log(`media: asset ${id} was not hashed: ${String((e as Error)?.message ?? e)}`));
      }
    } catch (e) {
      this.#log(`media: the hash fill of a project did not run: ${e instanceof Error ? e.message : String(e)}`);
    }
  }

  /**
   * `asset.hash`: hash asset `asset` of `branch` now. Answers its recorded hash (`unchanged`),
   * or the job that will commit one. `ASSET_NOT_FOUND`; `INVALID_REQUEST {reason: "legacy"}`
   * for a schema-8 location (relink it first); `ORIGINALS_MISSING` when its file is not here;
   * `ASSET_CHANGED` when the file is not the one the record names; `SERVER_UNAVAILABLE` without
   * a job engine.
   */
  hashNow(projectId: string, branch: string, asset: string): Effect.Effect<HashNowAnswer, FinError> {
    const self = this;
    return Effect.gen(function* () {
      const snap = yield* Effect.tryPromise({ try: () => self.#snapshot(projectId, branch), catch: toFinError });
      const all = snap.project.assets ?? {};
      const a = Object.hasOwn(all, asset) ? all[asset] : undefined;
      if (a === undefined) return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${asset} on ${branch}`, { asset, branch }, "use the id of an existing asset"));
      if (typeof a.contentHash === "string") return { asset, contentHash: a.contentHash, unchanged: true } as const;
      const loc = asLocation(a.location);
      if (loc?.root.kind === "legacy") {
        return yield* Effect.fail(finError("INVALID_REQUEST", `asset ${asset} still names its file by a schema-8 path`, { asset, reason: "legacy" }, `fin asset relink ${asset}, then hash it`));
      }
      const path = assetPath(a, rootsOfProject(self.#deps.registry, projectId));
      if (path === undefined) return yield* Effect.fail(finError("ORIGINALS_MISSING", `the original of asset ${asset} is offline`, { asset, reason: "unmapped", root: loc?.root ?? null }, "map its folder on this server, or relink the asset"));
      const r = yield* Effect.tryPromise({ try: () => self.#fill(projectId, branch, asset, a, path), catch: toFinError });
      if (r === "missing") return yield* Effect.fail(finError("ORIGINALS_MISSING", `the original of asset ${asset} is not on this machine`, { asset, reason: "missing" }, "put the file back, or relink the asset"));
      if (r === "changed") {
        return yield* Effect.fail(finError("ASSET_CHANGED", `the file of asset ${asset} changed since it was added`, { asset, reason: "fingerprint" }, "relink the asset to its file, or add the new file as an asset (fin asset add)"));
      }
      if (r === "noEngine") return yield* Effect.fail(finError("SERVER_UNAVAILABLE", "this server runs no media jobs", {}, "start finisherd with its job engine"));
      return { asset, job: r.job } as const;
    });
  }

  /**
   * A `media.hash` job's hash of the file `host` names (its kind's `onSucceeded`, at least
   * once): committed as `asset.hash`, or for a re-read that found another hash, as
   * `asset.update` to the `blake3:` fingerprint; a record that moved on gets nothing.
   */
  settle(host: MediaHashHost, hash: string): Effect.Effect<unknown, FinError> {
    return Effect.tapError(Effect.tryPromise({ try: () => this.#settle(host, hash), catch: toFinError }), (e) =>
      Effect.sync(() => this.#log(`media: the hash of asset ${host.asset} was not recorded: ${e.code} ${e.message}`)),
    );
  }

  async #settle(host: MediaHashHost, hash: string): Promise<unknown> {
    const { projectId, branch, asset } = host;
    const snap = await this.#snapshot(projectId, branch);
    const a = snap.project.assets?.[asset];
    if (a === undefined || a.fingerprint !== host.fingerprint) return { asset, unchanged: true };
    const mark = (fingerprint: string): void => this.#marks.put(projectId, asset, { ...host.file, fingerprint, contentHash: hash });
    if (a.contentHash === hash) {
      mark(host.fingerprint);
      return { asset, unchanged: true };
    }
    // A re-read (point 2) or a `blake3:` fingerprint the bytes no longer have: the content changed
    // where the samples do not look; the fingerprint becomes the full hash (Task 13 point 2).
    const changed = host.prior !== undefined || (a.fingerprint?.startsWith("blake3:") === true && a.fingerprint !== hash);
    if (!changed && a.contentHash === undefined) {
      const op = { op: "asset.hash", id: asset, fingerprint: host.fingerprint, contentHash: hash };
      const c = await this.#commit(projectId, branch, snap, op);
      mark(host.fingerprint);
      return c;
    }
    const op: Record<string, unknown> = { op: "asset.update", id: asset, kind: a.kind, location: a.location, fingerprint: hash, contentHash: hash };
    for (const f of PROBE_FIELDS) if (a[f] !== undefined) op[f] = a[f];
    const c = await this.#commit(projectId, branch, snap, op);
    mark(hash);
    return c;
  }

  async #commit(projectId: string, branch: string, snap: Snap, op: unknown): Promise<unknown> {
    const tx = { txId: ulid(), author: HASH_AUTHOR, branch, baseRev: snap.rev, schemaVersion: snap.project.schemaVersion, ops: [op] };
    return Effect.runPromise(this.#deps.registry.commit(projectId, tx));
  }

  async #snapshot(projectId: string, branch: string): Promise<Snap> {
    return (await Effect.runPromise(this.#deps.registry.snapshot(projectId, branch))) as unknown as Snap;
  }

  /** One asset at open or after its add (module docs). */
  async #consider(projectId: string, branch: string, id: string, a: AssetJson): Promise<void> {
    const loc = asLocation(a.location);
    if (loc === undefined || loc.root.kind === "legacy" || typeof a.fingerprint !== "string" || a.fingerprint.startsWith("fp1:")) return;
    const path = assetPath(a, rootsOfProject(this.#deps.registry, projectId));
    if (path === undefined) return;
    if (a.contentHash === undefined) {
      await this.#fill(projectId, branch, id, a, path);
      return;
    }
    const now = await statOf(path);
    if (now === undefined) return;
    const m = this.#marks.get(projectId, id);
    const current = m !== undefined && m.fingerprint === a.fingerprint && m.contentHash === a.contentHash;
    if (current && sameStat(m, now)) return;
    // Not compared yet: taken as unchanged when its samples match (the stated residual).
    if (!current) {
      if ((await sampledMatch(path, a.fingerprint, now)) !== false) this.#marks.put(projectId, id, { ...now, fingerprint: a.fingerprint, contentHash: a.contentHash });
      return;
    }
    await this.#fill(projectId, branch, id, a, path, a.contentHash);
  }

  /** Submits the job for `a`'s file at `path` (`prior`: a re-read), unless its samples say it is another file. */
  async #fill(projectId: string, branch: string, id: string, a: AssetJson, path: string, prior?: string): Promise<"missing" | "changed" | "noEngine" | { job: string }> {
    const engine = this.#deps.engine;
    const fingerprint = a.fingerprint ?? "";
    const key = JSON.stringify([projectId, branch, id, fingerprint]);
    const running = this.#inflight.get(key);
    if (running !== undefined) return { job: running };
    // The stat first: the worker refuses a file whose size or mtime moved after the sample check.
    const file = await statOf(path);
    if (file === undefined) return "missing";
    if ((await sampledMatch(path, fingerprint, file)) === false) return "changed";
    if (engine === undefined) return "noEngine";
    const loc = asLocation(a.location)!;
    const params = await this.#params(projectId, loc);
    if (params === undefined) return "missing";
    const host: MediaHashHost = { projectId, branch, asset: id, fingerprint, ...(prior === undefined ? {} : { prior }), rel: loc.path.split("/"), file };
    const job = await Effect.runPromise(engine.submit(HASH_OWNER, { kind: MEDIA_HASH, params, project: projectId, priority: "background", host }));
    this.#inflight.set(key, job.id);
    return { job: job.id };
  }

  /** The job's params for a file at `loc`: its root folder, the volume it is on, the read budget. */
  async #params(projectId: string, loc: NonNullable<ReturnType<typeof asLocation>>): Promise<LibraryHashParams | undefined> {
    const roots = rootsOfProject(this.#deps.registry, projectId);
    if (roots === undefined) return undefined;
    const id = (loc.root as { id?: string }).id;
    if (loc.root.kind === "library" && id !== undefined) {
      const lib = this.#deps.library?.(id);
      if (lib === undefined) return undefined;
      return { library: id, root: lib.root, hydrate: lib.hydrate, ...(lib.readBps === undefined ? {} : { readBps: lib.readBps }), volume: lib.volume, items: ["1"] };
    }
    const root = loc.root.kind === "project" ? roots.project : loc.root.kind === "folder" && id !== undefined ? roots.folders[id] : undefined;
    if (root === undefined || this.#deps.volumeOf === undefined) return undefined;
    const volume = await this.#deps.volumeOf(root);
    return { library: projectId, root, hydrate: false, readBps: HASH_READ_BPS, volume, items: ["1"] };
  }
}
