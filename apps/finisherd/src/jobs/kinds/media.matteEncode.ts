// The `media.matteEncode` kind and its test-hooks producer (6D Task 17, Decision 22; spec §3.3,
// §11.3). A producer's alpha frames, staged by the host after the producer exited, are copied
// into the matte job's `in/` and encoded by `fin-workers media` as a full-range luma AV1 at the
// source's sample table; the host then copies the file into the project's `assets/` write-once
// and commits an `asset.add` of kind `matte` under the job's `txId`.
// - **Cold and single-use** (both kinds): the chunks are a less-trusted process's bytes, so a
//   cold spawn serves this one job and exits (the worker refuses either kind when warm), with the
//   job host's memory rule and time limit.
// - `media.testMatteProducer` (registered only with a test-hooks fin-node): writes moving-circle
//   chunks into its `out/`; `onSucceeded` copies them through the checked handles hooks get into
//   `<server-data>/media/mattes/<jobId>/` (private), where the matte job's `prepare` finds them.
//   Sub-project 8's producers replace it.
// - `media.matteEncode` `prepare`: fin-node's `prepareMatteJob` writes `in/table.bin` from the
//   source's file (refusing a source whose file changed, `ASSET_CHANGED`) and copies the staged
//   chunks into `in/` with `fin_shm::write_input`, each checked against the shape; the staging is
//   removed once copied. `producer` must be a plain job id (`JOB_PARAMS_INVALID` otherwise), so
//   the folder read and removed is always below `<server-data>/media/mattes/`. `onSucceeded`: `out/matte.mp4` into `assets/matte-<txId>.mp4` (a new
//   file, never replaced: a rerun finds its own copy by content), probed as a matte, then one
//   `asset.add` committed at the branch head under `txId`, or the record already there answered.
// - Pools: SVT-AV1 is a software encoder, so `cpu` (spec §3.3's `gpu, hwenc` is for the OS matte
//   encoders that follow 6B-1 on macOS and Windows).
import { createHash } from "node:crypto";
import { lstat, link, mkdir, open, rm, unlink } from "node:fs/promises";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { CommittedTx, MatteEncodeParams, MatteEncodeResult, TestMatteProducerParams, TestMatteProducerResult } from "@finisher/core-types";
import { probe, probeAsMatte } from "@finisher/fin-node";
import { Effect } from "effect";
import { attemptJson, finError, toFinError } from "../../errors.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { jobDirs } from "../files.ts";
import { mkdirSafe } from "../fsafe.ts";
import type { KindSpec, PrepareCtx } from "../kinds.ts";
import { mediaJournal } from "./media.journal.ts";

export const MEDIA_MATTE_ENCODE = "media.matteEncode";
export const MEDIA_TEST_MATTE_PRODUCER = "media.testMatteProducer";
/** fin-media's chunk layout (`jobs/matte.rs`): the header, the frames a chunk holds at most and its largest file. */
const HEADER_BYTES = 32;
const CHUNK_FRAMES = 64;
const CHUNK_MAX_BYTES = 256 * 1024 * 1024;
/** A `txId` names the asset's file and a producer's job id its staging folder: plain characters only. */
export const TX_ID = /^[A-Za-z0-9_-]{1,64}$/;

/** The frames every chunk but the last holds (fin-media's `chunk_frames`). */
export function chunkFrames(width: number, height: number): number {
  return Math.max(1, Math.min(CHUNK_FRAMES, Math.floor((CHUNK_MAX_BYTES - HEADER_BYTES) / Math.max(1, width * height))));
}

/** The chunks' file names (`alpha-NNNNNN.bin`), in order. */
export function chunkFiles(frames: number, width: number, height: number): string[] {
  const n = Math.ceil(frames / chunkFrames(width, height));
  return Array.from({ length: n }, (_, i) => `alpha-${String(i).padStart(6, "0")}.bin`);
}

/** Where a finished producer's chunks are staged. */
export function matteStaging(serverData: string, producerJob: string): string {
  return join(serverData, "media", "mattes", producerJob);
}

/** The asset file a matte job commits, relative to the project's folder. */
export const mattePath = (txId: string): string => `assets/matte-${txId}.mp4`;

async function copyHandle(ctx: PrepareCtx<unknown>, name: string, to: string, cap: number): Promise<void> {
  const src = await ctx.open(name, "r");
  try {
    const size = (await src.stat()).size;
    if (size > cap) throw finError("SHM_REFUSED", `${name} is larger than a chunk may be`, { file: name, reason: "overCap", size, cap });
    const dst = await open(to, "wx", 0o600);
    try {
      const buf = Buffer.alloc(Math.min(Math.max(size, 1), 1 << 20));
      for (let at = 0; at < size; ) {
        const { bytesRead } = await src.read(buf, 0, Math.min(buf.length, size - at), at);
        if (bytesRead === 0) break;
        await dst.write(buf, 0, bytesRead);
        at += bytesRead;
      }
      await dst.sync();
    } finally {
      await dst.close();
    }
  } finally {
    await src.close();
  }
}

/** `media.testMatteProducer` v1 (test-hooks builds only). */
export function mediaTestMatteProducerKind(deps: { readonly serverData: string }): KindSpec<TestMatteProducerParams, TestMatteProducerResult> {
  return {
    kind: MEDIA_TEST_MATTE_PRODUCER,
    version: 1,
    family: "media",
    scopes: ["project.read"],
    resources: ["cpu"],
    warm: false,
    defaultPriority: "normal",
    qos: "normal",
    timeoutS: 300,
    maxAttempts: 1,
    files: [{ name: "out/", mode: "write" }],
    memory: { fixedMiB: 512 },
    journal: mediaJournal,
    onSucceeded: (ctx) =>
      Effect.tryPromise({
        try: async () => {
          const p = ctx.job.params;
          const dir = matteStaging(deps.serverData, ctx.job.id);
          // A rerun of the hook starts the staging again.
          await rm(dir, { recursive: true, force: true });
          await mkdir(dir, { recursive: true, mode: 0o700 });
          const per = chunkFrames(p.width, p.height);
          for (const f of chunkFiles(p.frames, p.width, p.height)) {
            await copyHandle(ctx as PrepareCtx<unknown>, `out/${f}`, join(dir, f), HEADER_BYTES + per * p.width * p.height);
          }
          return ctx.result;
        },
        catch: toFinError,
      }),
  };
}

export interface MatteKindDeps {
  readonly serverData: string;
  readonly projects: Pick<ProjectRegistryShape, "onBranch" | "dirOf" | "snapshot" | "commit" | "txGet">;
  /** `<server-data>/jobs` (default: `join(serverData, "jobs")`). */
  readonly jobsRoot?: string;
}

/** What a matte job answers once committed. */
export interface MatteCommitted extends MatteEncodeResult {
  readonly asset: string;
  readonly path: string;
  readonly rev: number;
  readonly txId: string;
}

const invalid = (field: string, why: string): FinError =>
  finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "make a matte through the media.matte.encode RPC");

async function sha256Of(path: string): Promise<string> {
  const h = createHash("sha256");
  const f = await open(path, "r");
  try {
    for await (const chunk of f.createReadStream()) h.update(chunk as Buffer);
  } finally {
    await f.close().catch(() => undefined);
  }
  return h.digest("hex");
}

/** `out/matte.mp4` as `<dir>/assets/matte-<txId>.mp4`: a new file, or this job's own earlier copy (same bytes). */
async function placeOnce(ctx: PrepareCtx<unknown>, dir: string, txId: string, tmpName: string): Promise<string> {
  const assets = join(dir, "assets");
  await mkdir(assets, { recursive: true });
  const st = await lstat(assets);
  if (!st.isDirectory()) throw finError("IO_ERROR", "the project's assets/ is not a folder", { path: assets });
  const final = join(dir, mattePath(txId));
  const tmp = join(assets, `.${tmpName}.tmp`);
  await rm(tmp, { force: true });
  await copyHandle(ctx, "out/matte.mp4", tmp, Number.MAX_SAFE_INTEGER);
  try {
    await link(tmp, final);
  } catch (e) {
    if ((e as { code?: unknown }).code !== "EEXIST") throw e;
    if ((await sha256Of(final)) !== (await sha256Of(tmp))) {
      throw finError("CONFLICT", `${mattePath(txId)} already holds another file`, { path: mattePath(txId), txId }, "make the matte again with a new transaction id");
    }
  } finally {
    await unlink(tmp).catch(() => undefined);
  }
  return final;
}

interface AssetAddRecord {
  readonly op?: string;
  readonly kind?: string;
  readonly path?: string;
}

/** The answer of the record committed under `txId`, or `undefined`. */
function fromLog(found: unknown, txId: string, path: string): { readonly asset: string; readonly rev: number } | { readonly error: FinError } | undefined {
  const c = found as Partial<CommittedTx> | null;
  if (c === null || typeof c !== "object" || c.tx === undefined || typeof c.rev !== "number") return undefined;
  const op = (c.tx.ops?.[0] ?? {}) as AssetAddRecord;
  if (c.tx.ops?.length !== 1 || op.op !== "asset.add" || op.kind !== "matte" || op.path !== path) {
    return { error: finError("IDEM_KEY_REUSED", `transaction ${txId} was committed by another command`, { txId }, "make the matte with a new transaction id") };
  }
  const added = c.diff?.changes?.find((ch) => ch.kind === "asset" && ch.change === "added");
  return { asset: added?.id ?? "", rev: c.rev };
}

/** `media.matteEncode` v1. */
export function mediaMatteEncodeKind(deps: MatteKindDeps): KindSpec<MatteEncodeParams, unknown> {
  const root = deps.jobsRoot ?? join(deps.serverData, "jobs");
  return {
    kind: MEDIA_MATTE_ENCODE,
    version: 1,
    family: "media",
    scopes: ["project.write"],
    requiresProject: true,
    resources: ["cpu"],
    warm: false,
    defaultPriority: "normal",
    qos: "normal",
    timeoutS: 3600,
    stallS: 300,
    maxAttempts: 2,
    memory: { fixedMiB: 2048 },
    dedupe: (p) => (p.txId == null ? undefined : JSON.stringify([MEDIA_MATTE_ENCODE, p.projectId, p.txId])),
    journal: mediaJournal,
    files: (p) => [
      { name: "in/table.bin", mode: "read" as const },
      ...chunkFiles(p.frames, p.width, p.height).map((f) => ({ name: `in/${f}`, mode: "read" as const })),
      { name: "out/", mode: "write" as const },
    ],
    prepare: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        // The producer's id names the staging folder that is read, then removed: never a path.
        if (p.producer == null || !TX_ID.test(p.producer)) return yield* Effect.fail(invalid("producer", "required: a job id"));
        if (p.txId == null || !TX_ID.test(p.txId)) return yield* Effect.fail(invalid("txId", "required: letters, digits, _ and -"));
        const staged = matteStaging(deps.serverData, p.producer);
        const dirs = jobDirs(root, ctx.job.id);
        yield* Effect.tryPromise({ try: () => mkdirSafe(dirs.job, "in"), catch: toFinError });
        const done = yield* deps.projects.onBranch<{ rev: number }>(p.projectId, p.branch ?? "main", (engine, branch) =>
          engine.prepareMatteJob(branch, JSON.stringify(p), staged, join(dirs.job, "in")),
        );
        yield* Effect.promise(() => rm(staged, { recursive: true, force: true }));
        return { extra: { rev: done.rev } };
      }),
    onSucceeded: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        const txId = p.txId ?? "";
        const branch = p.branch ?? "main";
        const result = ctx.result as MatteEncodeResult;
        const dir = deps.projects.dirOf(p.projectId);
        if (dir === undefined) return yield* Effect.fail(finError("PROJECT_NOT_FOUND", `project ${p.projectId} is not open`, { projectId: p.projectId }));
        const path = mattePath(txId);
        const logged = fromLog(yield* deps.projects.txGet(p.projectId, txId), txId, path);
        if (logged !== undefined && "error" in logged) return yield* Effect.fail(logged.error);
        if (logged !== undefined) return { ...result, asset: logged.asset, path, rev: logged.rev, txId } satisfies MatteCommitted;
        const final = yield* Effect.tryPromise({ try: () => placeOnce(ctx as PrepareCtx<unknown>, dir, txId, ctx.job.id), catch: toFinError });
        const probed = yield* attemptJson<{ fingerprint: string; duration?: unknown; video?: unknown }>(async () => probeAsMatte(await probe(final), final));
        const snap = yield* deps.projects.snapshot(p.projectId, branch);
        const schemaVersion = (snap.project as { schemaVersion?: unknown } | null)?.schemaVersion;
        if (typeof schemaVersion !== "number") return yield* Effect.fail(finError("INTERNAL", "the branch head has no schemaVersion", { projectId: p.projectId, branch }));
        const tx = {
          txId,
          author: p.author ?? "finisherd",
          branch,
          baseRev: snap.rev,
          schemaVersion,
          ops: [{ op: "asset.add", id: "$m", kind: "matte", path, fingerprint: probed.fingerprint, duration: probed.duration, video: probed.video }],
        };
        const committed = yield* deps.projects.commit(p.projectId, tx);
        const added = committed.diff.changes.find((c) => c.kind === "asset" && c.change === "added");
        return { ...result, asset: added?.id ?? "", path, rev: committed.rev, txId: committed.tx.txId } satisfies MatteCommitted;
      }),
  };
}
