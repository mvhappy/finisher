// `media.capabilities` (6A plan Task 13; v2, 6B-1 Task 8): what this machine's media worker can
// decode, encode and draw on (the capability probe's report), answered by a warm
// `media.capabilities` job once per server run and kept.
// - **One ask at a time** (6B-1 Task 8 review round 2; 6D re-check O-a): concurrent callers,
//   whatever their owner, share the probe in flight (the engine's dedupe is per owner; it runs
//   on, whichever of them is interrupted), and its answer is applied once (one `onAnswer`, one
//   `hwenc` resize, one pin and retire, one re-probe chain). A failure is kept for
//   [`FAILED_KEEP_MS`] (O-c): a call within it fails at once with the same error, then the next
//   call asks again.
// - A job outlives its wait (codex-o review of Task 8 with 6D): a wait that times out
//   (`WAIT_MS`) fails its callers with `WAIT_TIMEOUT` and starts the cache's failure keep, but the
//   job runs on and stays the one in flight. A later call (past the keep) waits on it, no other is
//   submitted while it is active, and its answer, whenever it ends, is applied (by `accept`).
// - A **provisional** answer (`provisional: true`: a timeout left something out, an encoder's clip
//   or intra-only clip hung or did not open for a transient reason, or a decoder's fixture timed
//   out, which a starved machine can cause; an answer from before the flag is provisional when an
//   encoder is `excluded` as `hung`) is kept and answered, and asked for again in the background
//   after each of `REPROBE_AFTER_MS` (three more probes at most per run, in one chain, until one is
//   final; a failed re-probe counts). A newer answer replaces it; a final answer is never replaced,
//   nor a newer one by an older (`accept`). `dispose` (server shutdown) cancels the pending
//   re-probe.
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
//   run's first pin (6D merge review S1).
// - Every probe, the first as well as a re-probe, is the server's own job (`system`/`media`),
//   whoever asks: no caller owns it, and no session's mode refuses it.
// - Unless `FIN_GPU=software`, a look waits for the first answer before it is submitted
//   (`pinFirst`, 6D review S1). A pin that stays missing through a media job's retries gets a
//   notice and stays (SF1): never dropped for the run.
// - **Export quality** (6E Task 30): given `quality` (`encoder-quality.ts`), each answer kept is
//   handed to it (it checks the hardware encoders without a current result), and every answer
//   served carries each hardware encoder's `exportQuality` from the server's data; `requalify`
//   (`fin media caps --requalify`) asks for a fresh answer first (it replaces the one kept,
//   final or not: a driver or OS update since the first probe changes the rows' `envId`, #285),
//   then checks them again.
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { MediaCapabilities } from "@finisher/core-types";
import { Cause, Effect, Exit, Option } from "effect";
import { finError, finErrorRaw } from "../errors.ts";
import { MEDIA_CAPABILITIES } from "../jobs/kinds/media.capabilities.ts";
import { MEDIA_FAMILY } from "../jobs/kinds/media.look.ts";
import type { JobEngine } from "../jobs/api.ts";
import type { EncoderQuality } from "./encoder-quality.ts";
import type { MediaRpcDeps } from "./look.ts";
import { capsWire } from "./wire-names.ts";
import { BUDGETS } from "@finisher/contracts/budgets";

const WAIT_MS = BUDGETS.serverWaitMs.capabilities;
/**
 * Whose a probe is: the server's own (review O2), as `proxy.ts`'s `MEDIA_SYSTEM_OWNER`, the first
 * as well as a re-probe (7G Task 13 review): every concurrent caller shares it, so no caller owns
 * it (none can cancel it for the others, and a session's mode never refuses it).
 */
const PROBE_OWNER: JobOwner = { kind: "system", id: "media" };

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
  /** A fresh answer (#285: asked for again, replacing the one kept), with its hardware encoders' export quality checked again (6E Task 30): `requalifying` names the check's job, a new one or the one already running (which may cover only the keys it was started for, #286). */
  readonly requalify: (owner: JobOwner) => Effect.Effect<MediaCapabilities & { requalifying?: string }, FinError>;
  /** The encoders of `codec` whose check is running or about to, when only hardware ones encode it (`EncoderQuality.checking`). */
  readonly checking: (codec: string) => ReadonlyArray<string>;
};

/** The report as `media.capabilities` answers it: its audio rows as `audioCodecs` (#571), and #771's renames (`capsWire`). */
export function capsAnswer<T extends { readonly audio: unknown }>(report: T): Omit<T, "audio"> & { audioCodecs: T["audio"] } {
  const { audio, ...rest } = capsWire(report) as T;
  return { ...rest, audioCodecs: audio };
}

/** A probe: its number (in start order) and the wait on its job that its callers share now. */
interface Flight {
  readonly seq: number;
  wait: Promise<Exit.Exit<MediaCapabilities, FinError>>;
}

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
  /** The hardware encoders' export quality (6E Task 30); absent: answers carry none. */
  readonly quality?: EncoderQuality;
}): CapabilitiesCache {
  const now = deps.now ?? Date.now;
  let cached: MediaCapabilities | undefined;
  let kept: Kept | undefined;
  let sized = HWENC_DEFAULT;
  /** The last probe's failure, and when (answered for `FAILED_KEEP_MS` while nothing is cached). */
  let failed: { readonly error: FinError; readonly at: number } | undefined;
  let reprobes = 0;
  let started = 0;
  /** The probe in flight (kept through a wait timeout, until its job ends) and the wait its callers share. */
  let inflight: Flight | undefined;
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
  /** One wait (at most `WAIT_MS`) on capability job `id`: its answer, its error, or `WAIT_TIMEOUT` while it runs on. */
  const waitFor = (id: string): Effect.Effect<MediaCapabilities, FinError> =>
    Effect.gen(function* () {
      const [done] = yield* deps.engine.wait([id], { timeoutMs: WAIT_MS });
      if (done?.state !== "succeeded") {
        const e = done?.error;
        return yield* Effect.fail(e === undefined ? finError("JOB_FAILED", `media.capabilities ended ${done?.state ?? "unknown"}`, { job: id }) : finErrorRaw(e.code, e.message, e.details, e.fix));
      }
      return done.result as MediaCapabilities;
    });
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
    deps.quality?.answered(answer);
    if (!final) later();
  };
  /** Probe `flight`'s end: its answer applied, else its failure kept. */
  const ended = (flight: Flight, exit: Exit.Exit<MediaCapabilities, FinError>): Exit.Exit<MediaCapabilities, FinError> => {
    if (inflight === flight) inflight = undefined;
    if (Exit.isSuccess(exit)) apply(exit.value, flight.seq);
    else {
      const error = Cause.findErrorOption(exit.cause);
      if (Option.isSome(error)) failed = { error: error.value, at: now() };
      // A failed re-probe of a provisional answer counts: the next one is scheduled.
      if (kept !== undefined && !kept.final) later();
    }
    return exit;
  };
  /** A wait on `flight`'s job `id`; one that times out fails its callers, and the next wait (the job runs on) is the flight's. */
  const watch = (flight: Flight, id: string): Promise<Exit.Exit<MediaCapabilities, FinError>> =>
    Effect.runPromiseExit(waitFor(id)).then((exit) => {
      const error = Exit.isFailure(exit) ? Cause.findErrorOption(exit.cause) : Option.none();
      if (disposed || !Option.isSome(error) || error.value.code !== "WAIT_TIMEOUT") return ended(flight, exit);
      failed = { error: error.value, at: now() };
      flight.wait = watch(flight, id);
      return exit;
    });
  /** The probe in flight (its callers share its current wait), else a new one. */
  const probe = (): Promise<Exit.Exit<MediaCapabilities, FinError>> => {
    if (inflight !== undefined) return inflight.wait;
    const flight: Flight = {
      seq: ++started,
      wait: Effect.runPromiseExit(deps.engine.submit(PROBE_OWNER, { kind: MEDIA_CAPABILITIES, params: {} })).then((submitted) =>
        Exit.isSuccess(submitted) ? watch(flight, submitted.value.id) : ended(flight, Exit.failCause(submitted.cause)),
      ),
    };
    inflight = flight;
    return flight.wait;
  };
  /** The next re-probe of a provisional answer, while any is left and none is pending (one chain). */
  const later = (): void => {
    if (disposed || cancel !== undefined) return;
    const ms = REPROBE_AFTER_MS[reprobes];
    if (ms === undefined) return;
    reprobes++;
    cancel = schedule(() => {
      cancel = undefined;
      if (!disposed) void probe();
    }, ms);
  };
  const served = (a: MediaCapabilities): MediaCapabilities => (deps.quality === undefined ? a : deps.quality.annotate(a));
  const raw = (): Effect.Effect<MediaCapabilities, FinError> =>
    Effect.suspend(() => {
      if (cached !== undefined) return Effect.succeed(cached);
      // Kept whether or not a timed-out job runs on: a call past the keep waits on that job.
      if (failed !== undefined && now() - failed.at < FAILED_KEEP_MS) return Effect.fail(failed.error);
      return Effect.flatten(Effect.promise(() => probe()));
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
  const ask = (): Effect.Effect<MediaCapabilities, FinError> => Effect.map(raw(), served);
  /** A fresh answer: the probe in flight, else a new one, whose answer replaces the one kept (final or not). */
  const fresh = (): Effect.Effect<MediaCapabilities, FinError> =>
    Effect.suspend(() => {
      kept = undefined;
      return Effect.flatten(Effect.promise(() => probe()));
    });
  const requalify = (): Effect.Effect<MediaCapabilities & { requalifying?: string }, FinError> =>
    Effect.gen(function* () {
      const answer = yield* fresh();
      const job = deps.quality === undefined ? undefined : yield* deps.quality.requalify(answer);
      return { ...served(answer), ...(job === undefined ? {} : { requalifying: job }) };
    });
  const checking = (codec: string): ReadonlyArray<string> => (cached === undefined || deps.quality === undefined ? [] : deps.quality.checking(cached, codec));
  return Object.assign(ask, { current: () => (cached === undefined ? undefined : served(cached)), adapterMissing, dispose, requalify, checking });
}
