// `media.matte.encode` (6D Task 17, Decision 22): a `matte` asset made for a video asset. The
// RPC reads what the matte must be (`matteSource`: the source's frame count and display size),
// runs a matte producer, then `media.matteEncode` over its staged chunks, whose `onSucceeded`
// copies the file into the project's `assets/` and commits one `asset.add` of kind `matte` under
// the caller's `txId` (`jobs/kinds/media.matteEncode.ts`). In 6D the producer is the test-hooks
// `media.testMatteProducer` (a moving circle); sub-project 8's matte producers (plugins, pl
// §10.3) take its place, so a build without test hooks has none (`MATTE_PRODUCER_UNAVAILABLE`,
// a `jobs` failure of the missing kind). A `txId` already in the log is answered from its record
// before anything runs. The matte job carries the caller (`SubmitSpec.host`: its actor and the
// chain's write guard), so its commit is the caller's write, re-checked at commit time. A
// producer's staging no matte job takes is released (`matte-staging.ts`), whatever ends the RPC.
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { MatteEncodeParams, TestMatteProducerParams } from "@finisher/core-types";
import { Effect } from "effect";
import type { CallMeta } from "../diagnostics.ts";
import { finError, finErrorRaw } from "../errors.ts";
import { MEDIA_MATTE_ENCODE, MEDIA_TEST_MATTE_PRODUCER, type MatteHost, TX_ID, matteArgsHash, matteFromLog } from "../jobs/kinds/media.matteEncode.ts";
import { anotherBranch } from "./idem-author.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import type { MediaRpcDeps } from "./look.ts";
import type { MatteStagings } from "./matte-staging.ts";

/** How long the RPC waits for each job. */
export const MATTE_WAIT_MS = 600_000;
/** The test producer's matte side: the source's display size fitted into this, even. */
export const TEST_MATTE_MAX_SIDE = 256;

export interface MatteEncodeRequest {
  readonly projectId: string;
  readonly source: string;
  readonly branch: string;
  readonly txId: string;
  readonly author: string;
}

export interface MatteDeps extends MediaRpcDeps {
  readonly registry: MediaRpcDeps["registry"] & Pick<ProjectRegistryShape, "onBranch" | "txGet">;
  /** Where a staging no matte job takes is released (absent: nothing removes it). */
  readonly stagings?: Pick<MatteStagings, "release"> | undefined;
}

interface MatteSource {
  readonly frames: number;
  readonly width: number;
  readonly height: number;
}

/** `display` fitted into `max` × `max`, each side even and at least 64. */
export function matteSize(width: number, height: number, max = TEST_MATTE_MAX_SIDE): { width: number; height: number } {
  const k = Math.min(1, max / Math.max(width, height, 1));
  const side = (v: number) => Math.max(64, 2 * Math.round((v * k) / 2));
  return { width: side(width), height: side(height) };
}

function resultOf(job: JobView, what: string): Effect.Effect<unknown, FinError> {
  if (job.state === "succeeded") return Effect.succeed(job.result);
  const e = job.error;
  return Effect.fail(e === undefined ? finError("JOB_FAILED", `the ${what} ended ${job.state}`, { job: job.id, state: job.state }) : finErrorRaw(e.code, e.message, e.details, e.fix));
}

function waitFor(deps: MatteDeps, job: JobView, what: string): Effect.Effect<unknown, FinError> {
  return deps.engine.wait([job.id], { timeoutMs: MATTE_WAIT_MS }).pipe(
    Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? finError(e.code, e.message, { ...(e.details as object), job: job.id }, `the ${what} keeps running: ask for its result with its job id`) : e)),
    Effect.flatMap(([done]) => resultOf(done as JobView, what)),
  );
}

/**
 * The answer of the record committed under `txId`, or `undefined` when there is none; held to
 * the key's scope (D3: author, kind, this command and its source, `matteFromLog`, #351; then the
 * branch, #340).
 */
function fromLog(deps: MatteDeps, found: unknown, req: MatteEncodeRequest): Effect.Effect<unknown, FinError> | undefined {
  const logged = matteFromLog(found, req.txId, req.author, matteArgsHash(req.source));
  if (logged === undefined) return undefined;
  if ("error" in logged) return Effect.fail(logged.error);
  const answer = { asset: logged.asset === "" ? null : logged.asset, path: logged.path, rev: logged.rev, txId: req.txId };
  return anotherBranch(req.txId, logged.rev, logged.branch, req.branch, (r) => deps.registry.resolveBranch(req.projectId, r)).pipe(
    Effect.flatMap((e) => (e === undefined ? Effect.succeed(answer) : Effect.fail(e))),
  );
}

/**
 * `media.matte.encode`. Errors: `INVALID_REQUEST {field: txId}` (a `txId` that is not plain: a request
 * field, refused before anything is read, media spec §7.2, #595), `PROJECT_NOT_FOUND`,
 * `BRANCH_NOT_FOUND`, `ASSET_NOT_FOUND`, `ASSET_TYPE_UNSUPPORTED` (not a video asset),
 * `ASSET_CHANGED`, `MATTE_PRODUCER_UNAVAILABLE`, `IDEM_KEY_REUSED` (the key another author, another kind, another command or another branch's write holds), `WAIT_TIMEOUT`, then the jobs'
 * own (`SHM_REFUSED`, `JOB_INPUT_INVALID`, `CODEC_UNAVAILABLE`, …). Answers `{asset, path, rev,
 * txId, frames, width, height, codec, backend}` (only the first four for a `txId` answered from
 * the log).
 */
export function matteEncode(deps: MatteDeps, owner: JobOwner, meta: CallMeta, req: MatteEncodeRequest, hasProducer: boolean): Effect.Effect<unknown, FinError> {
  return Effect.gen(function* () {
    if (!TX_ID.test(req.txId)) return yield* Effect.fail(finError("INVALID_REQUEST", "txId: letters, digits, _ and - only", { field: "txId" }, "name the write with letters, digits, _ and - only"));
    yield* deps.registry.ensure(req.projectId);
    const logged = fromLog(deps, yield* deps.registry.txGet(req.projectId, req.txId), req);
    if (logged !== undefined) return yield* logged;
    const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch);
    const src = yield* deps.registry.onBranch<MatteSource>(req.projectId, branch, (engine, b, roots) => engine.matteSource(roots, b, req.source));
    if (!hasProducer) {
      return yield* Effect.fail(
        finError("MATTE_PRODUCER_UNAVAILABLE", "no matte producer runs on this server", { source: req.source }, "matte producers come with plugins; add a matte video with fin asset add --matte"),
      );
    }
    const size = matteSize(src.width, src.height);
    const produce: TestMatteProducerParams = { frames: src.frames, ...size };
    const producer = yield* deps.engine.submit(owner, { kind: MEDIA_TEST_MATTE_PRODUCER, params: produce, project: req.projectId });
    // From here the producer's staging is this call's until a matte job of its own takes it.
    let taken = false;
    const job = yield* Effect.gen(function* () {
      yield* waitFor(deps, producer, "matte producer");
      const params: MatteEncodeParams = { projectId: req.projectId, source: req.source, branch, txId: req.txId, author: req.author, producer: producer.id, frames: src.frames, ...size };
      const host: MatteHost = { meta };
      const job = yield* deps.engine.submit(owner, { kind: MEDIA_MATTE_ENCODE, params, project: req.projectId, host });
      // Another job of this key's scope (txId, branch, author, source) answered the submit: it reads its
      // own producer's staging.
      taken = (job.params as { producer?: unknown } | null)?.producer === producer.id;
      return job;
    }).pipe(Effect.ensuring(Effect.sync(() => (taken ? undefined : deps.stagings?.release(producer.id)))));
    return yield* waitFor(deps, job, "matte encode");
  });
}
