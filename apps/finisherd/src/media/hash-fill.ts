// Filling an asset's whole-file hash (arch D40, plan arch-schema9 Task 11; Task 13 point 2).
//
// - **Fill.** `asset.probe` hashes a file of at most 256 MiB itself (`contentHash` in the add).
//   Every other project asset without a `contentHash` (a larger file, one added without a server
//   probe, one an `asset.update` or a relink left without one) gets a `media.hash` job
//   (`jobs/kinds/media.hash.ts`: background priority, a read budget of its own), started when a
//   commit leaves the asset without a hash and when the project is opened. Before the job the
//   file's sampled fingerprint is checked against the record: a file that is not the one the
//   record names is left alone (6E's refresh owns changed files). The job's hash is committed as
//   `asset.hash` by the system author `system:media`; a record that moved on meanwhile gets
//   nothing. A read-only project (`OLD_LAYOUT`, any `readOnly` status) is never hashed, nor is a
//   branch with a reason of its own (`branches[].readOnly`: its lease held elsewhere, …), nor a
//   branch catching up on a seed rebuild (#578: `SEED_DIFFERS` `details.readOnly`, refused
//   `CATCHING_UP`): its job's hash is marked only, and the store's `rebuilt` event runs the open's
//   fill again (`wiring.ts`), which records it from the mark (#762).
//   Nor does the fill write on a merged or archived branch (#639): a record there would make a
//   merged branch active again, and its merge would only find it already present. Only an explicit
//   `hashNow` on that branch records it (a deliberate edit, as any other).
// - **One read per file** (review B1): one job per project, asset and record fingerprint, whichever
//   branches ask; each branch that asked while it ran gets its own commit when it ends (they
//   merge clean: fin-core skips a copied `asset.hash` whose result the target has). A file this
//   server already read whole (its mark, below, at the file's stat now) is not read again: its
//   hash is committed at once.
// - **Point 2: a changed stat with an equal `fp2`.** Each whole read leaves a mark (`hash-marks.ts`,
//   per project, asset and record fingerprint: the file's hash, size, mtime and identity). At
//   open, a hashed asset whose file's stat moved while its sampled fingerprint did not is hashed
//   again: the same hash means untouched (the mark moves); another hash means the file changed
//   where the samples do not look, and the refresh commits `asset.update` whose `fingerprint`
//   and `contentHash` are both that `blake3:` value (Task 13 point 2: every cache key moves with
//   the fingerprint), the asset's location and probe fields as they were. A hashed asset with no
//   mark is taken as unchanged and marked (the residual the spec records).
// - **A `blake3:` fingerprint** names the bytes themselves (review B3): a file whose hash is
//   another is another file, and nothing is committed (6E's refresh owns it).
// - **`hashNow`** (`asset.hash` RPC, `fin asset hash <id> [--wait]`): the same, for one asset,
//   now; it answers the job, or with `wait` the hash once recorded (or why it was not), waited
//   for here, so the caller needs no access to the server's job (review B2).
// - `legacy` assets (schema 8's path) are not hashed: `legacy-relink.ts` converts them first.
import { open, stat } from "node:fs/promises";
import { forClient, isBusy, ORIGINAL_FS } from "./original-fs.ts";
import { type FinError, type FinErrorData, JOB_WAIT_DEFAULT_MS, JOB_WAIT_MAX_MS, type JobOwner, type JobView } from "@finisher/contracts";
import type { LibraryHashParams, VolumeIdentity } from "@finisher/core-types";
import { Effect } from "effect";
import { ulid } from "../control/ulid.ts";
import { finError, finErrorRaw, toFinError } from "../errors.ts";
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

/**
 * A system commit's meta: committed only while the branch head is `rev` (else `CONFLICT {reason:
 * headMoved}`); `activeOnly`: and only while the branch is not merged, checked by the store in the
 * write (else `CONFLICT {reason: branchMerged}`, #639), for the server's own file facts.
 */
export const ON_HEAD = (rev: number, activeOnly = false) => ({ actor: { kind: "system" }, expectRev: rev, ...(activeOnly ? { activeOnly: true } : {}) });

/** The store's refusal of an `expectRev` that is no longer the head. */
export const headMoved = (e: FinError): boolean => e.code === "CONFLICT" && (e.details as { reason?: unknown } | null | undefined)?.reason === "headMoved";

/** The store's refusal of an `activeOnly` commit on a merged branch (#639). */
export const branchMerged = (e: FinError): boolean => e.code === "CONFLICT" && (e.details as { reason?: unknown } | null | undefined)?.reason === "branchMerged";

/** The branches a seed rebuild holds read-only (`CATCHING_UP`) until its swap: status `SEED_DIFFERS` `details.readOnly` (#578). */
export function catchingUp(status: { readonly warnings?: ReadonlyArray<{ readonly code: string; readonly details?: Readonly<Record<string, unknown>> }> }): ReadonlySet<string> {
  const w = status.warnings?.find((x) => x.code === "SEED_DIFFERS");
  const ids = w?.details?.readOnly;
  return new Set(Array.isArray(ids) ? ids.filter((b): b is string => typeof b === "string") : []);
}

type ReadOnlyStatus = { readonly readOnly?: { readonly reason: string; readonly fix: string } | null; readonly branches?: ReadonlyArray<{ readonly branch: string; readonly readOnly?: { readonly reason: string; readonly fix?: string } | null }> };

/**
 * Why a write on `branch` is refused before it is tried: the project's reason (`status.readOnly`),
 * else the branch's own (`branches[].readOnly`: a fork or conflict copy in its subtree, another
 * device's branch, its lease held elsewhere or lost; U2 stage 3 Task 12), with its `fix` and, for
 * the branch's own, the `branch` it names.
 */
export function readOnlyOf(status: ReadOnlyStatus, branch: string): { readonly reason: string; readonly fix?: string; readonly branch?: string } | undefined {
  if (status.readOnly != null) return status.readOnly;
  const own = status.branches?.find((b) => b.branch === branch)?.readOnly;
  return own == null ? undefined : { reason: own.reason, ...(own.fix === undefined ? {} : { fix: own.fix }), branch };
}

/**
 * `PROJECT_READ_ONLY {reason: CATCHING_UP}` for `branch` while a seed rebuild holds it, in the
 * shape of the store's own refusal of a write there (`catching_up_error`, without `seedBranch`,
 * which status does not name per branch): retryable until the swap, unless the rebuild failed.
 */
export function catchingUpRefusal(status: Parameters<typeof catchingUp>[0], projectId: string, branch: string): FinError | undefined {
  if (!catchingUp(status).has(branch)) return undefined;
  const failed = status.warnings?.find((x) => x.code === "SEED_DIFFERS")?.details?.rebuildFailed;
  const fix =
    typeof failed === "string"
      ? "the rebuild of this branch's database from the log failed: run fin project rebuild (it takes no snapshot)"
      : "wait: the project database is being rebuilt from the log, as a folder snapshot it was seeded from differs from it; the branch is writable again once the rebuilt database is in place";
  return finError(
    "PROJECT_READ_ONLY",
    `branch ${branch} is read-only (CATCHING_UP): its assets are not hashed until the project database is rebuilt`,
    { reason: "CATCHING_UP", projectId, branch, ...(typeof failed === "string" ? { seedRebuildFailed: failed } : {}) },
    fix,
  );
}

/** A library root's job fields (the library registry's row). */
export interface HashLibrary {
  readonly root: string;
  readonly volume: VolumeIdentity;
  readonly hydrate: boolean;
  readonly readBps?: number | undefined;
}

export interface HashFillDeps {
  readonly registry: Pick<ProjectRegistryShape, "snapshot" | "commit" | "dirOf" | "status" | "branches"> & { readonly rootsOf?: ((projectId: string) => Roots | undefined) | undefined };
  /** Submits and waits for the job (the engine's); absent: nothing is hashed in the background. */
  readonly engine?: Pick<JobEngine, "submit" | "wait">;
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
  | { readonly asset: string; readonly job: string }
  | { readonly asset: string; readonly contentHash: string; readonly job?: string };

/** `hashNow`'s options: `wait` for the hash to be recorded, at most `timeoutMs`. */
export interface HashNowOptions {
  readonly wait?: boolean | undefined;
  readonly timeoutMs?: number | undefined;
}

/** One branch's outcome of a read hash (the job's result's `settled`). */
export type Settled =
  | { readonly contentHash: string; readonly rev?: number; readonly txId?: string }
  | { readonly skipped: "changed" | "moved" | "readOnly" | "inactive" }
  | { readonly error: FinErrorData };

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

/** A job in flight for one project, asset and fingerprint: its id once submitted, every branch that asked, and those that asked by `hashNow`. */
interface InFlight {
  readonly started: Promise<FillResult>;
  readonly branches: Set<string>;
  readonly explicit: Set<string>;
  id?: string;
}

type FillResult = "changed" | "noEngine" | "missing" | { readonly job: string };

/** A file's stat, `undefined` when it is not a regular file now (also the analysis reach's live check, `analysis/reach.ts`). */
export async function statOf(path: string): Promise<FileStat | undefined> {
  try {
    const s = await ORIGINAL_FS.call(path, () => stat(path, { bigint: true }));
    return s.isFile() ? { size: Number(s.size), mtimeNs: String(s.mtimeNs), dev: String(s.dev), ino: String(s.ino) } : undefined;
  } catch (e) {
    // A stalled volume (#218) is no missing file: its caller fails retryable.
    if (isBusy(e)) throw forClient(e);
    return undefined;
  }
}

/** Whether `path` holds the content `fingerprint` names, by its samples (`fp2`/`fp1`); a `blake3:` value is left to the job (`undefined`). Also the analysis reach's live check. */
export async function sampledMatch(path: string, fingerprint: string, s: FileStat): Promise<boolean | undefined> {
  if (fingerprint.startsWith("blake3:")) return undefined;
  // The open and the sampled reads, as one call under the shared limiter (#218): a stalled volume throws `MEDIA_BUSY`.
  return ORIGINAL_FS.call(
    path,
    async () => {
      const fh = await open(path, "r").catch(() => undefined);
      if (fh === undefined) return false;
      try {
        return await fingerprintMatches(fingerprint, fh, BigInt(s.size), BigInt(s.mtimeNs), { maxWholeBytes: 0 });
      } catch {
        return false;
      } finally {
        await fh.close();
      }
    },
    { kind: "read" },
  ).catch((e: unknown) => {
    throw forClient(e);
  });
}

const dataOf = (e: FinError): FinErrorData => ({ code: e.code, message: e.message, details: e.details, ...(e.fix === undefined ? {} : { fix: e.fix }) });
const errorOf = (d: FinErrorData): FinError => finErrorRaw(d.code, d.message, d.details, d.fix);
const keyOf = (projectId: string, asset: string, fingerprint: string): string => JSON.stringify([projectId, asset, fingerprint]);

/** The fields of an asset the refresh's `asset.update` carries over unchanged (its probe's). */
const PROBE_FIELDS = ["duration", "video", "audio", "image", "lottie", "font", "lut"] as const;

export class HashFill {
  readonly #deps: HashFillDeps;
  readonly #marks: HashMarkStore;
  readonly #log: (message: string) => void;
  /** Jobs in flight, by project, asset and fingerprint (`keyOf`). */
  readonly #inflight = new Map<string, InFlight>();

  constructor(deps: HashFillDeps) {
    this.#deps = deps;
    this.#marks = deps.marks ?? new MemoryHashMarks();
    this.#log = deps.log ?? (() => undefined);
  }

  /** A job ended (the engine's `onDone`): its asset may be asked for again. */
  jobDone(job: Pick<JobView, "id" | "kind">): void {
    if (job.kind !== MEDIA_HASH) return;
    for (const [k, f] of this.#inflight) if (f.id === job.id) this.#inflight.delete(k);
  }

  /**
   * The project was opened (`assets` absent: every asset of the branch), or a commit left
   * `assets` changed (`missingOnly`: only those without a hash are looked at): each asset without
   * a hash gets one, and each hashed one whose file's stat moved is re-read (module docs). Never
   * fails: a refusal is logged.
   */
  async used(projectId: string, branch: string, assets?: ReadonlyArray<string>, missingOnly = false): Promise<void> {
    try {
      if ((await this.#readOnly(projectId, branch)) || !(await this.#active(projectId, branch))) return;
      const snap = await this.#snapshot(projectId, branch);
      const all = snap.project.assets ?? {};
      for (const id of assets ?? Object.keys(all)) {
        const a = Object.hasOwn(all, id) ? all[id] : undefined;
        if (a === undefined || (missingOnly && a.contentHash !== undefined)) continue;
        await this.#consider(projectId, branch, id, a).catch((e: unknown) => this.#log(`media: asset ${id} was not hashed: ${String((e as Error)?.message ?? e)}`));
      }
    } catch (e) {
      this.#log(`media: the hash fill of a project did not run: ${e instanceof Error ? e.message : String(e)}`);
    }
  }

  /**
   * `asset.hash`: hash asset `asset` of `branch` now. Answers its recorded hash (`unchanged`), the
   * job that will commit one, or with `wait` the hash once recorded (`HashNowOptions`).
   * `ASSET_NOT_FOUND`; `PROJECT_READ_ONLY` (also `CATCHING_UP` for a branch a seed rebuild holds,
   * up front: no job is started); `INVALID_REQUEST {reason: "legacy"}` for a schema-8
   * location (relink it first); `ORIGINALS_MISSING` when its file is not here; `ASSET_CHANGED`
   * when the file is not the one the record names; `SERVER_UNAVAILABLE` without a job engine;
   * waiting, `WAIT_TIMEOUT {jobs, timeoutMs}` (the job runs on), the job's error, or the error
   * that kept the hash from being recorded.
   */
  hashNow(projectId: string, branch: string, asset: string, opts: HashNowOptions = {}): Effect.Effect<HashNowAnswer, FinError> {
    const self = this;
    const attempt = <A>(f: () => Promise<A>) => Effect.tryPromise({ try: f, catch: toFinError });
    return Effect.gen(function* () {
      const timeoutMs = opts.timeoutMs ?? JOB_WAIT_DEFAULT_MS;
      if (!(Number.isInteger(timeoutMs) && timeoutMs >= 1 && timeoutMs <= JOB_WAIT_MAX_MS)) {
        return yield* Effect.fail(finError("INVALID_REQUEST", `timeoutMs is 1 to ${JOB_WAIT_MAX_MS}, not ${timeoutMs}`, { field: "timeoutMs", max: JOB_WAIT_MAX_MS }));
      }
      const status = yield* self.#deps.registry.status(projectId);
      const ro = readOnlyOf(status, branch);
      if (ro !== undefined) {
        return yield* Effect.fail(finError("PROJECT_READ_ONLY", "the project is read-only: its assets are not hashed", { projectId, reason: ro.reason, ...(ro.branch === undefined ? {} : { branch: ro.branch }) }, ro.fix));
      }
      const held = catchingUpRefusal(status, projectId, branch);
      if (held !== undefined) return yield* Effect.fail(held);
      const snap = yield* attempt(() => self.#snapshot(projectId, branch));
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
      const missing = finError("ORIGINALS_MISSING", `the original of asset ${asset} is not on this machine`, { asset, reason: "missing" }, "put the file back, or relink the asset");
      const file = yield* attempt(() => statOf(path));
      if (file === undefined) return yield* Effect.fail(missing);
      // Already read whole at this stat (another branch's job): recorded now, nothing is read.
      const known = self.#known(projectId, asset, a.fingerprint ?? "", file);
      if (known !== undefined) return yield* answerOf(asset, yield* attempt(() => self.#record(projectId, branch, asset, a.fingerprint ?? "", known, file, true)));
      const r = yield* attempt(() => self.#fill(projectId, branch, asset, a, path, file, undefined, true));
      if (r === "missing") return yield* Effect.fail(missing);
      if (r === "changed") return yield* Effect.fail(changedError(asset));
      if (r === "noEngine" || self.#deps.engine === undefined) return yield* Effect.fail(finError("SERVER_UNAVAILABLE", "this server runs no media jobs", {}, "start finisherd with its job engine"));
      if (opts.wait !== true) return { asset, job: r.job } as const;
      const [view] = yield* self.#deps.engine.wait([r.job], { timeoutMs });
      return yield* self.#waited(projectId, branch, asset, view!);
    });
  }

  /** The answer of a waited job for `branch` (its result's `settled`, else the record as it is now). */
  #waited(projectId: string, branch: string, asset: string, view: JobView): Effect.Effect<HashNowAnswer, FinError> {
    if (view.state !== "succeeded") return Effect.fail(errorOf(view.error ?? { code: "JOB_FAILED", message: `the hash job ended ${view.state}`, details: { job: view.id, state: view.state } }));
    const settled = (view.result as { settled?: Record<string, Settled> } | undefined)?.settled;
    const mine = settled !== undefined && Object.hasOwn(settled, branch) ? settled[branch] : undefined;
    if (mine !== undefined) return Effect.map(answerOf(asset, mine), (a) => ({ ...a, job: view.id }));
    const item = view.itemErrors?.[0]?.error;
    if (item !== undefined) return Effect.fail(errorOf(item));
    // Settled before this branch asked (a restart's re-run): the record says.
    return Effect.flatMap(
      Effect.tryPromise({ try: () => this.#snapshot(projectId, branch), catch: toFinError }),
      (snap) => {
        const h = snap.project.assets?.[asset]?.contentHash;
        return h === undefined ? Effect.fail(finError("ASSET_HASH_MISSING", `the hash of asset ${asset} was not recorded`, { assets: [asset] }, `run fin asset hash ${asset} --wait again`)) : Effect.succeed({ asset, contentHash: h, job: view.id });
      },
    );
  }

  /**
   * A `media.hash` job's hash of the file `host` names (its kind's `onSucceeded`, at least
   * once): marked, then committed on each branch that asked (`#record`). Never fails: each
   * branch's refusal is logged and is its outcome.
   */
  settle(host: MediaHashHost, hash: string, job: string): Effect.Effect<Readonly<Record<string, Settled>>> {
    return Effect.promise(async () => {
      const { projectId, asset, fingerprint } = host;
      const f = this.#inflight.get(keyOf(projectId, asset, fingerprint));
      const branches = new Set([host.branch, ...(f?.id === job ? f.branches : [])]);
      const explicit = f?.id === job ? f.explicit : new Set<string>();
      this.#marks.put(projectId, asset, { ...host.file, fingerprint, contentHash: hash });
      const out: Record<string, Settled> = {};
      for (const b of branches) {
        out[b] = await this.#record(projectId, b, asset, fingerprint, hash, host.file, explicit.has(b)).catch((e: unknown) => {
          const err = toFinError(e);
          this.#log(`media: the hash of asset ${asset} was not recorded on ${b}: ${err.code} ${err.message}`);
          return { error: dataOf(err) };
        });
      }
      return out;
    });
  }

  /**
   * Records `hash`, the whole hash of the file the record's `fingerprint` names (stat `file`),
   * on `branch`: `asset.hash` for a record without one; for a sampled fingerprint whose recorded
   * hash is another, `asset.update` to the `blake3:` fingerprint (module docs); nothing for a
   * `blake3:` fingerprint the bytes no longer have, a record that moved on, a read-only project,
   * or (unless `explicit`: asked by `hashNow`) a merged or archived branch (#639).
   */
  async #record(projectId: string, branch: string, asset: string, fingerprint: string, hash: string, file: FileStat, explicit = false): Promise<Settled> {
    // On the head it was decided at: a head that moved meanwhile is read again.
    for (let attempt = 0; ; attempt++) {
      try {
        return await this.#recordOnce(projectId, branch, asset, fingerprint, hash, file, explicit);
      } catch (e) {
        if (attempt >= 2 || !headMoved(toFinError(e))) throw e;
      }
    }
  }

  async #recordOnce(projectId: string, branch: string, asset: string, fingerprint: string, hash: string, file: FileStat, explicit: boolean): Promise<Settled> {
    if (await this.#readOnly(projectId, branch)) return { skipped: "readOnly" };
    const snap = await this.#snapshot(projectId, branch);
    const a = snap.project.assets?.[asset];
    if (a === undefined || a.fingerprint !== fingerprint) return { skipped: "moved" };
    if (a.contentHash === hash) return { contentHash: hash };
    if (fingerprint.startsWith("blake3:") && fingerprint !== hash) return { skipped: "changed" };
    if (a.contentHash === undefined) {
      const c = await this.#commit(projectId, branch, snap, { op: "asset.hash", id: asset, fingerprint, contentHash: hash }, explicit);
      return c === "inactive" ? { skipped: "inactive" } : { contentHash: hash, ...c };
    }
    const op: Record<string, unknown> = { op: "asset.update", id: asset, kind: a.kind, location: a.location, fingerprint: hash, contentHash: hash };
    for (const f of PROBE_FIELDS) if (a[f] !== undefined) op[f] = a[f];
    const c = await this.#commit(projectId, branch, snap, op, explicit);
    if (c === "inactive") return { skipped: "inactive" };
    this.#marks.put(projectId, asset, { ...file, fingerprint: hash, contentHash: hash });
    return { contentHash: hash, ...c };
  }

  /** Commits `op` on the head `snap` was read at; unless `explicit`, only on an active branch (the store's guard, #639): `"inactive"` when it is merged. */
  async #commit(projectId: string, branch: string, snap: Snap, op: unknown, explicit: boolean): Promise<{ rev: number; txId: string } | "inactive"> {
    const tx = { txId: ulid(), author: HASH_AUTHOR, branch, baseRev: snap.rev, schemaVersion: snap.project.schemaVersion, ops: [op] };
    const commit = Effect.map(this.#deps.registry.commit(projectId, tx, undefined, ON_HEAD(snap.rev, !explicit)), (c) => c as { rev: number; tx: { txId: string } });
    const c = await Effect.runPromise(Effect.catchIf(commit, branchMerged, () => Effect.succeed("inactive" as const)));
    return c === "inactive" ? c : { rev: c.rev, txId: c.tx.txId };
  }

  async #snapshot(projectId: string, branch: string): Promise<Snap> {
    return (await Effect.runPromise(this.#deps.registry.snapshot(projectId, branch))) as unknown as Snap;
  }

  /** The project or `branch` is read-only, or `branch` catches up on a seed rebuild (module docs). */
  async #readOnly(projectId: string, branch: string): Promise<boolean> {
    const status = await Effect.runPromise(this.#deps.registry.status(projectId));
    return readOnlyOf(status, branch) !== undefined || catchingUp(status).has(branch);
  }

  /** Whether `branch` is active: neither merged nor archived (#639). An unknown branch is not. */
  async #active(projectId: string, branch: string): Promise<boolean> {
    const { branches } = await Effect.runPromise(this.#deps.registry.branches(projectId, true));
    return branches.some((b) => b.id === branch && b.state === "active");
  }

  /** The hash this server read of the file `fingerprint` names, when its stat is still `file`'s. */
  #known(projectId: string, asset: string, fingerprint: string, file: FileStat): string | undefined {
    const m = this.#marks.get(projectId, asset, fingerprint);
    return m !== undefined && sameStat(m, file) ? m.contentHash : undefined;
  }

  /** One asset at open or after a commit (module docs). */
  async #consider(projectId: string, branch: string, id: string, a: AssetJson): Promise<void> {
    const loc = asLocation(a.location);
    if (loc === undefined || loc.root.kind === "legacy" || typeof a.fingerprint !== "string" || a.fingerprint.startsWith("fp1:")) return;
    const path = assetPath(a, rootsOfProject(this.#deps.registry, projectId));
    if (path === undefined) return;
    const now = await statOf(path);
    if (now === undefined) return;
    const known = this.#known(projectId, id, a.fingerprint, now);
    if (known !== undefined) {
      if (known === a.contentHash) return;
      // Read whole at this stat already (another branch's job, or this one's before a restart).
      const s = await this.#record(projectId, branch, id, a.fingerprint, known, now);
      if ("error" in s) this.#log(`media: the hash of asset ${id} was not recorded on ${branch}: ${s.error.code} ${s.error.message}`);
      return;
    }
    if (a.contentHash === undefined) {
      await this.#fill(projectId, branch, id, a, path, now);
      return;
    }
    if (this.#marks.get(projectId, id, a.fingerprint) === undefined) {
      // Not compared yet: taken as unchanged when its samples match (the stated residual).
      if ((await sampledMatch(path, a.fingerprint, now)) !== false) this.#marks.put(projectId, id, { ...now, fingerprint: a.fingerprint, contentHash: a.contentHash });
      return;
    }
    await this.#fill(projectId, branch, id, a, path, now, a.contentHash);
  }

  /**
   * The job for `a`'s file at `path` (stat `file`; `prior`: a re-read), unless its samples say it
   * is another file: one per project, asset and fingerprint, joined by every branch that asks
   * while it is in flight.
   */
  async #fill(projectId: string, branch: string, id: string, a: AssetJson, path: string, file: FileStat, prior?: string, explicit = false): Promise<FillResult> {
    const fingerprint = a.fingerprint ?? "";
    const key = keyOf(projectId, id, fingerprint);
    const running = this.#inflight.get(key);
    if (running !== undefined) {
      running.branches.add(branch);
      if (explicit) running.explicit.add(branch);
      return running.started;
    }
    const f: InFlight = { started: this.#submit(projectId, branch, id, a, path, file, prior), branches: new Set([branch]), explicit: new Set(explicit ? [branch] : []) };
    this.#inflight.set(key, f);
    const r = await f.started.catch((e: unknown) => {
      this.#inflight.delete(key);
      throw e;
    });
    if (typeof r === "string") this.#inflight.delete(key);
    else f.id = r.job;
    return r;
  }

  async #submit(projectId: string, branch: string, id: string, a: AssetJson, path: string, file: FileStat, prior: string | undefined): Promise<FillResult> {
    const engine = this.#deps.engine;
    const fingerprint = a.fingerprint ?? "";
    // The stat was read first: the worker refuses a file whose size or mtime moved after the sample check.
    if ((await sampledMatch(path, fingerprint, file)) === false) return "changed";
    if (engine === undefined) return "noEngine";
    const loc = asLocation(a.location)!;
    const params = await this.#params(projectId, loc);
    if (params === undefined) return "missing";
    const host: MediaHashHost = { projectId, branch, asset: id, fingerprint, ...(prior === undefined ? {} : { prior }), rel: loc.path.split("/"), file };
    const job = await Effect.runPromise(engine.submit(HASH_OWNER, { kind: MEDIA_HASH, params, project: projectId, priority: "background", host }));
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

const changedError = (asset: string): FinError =>
  finError("ASSET_CHANGED", `the file of asset ${asset} changed since it was added`, { asset, reason: "fingerprint" }, "relink the asset to its file, or add the new file as an asset (fin asset add)");

/** What `asset.hash` answers for a branch's outcome. */
function answerOf(asset: string, s: Settled): Effect.Effect<{ readonly asset: string; readonly contentHash: string }, FinError> {
  if ("contentHash" in s) return Effect.succeed({ asset, contentHash: s.contentHash });
  if ("error" in s) return Effect.fail(errorOf(s.error));
  switch (s.skipped) {
    case "changed":
      return Effect.fail(changedError(asset));
    case "readOnly":
      return Effect.fail(finError("PROJECT_READ_ONLY", "the project is read-only: its assets are not hashed", { asset }, "open a writable copy of the project"));
    case "moved":
      return Effect.fail(finError("ASSET_CHANGED", `asset ${asset} was changed while its file was read`, { asset, reason: "record" }, `run fin asset hash ${asset} again`));
    case "inactive":
      // Never for a branch `hashNow` asked on (recorded there): a job another branch started.
      return Effect.fail(finError("INVALID_REQUEST", `the hash of asset ${asset} is not recorded on a merged or archived branch`, { asset, reason: "branchInactive" }, `run fin asset hash ${asset} on an active branch`));
  }
}
