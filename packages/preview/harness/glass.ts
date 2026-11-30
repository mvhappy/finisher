// The glass capture's analysis (6F Task 24, #810; `av-capture/README.md`): what the capture tool
// (`av-capture/GlassCapture.swift`) recorded, turned into per-event offsets of light and sound
// leaving the machine, and the macOS display constant. Pure: the spec (`specs/glass.spec.ts`) feeds
// it a run's files, and it can be rerun on kept raw data. Every time is host milliseconds
// (`mach_absolute_time` in ns ÷ 1e6), the clock the capture, Node's `hrtime` and the page's
// `performance.now()` (shifted by a measured constant) share on macOS. Test tooling, never shipped.
//
// Sign (arch §27.2): **offset = sound − light**, positive when the audio is late. The first two
// events of each run are left out (the scheduler is still measuring the pipeline depth). The kept
// events alternate between a **fit** half and a **held** half: a display constant is chosen on the
// fit half only and the compensated numbers are the held half's.
import { quantile } from "./budgets.ts";
import { beepOnsets, flashFrames } from "./flash-beep.ts";

export interface VideoSample {
  /** The sample's presentation timestamp, host ns. */
  ptsNs: number;
  /** The window server's display time (`SCStreamFrameInfo.displayTime`), host ns, when given. */
  displayNs?: number;
  /** Mean full-range luma (0–255) per named region; null when the region was off the frame. */
  luma: Record<string, number | null>;
}

export interface AudioBuf {
  ptsNs: number;
  /** The buffer's first sample's index in the capture's mono samples. */
  offset: number;
  frames: number;
  rate: number;
}

export interface Capture {
  start: Record<string, unknown> | undefined;
  stop: Record<string, unknown> | undefined;
  video: VideoSample[];
  audio: AudioBuf[];
  samples: Float32Array;
  warnings: Record<string, unknown>[];
  errors: Record<string, unknown>[];
}

/** The tool's `capture.ndjson` and `audio.f32` (mono float32, little-endian). */
export function parseCapture(ndjson: string, pcm: Uint8Array): Capture {
  const c: Capture = { start: undefined, stop: undefined, video: [], audio: [], samples: new Float32Array(0), warnings: [], errors: [] };
  for (const line of ndjson.split("\n")) {
    if (line.trim() === "") continue;
    const o = JSON.parse(line) as Record<string, unknown> & { type: string };
    if (o.type === "video") c.video.push({ ptsNs: o.ptsNs as number, ...(typeof o.displayNs === "number" ? { displayNs: o.displayNs } : {}), luma: o.luma as VideoSample["luma"] });
    else if (o.type === "audio") c.audio.push({ ptsNs: o.ptsNs as number, offset: o.offset as number, frames: o.frames as number, rate: o.rate as number });
    else if (o.type === "start") c.start = o;
    else if (o.type === "stop") c.stop = o;
    else if (o.type === "warning") c.warnings.push(o);
    else if (o.type === "error") c.errors.push(o);
  }
  const bytes = pcm.byteLength - (pcm.byteLength % 4);
  const copy = new Uint8Array(bytes);
  copy.set(pcm.subarray(0, bytes));
  c.samples = new Float32Array(copy.buffer);
  return c;
}

/**
 * The flash onsets of `region` (host ms): a frame above the midpoint of black and white
 * (`flashFrames`) whose delivered predecessor is not. ScreenCaptureKit delivers a frame only when
 * the window changes, so a flash is one or more bright samples between dark ones. `clock` picks
 * the sample's presentation timestamp (the README's light time) or the window server's display time.
 */
export function lightOnsets(video: readonly VideoSample[], region: string, clock: "pts" | "display" = "pts"): number[] {
  const bright = new Set(flashFrames(video.map((v) => v.luma[region] ?? 0)));
  const out: number[] = [];
  video.forEach((v, i) => {
    if (!bright.has(i) || bright.has(i - 1)) return;
    out.push((clock === "display" ? (v.displayNs ?? v.ptsNs) : v.ptsNs) / 1e6);
  });
  return out;
}

/**
 * The beep onsets of the captured output (host ms): `beepOnsets` over the mono samples (at or
 * above half the peak, none in the `gapMs` before), each at its buffer's host time plus its index
 * in the buffer at the buffer's rate.
 */
export function soundOnsets(audio: readonly AudioBuf[], samples: ArrayLike<number>, gapMs = 250): number[] {
  if (audio.length === 0) return [];
  const rate = audio[0]!.rate;
  const idx = beepOnsets(samples, Math.round((gapMs / 1000) * rate));
  const out: number[] = [];
  let b = 0;
  for (const i of idx) {
    while (b + 1 < audio.length && audio[b + 1]!.offset <= i) b++;
    const buf = audio[b]!;
    if (i < buf.offset || i >= buf.offset + buf.frames) continue;
    out.push(buf.ptsNs / 1e6 + ((i - buf.offset) / buf.rate) * 1000);
  }
  return out;
}

export interface Stats {
  n: number;
  /** The median offset (signed), ms. */
  p50: number;
  /** |offset| p95, ms. */
  absP95: number;
  min: number;
  max: number;
}

export function stats(xs: readonly number[]): Stats {
  return { n: xs.length, p50: quantile(xs, 0.5), absP95: quantile(xs.map(Math.abs), 0.95), min: xs.length ? Math.min(...xs) : Number.NaN, max: xs.length ? Math.max(...xs) : Number.NaN };
}

export interface GlassEvent {
  run: number;
  /** The event's place in its run, from 0 (the first two are left out). */
  index: number;
  lightMs: number;
  soundMs: number;
  offsetMs: number;
  half: "fit" | "held";
}

export interface GlassInput {
  /** Flash onsets of the canvas region, host ms. */
  light: readonly number[];
  /** Beep onsets, host ms. */
  sound: readonly number[];
  /** Each played run's window, host ms. */
  runs: ReadonlyArray<{ fromMs: number; toMs: number }>;
  /** The display constant the page played with (`report.scheduler.display.offsetMs`), ms. */
  constantMs: number;
  /** Events left out at the start of each run (default 2). */
  skipPerRun?: number;
  /**
   * The timeline's first event and period, ms. With both, an event's place in its run is read
   * from its time since the run's start (so a missed first flash does not shift the count), and
   * the first `skipPerRun` places are left out; without them, the first paired events are.
   */
  firstMs?: number;
  periodMs?: number;
  /** A beep pairs with a flash only this near, ms (default 250: half the timeline's 1 s period). */
  pairWindowMs?: number;
  /** The Element Timing markers' `presentationTime`, mapped to host ms. */
  marks?: ReadonlyArray<{ presentedMs: number }>;
  /** The markers' glass onsets (their region's `lightOnsets`), host ms. */
  markLight?: readonly number[];
  /** A marker pairs with a glass onset only this near, ms (default 50). */
  markWindowMs?: number;
}

export interface DisplayEstimate {
  /** `presentationTime − glass time` per paired marker, ms. */
  offsetsMs: number[];
  unpaired: number;
  fit: Stats;
  held: Stats;
  /** The measured constant: the fit half's median, ms. */
  constantMs: number;
  /** The run's held-half offsets with this constant in place of the one played with. */
  compensatedHeld: Stats;
}

export interface GlassAnalysis {
  events: GlassEvent[];
  skipped: number;
  unpaired: { light: number; sound: number };
  uncompensated: { all: Stats; fit: Stats; held: Stats };
  /**
   * The constant chosen on the fit half: the one that centres it (offset falls by ĉ − c₀, so
   * ĉ = c₀ + the fit half's median); the held half shifted by it.
   */
  compensated: { shiftMs: number; displayConstantMs: number; held: Stats };
  display?: DisplayEstimate;
}

/** Pairs each of `from` with the nearest unused `to` inside `windowMs`, in order. */
function pairNearest(from: readonly number[], to: readonly number[], windowMs: number): { pairs: Array<[number, number]>; unpairedFrom: number; unpairedTo: number } {
  const used = new Set<number>();
  const pairs: Array<[number, number]> = [];
  for (const f of from) {
    let best = -1;
    for (let j = 0; j < to.length; j++) {
      if (used.has(j) || Math.abs(to[j]! - f) > windowMs) continue;
      if (best === -1 || Math.abs(to[j]! - f) < Math.abs(to[best]! - f)) best = j;
    }
    if (best === -1) continue;
    used.add(best);
    pairs.push([f, to[best]!]);
  }
  return { pairs, unpairedFrom: from.length - pairs.length, unpairedTo: to.length - used.size };
}

const inRun = (t: number, r: { fromMs: number; toMs: number }): boolean => t >= r.fromMs && t <= r.toMs;

export function analyseGlass(i: GlassInput): GlassAnalysis {
  const skip = i.skipPerRun ?? 2;
  const window = i.pairWindowMs ?? 250;
  const events: GlassEvent[] = [];
  let skipped = 0;
  const unpaired = { light: 0, sound: 0 };
  i.runs.forEach((r, run) => {
    const light = i.light.filter((t) => inRun(t, r));
    const sound = i.sound.filter((t) => inRun(t, r));
    const p = pairNearest(light, sound, window);
    unpaired.light += p.unpairedFrom;
    unpaired.sound += p.unpairedTo;
    p.pairs.forEach(([l, s], k) => {
      const index = i.firstMs !== undefined && i.periodMs !== undefined ? Math.max(0, Math.round((l - r.fromMs - i.firstMs) / i.periodMs)) : k;
      if (index < skip) {
        skipped++;
        return;
      }
      events.push({ run, index, lightMs: l, soundMs: s, offsetMs: s - l, half: "fit" });
    });
  });
  events.forEach((e, k) => (e.half = k % 2 === 0 ? "fit" : "held"));
  const fit = events.filter((e) => e.half === "fit").map((e) => e.offsetMs);
  const held = events.filter((e) => e.half === "held").map((e) => e.offsetMs);
  const shiftMs = quantile(fit, 0.5);
  const out: GlassAnalysis = {
    events,
    skipped,
    unpaired,
    uncompensated: { all: stats(events.map((e) => e.offsetMs)), fit: stats(fit), held: stats(held) },
    compensated: { shiftMs, displayConstantMs: i.constantMs + shiftMs, held: stats(held.map((o) => o - shiftMs)) },
  };
  if (i.marks !== undefined && i.markLight !== undefined) {
    const p = pairNearest(
      i.marks.map((m) => m.presentedMs),
      i.markLight,
      i.markWindowMs ?? 50,
    );
    const offsetsMs = p.pairs.map(([presented, glass]) => presented - glass);
    const dFit = offsetsMs.filter((_, k) => k % 2 === 0);
    const dHeld = offsetsMs.filter((_, k) => k % 2 === 1);
    const constantMs = quantile(dFit, 0.5);
    const shift = constantMs - i.constantMs;
    out.display = { offsetsMs, unpaired: p.unpairedFrom, fit: stats(dFit), held: stats(dHeld), constantMs, compensatedHeld: stats(held.map((o) => o - shift)) };
  }
  return out;
}

/**
 * The page's `performance.now()` → host ms: `hostMs − perfMs` from the round trip with the least
 * time (its midpoint), and that round trip's half-width as the mapping's uncertainty.
 */
export function clockMapping(samples: ReadonlyArray<{ beforeMs: number; perfMs: number; afterMs: number }>): { offsetMs: number; uncertaintyMs: number } {
  if (samples.length === 0) throw new RangeError("no clock samples");
  const best = samples.reduce((a, b) => (b.afterMs - b.beforeMs < a.afterMs - a.beforeMs ? b : a));
  return { offsetMs: (best.beforeMs + best.afterMs) / 2 - best.perfMs, uncertaintyMs: (best.afterMs - best.beforeMs) / 2 };
}

/** A flash's first draw: the scheduler's `displayAtMs` for it (`due`), mapped to host ms. */
export interface FlashDue {
  run: number;
  /** The event's place in its run (`GlassEvent.index`). */
  index: number;
  dueMs: number;
}

/** A beep as the page heard it (`getOutputTimestamp`, the tap's `perfMs`), mapped to host ms. */
export interface HeardBeep {
  run: number;
  heardMs: number;
}

export interface GlassTerms {
  /** light − due per event: the glass against the time the scheduler put the light at mid-panel (spec 6 §30.7). */
  lightVsDue: Stats;
  /** light − (due − scan-out − panel response): the glass against the composite time the scheduler predicted. */
  lightVsComposite: Stats;
  /** sound − heard per event: the captured audio against the page's own heard time. */
  soundVsHeard: Stats;
  /**
   * The canvas split (spec 6 §30.7): of the events with a first draw, the share whose light is
   * more than half a refresh before the predicted composite, i.e. a refresh early. Against the
   * prediction, not the run's own median, so it cannot pass with most of them early.
   */
  canvasEarly: { n: number; share: number };
  /** sound − heard by run: whether it steps between runs (#810: +256 frames at a resume, spec 6 §30.7). */
  soundVsHeardSteps: RunSteps;
}

/** A term's per-run medians and how they move from run to run. */
export interface RunSteps {
  perRun: Array<{ run: number; n: number; p50: number }>;
  /** The largest per-run median less the smallest, ms (NaN under two runs). */
  rangeMs: number;
  /** The run-to-run change of the median largest in size, signed, ms (NaN under two runs). */
  maxStepMs: number;
  /** The last run's median less the first's, ms (NaN under two runs). */
  firstToLastMs: number;
}

/** `RunSteps` of values tagged with their run, the runs in order. */
export function runSteps(xs: ReadonlyArray<{ run: number; value: number }>): RunSteps {
  const runs = [...new Set(xs.filter((x) => Number.isFinite(x.value)).map((x) => x.run))].sort((a, b) => a - b);
  const perRun = runs.map((run) => {
    const v = xs.filter((x) => x.run === run && Number.isFinite(x.value)).map((x) => x.value);
    return { run, n: v.length, p50: quantile(v, 0.5) };
  });
  if (perRun.length < 2) return { perRun, rangeMs: Number.NaN, maxStepMs: Number.NaN, firstToLastMs: Number.NaN };
  const m = perRun.map((r) => r.p50);
  let step = 0;
  for (let k = 1; k < m.length; k++) if (Math.abs(m[k]! - m[k - 1]!) > Math.abs(step)) step = m[k]! - m[k - 1]!;
  return { perRun, rangeMs: Math.max(...m) - Math.min(...m), maxStepMs: step, firstToLastMs: m.at(-1)! - m[0]! };
}

/**
 * The terms that make up the uncompensated offset (spec 6 §30.7), per kept event: where its light
 * is against its first draw's `due` (the scheduler's mid-panel light time) and against that less
 * the scan-out and panel response it adds (`panelMs`: its predicted composite time); where its
 * sound is against the page's heard time of the same beep (the nearest within `windowMs`, default
 * 100); and the share a refresh early against that composite (`refreshMs`). An event with no
 * draw or no beep is left out of that term.
 */
export function glassTerms(events: readonly GlassEvent[], dues: readonly FlashDue[], beeps: readonly HeardBeep[], o: { panelMs: number; refreshMs: number; windowMs?: number }): GlassTerms {
  const window = o.windowMs ?? 100;
  const ld: number[] = [];
  const sh: number[] = [];
  const byRun: Array<{ run: number; value: number }> = [];
  for (const e of events) {
    const d = dues.find((x) => x.run === e.run && x.index === e.index);
    if (d !== undefined) ld.push(e.lightMs - d.dueMs);
    let best: number | undefined;
    for (const b of beeps) {
      if (b.run !== e.run || Math.abs(e.soundMs - b.heardMs) > window) continue;
      if (best === undefined || Math.abs(e.soundMs - b.heardMs) < Math.abs(e.soundMs - best)) best = b.heardMs;
    }
    if (best !== undefined) {
      sh.push(e.soundMs - best);
      byRun.push({ run: e.run, value: e.soundMs - best });
    }
  }
  const composite = ld.map((x) => x + o.panelMs);
  const early = composite.filter((x) => x < -o.refreshMs / 2).length;
  return { lightVsDue: stats(ld), lightVsComposite: stats(composite), soundVsHeard: stats(sh), canvasEarly: { n: composite.length, share: composite.length === 0 ? Number.NaN : early / composite.length }, soundVsHeardSteps: runSteps(byRun) };
}
