/**
 * Composite GPU time (spec §14 "Preview composite (GPU time per frame)", #860): the times a
 * provider's compositor measured with timestamp queries (`fin-compositor` `timing.rs`, through
 * `Compositor.takeGpuTimes`), kept while the harness measures, and their summary for the
 * provider's report. Nearest-rank percentiles over every frame timed (the last [`KEPT`]).
 */

/** The most frame times kept (about 5.5 min at 60 fps). */
export const KEPT = 20_000;

/** `ProviderReport.gpuTime`: the summary, or why there is none. */
export type GpuTimeReport =
  | { readonly available: true; readonly frames: number; readonly p50Ms?: number; readonly p95Ms?: number; readonly maxMs?: number }
  | { readonly available: false; readonly reason: string };

const round = (ms: number): number => Math.round(ms * 1000) / 1000;

/** The nearest-rank `q` quantile of sorted `xs` (not empty). */
function rank(xs: readonly number[], q: number): number {
  return xs[Math.min(xs.length - 1, Math.max(0, Math.ceil(q * xs.length) - 1))]!;
}

export class GpuTimes {
  readonly #kept: number;
  #times: number[] = [];
  #reason: string | undefined;
  #summary: GpuTimeReport | undefined;

  constructor(kept = KEPT) {
    this.#kept = kept;
  }

  /** No time can be measured here, for `reason` (`noTimestampQuery`, `noTimingApi`). */
  unavailable(reason: string): void {
    this.#reason = reason;
    this.#summary = undefined;
  }

  /** Times can be measured again (a device opened again offers timestamps); the earlier times are kept. */
  available(): void {
    this.#reason = undefined;
    this.#summary = undefined;
  }

  /** Frame times (ms) as they landed. */
  add(ms: ArrayLike<number>): void {
    if (ms.length === 0 || this.#reason !== undefined) return;
    for (let i = 0; i < ms.length; i++) this.#times.push(round(ms[i]!));
    if (this.#times.length > this.#kept) this.#times.splice(0, this.#times.length - this.#kept);
    this.#summary = undefined;
  }

  /** The kept times, in the order they landed. */
  values(): readonly number[] {
    return this.#times;
  }

  /** The report: computed again only after new times. */
  summary(): GpuTimeReport {
    if (this.#reason !== undefined) return { available: false, reason: this.#reason };
    if (this.#summary !== undefined) return this.#summary;
    const s = [...this.#times].sort((a, b) => a - b);
    this.#summary = s.length === 0 ? { available: true, frames: 0 } : { available: true, frames: s.length, p50Ms: rank(s, 0.5), p95Ms: rank(s, 0.95), maxMs: s.at(-1)! };
    return this.#summary;
  }
}
