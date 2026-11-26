import { describe, expect, it } from "vitest";
import {
  DISPLAY_CONSTANTS,
  detectDisplayPlatform,
  displayConstantsFor,
  type DisplayConstant,
} from "../src/clock/display-constants.ts";
import { PROBE_EVERY_RAFS, PROBE_WINDOW, PresentationProbe, attachElementTimingProbe } from "../src/clock/presentation-probe.ts";
import { AudioClock, Scheduler, nearestFrame, type AudioClockSource } from "../src/clock/scheduler.ts";

/** A display constant with no correction and no panel term, so a test sees only the rule it checks. */
const BARE: DisplayConstant = { os: "linux", browser: "chromium", offsetMs: 0, measured: true, scanOutFraction: 0, panelResponseMs: 0, panelVerified: true };

/** A fake audio context: audio plays from context time `startCtx` at perf time `startMs`, rate 1. */
function fakeAudio(opts: { startMs: number; startCtx?: number; stepMs?: number; outputLatency?: number; echoQueryTime?: boolean }) {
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
      return { contextTime: truth(at), performanceTime: opts.echoQueryTime ? clock.now : at };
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
    const host = attachElementTimingProbe({ document: doc as never, PerformanceObserver: FakeObserver as never, onPresented: (id, t) => got.push([id, t]) });
    host.insert(7);
    expect(appended).toHaveLength(1);
    expect(appended[0]!.attrs.elementtiming).toBe("fin-probe-7");
    cb!({ getEntries: () => [{ identifier: "fin-probe-7", presentationTime: 123.5, renderTime: 120 }, { identifier: "other", renderTime: 1 }] });
    expect(got).toEqual([[7, 123.5]]);
    expect(appended[0]!.removed).toBe(true);
    host.close();
  });
});

describe("display constants", () => {
  it("display_constants_table", () => {
    const mac = displayConstantsFor({ os: "macos", browser: "chromium" });
    expect(mac).toMatchObject({ offsetMs: 1.75, measured: true, panelResponseMs: 5, panelVerified: false });
    expect(displayConstantsFor({ os: "macos", browser: "electron" }).offsetMs).toBe(1.75);
    const win = displayConstantsFor({ os: "windows", browser: "chromium" });
    expect(win).toMatchObject({ offsetMs: -4.8, measured: true, panelResponseMs: 5 });
    for (const pf of [{ os: "linux", browser: "chromium" }, { os: "linux", browser: "electron" }, { os: "other", browser: "other" }, { os: "macos", browser: "other" }] as const) {
      expect(displayConstantsFor(pf)).toMatchObject({ offsetMs: 0, measured: false, panelResponseMs: 5 });
    }
    expect(DISPLAY_CONSTANTS.every((c) => c.measured)).toBe(true);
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
    const targets = [0, 0.25].map((outputLatency) => {
      const { clock, src } = fakeAudio({ startMs: 1000, outputLatency });
      const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 1000 / 60 });
      s.play(0);
      const out: number[] = [];
      for (let t = 1000; t < 1500; t += 1000 / 60) {
        clock.now = t;
        out.push(s.tick(t).seconds);
      }
      return out;
    });
    expect(targets[1]).toEqual(targets[0]);
    // And the target is the audio heard at display time (here: the rAF itself), not that minus a latency.
    expect(targets[0]![12]).toBeCloseTo((12 * 1000) / 60 / 1000, 9);
  });

  it("display time adds the probe median, the platform correction, scan-out and panel response", () => {
    const { clock, src } = fakeAudio({ startMs: 1000 });
    const display: DisplayConstant = { ...BARE, offsetMs: 1.75, scanOutFraction: 0.5, panelResponseMs: 5 };
    const s = new Scheduler({ fps: "30", audio: src, display, displayIntervalMs: 10 });
    s.play(0);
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
    s.play(0);
    clock.now = 1029.9;
    const a = s.tick(1029.9);
    expect(a.windowMs).toBeCloseTo(hz144 / 2, 9);
    expect(a.frame).toBe(1);
    expect(a.time).toBe("1/30");
    clock.now = 1029.8;
    s.seek("0");
    s.play(0);
    expect(s.tick(1029.8).frame).toBe(0);
  });

  it("cadence_follows_measured_raf", () => {
    const { clock, src } = fakeAudio({ startMs: 0 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 1000 / 60 });
    s.play(0);
    expect(s.tick(0).cadenceMs).toBeCloseTo(1000 / 60, 9); // nothing measured yet: the injected interval
    const interval = 1000 / 53; // the compositor fell to 53 Hz under contention
    let last = s.tick(0);
    for (let i = 1; i <= 40; i++) {
      clock.now = i * interval;
      last = s.tick(i * interval);
    }
    expect(last.cadenceMs).toBeCloseTo(interval, 6);
    expect(last.windowMs).toBeCloseTo(interval / 2, 6);
    expect(s.report().cadenceMs).toBeCloseTo(interval, 6);
    // A frame 3.47 ms before its start is not shown early at 53 Hz… but within 9.43 ms it is.
    expect(nearestFrame(0.0333 - 0.009, "30", last.cadenceMs)).toBe(1);
    expect(nearestFrame(0.0333 - 0.010, "30", last.cadenceMs)).toBe(0);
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
    s.play(2); // position 0 is heard at context time 2, i.e. perf 1000
    for (let t = 1000; t <= 1500; t += 1000 / 60) {
      clock.now = t;
      const k = s.tick(t);
      expect(k.state).toBe("playing");
      expect(k.seconds).toBeCloseTo((t - 1000) / 1000, 9);
    }
    // Pause: the shown frame stays and becomes the exact position.
    clock.now = 1510;
    const shown = s.tick(1510);
    s.pause();
    expect(s.position()).toBe(shown.time);
    clock.now = 1800; // the audio context keeps running while paused
    expect(s.tick(1800)).toMatchObject({ state: "paused", frame: shown.frame, time: shown.time });
    // Seek while paused: exact, on the frame grid of the seek time.
    s.seek("101/10"); // 10.1 s → frame 303
    expect(s.position()).toBe("101/10");
    expect(s.tick(1810)).toMatchObject({ state: "paused", frame: 303, time: "101/10" });
    // Resume: the audio side starts position 10.1 s at context time 3 (perf 2000); before that, video waits.
    s.play(3);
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
    s.seek("20");
    expect(s.tick(2510)).toMatchObject({ state: "waiting", frame: 600, time: "20" });
    s.play(3.6); // perf 2600
    clock.now = 2700;
    expect(s.tick(2700).seconds).toBeCloseTo(20.1, 9);
  });

  it("an audio stall holds video and is counted", () => {
    const { clock, src } = fakeAudio({ startMs: 0 });
    const s = new Scheduler({ fps: "30", audio: src, display: BARE, displayIntervalMs: 10 });
    s.play(0);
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
