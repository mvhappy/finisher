// 6F Task 22: latency and budget instrumentation (Decisions 15, 26; spec §14's preview rows). CI
// measures what it can and records every row as JSON test output (`budgets.ts` `record`): drops
// at the headless rAF, scrub latency, the worklet's quantum cost, and the composite GPU time,
// which has nothing to measure here (frames come from the `serverFrames` provider); §14's scene
// and its composite GPU time play through the compositor in `scene.spec.ts` (#860). Each row's CI bound is loose and always gates; the §14 bound
// gates only on hosts that set `FIN_STRICT_TIMING=1`.
//
// The project is the generated flash/beep timeline (`flash-beep.ts`): white frames and 1 kHz
// beeps at exact rational times, played by the shipped player (`mount`) over the wire client.
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import type {} from "../harness.ts";
import { type FlashBeepProject, flashBeepProject, judge, quantile, rafDrops, record, round, type Row, strictTiming } from "../budgets.ts";
import { expect, type RunningHarness, test } from "../fixtures.ts";
import { rationalSeconds } from "../flash-beep.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const PLAY_SECONDS = 10;

const projects = new Map<string, Promise<FlashBeepProject>>();
/** The flash/beep project, made once per server. */
function project(h: RunningHarness): Promise<FlashBeepProject> {
  let p = projects.get(h.origin);
  if (p === undefined) projects.set(h.origin, (p = flashBeepProject(h)));
  return p;
}

async function open(page: Page, h: RunningHarness, p: FlashBeepProject) {
  await page.exposeFunction("__finTicket", () => h.ticket());
  return page.evaluate((o) => window.__harness.budgets.mount(o), { ws: `${h.origin.replace(/^http/, "ws")}/rpc`, projectId: p.projectId, timeline: p.timeline, width: 320, height: 180 });
}

test.describe("budgets", () => {
  test.beforeEach(() => test.setTimeout(600_000));

  test("drops_recorded_and_within_ci_bound", async ({ opened, harness }, info) => {
    const p = await project(harness);
    const page = opened.page;
    const mounted = await open(page, harness, p);
    expect(mounted.mode).toBe("engine");
    const r = await page.evaluate((s) => window.__harness.budgets.play(s), PLAY_SECONDS);
    await page.evaluate(() => window.__harness.budgets.close());
    const raf = rafDrops(r.rafs);
    const shown = r.frames.filter((f) => f.stale !== true).length;
    const contentFrames = Math.round(PLAY_SECONDS * rationalSeconds(p.tl.fps));
    const rows: Row[] = [
      // §14 playback drops (D31 minimum ≤ 0.5 %, reference ≤ 0.1 %) are frames the page's loop
      // missed: rAF deltas past 1.5× the measured cadence, while playing.
      { name: "rafDropFraction", unit: "", value: round(raf.fraction, 4), ci: 0.25, strict: 0.005, reference: 0.001 },
      { name: "rafMissed", unit: "frames", value: raf.missed },
      { name: "rafMedianMs", unit: "ms", value: round(raf.medianMs) },
      { name: "schedulerLateFrames", unit: "frames", value: r.report.scheduler?.lateFrames ?? null },
      { name: "framesLate", unit: "frames", value: r.report.frames.late },
      // Server frames ask every frame ahead since 6F Task 24 but skip what a slow server has not
      // answered: content frames are recorded, not gated, until the compositor provider draws them.
      { name: "contentFramesShownFraction", unit: "", value: round(shown / contentFrames, 3), ...(r.report.provider === "serverFrames" ? { note: "provider serverFrames: frames the server has not answered in time are skipped" } : {}) },
      compositeGpuRow(r.report.provider),
    ];
    const v = record(info, "drops", rows, { provider: r.report.provider, audioPath: r.report.audioPath, frames: r.report.frames, scheduler: r.report.scheduler, rafs: raf.rafs, played: r.played });
    // The player played: the audio clock ran the frames for the whole window.
    expect(r.played).toBeGreaterThan(PLAY_SECONDS * 0.8);
    expect(raf.rafs).toBeGreaterThan(PLAY_SECONDS * 10);
    expect(v.failures).toEqual([]);
  });

  test("scrub_latency_p95_recorded", async ({ opened, harness }, info) => {
    // A project of its own: no frame of it is in the server's cache yet (a scrub to a new frame).
    const p = await flashBeepProject(harness);
    const page = opened.page;
    await open(page, harness, p);
    // 41 frame starts spread over the timeline (a frame start gets a frame event of its own; a
    // time between two has none), as canonical rationals, which is how the player names them.
    // The first seek is cold (the server's first frame job): a row of its own; p95 over the rest.
    const times = Array.from({ length: 41 }, (_, j) => frameStart(8 * j + 7, 30));
    const r = await page.evaluate((t) => window.__harness.budgets.scrub(t), times);
    await page.evaluate(() => window.__harness.budgets.close());
    const warm = r.ms.slice(1);
    const rows: Row[] = [
      { name: "scrubColdFirstMs", unit: "ms", value: round(r.ms[0]!) },
      { name: "scrubP50Ms", unit: "ms", value: round(quantile(warm, 0.5)) },
      // §14 "Scrub to a new frame": ≤ 120 ms p95 on the D31 minimum (`540`); ≤ 50 ms local `1080` on the reference machines.
      { name: "scrubP95Ms", unit: "ms", value: round(quantile(warm, 0.95)), ci: 3000, strict: 120, reference: 50 },
      { name: "scrubMaxMs", unit: "ms", value: round(Math.max(...warm)) },
      { name: "scrubSeeks", unit: "seeks", value: warm.length },
    ];
    const v = record(info, "scrub", rows, { provider: r.report.provider, times, ms: r.ms.map((x) => round(x)) });
    // Every seek drew its own frame.
    expect(r.shown).toEqual(times);
    expect(v.failures).toEqual([]);
  });

  test("quantum_cost_recorded", async ({ opened }, info) => {
    const chain = readFileSync(join(repo, "crates/fin-audio/tests/a0/plans/05-chain.json"), "utf8");
    const r = await opened.page.evaluate((c) => window.__harness.budgets.quantum(c), chain);
    const worst = r.rows.find((x) => x.stretched === 8)!;
    const rows: Row[] = [
      ...r.rows.map((x): Row => ({ name: `quantumP99Us.stretched${x.stretched}`, unit: "µs", value: round(x.p99Us, 1) })),
      // §14 "AudioWorklet render quantum (128 frames, 8 items with effects)": ≤ 1.5 ms on the D31
      // minimum, ≤ 0.5 ms on the reference machines (also the mix-ahead switch, Decision 14).
      { name: "quantumP99Us", unit: "µs", value: round(worst.p99Us, 1), ci: 20_000, strict: 1500, reference: 500 },
      { name: "quantumMaxUs", unit: "µs", value: round(worst.maxUs, 1) },
    ];
    const v = record(info, "quantum", rows, { where: r.where, quanta: r.rows });
    // The scene's whole 4 s (`05-chain` runs 0–4 s): every quantum mixes.
    expect(r.rows.map((x) => x.quanta)).toEqual([1500, 1500]);
    expect(v.failures).toEqual([]);
  });

  test("strict_timing_gates_on_hosts_only", () => {
    // Only `FIN_STRICT_TIMING=1` turns the §14 bounds on.
    expect(strictTiming({})).toBe(false);
    expect(strictTiming({ FIN_STRICT_TIMING: "0" })).toBe(false);
    expect(strictTiming({ FIN_STRICT_TIMING: "1" })).toBe(true);
    // A value past §14 but inside the CI bound: recorded on CI, a failure on a host.
    const slow: Row = { name: "scrubP95Ms", unit: "ms", value: 400, ci: 3000, strict: 120 };
    expect(judge([slow], false).failures).toEqual([]);
    expect(judge([slow], false).rows[0]).toMatchObject({ ciPass: true, strictPass: false });
    expect(judge([slow], true).failures).toEqual(["scrubP95Ms: 400 ms > §14 bound 120 ms (FIN_STRICT_TIMING=1)"]);
    // Past the CI bound fails everywhere.
    expect(judge([{ ...slow, value: 4000 }], false).failures).toHaveLength(1);
    expect(judge([{ ...slow, value: 4000 }], true).failures).toHaveLength(2);
    // Nothing to measure: recorded with why, never a failure.
    const gpu = compositeGpuRow("serverFrames");
    expect(gpu).toMatchObject({ value: null, note: "not available (provider serverFrames)" });
    expect(judge([gpu], true).failures).toEqual([]);
    expect(judge([gpu], true).rows[0]).toMatchObject({ ciPass: null, strictPass: null, strictStatus: "not measured" });
    expect(judge([slow], true).rows[0]).toMatchObject({ strictStatus: "fail" });
    expect(judge([{ name: "rafMissed", unit: "frames", value: 3 }], true).rows[0]).toMatchObject({ strictStatus: "no bound" });
  });
});

/**
 * §14 "Preview composite (GPU time per frame)": timed on the compositor provider in
 * `scene.spec.ts` (#860). These rows' frames come from the server: nothing to time in the page.
 */
function compositeGpuRow(provider: string): Row {
  return { name: "compositeGpuP95Ms", unit: "ms", value: null, strict: 12, reference: 4, note: `not available (provider ${provider})` };
}

/** Frame `k`'s start at `fps`, a reduced Rational. */
function frameStart(k: number, fps: number): string {
  const gcd = (a: number, b: number): number => (b === 0 ? a : gcd(b, a % b));
  const g = gcd(k, fps);
  return fps / g === 1 ? `${k / g}` : `${k / g}/${fps / g}`;
}
