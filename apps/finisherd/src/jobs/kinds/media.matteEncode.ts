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
// - `onSucceeded`, one at a time per project (lookup, placement, commit and cleanup together):
//   the record already under `txId` is answered; otherwise `out/matte.mp4` goes into
//   `assets/matte-<BLAKE3 of its bytes>.mp4` (content-addressed, as the architecture's assets
//   are: the same bytes are one file and other bytes another name, so nothing is ever replaced)
//   with fin-store's write-once chain (`placeContentOnce`: SMB, exFAT and sync folders included,
//   the folder synced), is probed as a matte, and one `asset.add` is committed at the branch
//   head under `txId` **as the RPC's caller** (`SubmitSpec.host`: its actor and the chain's write
//   guard, so a protected branch, a branch outside an allow-list or a credential revoked during
//   the encode is refused inside the write: `BRANCH_PROTECTED`, `BRANCH_NOT_ALLOWED`,
//   `CREDENTIAL_REVOKED`). The caller's credential is first checked against the durable auth
//   store (`credentials`), so a run recovered after a restart, whose process never saw the
//   revocation, is refused too. The project is reopened from the index first when it is not
//   open (a replay on a fresh server). A job without a caller is refused (`INTERNAL`): never an open
//   guard. A failed commit (or one answered by another attempt's record) removes the file only
//   when this job created it (this run, or on a replay the run that died) and no asset on any
//   branch names it. A replay that ends without placing (the log answers or refuses, or it fails
//   first) places `out/matte.mp4` again only to learn its content name, then removes that file
//   the same way, unless it is the log's own record's (#363; best effort: the answer stands).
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
import { blake3Hex, placeContentOnce, probe, probeAsMatte } from "@finisher/fin-node";
import { Effect } from "effect";
import type { CallMeta } from "../../diagnostics.ts";
import { attemptJson, finError, toFinError } from "../../errors.ts";
import { anotherArgs, anotherAuthors, anotherBranch, anotherKind } from "../../media/idem-author.ts";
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
  readonly projects: Pick<ProjectRegistryShape, "ensure" | "onBranch" | "dirOf" | "snapshot" | "commit" | "txGet" | "branches" | "resolveBranch">;
  /** The durable auth store: a caller's credential must still be live (review B3). */
  readonly credentials?: { isLive(p: { readonly kind: string; readonly id: string }): boolean } | undefined;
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

/** The caller's credential, when it names one, must be live in the durable store (fail closed without one). */
function liveCaller(deps: MatteKindDeps, meta: CallMeta): Effect.Effect<void, FinError> {
  const c = meta.guard?.credential;
  if (c === undefined) return Effect.void;
  const at = c.indexOf(":");
  const live = deps.credentials?.isLive({ kind: c.slice(0, at), id: c.slice(at + 1) }) === true;
  return live ? Effect.void : Effect.fail(finError("CREDENTIAL_REVOKED", "the matte's caller is no longer signed in", { credential: c }, "make the matte again from a live session"));
}

/** One project's matte commits run one at a time (review B1): a promise chain per project. */
const turns = new Map<string, Promise<void>>();
function oneAtATime<A, E>(key: string, effect: Effect.Effect<A, E>): Effect.Effect<A, E> {
  return Effect.suspend(() => {
    const before = turns.get(key) ?? Promise.resolve();
    let release = (): void => undefined;
    const mine = new Promise<void>((r) => (release = r));
    const tail = before.then(() => mine);
    turns.set(key, tail);
    return Effect.promise(() => before).pipe(
      Effect.andThen(effect),
      Effect.ensuring(
        Effect.sync(() => {
          release();
          if (turns.get(key) === tail) turns.delete(key);
        }),
      ),
    );
  });
}

/** `out/matte.mp4` into `<dir>/assets/` under its content's name: the path and whether this call created the file. */
async function placeMatte(ctx: PrepareCtx<unknown>, dir: string, tmpName: string, cap: number): Promise<{ path: string; created: boolean }> {
  const assets = join(dir, "assets");
  await mkdir(assets, { recursive: true });
  const st = await lstat(assets);
  if (!st.isDirectory()) throw finError("IO_ERROR", "the project's assets/ is not a folder", { path: assets });
  const tmp = join(assets, `.${tmpName}.tmp`);
  await rm(tmp, { force: true });
  try {
    await copyHandle(ctx, "out/matte.mp4", tmp, cap);
    const placed = await placeContentOnce(tmp, assets, "matte-", ".mp4");
    return { path: `assets/${placed.name}`, created: placed.created };
  } finally {
    await unlink(tmp).catch(() => undefined);
  }
}

/**
 * Removes `path` when `created` and no asset on any branch (archived ones too) names it; any
 * doubt (a branch that cannot be read) keeps it.
 */
function removeUnreferenced(deps: MatteKindDeps, projectId: string, dir: string, path: string, created: boolean): Effect.Effect<void> {
  if (!created) return Effect.void;
  return Effect.gen(function* () {
    const { branches } = yield* deps.projects.branches(projectId, true);
    for (const b of branches) {
      const snap = yield* deps.projects.snapshot(projectId, b.id);
      const assets = (snap.project as { assets?: Record<string, { path?: unknown }> } | null)?.assets ?? {};
      if (Object.values(assets).some((a) => a.path === path)) return;
    }
    yield* Effect.promise(() => unlink(join(dir, path)).catch(() => undefined));
  }).pipe(Effect.ignore);
}

/**
 * A replay's cleanup (#363): the run that died may have placed its file before its commit, and
 * this replay ends without placing (the log answered or refused, or it failed first). Its name
 * is learnt by placing `out/matte.mp4` again (content-named, write-once: the file there, or a new
 * one), then it is removed unless `keep` (the path the log's own record names) or an asset on
 * any branch names it. Best effort: nothing here changes the replay's answer or error.
 */
function forgetPreCrash(deps: MatteKindDeps, ctx: PrepareCtx<unknown>, projectId: string, dir: string, cap: number, keep?: string): Effect.Effect<void> {
  return Effect.tryPromise({ try: () => placeMatte(ctx, dir, ctx.job.id, cap), catch: toFinError }).pipe(
    Effect.flatMap((placed) => (placed.path === keep ? Effect.void : removeUnreferenced(deps, projectId, dir, placed.path, true))),
    Effect.ignore,
  );
}

interface AssetAddRecord {
  readonly op?: string;
  readonly kind?: string;
  readonly path?: string;
}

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
  if (c.tx.ops?.length !== 1 || op.op !== "asset.add" || op.kind !== "matte" || typeof op.path !== "string" || !MATTE_FILE.test(op.path)) {
    return { error: finError("IDEM_KEY_REUSED", `transaction ${txId} was committed by another command`, { txId }, "make the matte with a new transaction id") };
  }
  const args = anotherArgs(txId, c, argsHash);
  if (args !== undefined) return { error: args };
  const added = c.diff?.changes?.find((ch) => ch.kind === "asset" && ch.change === "added");
  return { asset: added?.id ?? "", rev: c.rev, path: op.path, branch: c.tx.branch };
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
        const done = yield* deps.projects.onBranch<{ rev: number }>(p.projectId, p.branch ?? "main", (engine, branch) =>
          engine.prepareMatteJob(branch, JSON.stringify(p), staged, join(dirs.job, "in")),
        );
        yield* Effect.tryPromise({ try: () => rm(staged, { recursive: true, force: true }), catch: toFinError });
        return { extra: { rev: done.rev } };
      }),
    onSucceeded: (ctx) =>
      oneAtATime(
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
          // A replay that ends here, without placing, cleans up after the run that died (#363).
          const forget = (keep?: string) => (ctx.rerun ? forgetPreCrash(deps, ctx as PrepareCtx<unknown>, p.projectId, dir, matteFileCap(p), keep) : Effect.void);
          const before = yield* Effect.gen(function* () {
            const logged = matteFromLog(yield* deps.projects.txGet(p.projectId, txId), txId, p.author, argsHash);
            if (logged !== undefined && "error" in logged) return yield* Effect.fail(logged.error);
            // The key is bound to its branch too (D3, #340): `branch` is the RPC's resolved id,
            // or a direct submit's reference.
            const elsewhere = logged === undefined ? undefined : yield* anotherBranch(txId, logged.rev, logged.branch, branch, (r) => deps.projects.resolveBranch(p.projectId, r));
            if (elsewhere !== undefined) return yield* Effect.fail(elsewhere);
            if (logged !== undefined) return { logged };
            const meta = matteCaller(ctx.host);
            if (meta === undefined) return yield* Effect.fail(noCaller());
            return { meta };
          }).pipe(Effect.tapError(() => forget()));
          if ("logged" in before) {
            const { logged } = before;
            yield* forget(logged.path);
            return { ...result, asset: logged.asset, path: logged.path, rev: logged.rev, txId } satisfies MatteCommitted;
          }
          const { meta } = before;
          const placed = yield* Effect.tryPromise({ try: () => placeMatte(ctx as PrepareCtx<unknown>, dir, ctx.job.id, matteFileCap(p)), catch: toFinError });
          const { path } = placed;
          // Whatever fails from here, a file this job made and nothing names goes: this run's, or
          // on a replay (`rerun`) the earlier run's, which died before its commit.
          const cleanup = removeUnreferenced(deps, p.projectId, dir, path, placed.created || ctx.rerun);
          return yield* Effect.gen(function* () {
            yield* liveCaller(deps, meta);
            const final = join(dir, path);
            const probed = yield* attemptJson<{ fingerprint: string; duration?: unknown; video?: unknown }>(async () => probeAsMatte(await probe(final), final));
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
              ops: [{ op: "asset.add", id: "$m", kind: "matte", path, fingerprint: probed.fingerprint, duration: probed.duration, video: probed.video }],
            };
            const committed = yield* deps.projects.commit(p.projectId, tx, undefined, meta);
            const answer = matteFromLog(committed, txId, p.author, argsHash);
            if (answer === undefined || "error" in answer) return yield* Effect.fail(answer?.error ?? finError("INTERNAL", "the commit answered no record", { txId }));
            // Another attempt's record answered the commit: this attempt's file is nobody's.
            if (answer.path !== path) yield* cleanup;
            return { ...result, asset: answer.asset, path: answer.path, rev: answer.rev, txId } satisfies MatteCommitted;
          }).pipe(Effect.tapError(() => cleanup));
        }),
      ),
  };
}
