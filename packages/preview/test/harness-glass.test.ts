import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { analyseGlass, type AudioBuf, clockMapping, lightOnsets, parseCapture, soundOnsets, type VideoSample } from "../harness/glass.ts";
import { analyseRunDir, type PageRecord } from "../harness/glass-run.ts";
import { beepPlane, flashBeep } from "../harness/flash-beep.ts";

const MS = 1e6; // ns per ms

/** Frames at 60 Hz from `t0Ns` whose `canvas` region is white on the listed frame indices. */
function frames(t0Ns: number, n: number, white: ReadonlySet<number>, displayLagNs = 0): VideoSample[] {
  return Array.from({ length: n }, (_, i) => ({ ptsNs: t0Ns + (i * 1000 * MS) / 60, displayNs: t0Ns + (i * 1000 * MS) / 60 + displayLagNs, luma: { canvas: white.has(i) ? 235 : 16 } }));
}

describe("the glass capture's light onsets", () => {
  it("light_onset_is_the_first_bright_frame_of_each_run_of_bright_frames", () => {
    const v = frames(1000 * MS, 20, new Set([3, 4, 5, 12, 13]));
    expect(lightOnsets(v, "canvas", "pts")).toEqual([v[3]!.ptsNs / MS, v[12]!.ptsNs / MS]);
  });

  it("light_onset_can_use_the_window_servers_display_time", () => {
    const v = frames(0, 10, new Set([2]), 4 * MS);
    expect(lightOnsets(v, "canvas", "display")).toEqual([v[2]!.displayNs! / MS]);
  });

  it("a_frame_with_no_luma_for_the_region_counts_as_dark", () => {
    const v: VideoSample[] = [
      { ptsNs: 0, luma: { canvas: 200 } },
      { ptsNs: 1 * MS, luma: { canvas: null } },
      { ptsNs: 2 * MS, luma: { canvas: 200 } },
      { ptsNs: 3 * MS, luma: {} },
    ];
    expect(lightOnsets(v, "canvas", "pts")).toEqual([0, 2]);
  });
});

describe("the glass capture's sound onsets", () => {
  it("sound_onset_is_the_buffers_host_time_plus_the_onset_index_at_its_rate", () => {
    const tl = flashBeep({ end: "3" }); // beeps at 0.5, 1.5, 2.5 s
    const x = beepPlane(tl);
    // 1024-frame buffers whose host times start at 7 s, with a 0.3 ms step after the 40th (a resync).
    const audio: AudioBuf[] = [];
    for (let off = 0, k = 0; off < x.length; off += 1024, k++) audio.push({ ptsNs: 7000 * MS + (off / 48_000) * 1e9 + (k >= 40 ? 0.3 * MS : 0), offset: off, frames: Math.min(1024, x.length - off), rate: 48_000 });
    const got = soundOnsets(audio, x);
    expect(got).toHaveLength(3);
    expect(got[0]).toBeCloseTo(7500, 6);
    expect(got[1]).toBeCloseTo(8500.3, 6); // past buffer 40 (sample 40 960 < 72 000)
    expect(got[2]).toBeCloseTo(9500.3, 6);
  });

  it("no_sound_no_onsets", () => {
    expect(soundOnsets([{ ptsNs: 0, offset: 0, frames: 4, rate: 48_000 }], new Float32Array(4))).toEqual([]);
  });
});

describe("parsing a capture", () => {
  it("parse_capture_reads_the_ndjson_lines_and_the_float32_samples", () => {
    const lines = [
      { type: "start", hostNs: 1, refreshHz: 60, window: { title: "t" } },
      { type: "video", ptsNs: 10, displayNs: 11, arrivalNs: 12, luma: { canvas: 20 } },
      { type: "audio", ptsNs: 20, arrivalNs: 21, offset: 0, frames: 2, rate: 48_000 },
      { type: "warning", hostNs: 30, coveredBy: [{ owner: "x" }] },
      { type: "stop", hostNs: 40, reason: "SIGINT" },
    ];
    const pcm = new Uint8Array(new Float32Array([0.25, -0.5]).buffer);
    const c = parseCapture(lines.map((l) => JSON.stringify(l)).join("\n") + "\n", pcm);
    expect(c.start?.refreshHz).toBe(60);
    expect(c.video).toEqual([{ ptsNs: 10, displayNs: 11, luma: { canvas: 20 } }]);
    expect(c.audio).toEqual([{ ptsNs: 20, offset: 0, frames: 2, rate: 48_000 }]);
    expect([...c.samples]).toEqual([0.25, -0.5]);
    expect(c.warnings).toHaveLength(1);
    expect(c.errors).toEqual([]);
    expect(c.stop?.reason).toBe("SIGINT");
  });
});

/** Two runs of five events a second apart; each sound is `offsets[k]` ms after its light. */
function twoRuns(offsets: readonly number[]) {
  const light: number[] = [];
  const sound: number[] = [];
  const runs = [
    { fromMs: 0, toMs: 5000 },
    { fromMs: 10_000, toMs: 15_000 },
  ];
  offsets.forEach((o, k) => {
    const t = runs[k < 5 ? 0 : 1]!.fromMs + 500 + (k % 5) * 1000;
    light.push(t);
    sound.push(t + o);
  });
  return { light, sound, runs };
}

describe("analysing a glass capture", () => {
  it("offsets_are_sound_minus_light_and_the_first_two_events_of_each_run_are_left_out", () => {
    const { light, sound, runs } = twoRuns([50, 40, 1, 2, 3, 60, 70, 4, 5, 6]);
    const a = analyseGlass({ light, sound, runs, constantMs: 1.75 });
    expect(a.events.map((e) => e.offsetMs)).toEqual([1, 2, 3, 4, 5, 6]);
    expect(a.events.map((e) => [e.run, e.index])).toEqual([[0, 2], [0, 3], [0, 4], [1, 2], [1, 3], [1, 4]]);
    expect(a.skipped).toBe(4);
    expect(a.uncompensated.all.n).toBe(6);
    expect(a.uncompensated.all.p50).toBe(3);
    expect(a.uncompensated.all.absP95).toBe(6);
  });

  it("a_negative_offset_is_audio_early", () => {
    const { light, sound, runs } = twoRuns([0, 0, -8, -8, -8, 0, 0, -8, -8, -8]);
    const a = analyseGlass({ light, sound, runs, constantMs: 0 });
    expect(a.uncompensated.all.p50).toBe(-8);
    expect(a.uncompensated.all.absP95).toBe(8);
  });

  it("halves_alternate_and_the_compensation_is_chosen_on_the_fit_half_only", () => {
    // Fit half (kept events 0, 2, 4): 10, 12, 14 → median 12; held half (1, 3, 5): 11, 13, 30.
    const { light, sound, runs } = twoRuns([0, 0, 10, 11, 12, 0, 0, 13, 14, 30]);
    const a = analyseGlass({ light, sound, runs, constantMs: 1.75 });
    expect(a.events.map((e) => e.half)).toEqual(["fit", "held", "fit", "held", "fit", "held"]);
    expect(a.compensated.shiftMs).toBe(12);
    // The constant that would have centred the fit half: offset falls by (ĉ − c₀).
    expect(a.compensated.displayConstantMs).toBeCloseTo(13.75, 9);
    expect(a.compensated.held.n).toBe(3);
    expect(a.compensated.held.p50).toBe(1);
    expect(a.compensated.held.absP95).toBe(18);
    expect(a.uncompensated.held.absP95).toBe(30);
  });

  it("each_light_pairs_with_the_nearest_unused_sound_inside_the_window", () => {
    const runs = [{ fromMs: 0, toMs: 10_000 }];
    const light = [500, 1500, 2500, 3500, 4500];
    // No beep near 3500; an extra stray onset at 4100 is farther from 4500 than 4510 is.
    const sound = [505, 1505, 2505, 4100, 4510];
    const a = analyseGlass({ light, sound, runs, constantMs: 0, skipPerRun: 0 });
    expect(a.events.map((e) => e.offsetMs)).toEqual([5, 5, 5, 10]);
    expect(a.unpaired.light).toBe(1);
    expect(a.unpaired.sound).toBe(1);
  });

  it("events_outside_every_run_window_are_ignored", () => {
    const a = analyseGlass({ light: [100, 20_000], sound: [101, 20_001], runs: [{ fromMs: 0, toMs: 1000 }], constantMs: 0, skipPerRun: 0 });
    expect(a.events).toHaveLength(1);
  });

  it("the_display_constant_is_presentation_time_minus_the_markers_glass_time_on_the_fit_half", () => {
    const { light, sound, runs } = twoRuns([0, 0, 20, 20, 20, 0, 0, 20, 20, 20]);
    // Markers: presentationTime 2, 3, 2, 3, 100 (one has no glass onset within the window) ms after glass.
    const markGlass = [100, 600, 1100, 1600, 2100];
    const marks = markGlass.map((g, i) => ({ presentedMs: g + [2, 3, 2, 3, 100][i]! }));
    const a = analyseGlass({ light, sound, runs, constantMs: 1.75, marks, markLight: markGlass, markWindowMs: 50 });
    expect(a.display).toBeDefined();
    const d = a.display!;
    expect(d.unpaired).toBe(1);
    expect(d.offsetsMs).toEqual([2, 3, 2, 3]);
    expect(d.fit.p50).toBe(2);
    expect(d.constantMs).toBe(2);
    expect(d.held.p50).toBe(3);
    // The run's offsets with that constant in place of 1.75: each falls by 0.25 ms.
    expect(d.compensatedHeld.p50).toBeCloseTo(19.75, 9);
  });

  it("no_events_gives_nan_rows_not_a_throw", () => {
    const a = analyseGlass({ light: [], sound: [], runs: [{ fromMs: 0, toMs: 1 }], constantMs: 0 });
    expect(a.events).toEqual([]);
    expect(Number.isNaN(a.compensated.held.absP95)).toBe(true);
  });
});

describe("the page clock's mapping to host time", () => {
  it("clock_mapping_takes_the_tightest_round_trip", () => {
    const m = clockMapping([
      { beforeMs: 1000, perfMs: 10, afterMs: 1004 },
      { beforeMs: 2000, perfMs: 1010.6, afterMs: 2001 },
      { beforeMs: 3000, perfMs: 2009, afterMs: 3003 },
    ]);
    expect(m.offsetMs).toBeCloseTo(989.9, 9);
    expect(m.uncertaintyMs).toBe(0.5);
  });

  it("clock_mapping_needs_a_sample", () => {
    expect(() => clockMapping([])).toThrow(RangeError);
  });
});

describe("a kept run folder", () => {
  it("analyse_run_dir_maps_the_page_clock_and_records_the_rows", () => {
    const dir = mkdtempSync(join(tmpdir(), "fin-glass-"));
    try {
      const K = 5_000; // host ms − performance ms
      const t0 = 10_000; // host ms of the run's start
      // 60 Hz frames for 8 s: the canvas white for 2 frames at t0 + 0.5 s + k s, the marker for 6
      // frames every 0.5 s from t0 + 0.25 s.
      const lines: string[] = [JSON.stringify({ type: "start", hostNs: t0 * MS, refreshHz: 60 })];
      const canvasOn = new Set<number>();
      const markerOn = new Set<number>();
      for (let k = 0; k < 7; k++) for (let f = 0; f < 2; f++) canvasOn.add(30 + k * 60 + f);
      for (let k = 0; k < 15; k++) for (let f = 0; f < 6; f++) markerOn.add(15 + k * 30 + f);
      for (let i = 0; i < 480; i++) lines.push(JSON.stringify({ type: "video", ptsNs: (t0 + (i * 1000) / 60) * MS, luma: { canvas: canvasOn.has(i) ? 255 : 0, marker: markerOn.has(i) ? 255 : 0 } }));
      // The beeps 10 ms after each flash: one buffer of 8 s from t0 + 10 ms.
      const tl = flashBeep({ end: "8" });
      const x = beepPlane(tl);
      lines.push(JSON.stringify({ type: "audio", ptsNs: (t0 + 10) * MS, offset: 0, frames: x.length, rate: 48_000 }));
      lines.push(JSON.stringify({ type: "stop", hostNs: (t0 + 8000) * MS }));
      writeFileSync(join(dir, "capture.ndjson"), lines.join("\n") + "\n");
      writeFileSync(join(dir, "audio.f32"), new Uint8Array(x.buffer));
      // Each marker presented 3 ms after its glass onset, in page time.
      const marks = Array.from({ length: 15 }, (_, k) => ({ id: k, presentationTime: t0 + ((15 + k * 30) * 1000) / 60 + 3 - K, renderTime: 0 }));
      const page: PageRecord = {
        shell: "chromium",
        userAgent: "test",
        title: "t",
        display: { os: "macos", browser: "chromium", offsetMs: 1.75, measured: true },
        mapping: { before: { offsetMs: K - 0.1, uncertaintyMs: 0.2 }, after: { offsetMs: K + 0.1, uncertaintyMs: 0.3 } },
        runs: [{ fromPerfMs: t0 - K, toPerfMs: t0 + 8000 - K, played: 8, displayDelayMs: 30, probes: 9, lateFrames: 0, inPageBeeps: 8 }],
        marks,
        canvasRegion: "canvas",
        markerRegion: "marker",
      };
      writeFileSync(join(dir, "page.json"), JSON.stringify(page));
      const r = analyseRunDir(dir);
      expect(r.capture.lightOnsets).toBe(7);
      expect(r.capture.soundOnsets).toBe(8);
      expect(r.analysis.events).toHaveLength(5); // 7 paired, the first two left out
      for (const e of r.analysis.events) expect(e.offsetMs).toBeCloseTo(10, 6);
      const row = (n: string) => r.rows.find((x) => x.name === n)!;
      expect(row("avOffsetGlassUncompensatedP95Ms").value).toBe(10);
      expect(row("avOffsetGlassP95Ms").value).toBe(0);
      expect(row("avOffsetGlassP95Ms").strict).toBe(16);
      expect(row("displayConstantMeasuredMs").value).toBe(3);
      expect(row("displayConstantCentredMs").value).toBe(11.75);
      // With 3 ms in place of 1.75 the offsets fall by 1.25 ms.
      expect(row("avOffsetGlassP95MsMeasuredConstant").value).toBe(8.75);
      // Light at mid-panel + response: 8.33 + 5 ms later.
      expect(row("avOffsetGlassPanelModelP50Ms").value).toBeCloseTo(8.75 - 13.33, 2);
      expect(row("clockMappingDriftMs").value).toBe(0.2);
      expect(row("clockMappingUncertaintyMs").value).toBe(0.3);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
