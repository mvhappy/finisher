// `media.capabilities` (6A plan Task 13; v2, 6B-1 Task 8): what this machine's media worker can
// decode, encode and draw on (the capability probe's report), answered by a warm
// `media.capabilities` job once per server run and kept.
// - **One ask at a time** (6B-1 Task 8 review round 2; 6D re-check O-a): concurrent callers,
//   whatever their owner, share the probe in flight (the engine's dedupe is per owner; it runs
//   on, whichever of them is interrupted), and its answer is applied once (one `onAnswer`, one
//   `hwenc` resize, one pin and retire, one re-probe chain). A failure is kept for
//   [`FAILED_KEEP_MS`] (O-c): a call within it fails at once with the same error, then the next
//   call asks again.
// - A **provisional** answer (`provisional: true`: a timeout left something out, an encoder's
//   clip or intra-only clip hung or a decoder's fixture timed out, which a starved machine can
//   cause; an answer from before the flag is provisional when an encoder is `excluded` as
//   `hung`) is kept and answered, and asked for again in the background after each of
//   `REPROBE_AFTER_MS` (three more probes at most per run, in one chain, until one is final; a
//   failed re-probe counts). A newer answer replaces it; a final answer is never replaced, nor a
//   newer one by an older (`accept`). `dispose` (server shutdown) cancels the pending re-probe.
// - Each answer kept sizes the `hwenc` pool (6B-1 Task 9, Decision 18): the smallest session
//   limit the probe counted on a hardware encoder, else 2 (the pool's default, which a failed
//   answer leaves as it is).
// - The **first** answer pins the media GPU adapter (6D): its adapter, which the worker's probe
//   chose as the best of up to three enumerations, becomes the family's `FIN_GPU_ADAPTER`, and
//   the warm media workers spawned before it are renewed. An operator's own `FIN_GPU_ADAPTER`
//   (`none` turns pinning off) wins; a software adapter is never pinned. A re-probe's answer
//   never re-pins (spec 6 §5.2, 6D note: the probe's choice is pinned for the run): it runs on a
//   worker spawned with the pin, and a re-pin under the load that made the first answer
//   provisional is the race re-check SF1 removed. Only while the run has no pin (the first answer
//   had nothing pinnable, e.g. a software GPU under load) does a re-probe's answer pin, as the
//   run's first pin (6D merge review S1). Re-probes are the server's own jobs (`system`/`media`).
//   Unless `FIN_GPU=software`, a look waits for
//   the first answer before it is submitted (`pinFirst`, 6D review S1). A pin that stays missing
//   through a media job's retries gets a notice and stays (SF1): never dropped for the run.
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { MediaCapabilities } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { finError } from "../errors.ts";
import { MEDIA_CAPABILITIES } from "../jobs/kinds/media.capabilities.ts";
import { MEDIA_FAMILY } from "../jobs/kinds/media.look.ts";
import type { JobEngine } from "../jobs/api.ts";
import type { MediaRpcDeps } from "./look.ts";

const WAIT_MS = 60_000;
/** Whose a re-probe is: the server's own (review O2), as `proxy.ts`'s `MEDIA_SYSTEM_OWNER`. */
const REPROBE_OWNER: JobOwner = { kind: "system", id: "media" };

/** How long a failed ask is kept: a call within it fails at once with the same error (O-c). */
export const FAILED_KEEP_MS = 30_000;

/** `hwenc` when the report counts no session limit on a hardware encoder. */
export const HWENC_DEFAULT = 2;

/** When a provisional answer is asked for again: after the first answer, then after each re-probe that was provisional too. */
export const REPROBE_AFTER_MS: ReadonlyArray<number> = [60_000, 5 * 60_000, 15 * 60_000];

/** Whether an answer is provisional: its `provisional` flag, or (an answer from before it) an encoder left out because its test clip hung. */
export function provisional(answer: unknown): boolean {
  if (typeof answer !== "object" || answer === null) return false;
  const a = answer as { provisional?: unknown; excluded?: unknown };
  if (a.provisional === true) return true;
  return Array.isArray(a.excluded) && a.excluded.some((x: { reason?: unknown } | null) => x?.reason === "hung");
}

/** The answer kept: the probe that made it (in start order) and whether it is final. */
export interface Kept {
  readonly seq: number;
  readonly final: boolean;
}

/** Whether probe `seq`'s answer replaces `kept`: nothing kept yet, or a provisional answer of an older probe. */
export function accept(kept: Kept | undefined, seq: number): boolean {
  return kept === undefined || (!kept.final && seq > kept.seq);
}

/** The `hwenc` pool size a report asks for: the smallest counted limit of a hardware encoder
 * (the pool is shared by them all), else [`HWENC_DEFAULT`]. Reads v2's `encoders` (each passed
 * the probe's test clip; those that failed are in `excluded`). */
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

/** The cache's ask, its answer so far (sync: the `media.proxy` kind's resources read it, 6B-1 Task 14), its pin notices and its shutdown. */
export type CapabilitiesCache = ((owner: JobOwner) => Effect.Effect<MediaCapabilities, FinError>) & {
  readonly current: () => MediaCapabilities | undefined;
  /**
   * A media job failed with pinned adapter `wanted` missing after its retries (O4). A notice,
   * once a run, for the host's pin as for an operator's; nothing is dropped (re-check SF1): an
   * unpinned worker could draw on another GPU, and a probe under the same load could pin one.
   */
  readonly adapterMissing: (wanted: string) => void;
  /** Cancels the pending re-probe and schedules no more (server shutdown). */
  readonly dispose: () => void;
};

/** The cache of one server run: the answer, or the probe in flight (every caller shares it). */
export function mediaCapabilities(deps: {
  readonly engine: MediaRpcDeps["engine"] & Partial<Pick<JobEngine, "definePool" | "kinds" | "retireWarm">>;
  /** Called once, with the first answer (6B-1 Task 14: the `proxy540` stage registers then). */
  readonly onAnswer?: (answer: MediaCapabilities) => void;
  /** Notices (a pin missing through a job's retries). */
  readonly log?: (message: string) => void;
  /** The clock of the failure's keep ([`FAILED_KEEP_MS`]); `Date.now` by default. */
  readonly now?: () => number;
  /** Runs `f` after `ms` and answers its cancel (default: an unref'd timer; tests run it themselves). */
  readonly schedule?: (f: () => void, ms: number) => () => void;
}): CapabilitiesCache {
  const now = deps.now ?? Date.now;
  let cached: MediaCapabilities | undefined;
  let kept: Kept | undefined;
  let sized = HWENC_DEFAULT;
  /** The last probe's failure, and when (answered for `FAILED_KEEP_MS` while nothing is cached). */
  let failed: { readonly error: FinError; readonly at: number } | undefined;
  let reprobes = 0;
  let started = 0;
  let inflight: Promise<Exit.Exit<MediaCapabilities, FinError>> | undefined;
  let cancel: (() => void) | undefined;
  let disposed = false;
  /** The pin this cache set (`undefined`: none, or the operator's). */
  let hostPin: string | undefined;
  /** The pins already noticed missing (one notice each a run). */
  const noticed = new Set<string>();
  const schedule =
    deps.schedule ??
    ((f: () => void, ms: number) => {
      const t = setTimeout(f, ms);
      t.unref();
      return () => clearTimeout(t);
    });
  const job = (owner: JobOwner): Effect.Effect<MediaCapabilities, FinError> =>
    Effect.gen(function* () {
      const submitted = yield* deps.engine.submit(owner, { kind: MEDIA_CAPABILITIES, params: {} });
      const [done] = yield* deps.engine.wait([submitted.id], { timeoutMs: WAIT_MS });
      if (done?.state !== "succeeded") {
        const e = done?.error;
        return yield* Effect.fail(e === undefined ? finError("JOB_FAILED", `media.capabilities ended ${done?.state ?? "unknown"}`, { job: submitted.id }) : finError(e.code, e.message, e.details, e.fix));
      }
      return done.result as MediaCapabilities;
    }).pipe(Effect.tapError((error) => Effect.sync(() => (failed = { error, at: now() }))));
  /** The first answer's pin (6D), unless the operator set their own; only a pin that changes renews the workers (O-a). */
  const pin = (answer: MediaCapabilities): void => {
    const p = process.env.FIN_GPU_ADAPTER === undefined ? adapterPin(answer) : undefined;
    if (p === undefined || p === hostPin || deps.engine.kinds === undefined) return;
    hostPin = p;
    deps.engine.kinds.setFamilyEnv(MEDIA_FAMILY, "FIN_GPU_ADAPTER", p);
    deps.engine.retireWarm?.(MEDIA_FAMILY, () => true);
  };
  /** Probe `seq`'s answer, applied once however many callers wait on it. */
  const apply = (answer: MediaCapabilities, seq: number): void => {
    if (!accept(kept, seq)) return;
    const final = !provisional(answer);
    const first = cached === undefined;
    cached = answer;
    kept = { seq, final };
    failed = undefined;
    const size = hwencSize(answer);
    if (size !== sized) deps.engine.definePool?.("hwenc", size);
    sized = size;
    // A re-probe's answer keeps the run's pin; it pins only while the run has none (see the header).
    if (hostPin === undefined) pin(answer);
    if (first) deps.onAnswer?.(answer);
    if (!final) later();
  };
  /** The probe in flight, else a new one. */
  const probe = (owner: JobOwner): Promise<Exit.Exit<MediaCapabilities, FinError>> => {
    if (inflight !== undefined) return inflight;
    const seq = ++started;
    const run = Effect.runPromiseExit(job(owner)).then((exit) => {
      inflight = undefined;
      if (Exit.isSuccess(exit)) apply(exit.value, seq);
      // A failed re-probe of a provisional answer counts: the next one is scheduled.
      else if (kept !== undefined && !kept.final) later();
      return exit;
    });
    inflight = run;
    return run;
  };
  /** The next re-probe of a provisional answer, while any is left and none is pending (one chain). */
  const later = (): void => {
    if (disposed || cancel !== undefined) return;
    const ms = REPROBE_AFTER_MS[reprobes];
    if (ms === undefined) return;
    reprobes++;
    cancel = schedule(() => {
      cancel = undefined;
      if (!disposed) void probe(REPROBE_OWNER);
    }, ms);
  };
  const ask = (owner: JobOwner): Effect.Effect<MediaCapabilities, FinError> =>
    Effect.suspend(() => {
      if (cached !== undefined) return Effect.succeed(cached);
      if (inflight === undefined && failed !== undefined && now() - failed.at < FAILED_KEEP_MS) return Effect.fail(failed.error);
      return Effect.flatten(Effect.promise(() => probe(owner)));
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
  const dispose = (): void => {
    disposed = true;
    cancel?.();
    cancel = undefined;
  };
  return Object.assign(ask, { current: () => cached, adapterMissing, dispose });
}
