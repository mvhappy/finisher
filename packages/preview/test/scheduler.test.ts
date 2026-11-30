import { describe, expect, it } from "vitest";
import {
  DISPLAY_CONSTANTS,
  detectDisplayPlatform,
  displayConstantsFor,
  type DisplayConstant,
} from "../src/clock/display-constants.ts";
import { PROBE_EVERY_RAFS, PROBE_WINDOW, PresentationProbe, attachElementTimingProbe } from "../src/clock/presentation-probe.ts";
import { AudioClock, HOLD_MARGIN_MS, Scheduler, nearestFrame, type AudioClockSource } from "../src/clock/scheduler.ts";

/** A display constant with no correction and no panel term, so a test sees only the rule it checks. */
const BARE: DisplayConstant = { os: "linux", browser: "chromium", offsetMs: 0, measured: true, scanOutFraction: 0, panelResponseMs: 0, panelVerified: true, canvasLagRefreshes: 0 };

/**
 * A fake audio context: context time `startCtx` is rendered at perf time `startMs`, rate 1, and is
 * heard `latencyMs` later; `getOutputTimestamp` reports what is heard (it includes the latency, as
 * CoreAudio and WASAPI do, arch §27.2), while `outputLatency` is a separate field.
 */
function fakeAudio(opts: { startMs: number; startCtx?: number; stepMs?: number; latencyMs?: number; outputLatency?: number; echoQueryTime?: boolean }) {
  const clock = { now: opts.startMs };
  const startCtx = opts.startCtx ?? 0;
  const truth = (ms: number) => startCtx + (ms - opts.startMs) / 1000;
  const src: AudioClockSource & { outputLatency: number; baseLatency: number } = {
    outputLatency: opts.outputLatency ?? 0,
    baseLatency: opts.outputLatency ?? 0,
    getOutputTimestamp() {
      const step = opts.stepMs ?? 0;
      const at = step > 0 ? opts.startMs + Math.floor((clock.now - opts.startMs) / step) * step : clock.now;
      // A stepped clock either reports the step's own time (consistent pair) or, worse, the query time.
      return { contextTime: truth(at - (opts.latencyMs ?? 0)), performanceTime: opts.echoQueryTime ? clock.now : at };
    },
  };
  return { clock, truth, src };
}

describe("AudioClock", () => {
  it("audio_clock_interpolated_between_callbacks", () => {
    for (const echoQueryTime of [false, true]) {
      const { clock, truth, src } = fakeAudio({ startMs: 1000, startCtx: 5, stepMs: 10, echoQueryTime });
      const ac = new AudioClock(src);
      const seen: number[] = [];
      for (let t = 1000; t <= 1100; t += 1) {
        clock.now = t;
        const v = ac.at(t);
        expect(v).toBeDefined();
        seen.push(v!);
      }
      // Linear between the 10 ms steps: every 1 ms query advances, never a staircase.
      for (let i = 1; i < seen.length; i++) expect(seen[i]!).toBeGreaterThan(seen[i - 1]!);
      // A consistent pair is exact; a pair echoing the query time is late by at most one query step.
      const tol = echoQueryTime ? 0.0011 : 1e-9;
      for (let i = 0; i < seen.length; i++) expect(Math.abs(seen[i]! - truth(1000 + i))).toBeLessThanOrEqual(tol);
      // A naive read of contextTime would be a staircase: 9 of every 10 reads equal.
      const naive = Array.from({ length: 10 }, (_, i) => {
        clock.now = 1050 + i;
        return src.getOutputTimestamp().contextTime;
      });
      expect(new Set(naive).size).toBe(1);
    }
  });

  it("a_reanchor_follows_the_next_pair_at_once_and_never_runs_backwards", () => {
    // A device change (#810): the output's latency moves by 5 ms, under the 15 ms that restarts
    // the average by itself, so without a re-anchor the clock would creep there over 32 pairs.
    let shiftMs = 0;
    let now = 1000;
    const src: AudioClockSource = { getOutputTimestamp: () => ({ contextTime: (now - 1000 - shiftMs) / 1000 + 5, performanceTime: now }) };
    const read = (reanchor: boolean): number => {
      shiftMs = 0;
      const ac = new AudioClock(src);
      for (now = 1000; now <= 1320; now += 10) ac.at(now);
      shiftMs = -5;
      if (reanchor) ac.reanchor();
      now = 1340;
      return ac.at(now)!;
    };
    expect(read(true)).toBeCloseTo(5.345, 9);
    expect(Math.abs(read(false) - 5.345)).toBeGreaterThan(0.004);
    // A shift the other way is followed too, but the clock holds rather than step back.
    const ac = new AudioClock(src);
    shiftMs = 0;
    for (now = 1000; now <= 1100; now += 10) ac.at(now);
    now = 1100;
    const before = ac.at(now)!;
    shiftMs = 5;
    ac.reanchor();
    expect(ac.at(now)).toBe(before);
    now = 1110;
    expect(ac.at(now)!).toBeCloseTo(5.105, 9);
  });
});

describe("AudioClock on uneven timestamp pairs (6F Task 25)", () => {
  /**
   * Windows' pairs as measured (spec §31): a render callback every 10 ms whose `contextTime` is off
   * the true line by a slow sawtooth of ±5 ms (each step 0.52 ms short, then a catch-up), so a
   * clock re-anchored on each new pair carries the sawtooth. `jumpAtMs` moves the truth itself by
   * `jumpMs` (the context really is that much further on from then; the clock never runs backwards,
   * so only a forward jump can be followed at once).
   */
  function sawtoothAudio(o: { jumpAtMs?: number; jumpMs?: number } = {}) {
    const clock = { now: 1000 };
    const truth = (ms: number) => 5 + (ms - 1000 + (o.jumpAtMs !== undefined && ms >= o.jumpAtMs ? (o.jumpMs ?? 0) : 0)) / 1000;
    const src: AudioClockSource = {
      getOutputTimestamp() {
        const k = Math.floor((clock.now - 1000) / 10);
        const at = 1000 + k * 10;
        const phase = k % 20;
        const errMs = 4.8 - phase * 0.505; // +4.8 … −4.8, then back up
        return { contextTime: truth(at) + errMs / 1000, performanceTime: at };
      },
    };
    return { clock, truth, src };
  }

  it("audio_clock_smooths_uneven_pairs", () => {
    const { clock, truth, src } = sawtoothAudio();
    const ac = new AudioClock(src);
    const err: number[] = [];
    for (let t = 1000; t <= 6000; t += 1) {
      clock.now = t;
      const v = ac.at(t)!;
      if (t >= 1500) err.push(Math.abs(v - truth(t)) * 1000);
    }
    err.sort((a, b) => a - b);
    // Re-anchoring on each pair would be off by up to 4.8 ms; a windowed estimate keeps within 1.5 ms.
    expect(err[Math.floor(err.length * 0.99)]!).toBeLessThan(1.5);
  });

  it("audio_clock_follows_a_real_jump_at_once", () => {
    const { clock, truth, src } = sawtoothAudio({ jumpAtMs: 3000, jumpMs: 60 });
    const ac = new AudioClock(src);
    let worstAfter = 0;
    let last = -Infinity;
    for (let t = 1000; t <= 4000; t += 1) {
      clock.now = t;
      const v = ac.at(t)!;
      expect(v).toBeGreaterThanOrEqual(last);
      last = v;
      // From two callbacks after the jump the clock is on the new line again (within the sawtooth).
      if (t >= 3020) worstAfter = Math.max(worstAfter, Math.abs(v - truth(t)) * 1000);
    }
    expect(worstAfter).toBeLessThan(6);
  });
});

describe("PresentationProbe", () => {
  it("probe_every_30_rafs", () => {
    expect(PROBE_EVERY_RAFS).toBe(30);
    const p = new PresentationProbe();
    const probed: number[] = [];
    for (let i = 0; i < 100; i++) if (p.onRaf(1000 + i * 16.7) !== null) probed.push(i);
    expect(probed).toEqual([0, 30, 60, 90]);
  });

  it("median_of_last_9_probes", () => {
    expect(PROBE_WINDOW).toBe(9);
    const p = new PresentationProbe();
    expect(p.medianMs()).toBeUndefined();
    const delays = [40, 10, 90, 20, 30, 80, 50, 70, 60, 100, 25];
    let raf = 0;
    for (const d of delays) {
      let id: number | null = null;
      for (let i = 0; i < PROBE_EVERY_RAFS; i++) {
        const got = p.onRaf(raf);
        if (got !== null) id = got;
        if (i === 0) p.presented(id!, raf + d);
        raf += 16;
      }
    }
    // The last 9 are 90 20 30 80 50 70 60 100 25 → sorted 20 25 30 50 60 70 80 90 100 → 60.
    expect(p.medianMs()).toBe(60);
    expect(p.count).toBe(9);
    // Unknown and repeated ids are ignored.
    p.presented(12345, 1e9);
    expect(p.medianMs()).toBe(60);
  });

  it("element timing host inserts a 1-px probe and reports its presentation time", () => {
    const appended: { attrs: Record<string, string>; removed: boolean; style: Record<string, string>; textContent: string }[] = [];
    const doc = {
      createElement: () => {
        const el = {
          attrs: {} as Record<string, string>,
          style: {} as Record<string, string>,
          textContent: "",
          removed: false,
          setAttribute(k: string, v: string) { el.attrs[k] = v; },
          remove() { el.removed = true; },
        };
        return el;
      },
      body: { append: (el: (typeof appended)[number]) => appended.push(el) },
    };
    let cb: ((list: { getEntries(): unknown[] }) => void) | undefined;
    class FakeObserver {
      constructor(f: typeof cb) { cb = f; }
      observe() {}
      disconnect() {}
    }
    const got: [number, number][] = [];
    const unusable: number[] = [];
    const host = attachElementTimingProbe({
      document: doc as never,
      PerformanceObserver: FakeObserver as never,
      onPresented: (id, t) => got.push([id, t]),
      onUnusable: (id) => unusable.push(id),
    });
    host.insert(7);
    host.insert(8);
    expect(appended).toHaveLength(2);
    expect(appended[0]!.attrs.elementtiming).toBe("fin-probe-7");
    cb!({ getEntries: () => [{ identifier: "fin-probe-7", presentationTime: 123.5, renderTime: 120 }, { identifier: "other", renderTime: 1 }] });
    expect(got).toEqual([[7, 123.5]]);
    expect(appended[0]!.removed).toBe(true);
    // No presentationTime: ignored (never renderTime, which the offsets were not measured against).
    cb!({ getEntries: () => [{ identifier: "fin-probe-8", renderTime: 140 }] });
    expect(got).toEqual([[7, 123.5]]);
    expect(unusable).toEqual([8]);
    expect(appended[1]!.removed).toBe(true);
    host.close();

    // The scheduler counts such probes in its report and keeps them out of the median.
    const { src } = fakeAudio({ startMs: 0 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 10 });
    const id = s.tick(0).probe!;
    s.probeUnusable(id);
    s.presented(id, 50);
    expect(s.report()).toMatchObject({ probes: 0, probesWithoutPresentationTime: 1 });
  });
});

describe("display constants", () => {
  it("display_constants_table", () => {
    const mac = displayConstantsFor({ os: "macos", browser: "chromium" });
    expect(mac).toMatchObject({ offsetMs: -0.54, measured: true, panelResponseMs: 5, panelVerified: false });
    expect(displayConstantsFor({ os: "macos", browser: "electron" }).offsetMs).toBe(-0.54);
    const win = displayConstantsFor({ os: "windows", browser: "chromium" });
    expect(win).toMatchObject({ offsetMs: -4.8, measured: true, panelResponseMs: 5 });
    for (const pf of [{ os: "linux", browser: "chromium" }, { os: "linux", browser: "electron" }, { os: "other", browser: "other" }, { os: "macos", browser: "other" }] as const) {
      expect(displayConstantsFor(pf)).toMatchObject({ offsetMs: 0, measured: false, panelResponseMs: 5 });
    }
    expect(DISPLAY_CONSTANTS.every((c) => c.measured)).toBe(true);
    // The canvas path's extra refresh is measured on macOS only (spec 6 §30.7): 0 everywhere else.
    expect(mac.canvasLagRefreshes).toBe(1);
    expect(displayConstantsFor({ os: "macos", browser: "electron" }).canvasLagRefreshes).toBe(1);
    for (const pf of [{ os: "windows", browser: "chromium" }, { os: "windows", browser: "electron" }, { os: "linux", browser: "chromium" }, { os: "macos", browser: "other" }, { os: "other", browser: "other" }] as const) {
      expect(displayConstantsFor(pf).canvasLagRefreshes).toBe(0);
    }
    expect(detectDisplayPlatform({ userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36" })).toEqual({ os: "macos", browser: "chromium" });
    expect(detectDisplayPlatform({ userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) finisher/1.0 Chrome/140.0.0.0 Electron/45.2.3 Safari/537.36" })).toEqual({ os: "windows", browser: "electron" });
    expect(detectDisplayPlatform({ userAgent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/140.0.0.0 Safari/537.36" })).toEqual({ os: "linux", browser: "chromium" });
    expect(detectDisplayPlatform({ userAgent: "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0" })).toEqual({ os: "linux", browser: "other" });

    // The scheduler's report carries a notice for an unmeasured platform, none for a measured one.
    const { src } = fakeAudio({ startMs: 0 });
    const unmeasured = new Scheduler({ fps: "30", audio: src, display: displayConstantsFor({ os: "linux", browser: "chromium" }), displayIntervalMs: 1000 / 60 });
    expect(unmeasured.report().notices).toEqual([expect.objectContaining({ kind: "displayUnmeasured", os: "linux", browser: "chromium" })]);
    const measured = new Scheduler({ fps: "30", audio: src, display: mac, displayIntervalMs: 1000 / 60 });
    expect(measured.report().notices).toEqual([]);
    expect(measured.report().display).toEqual(mac);
  });
});

describe("Scheduler", () => {
  it("never_adds_output_latency", () => {
    // 250 ms of output latency: context time 0 is rendered at perf 1000 and heard at 1250, and
    // getOutputTimestamp already says so. outputLatency reports the same 250 ms (or nothing).
    const run = (outputLatency: number) => {
      const { clock, src } = fakeAudio({ startMs: 1000, latencyMs: 250, outputLatency });
      const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 10 });
      s.play(0, 1000);
      const out = new Map<number, { seconds: number; state: string }>();
      for (let t = 1000; t <= 1600; t += 10) {
        clock.now = t;
        out.set(t, s.tick(t));
      }
      return out;
    };
    const withField = run(0.25);
    const without = run(0);
    expect([...withField.values()]).toEqual([...without.values()]);
    // Before 1250 nothing is heard yet; after, the target is what is heard at display time (the rAF
    // here): at 1500 that is 0.25 s. Subtracting outputLatency again would give 0 s.
    expect(withField.get(1200)!.state).toBe("waiting");
    expect(withField.get(1500)).toMatchObject({ state: "playing" });
    expect(withField.get(1500)!.seconds).toBeCloseTo(0.25, 9);
    expect(withField.get(1600)!.seconds).toBeCloseTo(0.35, 9);
  });

  it("display time adds the probe median, the platform correction, scan-out and panel response", () => {
    const { clock, src } = fakeAudio({ startMs: 1000 });
    const display: DisplayConstant = { ...BARE, offsetMs: 1.75, scanOutFraction: 0.5, panelResponseMs: 5 };
    const s = new Scheduler({ fps: "30", audio: src, display, displayIntervalMs: 10 });
    s.play(0, 1000);
    clock.now = 1000;
    const first = s.tick(1000);
    expect(first.probe).toBe(0);
    s.presented(first.probe!, 1000 + 40); // presentationTime − rAF = 40
    clock.now = 1010;
    const t = s.tick(1010);
    // 1010 + 40 − 1.75 + 0.5 × 10 + 5
    expect(t.displayAtMs).toBeCloseTo(1058.25, 9);
    expect(t.seconds).toBeCloseTo(0.05825, 9);
    expect(s.report().displayDelayMs).toBeCloseTo(48.25, 9);
  });

  it("display time adds the canvas path's lag in whole refreshes (spec 6 §30.7)", () => {
    // The worker's OffscreenCanvas reaches the composite a refresh after the DOM probe on macOS:
    // the probe cannot see it (Element Timing has no canvas entry), so the platform row adds it.
    const run = (canvasLagRefreshes: number) => {
      const { clock, src } = fakeAudio({ startMs: 1000 });
      const s = new Scheduler({ fps: "30", audio: src, display: { ...BARE, canvasLagRefreshes }, displayIntervalMs: 1000 / 60 });
      s.play(0, 1000);
      clock.now = 1000;
      s.presented(s.tick(1000).probe!, 1000 + 20);
      clock.now = 1010;
      return { tick: s.tick(1010), delay: s.report().displayDelayMs };
    };
    const without = run(0);
    const with1 = run(1);
    expect(without.delay).toBeCloseTo(20, 9);
    // + 1 × the nominal refresh (16.667 ms at 60 Hz), not the measured rAF cadence.
    expect(with1.delay).toBeCloseTo(20 + 1000 / 60, 9);
    expect(with1.tick.displayAtMs - without.tick.displayAtMs).toBeCloseTo(1000 / 60, 9);
    expect(with1.tick.seconds - without.tick.seconds).toBeCloseTo(1 / 60, 9);
  });

  it("a_lagging_canvas_holds_a_playing_draw_until_just_after_the_first_vsync_after_raf", () => {
    // macOS (spec 6 §30.7): the canvas reaches the composite 0 or 1 refresh after the probe's,
    // by whether the worker drew before the first vsync after rAF. The hold makes it always 1.
    const display: DisplayConstant = { ...BARE, offsetMs: -0.54, canvasLagRefreshes: 1 };
    const R = 1000 / 60;
    const { clock, src } = fakeAudio({ startMs: 1000 });
    const s = new Scheduler({ fps: "30", audio: src, display, displayIntervalMs: R });
    // Paused: never held.
    const paused = s.tick(990);
    expect(paused.holdUntilMs).toBeUndefined();
    s.presented(paused.probe!, 990 + 23); // presentationTime − rAF = 23
    s.play(0, 1000);
    clock.now = 1010;
    const t = s.tick(1010);
    expect(t.state).toBe("playing");
    // rAF + the probe's composite (23 + 0.54) − one refresh: the vsync before it, + the margin.
    expect(HOLD_MARGIN_MS).toBe(1);
    expect(t.holdUntilMs).toBeCloseTo(1010 + 23 + 0.54 - R + HOLD_MARGIN_MS, 9);
    // Due two refreshes after the held vsync: the probe's composite, then the canvas's a refresh later.
    expect(t.displayAtMs - t.holdUntilMs!).toBeCloseTo(2 * R - HOLD_MARGIN_MS, 9);

    // No lag on the platform, or no probe measured yet: no hold.
    const flat = new Scheduler({ fps: "30", audio: src, display: { ...display, canvasLagRefreshes: 0 }, displayIntervalMs: R });
    flat.presented(flat.tick(990).probe!, 1013);
    flat.play(0, 1000);
    expect(flat.tick(1010).holdUntilMs).toBeUndefined();
    const fresh = new Scheduler({ fps: "30", audio: src, display, displayIntervalMs: R });
    fresh.play(0, 1000);
    const unprobed = fresh.tick(1010);
    expect(unprobed.state).toBe("playing");
    expect(unprobed.holdUntilMs).toBeUndefined();
  });

  it("the_hold_is_skipped_when_the_probe_puts_it_outside_the_first_refresh", () => {
    // Under load or on the first probes the median can be far off: a hold a refresh or more after
    // rAF (or before it) is not the first vsync after rAF, and would cost the next rAF its frame.
    const R = 1000 / 60;
    const at = (presentedAfterMs: number, canvasLagRefreshes = 1) => {
      const { clock, src } = fakeAudio({ startMs: 1000 });
      const s = new Scheduler({ fps: "30", audio: src, display: { ...BARE, offsetMs: -0.54, canvasLagRefreshes }, displayIntervalMs: R });
      s.presented(s.tick(990).probe!, 990 + presentedAfterMs);
      s.play(0, 1000);
      clock.now = 1010;
      const t = s.tick(1010);
      expect(t.state).toBe("playing");
      return t.holdUntilMs === undefined ? undefined : t.holdUntilMs - 1010;
    };
    expect(at(23)).toBeCloseTo(23 + 0.54 - R + HOLD_MARGIN_MS, 9);
    // 60 ms: the hold would land 44.9 ms after rAF, past the next one.
    expect(at(60)).toBeUndefined();
    expect(at(R - 0.54 - HOLD_MARGIN_MS - 0.1)).toBeUndefined(); // before rAF
    expect(at(R - 0.54 + R - HOLD_MARGIN_MS - 0.01)).toBeLessThan(R);
    // Only a lag of one refresh is measured (macOS); the hold is defined for it alone.
    expect(at(23, 2)).toBeUndefined();
  });

  it("the_hold_cap_excludes_both_ends_of_the_first_refresh", () => {
    // On a 16 ms refresh and no platform offset the hold lands median − 16 + 1 ms after rAF.
    const after = (median: number) => {
      const { clock, src } = fakeAudio({ startMs: 1000 });
      const s = new Scheduler({ fps: "30", audio: src, display: { ...BARE, canvasLagRefreshes: 1 }, displayIntervalMs: 16 });
      s.presented(s.tick(990).probe!, 990 + median);
      s.play(0, 1000);
      clock.now = 1010;
      const h = s.tick(1010).holdUntilMs;
      return h === undefined ? undefined : h - 1010;
    };
    expect(after(15)).toBeUndefined(); // exactly at rAF
    expect(after(15.5)).toBe(0.5);
    expect(after(30.5)).toBe(15.5);
    expect(after(31)).toBeUndefined(); // exactly a refresh after rAF: the next rAF's
  });

  it("no_hold_on_a_waiting_or_stalled_tick", () => {
    const display: DisplayConstant = { ...BARE, offsetMs: -0.54, canvasLagRefreshes: 1 };
    const { clock, src } = fakeAudio({ startMs: 1000 });
    const s = new Scheduler({ fps: "30", audio: src, display, displayIntervalMs: 1000 / 60 });
    s.presented(s.tick(990).probe!, 990 + 23);
    // Waiting: playing, the audio not started yet.
    s.play(5, 1000);
    clock.now = 1010;
    const waiting = s.tick(1010);
    expect(waiting.state).toBe("waiting");
    expect(waiting.holdUntilMs).toBeUndefined();
    s.play(0, 1000);
    clock.now = 1020;
    expect(s.tick(1020).holdUntilMs).toBeDefined();
    s.setAudioStalled(true, 1025);
    clock.now = 1030;
    const stalled = s.tick(1030);
    expect(stalled.state).toBe("stalled");
    expect(stalled.holdUntilMs).toBeUndefined();
  });

  it("nearest_frame_half_display_interval", () => {
    const hz144 = 1000 / 144;
    expect(hz144 / 2).toBeCloseTo(3.47, 2);
    // 30 fps: frame 1 starts at 33.333 ms. Within 3.47 ms of it, it is the nearest frame; outside, frame 0 still shows.
    expect(nearestFrame(0.0299, "30", hz144)).toBe(1); // 3.43 ms before frame 1
    expect(nearestFrame(0.0298, "30", hz144)).toBe(0); // 3.53 ms before: not half the content frame (16.7 ms)
    expect(nearestFrame(0.02, "30", hz144)).toBe(0);
    expect(nearestFrame(0.0335, "30", hz144)).toBe(1);
    expect(nearestFrame(0.0667, "30", hz144)).toBe(2);
    // NTSC rate: frame 1 of 30000/1001 starts at 33.3667 ms.
    expect(nearestFrame(0.0298, "30000/1001", hz144)).toBe(0); // 3.57 ms before 33.3667 ms
    expect(nearestFrame(0.0300, "30000/1001", hz144)).toBe(1);

    // The scheduler uses the display interval, and its tick names the frame's exact time.
    const { clock, src } = fakeAudio({ startMs: 1000 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: hz144 });
    s.play(0, 1000);
    clock.now = 1029.9;
    const a = s.tick(1029.9);
    expect(a.windowMs).toBeCloseTo(hz144 / 2, 9);
    expect(a.frame).toBe(1);
    expect(a.time).toBe("1/30");
    clock.now = 1029.8;
    s.seek("0", 1029.8);
    s.play(0, 1029.8);
    expect(s.tick(1029.8).frame).toBe(0);
  });

  it("cadence_follows_measured_raf", () => {
    const { clock, src } = fakeAudio({ startMs: 0 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 1000 / 60 });
    s.play(0, 0);
    expect(s.tick(0).cadenceMs).toBeCloseTo(1000 / 60, 9); // nothing measured yet: the injected interval
    const interval = 1000 / 53; // the compositor fell to 53 Hz under contention
    let last = s.tick(0);
    for (let i = 1; i <= 40; i++) {
      clock.now = i * interval;
      last = s.tick(i * interval);
    }
    // Pacing follows the measured 53 Hz; the nearest-frame window stays half the 60 Hz *display*
    // interval (8.33 ms, §27.2), not half the cadence (9.43 ms).
    expect(last.cadenceMs).toBeCloseTo(interval, 6);
    expect(s.report().cadenceMs).toBeCloseTo(interval, 6);
    expect(last.windowMs).toBeCloseTo(1000 / 120, 6);
    expect(last.frame).toBe(nearestFrame(last.seconds, "30", 1000 / 60));
    // A target 9 ms before frame 1 is inside half the cadence but outside half the display interval.
    const a2 = fakeAudio({ startMs: 1000 }); // audio starts after the cadence is measured
    const s2 = new Scheduler({ fps: "30", audio: a2.src, display: BARE, displayIntervalMs: 1000 / 60 });
    s2.play(0, 0);
    for (let i = 0; i < 20; i++) {
      a2.clock.now = i * interval;
      s2.tick(i * interval);
    }
    expect(s2.report().cadenceMs).toBeCloseTo(interval, 6);
    a2.clock.now = 1000 + 1000 / 30 - 9;
    expect(s2.tick(a2.clock.now).frame).toBe(0);
    a2.clock.now = 1000 + 1000 / 30 - 8;
    expect(s2.tick(a2.clock.now).frame).toBe(1);
    // A missed rAF (two intervals) counts as late and does not move the median.
    clock.now += 2 * interval;
    const late = s.tick(clock.now);
    expect(late.cadenceMs).toBeCloseTo(interval, 6);
    expect(s.report().lateFrames).toBe(1);
    // A hidden tab's long gap resets nothing it should not: the cadence holds.
    clock.now += 5000;
    expect(s.tick(clock.now).cadenceMs).toBeCloseTo(interval, 6);
  });

  it("pause_seek_resume_keeps_sync", () => {
    const { clock, src } = fakeAudio({ startMs: 1000, startCtx: 2 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 1000 / 60 });
    expect(s.tick(1000)).toMatchObject({ state: "paused", frame: 0, time: "0" });
    s.play(2, 1000); // position 0 is heard at context time 2, i.e. perf 1000
    for (let t = 1000; t <= 1500; t += 1000 / 60) {
      clock.now = t;
      const k = s.tick(t);
      expect(k.state).toBe("playing");
      expect(k.seconds).toBeCloseTo((t - 1000) / 1000, 9);
    }
    // Pause: the frame heard now (the one shown) becomes the exact position.
    clock.now = 1510;
    const shown = s.tick(1510);
    s.pause(1510);
    expect(s.position()).toBe(shown.time);
    clock.now = 1800; // the audio context keeps running while paused
    expect(s.tick(1800)).toMatchObject({ state: "paused", frame: shown.frame, time: shown.time });
    // Seek while paused: exact, on the frame grid of the seek time.
    s.seek("101/10", 1805); // 10.1 s → frame 303
    expect(s.position()).toBe("101/10");
    expect(s.tick(1810)).toMatchObject({ state: "paused", frame: 303, time: "101/10" });
    // Resume: the audio side starts position 10.1 s at context time 3 (perf 2000); before that, video waits.
    s.play(3, 1805);
    clock.now = 1990;
    expect(s.tick(1990)).toMatchObject({ state: "waiting", frame: 303 });
    for (let t = 2000; t <= 2500; t += 1000 / 60) {
      clock.now = t;
      const k = s.tick(t);
      expect(k.state).toBe("playing");
      expect(k.seconds).toBeCloseTo(10.1 + (t - 2000) / 1000, 9);
      expect(k.frame).toBe(nearestFrame(k.seconds, "30", k.windowMs * 2));
    }
    // A seek while playing waits for the audio side's new start; the stale audio anchor is not reused.
    s.seek("20", 2505);
    expect(s.tick(2510)).toMatchObject({ state: "waiting", frame: 600, time: "20" });
    s.play(3.6, 2510); // perf 2600
    clock.now = 2700;
    expect(s.tick(2700).seconds).toBeCloseTo(20.1, 9);
  });

  it("pause then resume with no seek keeps sync", () => {
    const { clock, src } = fakeAudio({ startMs: 1000 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 1000 / 60 });
    s.play(0, 1000);
    for (let t = 1000; t <= 1400; t += 1000 / 60) {
      clock.now = t;
      s.tick(t);
    }
    clock.now = 1405;
    s.pause(1405); // heard: 0.405 s → frame 12 (12/30 = 0.4 s)
    expect(s.position()).toBe("2/5");
    clock.now = 3000;
    expect(s.tick(3000)).toMatchObject({ state: "paused", frame: 12, time: "2/5" });
    // The audio side resumes position 0.4 s at context time 2.5 (perf 3500).
    s.play(2.5, 3000);
    for (let t = 3500; t <= 3800; t += 1000 / 60) {
      clock.now = t;
      const k = s.tick(t);
      expect(k.state).toBe("playing");
      expect(k.seconds).toBeCloseTo(0.4 + (t - 3500) / 1000, 9);
    }
  });

  it("play after pause probes again on the first rAF", () => {
    const { clock, src } = fakeAudio({ startMs: 1000 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 1000 / 60 });
    s.play(0, 1000);
    const probes: (number | null)[] = [];
    for (let i = 0; i < 7; i++) {
      clock.now = 1000 + i * 16;
      probes.push(s.tick(clock.now).probe);
    }
    expect(probes.filter((p) => p !== null)).toHaveLength(1); // the first rAF only; 7 is not a multiple of 30
    clock.now = 1200;
    s.pause(1200);
    s.play(0.5, 1300);
    clock.now = 1316;
    expect(s.tick(1316).probe).not.toBeNull();
  });

  it("pause after a stale tick takes the audio position", () => {
    const { clock, src } = fakeAudio({ startMs: 1000 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 1000 / 60 });
    s.play(0, 1000);
    clock.now = 1100;
    expect(s.tick(1100).frame).toBe(3);
    // A hidden tab: no rAF for 5 s while audio plays on; the user pauses before the next rAF.
    clock.now = 6100;
    s.pause(6100);
    expect(s.position()).toBe("51/10"); // 5.1 s heard, frame 153 — not 0.1 s, the stale tick
    expect(s.tick(6110)).toMatchObject({ state: "paused", frame: 153 });
  });

  it("seek and pause end a stall", () => {
    const { clock, src } = fakeAudio({ startMs: 0 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 10 });
    s.play(0, 0);
    clock.now = 100;
    s.tick(100);
    s.setAudioStalled(true, 100);
    s.seek("5", 300);
    expect(s.report()).toMatchObject({ stalls: 1, stalledMs: 200 });
    s.play(1, 300);
    clock.now = 1100;
    expect(s.tick(1100)).toMatchObject({ state: "playing", frame: 153 }); // 5 s + 0.1 s heard
    s.setAudioStalled(true, 1100);
    s.pause(1150);
    expect(s.report()).toMatchObject({ stalls: 2, stalledMs: 250 });
    expect(s.tick(1200).state).toBe("paused");
  });

  it("an audio stall holds video and is counted", () => {
    const { clock, src } = fakeAudio({ startMs: 0 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 10 });
    s.play(0, 0);
    clock.now = 100;
    const before = s.tick(100);
    s.setAudioStalled(true, 150);
    clock.now = 200;
    expect(s.tick(200)).toMatchObject({ state: "stalled", frame: before.frame });
    clock.now = 350;
    expect(s.tick(350)).toMatchObject({ state: "stalled", frame: before.frame });
    s.setAudioStalled(false, 400);
    clock.now = 400;
    const after = s.tick(400);
    expect(after.state).toBe("playing");
    expect(after.seconds).toBeCloseTo(0.4, 9); // audio drives video: it catches up to what is heard
    expect(s.report()).toMatchObject({ stalls: 1, stalledMs: 250 });
  });
});
