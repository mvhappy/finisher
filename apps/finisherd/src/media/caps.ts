// `media.capabilities` (6A plan Task 13; v2, 6B-1 Task 8): what this machine's media worker can
// decode, encode and draw on (the capability probe's report), answered by a warm
// `media.capabilities` job once per server run and kept.
// - **One probe at a time** (6B-1 Task 8 review round 2): concurrent callers, whatever their
//   owner, share the probe in flight (the engine's dedupe is per owner), and its answer is
//   applied once. A failure is not kept: the next call asks again.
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
import type { FinError, JobOwner } from "@finisher/contracts";
import type { MediaCapabilities } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { finError } from "../errors.ts";
import { MEDIA_CAPABILITIES } from "../jobs/kinds/media.capabilities.ts";
import type { JobEngine } from "../jobs/api.ts";
import type { MediaRpcDeps } from "./look.ts";

const WAIT_MS = 60_000;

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

/** The cache's ask, its answer so far (sync: the `media.proxy` kind's resources read it, 6B-1 Task 14) and its shutdown. */
export type CapabilitiesCache = ((owner: JobOwner) => Effect.Effect<MediaCapabilities, FinError>) & {
  readonly current: () => MediaCapabilities | undefined;
  /** Cancels the pending re-probe and schedules no more (server shutdown). */
  readonly dispose: () => void;
};

/** The cache of one server run: the answer, or the probe in flight (every caller shares it). */
export function mediaCapabilities(deps: {
  readonly engine: MediaRpcDeps["engine"] & Partial<Pick<JobEngine, "definePool">>;
  /** Called once, with the first answer (6B-1 Task 14: the `proxy540` stage registers then). */
  readonly onAnswer?: (answer: MediaCapabilities) => void;
  /** Runs `f` after `ms` and answers its cancel (default: an unref'd timer; tests run it themselves). */
  readonly schedule?: (f: () => void, ms: number) => () => void;
}): CapabilitiesCache {
  let cached: MediaCapabilities | undefined;
  let kept: Kept | undefined;
  let sized = HWENC_DEFAULT;
  let reprobes = 0;
  let started = 0;
  let inflight: Promise<Exit.Exit<MediaCapabilities, FinError>> | undefined;
  let cancel: (() => void) | undefined;
  let disposed = false;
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
    });
  /** Probe `seq`'s answer, applied once however many callers wait on it. */
  const apply = (answer: MediaCapabilities, seq: number, owner: JobOwner): void => {
    if (!accept(kept, seq)) return;
    const final = !provisional(answer);
    const first = cached === undefined;
    cached = answer;
    kept = { seq, final };
    const size = hwencSize(answer);
    if (size !== sized) deps.engine.definePool?.("hwenc", size);
    sized = size;
    if (first) deps.onAnswer?.(answer);
    if (!final) later(owner);
  };
  /** The probe in flight, else a new one. */
  const probe = (owner: JobOwner): Promise<Exit.Exit<MediaCapabilities, FinError>> => {
    if (inflight !== undefined) return inflight;
    const seq = ++started;
    const run = Effect.runPromiseExit(job(owner)).then((exit) => {
      inflight = undefined;
      if (Exit.isSuccess(exit)) apply(exit.value, seq, owner);
      // A failed re-probe of a provisional answer counts: the next one is scheduled.
      else if (kept !== undefined && !kept.final) later(owner);
      return exit;
    });
    inflight = run;
    return run;
  };
  /** The next re-probe of a provisional answer, while any is left and none is pending (one chain). */
  const later = (owner: JobOwner): void => {
    if (disposed || cancel !== undefined) return;
    const ms = REPROBE_AFTER_MS[reprobes];
    if (ms === undefined) return;
    reprobes++;
    cancel = schedule(() => {
      cancel = undefined;
      if (!disposed) void probe(owner);
    }, ms);
  };
  const ask = (owner: JobOwner): Effect.Effect<MediaCapabilities, FinError> =>
    Effect.suspend(() => (cached !== undefined ? Effect.succeed(cached) : Effect.flatten(Effect.promise(() => probe(owner)))));
  const dispose = (): void => {
    disposed = true;
    cancel?.();
    cancel = undefined;
  };
  return Object.assign(ask, { current: () => cached, dispose });
}
