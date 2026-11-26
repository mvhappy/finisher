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
//   the folder read and removed is always below `<server-data>/media/mattes/`. The staging is
//   also removed when the job ends however it ends (`media/matte-staging.ts`).
// - `onSucceeded`, one at a time per project (lookup, placement and commit together, in the
//   project's matte turn, `media/matte-turn.ts`, which the orphan sweep at open shares):
//   the record already under `txId` is answered; otherwise `out/matte.mp4` goes into
//   `assets/matte-<BLAKE3 of its bytes>.mp4` (content-addressed, as the architecture's assets
//   are: the same bytes are one file and other bytes another name, so nothing is ever replaced)
//   with fin-store's write-once chain (`Engine.placeMatte`, as `placeContentOnce`: SMB, exFAT and
//   sync folders included, the folder synced; its digest recorded in this server's database of the
//   project first, the files the orphan sweep may reclaim on sync or network storage, #363), is probed as a matte, and one `asset.add` is committed at the branch
//   head under `txId` **as the RPC's caller** (`SubmitSpec.host`: its actor and the chain's write
//   guard, so a protected branch, a branch outside an allow-list or a credential revoked during
//   the encode is refused inside the write: `BRANCH_PROTECTED`, `BRANCH_NOT_ALLOWED`,
//   `CREDENTIAL_REVOKED`). The caller's credential is first checked against the durable auth
//   store (`credentials`), so a run recovered after a restart, whose process never saw the
//   revocation, is refused too. The project is reopened from the index first when it is not
//   open (a replay on a fresh server). A job without a caller is refused (`INTERNAL`): never an open
//   guard. A failed commit (or one answered by another attempt's record) leaves its file in
//   place (#388): the hook cannot prove no record names it (a record kept after its file went
//   missing, one named and undone meanwhile, an import from another server sharing the folder,
//   a path alias), and a removed file a redo names is lost work, a kept one only disk. An
//   unreferenced matte file is the orphan sweep's (#363).
// - **Identity** (`dedupe`, D3, #351): project, `txId`, branch, author and source, so a running
//   job answers only a request of the key's whole scope. Another branch, author or source under
//   the same `txId` runs its own producer and encode; whichever commits first binds the key, and
//   the other is refused in the store's shapes (`IDEM_KEY_REUSED` with the winner's `rev`), or
//   commits when the first failed. An empty author is answered from the first one's record. The
//   commit carries the request's args hash (`matteArgsHash`: the command and its source, made
//   here, for the asset.add names no source), which the store and the log replays compare.
// - Pools: SVT-AV1 is a software encoder, so `cpu` (spec §3.3's `gpu, hwenc` is for the OS matte
//   encoders that follow 6B-1 on macOS and Windows).
import { lstat, mkdir, open, rm, unlink } from "node:fs/promises";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { CommittedTx, MatteEncodeParams, MatteEncodeResult, TestMatteProducerParams, TestMatteProducerResult } from "@finisher/core-types";
import { blake3Hex, probe, probeAsMatte, testHooks } from "@finisher/fin-node";
import { type MediaProbeWorker, workerBackedProbe } from "../../media/probe-worker.ts";
import { deadlineIn } from "../../media/deadline.ts";
import { Effect } from "effect";
import type { CallMeta } from "../../diagnostics.ts";
import { attemptJson, finError, toFinError } from "../../errors.ts";
import { anotherArgs, anotherAuthors, anotherBranch, anotherKind } from "../../media/idem-author.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { asLocation } from "../../media/roots.ts";
import { matteTurn } from "../../media/matte-turn.ts";
import { jobDirs } from "../files.ts";
import { mkdirSafe } from "../fsafe.ts";
import type { KindSpec, PrepareCtx } from "../kinds.ts";
import type { MediaKindRegister } from "./media.look.ts";
import { mediaJournal } from "./media.journal.ts";
import { ORIGINAL_FS } from "../../media/original-fs.ts";

export const MEDIA_MATTE_ENCODE = "media.matteEncode";
export const MEDIA_TEST_MATTE_PRODUCER = "media.testMatteProducer";
/** The matte hooks' time budget (`hookTimeoutS`); the orphan sweep's least age is twice it (#363). */
export const MATTE_HOOK_TIMEOUT_S = 60;
/** What a matte's worker probe leaves of the hook's budget for the commit after it. */
const MATTE_COMMIT_ROOM_MS = 10_000;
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

/** The asset file a matte job commits, relative to the project's folder: named by its BLAKE3. */
export const MATTE_FILE = /^assets\/matte-[0-9a-f]{64}\.mp4$/;

/** What a matte job's submitter leaves for its hooks (`SubmitSpec.host`): the RPC's caller. */
export interface MatteHost {
  readonly meta: CallMeta;
}

/** The caller a matte job commits as, or `undefined` for a job without a well-formed one. */
export function matteCaller(host: unknown): CallMeta | undefined {
  const m = (host as { meta?: unknown } | null | undefined)?.meta as Partial<CallMeta> | null | undefined;
  if (m === null || typeof m !== "object" || typeof m.actor?.kind !== "string") return undefined;
  return m.guard !== null && typeof m.guard === "object" ? (m as CallMeta) : undefined;
}

const noCaller = (): FinError => finError("INTERNAL", "the matte job carries no caller to commit as", { field: "host" }, "make the matte through the media.matte.encode RPC");

/** The args hash a matte commit carries: the command and its source (D3, #351; the store's form). */
export function matteArgsHash(source: string): string {
  return `blake3:${blake3Hex(Buffer.from(JSON.stringify({ cmd: "media.matte.encode", args: { source } })))}`;
}

/** `out/matte.mp4`'s cap: a raw 4:2:0 frame per frame plus room for the container. */
export const matteFileCap = (p: Pick<MatteEncodeParams, "frames" | "width" | "height">): number => Math.ceil(p.frames * p.width * p.height * 1.5) + 64 * 1024 * 1024;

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
  readonly projects: Pick<ProjectRegistryShape, "ensure" | "onBranch" | "dirOf" | "snapshot" | "commit" | "txGet" | "branches" | "resolveBranch" | "on">;
  /** The durable auth store: a caller's credential must still be live (review B3). */
  readonly credentials?: { isLive(p: { readonly kind: string; readonly id: string }): boolean } | undefined;
  /** `<server-data>/jobs` (default: `join(serverData, "jobs")`). */
  readonly jobsRoot?: string;
  /** The matte file's probe over the in-process sample limit (MEDIAIO-2 part 2); absent: in process only. */
  readonly mediaProbes?: MediaProbeWorker;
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

/** The caller's credential, when it names one, must be live in the durable store (fail closed without one). */
function liveCaller(deps: MatteKindDeps, meta: CallMeta): Effect.Effect<void, FinError> {
  const c = meta.guard?.credential;
  if (c === undefined) return Effect.void;
  const at = c.indexOf(":");
  const live = deps.credentials?.isLive({ kind: c.slice(0, at), id: c.slice(at + 1) }) === true;
  return live ? Effect.void : Effect.fail(finError("CREDENTIAL_REVOKED", "the matte's caller is no longer signed in", { credential: c }, "make the matte again from a live session"));
}

/**
 * `out/matte.mp4` into `<dir>/assets/` under its content's name: the path and whether this call created the file. `place`
 * moves the copy in, recording its digest in this server's database first (`Engine.placeMatte`, #363 2026-11-26).
 */
async function placeMatte(ctx: PrepareCtx<unknown>, dir: string, tmpName: string, cap: number, place: (from: string, assets: string) => Promise<{ name: string; created: boolean }>): Promise<{ path: string; created: boolean }> {
  const assets = join(dir, "assets");
  await mkdir(assets, { recursive: true });
  const st = await lstat(assets);
  if (!st.isDirectory()) throw finError("IO_ERROR", "the project's assets/ is not a folder", { path: assets });
  const tmp = join(assets, `.${tmpName}.tmp`);
  await rm(tmp, { force: true });
  // A copy that fails part-way removes its temp file too (#363).
  try {
    await copyHandle(ctx, "out/matte.mp4", tmp, cap);
    const placed = await place(tmp, assets);
    return { path: `assets/${placed.name}`, created: placed.created };
  } finally {
    await unlink(tmp).catch(() => undefined);
  }
}

interface AssetAddRecord {
  readonly op?: string;
  readonly kind?: string;
  readonly location?: unknown;
}

/** The path below the project folder a location names (arch D40: `project`, or schema 8's `legacy` string), else `undefined`. */
const projectPathOf = (loc: unknown): string | undefined => {
  const l = asLocation(loc);
  return l !== undefined && (l.root.kind === "project" || l.root.kind === "legacy") ? l.path : undefined;
};

/**
 * The answer of the record committed under `txId`, or `undefined`. A record of another author
 * than `author` (the request's, as the chain stamped it) is `IDEM_KEY_REUSED` first (D3, #305),
 * then one that is no edit (#340), then another command (its shape, then `argsHash`, the
 * request's `matteArgsHash`, when the record carries one: #351); `branch` is the record's, for
 * the caller's branch check (`anotherBranch`; none where the store itself answered).
 */
export function matteFromLog(found: unknown, txId: string, author: string | undefined, argsHash?: string): { readonly asset: string; readonly rev: number; readonly path: string; readonly branch: string } | { readonly error: FinError } | undefined {
  const c = found as Partial<CommittedTx> | null;
  if (c === null || typeof c !== "object" || c.tx === undefined || typeof c.rev !== "number") return undefined;
  const theirs = anotherAuthors(txId, c.rev, c.tx.author, author);
  if (theirs !== undefined) return { error: theirs };
  const kind = anotherKind(txId, c);
  if (kind !== undefined) return { error: kind };
  const op = (c.tx.ops?.[0] ?? {}) as AssetAddRecord;
  const path = projectPathOf(op.location);
  if (c.tx.ops?.length !== 1 || op.op !== "asset.add" || op.kind !== "matte" || path === undefined || !MATTE_FILE.test(path)) {
    return { error: finError("IDEM_KEY_REUSED", `transaction ${txId} was committed by another command`, { txId }, "make the matte with a new transaction id") };
  }
  const args = anotherArgs(txId, c, argsHash);
  if (args !== undefined) return { error: args };
  const added = c.diff?.changes?.find((ch) => ch.kind === "asset" && ch.change === "added");
  return { asset: added?.id ?? "", rev: c.rev, path, branch: c.tx.branch };
}

/** `media.matteEncode` v1. */
export function mediaMatteEncodeKind(deps: MatteKindDeps): KindSpec<MatteEncodeParams, unknown> {
  const root = deps.jobsRoot ?? join(deps.serverData, "jobs");
  // A matte as long as its source may hold more frames than the in-process probe reads.
  const probeMatte = deps.mediaProbes === undefined ? (path: string) => probe(path) : workerBackedProbe(deps.mediaProbes);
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
    hookTimeoutS: MATTE_HOOK_TIMEOUT_S,
    maxAttempts: 2,
    memory: { fixedMiB: 2048 },
    // The key's whole scope (D3, #351): only a request of the same branch, author and source shares a
    // running job; another scope runs its own and is refused at its commit (`matteFromLog`).
    dedupe: (p) => (p.txId == null ? undefined : JSON.stringify([MEDIA_MATTE_ENCODE, p.projectId, p.txId, p.branch ?? "main", p.author ?? "", p.source])),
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
        const caller = matteCaller(ctx.host);
        if (caller === undefined) return yield* Effect.fail(noCaller());
        yield* liveCaller(deps, caller);
        const staged = matteStaging(deps.serverData, p.producer);
        const dirs = jobDirs(root, ctx.job.id);
        yield* Effect.tryPromise({ try: () => mkdirSafe(dirs.job, "in"), catch: toFinError });
        const done = yield* deps.projects.onBranch<{ rev: number }>(p.projectId, p.branch ?? "main", (engine, branch, roots) =>
          // It reads the matte's source original on the libuv pool: one place under the limiter for originals (#218).
          ORIGINAL_FS.call(`the matte inputs of job ${ctx.job.id}`, () => engine.prepareMatteJob(roots, branch, JSON.stringify(p), staged, join(dirs.job, "in")), { kind: "batch", mark: false }),
        );
        yield* Effect.tryPromise({ try: () => rm(staged, { recursive: true, force: true }), catch: toFinError });
        return { extra: { rev: done.rev } };
      }),
    onSucceeded: (ctx) => {
      // The hook's budget from its start (the wait for the project's matte turn included), less
      // room to commit after the matte's probe: a worker probe (a matte over the in-process sample
      // limit) waits at most this long.
      const budget = deadlineIn(MATTE_HOOK_TIMEOUT_S * 1000 - MATTE_COMMIT_ROOM_MS);
      return matteTurn(
        ctx.job.params.projectId,
        Effect.gen(function* () {
          const p = ctx.job.params;
          const txId = p.txId ?? "";
          const branch = p.branch ?? "main";
          const result = ctx.result as MatteEncodeResult;
          // Reopened from the project index when it is not open (a run replayed after a restart).
          yield* deps.projects.ensure(p.projectId);
          const dir = deps.projects.dirOf(p.projectId);
          if (dir === undefined) return yield* Effect.fail(finError("PROJECT_NOT_FOUND", `project ${p.projectId} is not open`, { projectId: p.projectId }));
          const argsHash = matteArgsHash(p.source);
          const logged = matteFromLog(yield* deps.projects.txGet(p.projectId, txId), txId, p.author, argsHash);
          if (logged !== undefined && "error" in logged) return yield* Effect.fail(logged.error);
          // The key is bound to its branch too (D3, #340): `branch` is the RPC's resolved id, or
          // a direct submit's reference.
          const elsewhere = logged === undefined ? undefined : yield* anotherBranch(txId, logged.rev, logged.branch, branch, (r) => deps.projects.resolveBranch(p.projectId, r));
          if (elsewhere !== undefined) return yield* Effect.fail(elsewhere);
          if (logged !== undefined) return { ...result, asset: logged.asset, path: logged.path, rev: logged.rev, txId } satisfies MatteCommitted;
          const meta = matteCaller(ctx.host);
          if (meta === undefined) return yield* Effect.fail(noCaller());
          // Before anything is placed: a caller already revoked here leaves no file (#388: a placed one stays).
          yield* liveCaller(deps, meta);
          // Recorded as this server's before it appears: the sweep on sync or network storage reclaims only those (#363).
          const place = (from: string, assets: string) => Effect.runPromise(deps.projects.on<{ name: string; created: boolean }>(p.projectId, (engine) => engine.placeMatte(from, assets)));
          const placed = yield* Effect.tryPromise({ try: () => placeMatte(ctx as PrepareCtx<unknown>, dir, ctx.job.id, matteFileCap(p), place), catch: toFinError });
          // Whatever fails from here, the file stays (#388): the orphan sweep's (#363).
          const { path } = placed;
          return yield* Effect.gen(function* () {
            yield* liveCaller(deps, meta);
            const final = join(dir, path);
            const probed = yield* attemptJson<{ fingerprint: string; duration?: unknown; video?: unknown }>(async () => probeAsMatte(await probeMatte(final, p.projectId, budget), final));
            const snap = yield* deps.projects.snapshot(p.projectId, branch);
            const schemaVersion = (snap.project as { schemaVersion?: unknown } | null)?.schemaVersion;
            if (typeof schemaVersion !== "number") return yield* Effect.fail(finError("INTERNAL", "the branch head has no schemaVersion", { projectId: p.projectId, branch }));
            const tx = {
              txId,
              author: p.author ?? "finisherd",
              argsHash,
              branch,
              baseRev: snap.rev,
              schemaVersion,
              ops: [{ op: "asset.add", id: "$m", kind: "matte", location: { root: { kind: "project" }, path }, fingerprint: probed.fingerprint, duration: probed.duration, video: probed.video }],
            };
            const committed = yield* deps.projects.commit(p.projectId, tx, undefined, meta);
            const answer = matteFromLog(committed, txId, p.author, argsHash);
            if (answer === undefined || "error" in answer) return yield* Effect.fail(answer?.error ?? finError("INTERNAL", "the commit answered no record", { txId }));
            return { ...result, asset: answer.asset, path: answer.path, rev: answer.rev, txId } satisfies MatteCommitted;
          });
        }),
      );
    },
  };
}

/** Registers `media.matteEncode` given every matte read of `projects` (6D Task 17; #230 plan Task 8). */
export const register: MediaKindRegister = (registry, deps) => {
  const { onBranch, snapshot, commit, txGet, dirOf, branches, ensure, resolveBranch, on } = deps.projects;
  if (onBranch !== undefined && snapshot !== undefined && commit !== undefined && txGet !== undefined && branches !== undefined && ensure !== undefined && resolveBranch !== undefined && on !== undefined) {
    registry.registerKind(mediaMatteEncodeKind({ ...deps, projects: { ensure, onBranch, snapshot, commit, txGet, dirOf, branches, resolveBranch, on } }));
  }
};

/** Registers the test-hooks matte producer, in test builds only (6D Task 17). */
export const registerTestMatteProducer: MediaKindRegister = (registry, deps) => {
  if (testHooks !== undefined) registry.registerKind(mediaTestMatteProducerKind(deps));
};
