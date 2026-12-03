// Spec §14's playback scene through the compositor provider (#860): the budget rows of
// `budgets.spec.ts` for a 1080p proxy with 5 layers (the clip, a second instance of it at half
// opacity and scale, a PNG, a checked SVG, a dotLottie graphic) and measured captions, at 30 fps
// (`scene.ts`; and at 60 fps, the reference column's 60 fps playback row, #810), played by the shipped player offered the compositor only, with composite GPU
// timing on. Rows, in the budget rows' format (`budgets.ts` `record`): the rAF drops (§14
// "Preview playback"), the frames drawn, late and stale, and the composite GPU time per frame
// (§14 "Preview composite": timestamp queries where the adapter offers `timestamp-query`, else
// "not available" with the reason). The CI bounds are loose and always gate; the §14 ones gate
// only under `FIN_STRICT_TIMING=1`. The row also fails if the compositor left any of the scene's
// layers out: a caption, SVG or Lottie skip, or another provider.
//
// Needs (beside the shared harness builds): the release `fin`, fin-node's `test-hooks` build (the
// fixture writers and the generated font), and `make_fixture` (`cargo build --release -p
// fin-codecs --features testing --example make_fixture`). Skips without WebGPU unless
// `FIN_REQUIRE_BROWSER_GPU=1`.
import type {} from "../harness.ts";
import { judge, quantile, rafDrops, record, round, type Row } from "../budgets.ts";
import type { GpuTimeReport } from "../gpu-time.ts";
import { expect, test } from "../fixtures.ts";
import { SCENE_SECONDS, type SceneFps, scene } from "../scene.ts";

/** The 1080p composite: the canvas's pixel size, shown at a quarter of it. */
const OUT = { width: 1920, height: 1080 };

test.describe("budgets", () => {
  test.beforeEach(() => test.setTimeout(900_000));

  for (const fps of [30, 60] as const satisfies readonly SceneFps[]) {
    test(fps === 30 ? "scene_playback_and_composite_gpu_time_recorded" : `scene_playback_at_${fps}fps_and_composite_gpu_time_recorded`, async ({ opened, harness }, info) => {
      const page = opened.page;
      const gpu = await page.evaluate(() => window.__harness.webgpu());
      if (!gpu.available) {
        expect(process.env.FIN_REQUIRE_BROWSER_GPU, `no WebGPU: ${gpu.reason}`).not.toBe("1");
        test.skip(true, `§14's scene plays through the compositor, which needs WebGPU: ${gpu.reason}`);
      }
      const s = await scene(harness, fps);
      await page.exposeFunction("__finTicket", () => harness.ticket());
      const mounted = await page.evaluate((o) => window.__harness.budgets.mount(o), { ws: `${harness.origin.replace(/^http/, "ws")}/rpc`, projectId: s.projectId, timeline: s.timeline, ...OUT, cssWidth: OUT.width / 4, cssHeight: OUT.height / 4, providers: ["compositor" as const], gpuTiming: true });
      expect(mounted.mode).toBe("engine");
      expect(mounted.provider).toBe("compositor");
      const r = await page.evaluate((secs) => window.__harness.budgets.play(secs), SCENE_SECONDS - 1);
      await page.evaluate(() => window.__harness.budgets.close());
      const raf = rafDrops(r.rafs);
      const shown = r.frames.filter((f) => f.stale !== true).length;
      const contentFrames = Math.round(r.played * fps);
      const gpuTime = r.report.gpuTime;
      const rows: Row[] = [
        // §14 "Preview playback, 1080p proxy, 5 layers + captions + 1 Lottie": ≤ 0.5 % drops on the
        // D31 minimum, ≤ 0.1 % on the reference machines (missed rAFs, as `budgets.spec.ts` counts them).
        { name: "rafDropFraction", unit: "", value: round(raf.fraction, 4), ci: 0.25, strict: 0.005, reference: 0.001 },
        { name: "rafMissed", unit: "frames", value: raf.missed },
        { name: "rafMedianMs", unit: "ms", value: round(raf.medianMs) },
        { name: "framesDrawn", unit: "frames", value: r.report.frames.drawn },
        { name: "framesLate", unit: "frames", value: r.report.frames.late },
        { name: "framesStale", unit: "frames", value: r.report.frames.stale },
        { name: "schedulerLateFrames", unit: "frames", value: r.report.scheduler?.lateFrames ?? null },
        { name: "contentFramesShownFraction", unit: "", value: round(shown / Math.max(1, contentFrames), 3) },
        ...compositeGpuRows(gpuTime, gpu.features.includes("timestamp-query"), r.report.frames.drawn),
      ];
      const notices = r.report.notices.map((n) => ({ code: n.code, item: (n.details as { item?: unknown }).item, reason: (n.details as { reason?: unknown }).reason }));
      const v = record(info, fps === 30 ? "scene" : `scene${fps}`, rows, { provider: r.report.provider, lottieDraws: r.report.lottieDraws, adapter: r.report.adapter, timestampQuery: gpu.features.includes("timestamp-query"), gpuTime, audioPath: r.report.audioPath, frames: r.report.frames, scheduler: r.report.scheduler, rafs: raf.rafs, played: r.played, scene: s.items, notices });
      // The compositor drew it all: no layer of the scene was left out.
      const scened = new Set<unknown>([...s.items.clips, s.items.png, s.items.svg, s.items.graphic, ...s.items.captions]);
      // The graphic's first draws wait on its sized check (`TEMPLATE_UNCHECKED {sizeUnchecked}`, by
      // design, as `preview-lib.mjs` accepts it): accepted only with Lottie frames drawn after, and no
      // size refusal past the gate.
      const transient = (n: (typeof notices)[number]) => n.item === s.items.graphic && n.code === "TEMPLATE_UNCHECKED" && n.reason === "sizeUnchecked";
      expect(notices.filter((n) => scened.has(n.item) && !transient(n))).toEqual([]);
      expect(r.report.lottieDraws?.drawn ?? 0).toBeGreaterThan(0);
      expect(r.report.lottieDraws?.sizeRefusedAfterPass).toBe(0);
      expect(r.report.provider).toBe("compositor");
      expect(r.played).toBeGreaterThan((SCENE_SECONDS - 1) * 0.8);
      // Where the adapter offers timestamps, the composite was timed, nearly every frame drawn: only
      // the frames whose readback had not landed when the report was read (at most the 8 slots in
      // flight) and frames drawn while all 8 were in flight may lack a time.
      if (gpu.features.includes("timestamp-query")) {
        expect(gpuTime).toMatchObject({ available: true });
        const timed = gpuTime?.available === true ? gpuTime.frames : 0;
        expect(timed).toBeGreaterThan(0);
        expect(timed).toBeGreaterThanOrEqual(Math.floor(TIMED_FRACTION * r.report.frames.drawn));
      }
      expect(v.failures).toEqual([]);
    });
  }
});

/**
 * The least fraction of the frames drawn that must have a GPU time where timestamps are offered:
 * 10 % slack covers the 8 readbacks in flight when the report is read (3 % of a 270-frame run)
 * and frames drawn while all 8 were in flight on a loaded host; a timer that never lands fails.
 */
const TIMED_FRACTION = 0.9;

/**
 * §14 "Preview composite (GPU time per frame, same scene)": ≤ 12 ms p95 on the D31 minimum, ≤ 4 ms
 * on an iGPU (reference). Where the adapter offers `timestamp-query` (`offered`), no time is a
 * failure (`required`), not "not measured".
 */
export function compositeGpuRows(t: GpuTimeReport | undefined, offered = false, drawn?: number): Row[] {
  if (t === undefined || !t.available || t.frames === 0) {
    const note = `not available (${t === undefined ? "not measured" : t.available ? "no frame timed" : t.reason})`;
    return [{ name: "compositeGpuP95Ms", unit: "ms", value: null, strict: 12, reference: 4, note, ...(offered ? { required: true } : {}) }];
  }
  return [
    { name: "compositeGpuFrames", unit: "frames", value: t.frames },
    ...(drawn === undefined ? [] : [{ name: "compositeGpuTimedFraction", unit: "", value: round(t.frames / Math.max(1, drawn), 3) }]),
    { name: "compositeGpuP50Ms", unit: "ms", value: t.p50Ms ?? null },
    { name: "compositeGpuP95Ms", unit: "ms", value: t.p95Ms ?? null, ci: 250, strict: 12, reference: 4 },
    { name: "compositeGpuMaxMs", unit: "ms", value: t.maxMs ?? null },
  ];
}

test("composite_gpu_rows_say_why_when_not_available", () => {
  expect(compositeGpuRows(undefined)).toMatchObject([{ value: null, note: "not available (not measured)" }]);
  expect(compositeGpuRows({ available: false, reason: "noTimestampQuery" })).toMatchObject([{ value: null, note: "not available (noTimestampQuery)" }]);
  expect(compositeGpuRows({ available: true, frames: 0 })).toMatchObject([{ value: null, note: "not available (no frame timed)" }]);
  // Where timestamps are offered, no time fails, strict or not.
  const none = compositeGpuRows({ available: true, frames: 0 }, true);
  expect(judge(none, false).failures).toEqual(["compositeGpuP95Ms: no value, though this host can measure it (not available (no frame timed))"]);
  expect(judge(none, true).rows[0]).toMatchObject({ strictStatus: "fail" });
  expect(judge(compositeGpuRows({ available: false, reason: "noTimestampQuery" }), true).failures).toEqual([]);
  expect(compositeGpuRows({ available: true, frames: 3, p50Ms: 1, p95Ms: 2, maxMs: 2 }).map((r) => [r.name, r.value])).toEqual([["compositeGpuFrames", 3], ["compositeGpuP50Ms", 1], ["compositeGpuP95Ms", 2], ["compositeGpuMaxMs", 2]]);
  expect(quantile([1, 2, 3], 0.95)).toBe(3);
});
