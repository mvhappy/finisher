import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { analyseGlass, type AudioBuf, clockMapping, glassTerms, lightOnsets, parseCapture, runSteps, soundOnsets, type VideoSample } from "../harness/glass.ts";
import { judge } from "../harness/budgets.ts";
import { analyseRunDir, buildKey, clockAgreement, framesSkipped, glassRows, type PageRecord, runFolder, staleBuild } from "../harness/glass-run.ts";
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

  it("with_the_timeline_given_a_missed_first_event_skips_by_place_not_by_count", () => {
    // Events at 0.5 … 4.5 s from the run's start (+40 ms of start latency); the 0.5 s flash was never seen.
    const runs = [{ fromMs: 0, toMs: 6000 }];
    const light = [1540, 2540, 3540, 4540];
    const sound = light.map((t) => t + 5);
    const byCount = analyseGlass({ light, sound, runs, constantMs: 0 });
    expect(byCount.events.map((e) => e.lightMs)).toEqual([3540, 4540]);
    const byPlace = analyseGlass({ light, sound, runs, constantMs: 0, firstMs: 500, periodMs: 1000 });
    expect(byPlace.events.map((e) => [e.index, e.lightMs])).toEqual([[2, 2540], [3, 3540], [4, 4540]]);
    expect(byPlace.skipped).toBe(1);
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

  it("the_terms_set_light_against_due_and_the_composite_and_sound_against_the_heard_time", () => {
    const { light, sound, runs } = twoRuns([0, 0, -10, -12, -14, 0, 0, -10, -12, -14]);
    const a = analyseGlass({ light, sound, runs, constantMs: 0 });
    // Each kept event's first draw was due 3 ms before its light (its light 16.33 ms after the
    // predicted composite); the page heard each beep 12.7 ms after the capture's sound.
    const dues = a.events.map((e) => ({ run: e.run, index: e.index, dueMs: e.lightMs - 3 }));
    const beeps = a.events.map((e) => ({ run: e.run, heardMs: e.soundMs + 12.7 }));
    // A beep of the other run at the same time and one too far away are never paired; of two in
    // the window, the nearer is.
    const stray = [{ run: 1, heardMs: a.events[0]!.soundMs + 1 }, { run: 0, heardMs: a.events[0]!.soundMs - 150 }, { run: 0, heardMs: a.events[1]!.soundMs + 20 }];
    const t = glassTerms(a.events, dues.slice(1), [...stray, ...beeps], { panelMs: 13.33, refreshMs: 1000 / 60 });
    expect(t.lightVsDue).toMatchObject({ n: 5, p50: 3 });
    expect(t.lightVsComposite.n).toBe(5);
    expect(t.lightVsComposite.p50).toBeCloseTo(16.33, 9);
    expect(t.soundVsHeard.n).toBe(6);
    expect(t.soundVsHeard.p50).toBeCloseTo(-12.7, 9);
    expect(t.soundVsHeard.max).toBeCloseTo(-12.7, 9);
    expect(t.canvasEarly).toEqual({ n: 5, share: 0 });
    // Light 13.33 ms before due is on the composite; 30 ms before is a refresh early. Most early
    // is still counted early: the split is against the prediction, not the median.
    const split = glassTerms(a.events, a.events.map((e, k) => ({ run: e.run, index: e.index, dueMs: e.lightMs + (k < 4 ? 30 : 13.33) })), [], { panelMs: 13.33, refreshMs: 1000 / 60 });
    expect(split.canvasEarly).toEqual({ n: 6, share: 4 / 6 });
    // Nothing to set them against: empty terms, not a throw.
    const none = glassTerms(a.events, [], [], { panelMs: 13.33, refreshMs: 1000 / 60 });
    expect(none.lightVsComposite.n).toBe(0);
    expect(none.canvasEarly.n).toBe(0);
    expect(Number.isNaN(none.soundVsHeard.p50)).toBe(true);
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
      for (let i = 0; i < 480; i++) lines.push(JSON.stringify({ type: "video", ptsNs: (t0 + (i * 1000) / 60) * MS, displayNs: (t0 + 2 + (i * 1000) / 60) * MS, luma: { canvas: canvasOn.has(i) ? 255 : 0, marker: markerOn.has(i) ? 255 : 0 } }));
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
        runs: [
          {
            fromPerfMs: t0 - K,
            toPerfMs: t0 + 8000 - K,
            played: 8,
            displayDelayMs: 30,
            probes: 9,
            lateFrames: 0,
            inPageBeeps: 8,
            // Each flash's first frame: a stale stand-in first (left out), then its fresh draw due
            // 3 ms before its light (host t0 + 500 + 1000k).
            flashDraws: tl.events.flatMap((e, k) => [
              { frame: e.frame, shown: null, stale: true, late: false, atMs: 0, dueMs: t0 + 500 + 1000 * k - 40 - K },
              { frame: e.frame, shown: null, stale: false, late: false, atMs: 0, dueMs: t0 + 500 + 1000 * k - 3 - K },
            ]),
            // The page heard each beep 12.7 ms after the capture's sound (host t0 + 510 + 1000k).
            beeps: tl.events.map((e, k) => ({ frame: e.sample, perfMs: t0 + 510 + 1000 * k + 12.7 - K })),
          },
        ],
        marks,
        canvasRegion: "canvas",
        markerRegion: "marker",
        timeline: { firstMs: 500, periodMs: 1000, eventFrames: tl.events.map((e) => e.frame) },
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
      // The terms: light 3 ms after the due time, so 3 + 8.33 + 5 ms after the composite time aimed
      // at; the sound 12.7 ms before the page's heard time.
      expect(row("glassLightVsDueMs").value).toBe(3);
      expect(row("glassLightVsCompositeMs").value).toBeCloseTo(3 + 1000 / 120 + 5, 2);
      // Light after the predicted composite: none early.
      expect(row("glassCanvasEarlyShare").value).toBe(0);
      expect(row("glassSoundVsHeardMs").value).toBe(-12.7);
      expect(r.terms.lightVsDue.n).toBe(5);
      // The window server's display time 2 ms after the timestamp: those offsets are 2 ms less.
      for (const e of r.displayClock.events) expect(e.offsetMs).toBeCloseTo(8, 6);
      // A drift of 0.2 ms inside the mappings' 0.5 ms of uncertainty is no drift.
      expect(row("clockMappingDriftMs").value).toBe(0);
      expect(row("clockMappingUncertaintyMs").value).toBe(0.3);
      expect(row("clockMappingUncertaintyMs").ci).toBe(5);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("the glass rows", () => {
  const page = (before: number, after: number, unc: number): PageRecord => ({
    shell: "chromium",
    userAgent: "",
    title: "",
    display: { os: "macos", browser: "chromium", offsetMs: 1.75, measured: true },
    mapping: { before: { offsetMs: before, uncertaintyMs: unc }, after: { offsetMs: after, uncertaintyMs: unc } },
    runs: [],
    marks: [],
    canvasRegion: "canvas",
    markerRegion: "marker",
  });

  it("nothing_measured_gives_null_rows_and_no_failure", () => {
    const a = analyseGlass({ light: [], sound: [], runs: [], constantMs: 1.75 });
    const rows = glassRows(a, page(0, 0, 0.2), 0);
    const row = (n: string) => rows.find((x) => x.name === n)!;
    for (const n of ["avOffsetGlassP95Ms", "avOffsetGlassP50Ms", "displayConstantMeasuredMs", "avOffsetGlassP95MsMeasuredConstant", "avOffsetGlassPanelModelP95Ms", "glassLightVsCompositeMs", "glassLightVsDueMs", "glassSoundVsHeardMs", "glassCanvasEarlyShare"]) expect(row(n).value, n).toBeNull();
    expect(judge(rows, true).failures).toEqual([]);
  });

  it("skipped_frames_are_the_playing_frames_never_drawn_fresh_between_the_first_and_the_last", () => {
    expect(framesSkipped([])).toEqual({ span: 0, skipped: 0 });
    expect(framesSkipped([3, 4, 5, 6])).toEqual({ span: 4, skipped: 0 });
    // 60 fps: 7 and 9 never drawn; a frame drawn twice counts once.
    expect(framesSkipped([5, 6, 8, 8, 10])).toEqual({ span: 6, skipped: 2 });
    const a = analyseGlass({ light: [], sound: [], runs: [], constantMs: 0 });
    const p = { ...page(0, 0, 0.2), runs: [{ fromPerfMs: 0, toPerfMs: 1, played: 1, displayDelayMs: 0, probes: 0, lateFrames: 0, inPageBeeps: 0, skipped: { span: 6, skipped: 2 } }, { fromPerfMs: 0, toPerfMs: 1, played: 1, displayDelayMs: 0, probes: 0, lateFrames: 0, inPageBeeps: 0, skipped: { span: 4, skipped: 0 } }], timeline: { firstMs: 500, periodMs: 1000, fps: "60" } };
    const row = glassRows(a, p, 0).find((x) => x.name === "glassFramesSkippedFraction")!;
    expect(row.value).toBe(0.2);
    expect(row.note).toBe("2 of 10 frames at 60 fps");
    expect(glassRows(a, page(0, 0, 0.2), 0).find((x) => x.name === "glassFramesSkippedFraction")!.value).toBeNull();
  });

  it("busy_rafs_are_the_players_count_over_every_rAF_of_the_runs", () => {
    const a = analyseGlass({ light: [], sound: [], runs: [], constantMs: 0 });
    const run = (rafs: number, busy: number) => ({ fromPerfMs: 0, toPerfMs: 1, played: 1, displayDelayMs: 0, probes: 0, lateFrames: 0, inPageBeeps: 0, busy: { rafs, busy } });
    const row = glassRows(a, { ...page(0, 0, 0.2), runs: [run(700, 7), run(700, 0)] }, 0).find((x) => x.name === "glassRafsBusyFraction")!;
    expect(row.value).toBe(0.005);
    expect(row.note).toBe("7 of 1400 rAFs");
    expect(glassRows(a, page(0, 0, 0.2), 0).find((x) => x.name === "glassRafsBusyFraction")!.value).toBeNull();
  });

  it("run_steps_are_the_per_run_medians_range_largest_signed_step_and_first_to_last", () => {
    // #810's Chromium session: S − H −12.8 ms in runs 0–2, −7.4 in 3–4, −2.1 in 5.
    const xs = [-12.8, -12.8, -12.8, -7.4, -7.4, -2.1].flatMap((v, run) => [{ run, value: v - 0.1 }, { run, value: v }, { run, value: v + 0.1 }]);
    const r = runSteps([...xs, { run: 9, value: Number.NaN }]);
    expect(r.perRun.map((x) => x.run)).toEqual([0, 1, 2, 3, 4, 5]);
    expect(r.perRun[3]).toEqual({ run: 3, n: 3, p50: -7.4 });
    expect(r.rangeMs).toBeCloseTo(10.7, 9);
    expect(r.maxStepMs).toBeCloseTo(5.4, 9);
    expect(r.firstToLastMs).toBeCloseTo(10.7, 9);
    // A step down is signed; one run has no steps.
    expect(runSteps([{ run: 0, value: 3 }, { run: 1, value: 1 }, { run: 2, value: 1.5 }]).maxStepMs).toBe(-2);
    const one = runSteps([{ run: 0, value: 3 }]);
    expect(one.perRun).toHaveLength(1);
    expect(Number.isNaN(one.maxStepMs) && Number.isNaN(one.rangeMs)).toBe(true);
  });

  it("sound_vs_heard_is_stepped_by_run_and_the_audio_rows_read_each_runs_record", () => {
    const run = (k: number, shMs: number) => ({ fromMs: k * 10_000, toMs: k * 10_000 + 8_000, shMs });
    const runs = [run(0, -12.8), run(1, -12.8), run(2, -7.47)];
    const light: number[] = [];
    const sound: number[] = [];
    const beeps: Array<{ run: number; heardMs: number }> = [];
    runs.forEach((r, k) => {
      for (let i = 0; i < 6; i++) {
        const l = r.fromMs + 500 + i * 1000;
        light.push(l);
        sound.push(l + 10);
        beeps.push({ run: k, heardMs: l + 10 - r.shMs });
      }
    });
    const a = analyseGlass({ light, sound, runs, constantMs: 0 });
    const t = glassTerms(a.events, [], beeps, { panelMs: 13.33, refreshMs: 1000 / 60 });
    expect(t.soundVsHeardSteps.perRun.map((x) => x.n)).toEqual([4, 4, 4]);
    expect(t.soundVsHeardSteps.maxStepMs).toBeCloseTo(5.33, 9);
    const audio = (out: number, off: number) => ({ outputLatencyMs: out, baseLatencyMs: 5.33, timestampOffsetMs: off, pairs: 900 });
    const pr: PageRecord = { ...page(0, 0, 0.2), runs: [audio(12, 1000), audio(12.5, 1000.2), audio(12, 1003)].map((x) => ({ fromPerfMs: 0, toPerfMs: 1, played: 1, displayDelayMs: 0, probes: 0, lateFrames: 0, inPageBeeps: 0, audio: x })) };
    const rows = glassRows(a, pr, 0, undefined, t);
    const row = (n: string) => rows.find((x) => x.name === n)!;
    expect(row("glassSoundVsHeardMaxStepMs").value).toBe(5.33);
    expect(row("glassSoundVsHeardRunRangeMs").value).toBe(5.33);
    expect(row("glassSoundVsHeardRunRangeMs").note).toContain("3 runs");
    expect(row("glassOutputLatencyMs").value).toBe(12);
    expect(row("glassOutputLatencyMs").note).toBe("median of 3 runs, range 0.5 ms; baseLatency 5.33 ms");
    expect(row("glassTimestampOffsetMaxStepMs").value).toBe(2.8);
    // Not gated: a big step is recorded, never a failure.
    expect(judge(rows, true).failures).toEqual([]);
    // Older folders (no per-run audio, no terms) give null rows.
    const old = glassRows(a, page(0, 0, 0.2), 0);
    for (const n of ["glassSoundVsHeardMaxStepMs", "glassSoundVsHeardRunRangeMs", "glassOutputLatencyMs", "glassTimestampOffsetMaxStepMs"]) expect(old.find((x) => x.name === n)!.value, n).toBeNull();
  });

  it("drift_is_what_lies_beyond_both_mappings_uncertainty", () => {
    const a = analyseGlass({ light: [], sound: [], runs: [], constantMs: 0 });
    const drift = (p: PageRecord) => glassRows(a, p, 0).find((x) => x.name === "clockMappingDriftMs")!;
    expect(drift(page(100, 101.5, 0.6)).value).toBe(0.3);
    expect(drift(page(100, 98, 0.5)).value).toBe(1);
    expect(judge([drift(page(100, 103, 0.5))], false).failures).toHaveLength(1);
  });
});

describe("the tool's clock against Node's", () => {
  it("clock_agrees_when_the_tools_reading_lies_between_two_of_nodes", () => {
    expect(clockAgreement(1_000 * MS, 1_030 * MS, 1_060 * MS).ok).toBe(true);
    expect(clockAgreement(1_000 * MS, 999 * MS, 1_060 * MS, 2).ok).toBe(true);
    // CLOCK_MONOTONIC against uptime: off by the time asleep.
    const off = clockAgreement(1_000 * MS, 5_000_000 * MS, 1_060 * MS);
    expect(off.ok).toBe(false);
    expect(off.outsideMs).toBeCloseTo(4_998_940, 3);
  });
});

describe("the glass run's builds", () => {
  const tree = { head: "abc", diff: "", untracked: [] as Array<[string, string]> };

  it("the_build_key_follows_the_commit_the_uncommitted_changes_and_the_untracked_files", () => {
    const k = buildKey(tree);
    expect(buildKey({ ...tree })).toBe(k);
    expect(buildKey({ ...tree, head: "abd" })).not.toBe(k);
    expect(buildKey({ ...tree, diff: "diff --git a/crates/x/src/a.wgsl" })).not.toBe(k);
    const one = buildKey({ ...tree, untracked: [["crates/x/shader.wgsl", "h1"]] });
    expect(one).not.toBe(k);
    expect(buildKey({ ...tree, untracked: [["crates/x/shader.wgsl", "h2"]] })).not.toBe(one);
    // The listing's order does not matter.
    expect(buildKey({ ...tree, untracked: [["b", "2"], ["a", "1"]] })).toBe(buildKey({ ...tree, untracked: [["a", "1"], ["b", "2"]] }));
  });

  it("a_build_is_stale_when_a_file_is_missing_or_its_stamp_is_not_the_trees_key", () => {
    expect(staleBuild({ present: false, stamp: "k", key: "k" })).toBe(true);
    expect(staleBuild({ present: true, stamp: undefined, key: "k" })).toBe(true);
    expect(staleBuild({ present: true, stamp: "old", key: "k" })).toBe(true);
    expect(staleBuild({ present: true, stamp: "k", key: "k" })).toBe(false);
  });
});

describe("the run folder", () => {
  it("each_run_gets_a_folder_of_its_own_under_the_parent", () => {
    const at = new Date("2026-11-29T21:49:26.538Z");
    expect(runFolder({ target: "/t", shell: "chromium", at })).toBe(join("/t", "glass-runs", "2026-11-29T21-49-26-538Z-chromium"));
    // FIN_GLASS_OUT names the parent, not the run: back-to-back runs never overwrite each other.
    expect(runFolder({ parent: "/keep", target: "/t", shell: "electron", at })).toBe(join("/keep", "2026-11-29T21-49-26-538Z-electron"));
    expect(runFolder({ parent: "", target: "/t", shell: "electron", at })).toBe(join("/t", "glass-runs", "2026-11-29T21-49-26-538Z-electron"));
    expect(runFolder({ parent: "/keep", target: "/t", shell: "electron", at: new Date(at.getTime() + 1) })).not.toBe(runFolder({ parent: "/keep", target: "/t", shell: "electron", at }));
  });
});
