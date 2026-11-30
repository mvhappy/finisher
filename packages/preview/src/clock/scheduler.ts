/**
 * The audio-clock scheduler (6F Decision 15; arch §27.2 S3/S3b, rule by rule). Pure: every input
 * is injected, so a fake clock drives every rule in `test/scheduler.test.ts`.
 *
 * Public surface (what the player drives, once per rAF):
 *
 * ```ts
 * const s = new Scheduler({ fps, audio, display, displayIntervalMs });
 * //   fps: the timeline's Rational rate; audio: anything with getOutputTimestamp() (an AudioContext);
 * //   display: displayConstantsFor(detectDisplayPlatform(navigator)); displayIntervalMs: the
 * //   display refresh interval (the nearest-frame window and scan-out; rAF cadence is measured
 * //   separately, for pacing and late frames).
 * s.play(startContextTime, now) // the audio side starts the current position() at this context time
 * s.pause(now)             // holds the frame heard now; position() becomes its exact time
 * s.seek(t, now)           // exact Rational position; while playing, waits for the next play()
 * s.setAudioStalled(b, now)// the audio side's underrun signal (Decision 14): video holds
 * const k = s.tick(rafTs)  // per rAF → { frame, time, seconds, state, probe, … }
 * if (k.probe !== null) probeHost.insert(k.probe); // its entry → s.presented(id, presentationTime)
 * s.report()               // display row, delay, cadence, late frames, stalls, notices
 * ```
 *
 * `tick` returns the frame to draw this rAF: `time` is the Rational the player evaluates
 * (`Session.frame(timeline, time)`); `state` is `paused`, `waiting` (playing, audio not started),
 * `playing` or `stalled`.
 *
 * It runs on the **main thread**: `AudioContext.getOutputTimestamp()` and Element Timing exist
 * only there. The probe measures the DOM paint path (a text element painted by the document's
 * compositor frame), not the render worker's `OffscreenCanvas` path, which Element Timing cannot
 * see. On the glass the canvas reaches the composite a refresh after the probe's frame on macOS
 * (spec 6 §30.7), so the platform row's `canvasLagRefreshes` adds it to the delay. That lag is a
 * race, though: a draw the worker finished before the first vsync after rAF often makes the
 * probe's refresh instead. So on such a platform a playing tick names `holdUntilMs`, just after
 * that vsync, and the player sends a playing draw so it commits after it (`draw-hold.ts`): the
 * lag is then always the row's.
 * The player passes the worker the `Tick` it computed here (Task 16).
 */
import type { Rational } from "@finisher/core-types";
import { displayNotice, type DisplayConstant, type DisplayUnmeasuredNotice } from "./display-constants.ts";
import { PresentationProbe } from "./presentation-probe.ts";

/** The part of `AudioContext.getOutputTimestamp()` used (contextTime in s, performanceTime in ms). */
export interface AudioTimestampLike {
  contextTime?: number;
  performanceTime?: number;
}

/**
 * Anything with `getOutputTimestamp()`. Deliberately not `outputLatency`: §27.2 "never adds
 * `outputLatency` (double-counting)", since `getOutputTimestamp` already includes it.
 */
export interface AudioClockSource {
  getOutputTimestamp(): AudioTimestampLike;
}

/** How far past its last fresh timestamp the clock extrapolates before it holds (a stopped device). */
const MAX_EXTRAPOLATION_MS = 250;

/** How far past the vsync before the probe's composite a held draw waits (spec 6 §30.7), ms. */
export const HOLD_MARGIN_MS = 1;

/** The new timestamp pairs whose offsets the clock averages. */
const PAIR_WINDOW = 32;
/** A new pair this far off the average is a real move of the context (a seek, a glitch): the average restarts. */
const PAIR_JUMP_MS = 15;

/**
 * §27.2: "The player interpolates the audio clock between render callbacks (Windows steps it every
 * 10 ms)". Each new `contextTime` gives one offset, `contextTime − performanceTime`; the clock is
 * the mean of the last `PAIR_WINDOW` offsets, run at rate 1 from the newest pair's
 * `performanceTime`, so a stepped source reads as a line, never a staircase. The mean matters on
 * Windows, whose pairs are themselves off the true line by a slow ±5 ms sawtooth (6F Task 25,
 * spec §31): re-anchoring on each pair carried it into every frame time. A pair more than
 * `PAIR_JUMP_MS` off the mean restarts it, so a real move is followed at the next pair. The clock
 * never runs backwards between resets.
 */
export class AudioClock {
  #offsets: number[] = [];
  #lastCtx: number | undefined;
  #lastPerf = 0;
  #last: number | undefined;

  readonly source: AudioClockSource;

  constructor(source: AudioClockSource) {
    this.source = source;
  }

  /** Forgets the pairs (play, pause, seek: the context may have been suspended or restarted). */
  reset(): void {
    this.#offsets = [];
    this.#lastCtx = undefined;
    this.#last = undefined;
  }

  /**
   * Forgets the pairs but not the last value (a resume, an output-device change, #810): the next
   * pair is the clock at once, and it still never runs backwards.
   */
  reanchor(): void {
    this.#offsets = [];
    this.#lastCtx = undefined;
  }

  /** The context time heard at performance time `atMs`, or undefined before output has started. */
  at(atMs: number): number | undefined {
    const ts = this.source.getOutputTimestamp();
    const ctx = ts.contextTime ?? 0;
    const perf = ts.performanceTime ?? 0;
    if (!(ctx > 0) && !(perf > 0)) return undefined;
    if (ctx !== this.#lastCtx) {
      const offsetMs = ctx * 1000 - perf;
      if (this.#offsets.length > 0 && Math.abs(offsetMs - mean(this.#offsets)) > PAIR_JUMP_MS) this.#offsets = [];
      this.#offsets.push(offsetMs);
      if (this.#offsets.length > PAIR_WINDOW) this.#offsets.shift();
      this.#lastCtx = ctx;
      this.#lastPerf = perf;
    }
    const runMs = this.#lastPerf + Math.min(atMs - this.#lastPerf, MAX_EXTRAPOLATION_MS);
    let v = (runMs + mean(this.#offsets)) / 1000;
    if (this.#last !== undefined && v < this.#last) v = this.#last;
    this.#last = v;
    return v;
  }
}

const mean = (xs: readonly number[]): number => xs.reduce((a, x) => a + x, 0) / xs.length;

/** Below this many rAF deltas the injected display interval is used. */
const CADENCE_MIN_SAMPLES = 5;
const CADENCE_WINDOW = 15;
/** A gap longer than this is a hidden tab or a breakpoint, not cadence. */
const CADENCE_GAP_MS = 250;
/** A delta this many times the measured cadence is a late (missed) frame. */
const LATE_FACTOR = 1.5;

/**
 * §27.2: "The preview scheduler must be cadence-aware: it measures the real display/rAF interval and
 * paces against it" (drops under contention came from the compositor falling to about 53 Hz).
 */
class CadenceMeter {
  #prev: number | undefined;
  readonly #deltas: number[] = [];
  late = 0;

  push(rafTs: number, countLate: boolean): void {
    const prev = this.#prev;
    this.#prev = rafTs;
    if (prev === undefined) return;
    const d = rafTs - prev;
    if (!(d > 0) || d > CADENCE_GAP_MS) return;
    const m = this.median();
    if (countLate && m !== undefined && d > LATE_FACTOR * m) this.late += 1;
    this.#deltas.push(d);
    if (this.#deltas.length > CADENCE_WINDOW) this.#deltas.shift();
  }

  median(): number | undefined {
    if (this.#deltas.length < CADENCE_MIN_SAMPLES) return undefined;
    const s = [...this.#deltas].sort((a, b) => a - b);
    const m = s.length >> 1;
    return s.length % 2 === 1 ? s[m]! : (s[m - 1]! + s[m]!) / 2;
  }
}

/* --- Rational seconds (canonical "n/d" or "n", core-types `Rational`) ---------------------------- */

interface Q {
  n: bigint;
  d: bigint;
}

function parseQ(r: Rational): Q {
  const m = /^(-?\d+)(?:\/(\d+))?$/.exec(r);
  if (m === null) throw new TypeError(`not a Rational: ${r}`);
  const d = BigInt(m[2] ?? "1");
  if (d === 0n) throw new TypeError(`not a Rational: ${r}`);
  return { n: BigInt(m[1]!), d };
}

const gcd = (a: bigint, b: bigint): bigint => {
  a = a < 0n ? -a : a;
  while (b !== 0n) [a, b] = [b, a % b];
  return a;
};

function formatQ(n: bigint, d: bigint): Rational {
  const g = gcd(n, d) || 1n;
  const [nn, dd] = [n / g, d / g];
  return dd === 1n ? `${nn}` : `${nn}/${dd}`;
}

const floorDiv = (a: bigint, b: bigint): bigint => {
  const q = a / b;
  return (a % b !== 0n && (a < 0n) !== (b < 0n)) ? q - 1n : q;
};

/** The frame index containing exact time `t` at rate `fps` (floor(t × fps)). */
function frameOf(t: Q, fps: Q): number {
  return Number(floorDiv(t.n * fps.n, t.d * fps.d));
}

/** Frame `k`'s exact start time at rate `fps` (k / fps). */
function frameTime(k: number, fps: Q): Rational {
  return formatQ(BigInt(k) * fps.d, fps.n);
}

/** Float tolerance on the frame boundary (ms-scale inputs; far below any display interval). */
const EPS = 1e-9;

/**
 * §27.2: "shows the **nearest** frame … The 'nearest frame' window is half the **display** refresh
 * interval, not half the content frame." A frame becomes current once its start is within half a
 * display interval of the target, i.e. the latest frame starting at or before `target + interval/2`.
 */
export function nearestFrame(targetSeconds: number, fps: Rational, displayIntervalMs: number): number {
  const q = parseQ(fps);
  const ms = targetSeconds * 1000 + displayIntervalMs / 2;
  const k = Math.floor((ms * Number(q.n)) / (Number(q.d) * 1000) + EPS);
  return Math.max(0, k);
}

/* --- The scheduler ------------------------------------------------------------------------------ */

export interface SchedulerOptions {
  fps: Rational;
  audio: AudioClockSource;
  display: DisplayConstant;
  /** The nominal display refresh interval, ms (injected; e.g. from the screen's refresh rate). */
  displayIntervalMs: number;
  probe?: PresentationProbe;
}

export type SchedulerState = "paused" | "waiting" | "playing" | "stalled";

export interface Tick {
  /** The timeline frame to draw. */
  frame: number;
  /** The exact time to evaluate: the frame's start while playing, the exact position otherwise. */
  time: Rational;
  /** The audio-driven target, seconds (the position when not playing). */
  seconds: number;
  state: SchedulerState;
  /** When this rAF's picture is expected on the glass (performance ms). */
  displayAtMs: number;
  /** The measured rAF cadence (or the injected interval until measured), ms. */
  cadenceMs: number;
  /** The nearest-frame window: half the display refresh interval, ms. */
  windowMs: number;
  /** A probe id to insert with this frame, or null. */
  probe: number | null;
  /**
   * A playing draw's canvas commit comes no earlier than this (performance ms): just after the
   * first vsync after rAF, so the canvas's lag is always `canvasLagRefreshes` (spec 6 §30.7).
   * Only while playing, on a platform with a lag of one refresh, once the probe is measured, and
   * only inside the first refresh after rAF.
   */
  holdUntilMs?: number;
}

export interface SchedulerReport {
  display: DisplayConstant;
  /** rAF → glass: probe median − platform offset + scan-out + panel response, ms. */
  displayDelayMs: number;
  probes: number;
  /** Probe entries with no `presentationTime` (an older Chromium): ignored, never `renderTime`. */
  probesWithoutPresentationTime: number;
  cadenceMs: number;
  lateFrames: number;
  stalls: number;
  stalledMs: number;
  notices: DisplayUnmeasuredNotice[];
}

export class Scheduler {
  readonly #fps: Q;
  readonly #fpsText: Rational;
  readonly #audio: AudioClock;
  readonly #display: DisplayConstant;
  readonly #probe: PresentationProbe;
  readonly #cadence = new CadenceMeter();
  #nominalMs: number;
  #pos: Rational = "0";
  #playing = false;
  #startCtx: number | undefined;
  #stalledSince: number | undefined;
  #stalls = 0;
  #stalledMs = 0;
  #last: Tick | undefined;

  constructor(o: SchedulerOptions) {
    this.#fpsText = o.fps;
    this.#fps = parseQ(o.fps);
    if (!(this.#fps.n > 0n)) throw new RangeError(`fps must be positive: ${o.fps}`);
    this.#audio = new AudioClock(o.audio);
    this.#display = o.display;
    this.#nominalMs = o.displayIntervalMs;
    this.#probe = o.probe ?? new PresentationProbe();
  }

  /** The audio side will play `position()` from context time `startContextTime` (s). */
  play(startContextTime: number, nowMs: number): void {
    this.#freeze(nowMs);
    this.#playing = true;
    this.#startCtx = startContextTime;
    this.#audio.reset();
    this.#probe.restart(); // re-measure the pipeline depth on the first rAF of the new run
  }

  /**
   * Holds the frame of the audio clock at `nowMs`, never earlier than the last tick's (the clock
   * never runs backwards, so shortly after a tick this is the frame last drawn, which can be a
   * frame or two ahead of what is heard at `nowMs`; resume stays in sync because the audio side
   * plays `position()` from its new start). A stale tick (a long rAF gap) is not used.
   */
  pause(nowMs: number): void {
    this.#freeze(nowMs);
    this.#endStall(nowMs);
    this.#playing = false;
    this.#startCtx = undefined;
    this.#audio.reset();
  }

  /** The audio side's context resumed or its output device changed: the clock restarts its average (`AudioClock.reanchor`). */
  reanchor(): void {
    this.#audio.reanchor();
  }

  /** An exact position. While playing, the scheduler waits for the audio side's next `play`. */
  seek(t: Rational, nowMs: number): void {
    parseQ(t);
    this.#pos = t;
    this.#startCtx = undefined;
    this.#last = undefined;
    this.#endStall(nowMs);
    this.#audio.reset();
  }

  /**
   * Decision 14: on an underrun "the scheduler stalls video rather than play silence silently".
   * `atMs` is the performance time of the audio side's signal; the player turns the report's
   * stalls into `PREVIEW_STALLED {what: audio}` notices.
   */
  setAudioStalled(stalled: boolean, atMs: number): void {
    if (stalled && this.#stalledSince === undefined) {
      this.#stalledSince = atMs;
      this.#stalls += 1;
    } else if (!stalled) {
      this.#endStall(atMs);
    }
  }

  /** A seek or pause ends a stall too: the audio side restarts from a new position. */
  #endStall(atMs: number): void {
    if (this.#stalledSince === undefined) return;
    this.#stalledMs += Math.max(0, atMs - this.#stalledSince);
    this.#stalledSince = undefined;
  }

  /** A probe's Element Timing `presentationTime` (from `attachElementTimingProbe`). */
  presented(id: number, presentationTime: number): void {
    this.#probe.presented(id, presentationTime);
  }

  /** A probe entry without `presentationTime` (ignored: the offsets are against it); counted. */
  probeUnusable(id: number): void {
    this.#probe.unusable(id);
  }

  /** A new nominal display interval (the window moved to another screen). */
  setDisplayInterval(ms: number): void {
    this.#nominalMs = ms;
  }

  /** The exact position: the seek target, or the frame heard at the pause. */
  position(): Rational {
    return this.#pos;
  }

  /** The frame for the rAF at `rafTs` (the rAF callback's timestamp, performance ms). */
  tick(rafTs: number): Tick {
    const running = this.#playing && this.#startCtx !== undefined;
    this.#cadence.push(rafTs, running && this.#stalledSince === undefined);
    const probe = this.#probe.onRaf(rafTs);
    const cadenceMs = this.#cadence.median() ?? this.#nominalMs;
    // §27.2: the window is half the **display** refresh interval; cadence paces and counts late frames.
    const base = { displayAtMs: rafTs + this.#delayMs(), cadenceMs, windowMs: this.#nominalMs / 2, probe };

    let tick: Tick;
    if (!running) {
      tick = { ...this.#atPosition(), state: this.#playing ? "waiting" : "paused", ...base };
    } else if (this.#stalledSince !== undefined) {
      // The last tick's frame, not its hold: a stalled tick draws nothing new.
      const { frame, time, seconds } = this.#last ?? this.#atPosition();
      tick = { frame, time, seconds, state: "stalled", ...base };
    } else {
      // §27.2: "samples the audio clock at rAF + the running median … + scan-out + panel response".
      const ctx = this.#audio.at(base.displayAtMs);
      if (ctx === undefined || ctx < this.#startCtx!) {
        tick = { ...this.#atPosition(), state: "waiting", ...base };
      } else {
        const p = parseQ(this.#pos);
        const seconds = Number(p.n) / Number(p.d) + (ctx - this.#startCtx!);
        const frame = Math.max(nearestFrame(seconds, this.#fpsText, this.#nominalMs), frameOf(p, this.#fps));
        const hold = this.#holdUntilMs(rafTs);
        tick = { frame, time: frameTime(frame, this.#fps), seconds, state: "playing", ...base, ...(hold === undefined ? {} : { holdUntilMs: hold }) };
      }
    }
    this.#last = tick;
    return tick;
  }

  report(): SchedulerReport {
    const notice = displayNotice(this.#display);
    return {
      display: this.#display,
      displayDelayMs: this.#delayMs(),
      probes: this.#probe.count,
      probesWithoutPresentationTime: this.#probe.unusableCount,
      cadenceMs: this.#cadence.median() ?? this.#nominalMs,
      lateFrames: this.#cadence.late,
      stalls: this.#stalls,
      stalledMs: this.#stalledMs,
      notices: notice === null ? [] : [notice],
    };
  }

  /**
   * rAF → glass (§27.2 S3b): the median of the last 9 `presentationTime − rAF`, corrected by the
   * platform's measured `presentationTime − display` offset, plus the canvas path's measured lag
   * behind the probe in whole refreshes (spec 6 §30.7), scan-out and panel response. No
   * `outputLatency` term: `getOutputTimestamp` already includes it.
   */
  #delayMs(): number {
    const d = this.#display;
    return (this.#probe.medianMs() ?? 0) - d.offsetMs + d.canvasLagRefreshes * this.#nominalMs + d.scanOutFraction * this.#nominalMs + d.panelResponseMs;
  }

  /**
   * The probe's composite P (rAF + its median − the platform offset) less one refresh T, on the
   * same nominal refresh as `#delayMs`: the vsync a canvas draw must miss not to share P, plus
   * `HOLD_MARGIN_MS`. Defined for a lag of one refresh only, the one measured (macOS). Skipped
   * when it falls outside the first refresh after rAF: a probe median far off (load, the first
   * probes) would put it past the next rAF, which would then find the draw still held.
   */
  #holdUntilMs(rafTs: number): number | undefined {
    const d = this.#display;
    const median = this.#probe.medianMs();
    if (d.canvasLagRefreshes !== 1 || median === undefined) return undefined;
    const after = median - d.offsetMs - this.#nominalMs + HOLD_MARGIN_MS;
    return after > 0 && after < this.#nominalMs ? rafTs + after : undefined;
  }

  #atPosition(): Pick<Tick, "frame" | "time" | "seconds"> {
    const p = parseQ(this.#pos);
    return { frame: frameOf(p, this.#fps), time: this.#pos, seconds: Number(p.n) / Number(p.d) };
  }

  /**
   * Playing → held: the audio clock's frame at `nowMs` (never behind the last tick's, see
   * `pause`) becomes the position. Read from the audio clock, not the last tick, which is stale
   * after a long rAF gap (a hidden tab).
   */
  #freeze(nowMs: number): void {
    if (!this.#playing || this.#startCtx === undefined) return;
    const ctx = this.#audio.at(nowMs);
    if (ctx === undefined || ctx < this.#startCtx) return;
    const p = parseQ(this.#pos);
    const seconds = Number(p.n) / Number(p.d) + (ctx - this.#startCtx);
    const frame = Math.max(nearestFrame(seconds, this.#fpsText, this.#nominalMs), frameOf(p, this.#fps));
    this.#pos = frameTime(frame, this.#fps);
  }
}
