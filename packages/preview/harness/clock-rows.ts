// The audio clock's host row (6F Task 25, arch §27.2: "the player interpolates the audio clock
// between render callbacks (Windows steps it every 10 ms)"; `specs/clock.spec.ts`). A running
// AudioContext's `getOutputTimestamp()` is read about every half millisecond for a few seconds,
// beside the shipped `AudioClock` (the scheduler's interpolated clock) at the same instants. The
// raw `contextTime` steps once per render callback; the row measures that step and how far each
// reading (raw and interpolated) is from the line through the step points (least squares of
// `contextTime` on `performanceTime` at each change), so a staircase shows as a residual of about
// one step and a good interpolation as a residual near zero. Test tooling, never shipped.
import { AudioClock } from "./clock/scheduler.ts";

export interface ClockStepReport {
  sampleRate: number;
  baseLatencyMs: number;
  outputLatencyMs: number;
  reads: number;
  /** How many times `contextTime` changed. */
  steps: number;
  /** Performance time between changes of `contextTime`, ms: median and p95. */
  stepIntervalMs: { p50: number; p95: number };
  /** `contextTime` advance per change, ms: median. */
  stepAdvanceMs: number;
  /** |reading − the line|, ms, p50 / p99 / max: the raw `contextTime` and the shipped `AudioClock`. */
  rawResidualMs: { p50: number; p99: number; max: number };
  interpolatedResidualMs: { p50: number; p99: number; max: number };
  /**
   * Reads at which the shipped clock held (equal to the read before, though 0.4 ms or more had
   * passed): `AudioClock` never runs backwards, so where its estimate would it holds instead.
   */
  heldReads: number;
  /** The line's slope: context seconds per performance second (1 when the device clock keeps time). */
  slope: number;
  /** Each step point's `performanceTime − contextTime` against the line's, ms (the pairs' own jitter): p50 / p99 / max of |·|. */
  pairJitterMs: { p50: number; p99: number; max: number };
  /** The step points as read, for a look: `[query time, performanceTime, contextTime × 1000]` (ms), at most 1,000. */
  points: Array<[number, number, number]>;
}

const quantile = (xs: readonly number[], p: number): number => {
  const s = [...xs].sort((a, b) => a - b);
  return s.length === 0 ? Number.NaN : s[Math.min(s.length - 1, Math.floor(p * s.length))]!;
};
const r3 = (x: number): number => Math.round(x * 1000) / 1000;
const stats = (xs: readonly number[]): { p50: number; p99: number; max: number } => ({ p50: r3(quantile(xs, 0.5)), p99: r3(quantile(xs, 0.99)), max: r3(Math.max(...xs)) });
const yieldNow = (): Promise<void> =>
  new Promise((r) => {
    const ch = new MessageChannel();
    ch.port1.onmessage = () => r();
    ch.port2.postMessage(0);
  });

/** Reads the clocks for `seconds` of a silent, running context. */
async function steps(seconds = 5): Promise<ClockStepReport> {
  const ctx = new AudioContext({ latencyHint: "interactive", sampleRate: 48_000 });
  try {
    const osc = new OscillatorNode(ctx);
    const gain = new GainNode(ctx, { gain: 0 });
    osc.connect(gain).connect(ctx.destination);
    osc.start();
    await ctx.resume();
    const t0 = performance.now();
    while (!((ctx.getOutputTimestamp().contextTime ?? 0) > 0.05)) {
      if (performance.now() - t0 > 10_000) throw new Error("the AudioContext's output never started");
      await new Promise((r) => setTimeout(r, 10));
    }
    const clock = new AudioClock(ctx);
    const reads: Array<{ now: number; ctx: number; perf: number; interp: number }> = [];
    const end = performance.now() + seconds * 1000;
    while (performance.now() < end) {
      // A burst of reads about 0.5 ms apart, then a yield so the page stays responsive.
      const burstEnd = performance.now() + 40;
      let next = performance.now();
      while (performance.now() < burstEnd) {
        const now = performance.now();
        if (now < next) continue;
        next = now + 0.5;
        const ts = ctx.getOutputTimestamp();
        const interp = clock.at(now);
        if (interp !== undefined && ts.contextTime !== undefined && ts.performanceTime !== undefined) reads.push({ now, ctx: ts.contextTime, perf: ts.performanceTime, interp });
      }
      await yieldNow();
    }
    // The step points: each read where contextTime changed, with the pair's own performanceTime.
    const pts = reads.filter((r, i) => i > 0 && r.ctx !== reads[i - 1]!.ctx);
    const intervals = pts.slice(1).map((p, i) => p.now - pts[i]!.now);
    const advances = pts.slice(1).map((p, i) => (p.ctx - pts[i]!.ctx) * 1000);
    const n = pts.length;
    const mx = pts.reduce((a, p) => a + p.perf, 0) / n;
    const my = pts.reduce((a, p) => a + p.ctx, 0) / n;
    const slopeMs = pts.reduce((a, p) => a + (p.perf - mx) * (p.ctx - my), 0) / pts.reduce((a, p) => a + (p.perf - mx) ** 2, 0); // ctx s per perf ms
    const line = (atMs: number): number => my + slopeMs * (atMs - mx);
    let heldReads = 0;
    for (let i = 1; i < reads.length; i++) if (reads[i]!.interp === reads[i - 1]!.interp && reads[i]!.now - reads[i - 1]!.now >= 0.4) heldReads++;
    return {
      sampleRate: ctx.sampleRate,
      baseLatencyMs: r3(ctx.baseLatency * 1000),
      outputLatencyMs: r3(ctx.outputLatency * 1000),
      reads: reads.length,
      steps: n,
      stepIntervalMs: { p50: r3(quantile(intervals, 0.5)), p95: r3(quantile(intervals, 0.95)) },
      stepAdvanceMs: r3(quantile(advances, 0.5)),
      rawResidualMs: stats(reads.map((r) => Math.abs(r.ctx - line(r.now)) * 1000)),
      interpolatedResidualMs: stats(reads.map((r) => Math.abs(r.interp - line(r.now)) * 1000)),
      heldReads,
      slope: Math.round(slopeMs * 1000 * 1e6) / 1e6,
      pairJitterMs: stats(pts.map((p) => Math.abs(p.ctx - line(p.perf)) * 1000)),
      points: pts.slice(0, 1000).map((p) => [r3(p.now), r3(p.perf), r3(p.ctx * 1000)]),
    };
  } finally {
    await ctx.close();
  }
}

export const clockRows = { steps };
export type ClockRows = typeof clockRows;
