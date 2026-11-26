// `media.probeDeep` (6B-1 plan Task 11): the RPC that probes one asset at the decode level.
// It reads the branch head once (the asset's kind, fingerprint and recorded size), asks the
// cached capability report for the worker's `renderVersion` and a digest of the report (the
// job's identity with the fingerprint, `probeDeepDedupe`), submits a `media.probeDeep` job and
// answers its `ProbeDeepResult`. Nothing is committed: the model's `VideoInfo` is unchanged.
import { createHash } from "node:crypto";
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { ProbeDeepParams } from "@finisher/core-types";
import { Effect } from "effect";
import { finError, finErrorRaw } from "../errors.ts";
import { MEDIA_PROBE_DEEP } from "../jobs/kinds/media.probeDeep.ts";
import { type Deadline, deadlineIn, waitLeft, within } from "./deadline.ts";
import type { MediaRpcDeps } from "./look.ts";
import { hdrWire, jobMediaWire } from "./wire-names.ts";
import { BUDGETS } from "@finisher/contracts/budgets";
import { hostOf, sourceTables } from "./table-memory.ts";

/** How long the RPC is held, the capability answer it needs and the job together (the budget
 * table, D4: under the agent tool timeout; one deadline, `deadline.ts`). */
export const PROBE_WAIT_MS = BUDGETS.serverWaitMs.probeDeep;

export interface ProbeDeepRequest {
  readonly projectId: string;
  readonly asset: string;
  readonly branch?: string | undefined;
}

export interface ProbeDeepDeps extends MediaRpcDeps {
  /** The cached `media.capabilities` answer (`media/caps.ts`). */
  readonly capabilities: (owner: JobOwner) => Effect.Effect<unknown, FinError>;
  /** The deadline's length (tests); default [`PROBE_WAIT_MS`]. */
  readonly waitMs?: number;
  /** A deadline the caller started (`asset.reprobe --deep`, whose own probe comes first). */
  readonly deadline?: Deadline;
}

interface AssetJson {
  readonly kind?: string;
  readonly fingerprint?: string;
  readonly video?: { readonly width?: number; readonly height?: number } | null;
}

/**
 * SHA-256 of the report's JSON without the encoders' `intraFps`: the probe times it on every run
 * (it varies run to run and says nothing of what decodes), so an unchanged machine digests the
 * same from one server run to the next; every other change of the report (a decoder dropped, an
 * encoder left out, another session limit, a new worker) is another digest.
 */
export function capsDigest(report: unknown): string {
  // `intraFps` is a field of `encoders[]` only (`EncoderCaps`).
  const stable = JSON.stringify(report, (key, value: unknown) => (key === "intraFps" ? undefined : value));
  return createHash("sha256").update(stable).digest("hex");
}

function renderVersionOf(report: unknown): number | undefined {
  const v = (report as { worker?: { renderVersion?: unknown } } | null | undefined)?.worker?.renderVersion;
  return typeof v === "number" && Number.isSafeInteger(v) ? v : undefined;
}

/** The job's result as the answer names it: its `media` (the `job.done` diagnostics) says
 * `resolutionClass` for the stored `resolution` bucket (#571), its `hdr` the mastering display's
 * `displayPrimaries` (#771). */
function answerOf(result: unknown): unknown {
  if (result === null || typeof result !== "object" || Array.isArray(result)) return result;
  const r = result as Record<string, unknown>;
  return { ...r, ...("media" in r && r.media != null ? { media: jobMediaWire(r.media) } : {}), ...("hdr" in r ? { hdr: hdrWire(r.hdr) } : {}) };
}

function resultOf(job: JobView): Effect.Effect<unknown, FinError> {
  if (job.state === "succeeded") return Effect.succeed(answerOf(job.result));
  const e = job.error;
  return Effect.fail(
    e === undefined ? finError("JOB_FAILED", `the probe ended ${job.state}`, { job: job.id, state: job.state }) : finErrorRaw(e.code, e.message, e.details, e.fix),
  );
}

/**
 * `media.probeDeep`. Errors: `PROJECT_NOT_FOUND`, `BRANCH_NOT_FOUND`, `ASSET_NOT_FOUND`,
 * `ASSET_TYPE_UNSUPPORTED` (not a `media` asset), `ASSET_CHANGED` (its fingerprint changed
 * before the job ran), `ORIGINALS_MISSING`, `MEDIA_CORRUPT`, `WAIT_TIMEOUT`, then the job's own.
 * A codec this machine cannot decode is not an error: the answer says `decodable: false` with
 * the decoder's `failure`.
 */
export function probeDeep(deps: ProbeDeepDeps, owner: JobOwner, req: ProbeDeepRequest): Effect.Effect<unknown, FinError> {
  return Effect.gen(function* () {
    yield* deps.registry.ensure(req.projectId);
    const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch ?? "main");
    const snap = yield* deps.registry.snapshot(req.projectId, branch);
    const assets = ((snap.project as { assets?: Record<string, AssetJson> } | null)?.assets ?? {}) as Record<string, AssetJson>;
    const a = Object.hasOwn(assets, req.asset) ? assets[req.asset] : undefined;
    if (a === undefined) {
      return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${req.asset} on ${branch}`, { asset: req.asset, branch }, "use the id of an existing asset"));
    }
    if (a.kind !== "media" || typeof a.fingerprint !== "string") {
      return yield* Effect.fail(finError("ASSET_TYPE_UNSUPPORTED", `asset ${req.asset} is not a media asset`, { asset: req.asset, kind: a.kind ?? null }, "probe a video asset"));
    }
    // One deadline for the capability answer the probe needs and the job (D4): together they
    // end within the table's wait, which fin reads the call with (plus slack).
    const deadline = deps.deadline ?? deadlineIn(deps.waitMs ?? PROBE_WAIT_MS);
    const report = yield* within(deps.capabilities(owner), deadline, () =>
      Effect.fail(finError("WAIT_TIMEOUT", "the capability answer the probe needs did not come in time", { timeoutMs: deps.waitMs ?? PROBE_WAIT_MS }, "probe again: the capability check keeps running")),
    );
    const renderVersion = renderVersionOf(report);
    const { width, height } = a.video ?? {};
    const params: ProbeDeepParams = {
      asset: req.asset,
      fingerprint: a.fingerprint,
      projectId: req.projectId,
      branch,
      ...(typeof width === "number" && typeof height === "number" ? { display: { width, height } } : {}),
      ...(renderVersion === undefined ? {} : { renderVersion, capsDigest: capsDigest(report) }),
    };
    const job = yield* deps.engine.submit(owner, { kind: MEDIA_PROBE_DEEP, params, project: req.projectId, ...hostOf(sourceTables(a, req.asset)) });
    const [done] = yield* deps.engine.wait([job.id], { timeoutMs: waitLeft(deadline) }).pipe(
      Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? finError(e.code, e.message, { ...(e.details as object), job: job.id }, "the probe keeps running: ask for its result with its job id") : e)),
    );
    return yield* resultOf(done as JobView);
  });
}
