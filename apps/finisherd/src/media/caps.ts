// `media.capabilities` (6A plan Task 13): what this machine's media worker can decode, encode
// and draw on, answered by a warm `media.capabilities` job once per server run and kept.
// Concurrent calls share one ask, so the answer's effects run once (6D re-check O-a). A failure
// is kept for [`FAILED_KEEP_MS`] (O-c), then the next call asks again. The first answer sizes the
// `hwenc` pool (6B-1 Task 9, Decision 18): the smallest session limit the probe counted on a
// hardware encoder, else 2 (the pool's default, which a failed or v1 answer leaves as it is). It
// also pins the media GPU adapter (6D): the answer's adapter, which the worker's probe chose as
// the best of up to three enumerations, becomes the family's `FIN_GPU_ADAPTER`, and the warm
// media workers spawned before it are renewed. An operator's own `FIN_GPU_ADAPTER` (`none` turns
// pinning off) wins; a software adapter is never pinned. Unless `FIN_GPU=software`, a look waits
// for that answer before it is submitted (`pinFirst`, 6D review S1). A pin that stays missing
// through a media job's retries gets a notice and stays (re-check SF1): never dropped for the run.
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
// v1 until the worker answers v2 (6B-1 Task 8).
import type { LegacyMediaCapabilities as MediaCapabilities } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { finError } from "../errors.ts";
import { MEDIA_CAPABILITIES } from "../jobs/kinds/media.capabilities.ts";
import { MEDIA_FAMILY } from "../jobs/kinds/media.look.ts";
import type { JobEngine } from "../jobs/api.ts";
import type { MediaRpcDeps } from "./look.ts";

const WAIT_MS = 60_000;

/** How long a failed ask is kept: a call within it fails at once with the same error (O-c). */
export const FAILED_KEEP_MS = 30_000;

/** `hwenc` when the report counts no session limit on a hardware encoder. */
export const HWENC_DEFAULT = 2;

/** The `hwenc` pool size a report asks for: the smallest counted limit of a hardware encoder
 * (the pool is shared by them all), else [`HWENC_DEFAULT`]. Reads v2's `encoders`; a v1
 * answer has none. */
export function hwencSize(answer: unknown): number {
  const encoders: ReadonlyArray<{ hw?: unknown; sessionLimit?: unknown }> =
    typeof answer === "object" && answer !== null && Array.isArray((answer as { encoders?: unknown }).encoders) ? (answer as { encoders: [] }).encoders : [];
  const limits = encoders.flatMap((e) => (e.hw === true && typeof e.sessionLimit === "number" && e.sessionLimit >= 1 ? [e.sessionLimit] : []));
  return limits.length === 0 ? HWENC_DEFAULT : Math.min(...limits);
}

/** `FIN_GPU_ADAPTER`'s value for an answer's GPU (`<backend>:<vendor hex>:<device hex>`), or
 * `undefined` for no GPU, a software one or an answer without numeric ids. */
export function adapterPin(answer: unknown): string | undefined {
  const g = typeof answer === "object" && answer !== null ? (answer as { gpu?: unknown }).gpu : undefined;
  if (typeof g !== "object" || g === null) return undefined;
  const { backend, vendor, device, software } = g as { backend?: unknown; vendor?: unknown; device?: unknown; software?: unknown };
  if (software !== false || typeof backend !== "string" || !/^[a-z0-9]+$/.test(backend)) return undefined;
  if (!Number.isSafeInteger(vendor) || !Number.isSafeInteger(device) || (vendor as number) < 0 || (device as number) < 0) return undefined;
  return `${backend}:${(vendor as number).toString(16)}:${(device as number).toString(16)}`;
}

/**
 * Whether the capability answer may pin a GPU (`FIN_GPU` is not `software`): then a look waits
 * for it before it is submitted, and the server asks for it at start (6D review S1).
 */
export function pinFirst(env: Readonly<Record<string, string | undefined>> = process.env): boolean {
  return (env.FIN_GPU ?? "").trim().toLowerCase() !== "software";
}

/**
 * The capability answer, asked for before a GPU job is submitted when [`pinFirst`]: the job
 * then runs on a worker spawned with the pin (the ones spawned before it are retired with the
 * answer). A failed ask is not the job's: it runs as it would have, unpinned.
 */
export function beforeGpuJob(capabilities: ((owner: JobOwner) => Effect.Effect<unknown, FinError>) | undefined, owner: JobOwner): Effect.Effect<void> {
  return capabilities === undefined || !pinFirst() ? Effect.void : Effect.ignore(capabilities(owner));
}

/** The pin a failed media job's adapter was missing for (`GPU_UNAVAILABLE {reason: adapterMissing}` after its retries), else `undefined`. */
export function adapterMissingOf(job: JobView): string | undefined {
  if (job.state !== "failed" || !job.kind.startsWith("media.") || job.error?.code !== "GPU_UNAVAILABLE") return undefined;
  const d = job.error.details as { reason?: unknown; wanted?: unknown } | undefined;
  return d?.reason === "adapterMissing" && typeof d.wanted === "string" ? d.wanted : undefined;
}

/** The cache's ask, and its answer so far (sync: the `media.proxy` kind's resources read it, 6B-1 Task 14). */
export type CapabilitiesCache = ((owner: JobOwner) => Effect.Effect<MediaCapabilities, FinError>) & {
  readonly current: () => MediaCapabilities | undefined;
  /**
   * A media job failed with pinned adapter `wanted` missing after its retries (O4). A notice,
   * once a run, for the host's pin as for an operator's; nothing is dropped (re-check SF1): an
   * unpinned worker could draw on another GPU, and a probe under the same load could pin one.
   */
  readonly adapterMissing: (wanted: string) => void;
};

/** The cache of one server run: the answer, or the ask in flight (concurrent calls share it). */
export function mediaCapabilities(deps: {
  readonly engine: MediaRpcDeps["engine"] & Partial<Pick<JobEngine, "definePool" | "kinds" | "retireWarm">>;
  /** Called once, with the first answer (6B-1 Task 14: the `proxy540` stage registers then). */
  readonly onAnswer?: (answer: MediaCapabilities) => void;
  /** Notices (a pin missing through a job's retries). */
  readonly log?: (message: string) => void;
  /** The clock of the failure's keep ([`FAILED_KEEP_MS`]); `Date.now` by default. */
  readonly now?: () => number;
}): CapabilitiesCache {
  const now = deps.now ?? Date.now;
  let cached: MediaCapabilities | undefined;
  /** The last ask's failure, and when (kept for `FAILED_KEEP_MS`). */
  let failed: { readonly error: FinError; readonly at: number } | undefined;
  /** The ask in flight: its waiters share it (it runs on, whichever of them is interrupted). */
  let inflight: Promise<Exit.Exit<MediaCapabilities, FinError>> | undefined;
  /** The pin this cache set (`undefined`: none, or the operator's). */
  let hostPin: string | undefined;
  /** The pins already noticed missing (one notice each a run). */
  const noticed = new Set<string>();
  const answered = (answer: MediaCapabilities): MediaCapabilities => {
    const first = cached === undefined;
    cached = answer;
    failed = undefined;
    const size = hwencSize(answer);
    if (size !== HWENC_DEFAULT) deps.engine.definePool?.("hwenc", size);
    const pin = process.env.FIN_GPU_ADAPTER === undefined ? adapterPin(answer) : undefined;
    // Only a pin that changes renews the workers (O-a).
    if (pin !== undefined && pin !== hostPin && deps.engine.kinds !== undefined) {
      hostPin = pin;
      deps.engine.kinds.setFamilyEnv(MEDIA_FAMILY, "FIN_GPU_ADAPTER", pin);
      deps.engine.retireWarm?.(MEDIA_FAMILY, () => true);
    }
    if (first) deps.onAnswer?.(answer);
    return answer;
  };
  const probe = (owner: JobOwner): Effect.Effect<MediaCapabilities, FinError> =>
    Effect.gen(function* () {
      const job = yield* deps.engine.submit(owner, { kind: MEDIA_CAPABILITIES, params: {} });
      const [done] = yield* deps.engine.wait([job.id], { timeoutMs: WAIT_MS });
      if (done?.state !== "succeeded") {
        const e = done?.error;
        return yield* Effect.fail(e === undefined ? finError("JOB_FAILED", `media.capabilities ended ${done?.state ?? "unknown"}`, { job: job.id }) : finError(e.code, e.message, e.details, e.fix));
      }
      return answered(done.result as MediaCapabilities);
    }).pipe(Effect.tapError((error) => Effect.sync(() => (failed = { error, at: now() }))));
  const ask = (owner: JobOwner): Effect.Effect<MediaCapabilities, FinError> =>
    Effect.suspend(() => {
      if (cached !== undefined) return Effect.succeed(cached);
      if (failed !== undefined && now() - failed.at < FAILED_KEEP_MS) return Effect.fail(failed.error);
      const shared = (inflight ??= Effect.runPromiseExit(probe(owner)).finally(() => (inflight = undefined)));
      return Effect.promise(() => shared).pipe(Effect.flatMap((exit) => (Exit.isSuccess(exit) ? Effect.succeed(exit.value) : Effect.failCause(exit.cause))));
    });
  const adapterMissing = (wanted: string): void => {
    const operator = process.env.FIN_GPU_ADAPTER !== undefined;
    if ((!operator && wanted !== hostPin) || noticed.has(wanted)) return;
    noticed.add(wanted);
    deps.log?.(
      operator
        ? `finisherd: the media GPU adapter ${wanted} that FIN_GPU_ADAPTER names stayed missing through a job's retries; set FIN_GPU_ADAPTER to another adapter, or to none`
        : `finisherd: the media GPU adapter ${wanted} pinned from the capability answer stayed missing through a job's retries; the pin stays for this run (media jobs fail rather than draw on another GPU, and draw on it again once it is back); to draw elsewhere, restart finisherd with FIN_GPU_ADAPTER set to another adapter, or to none`,
    );
  };
  return Object.assign(ask, { current: () => cached, adapterMissing });
}
