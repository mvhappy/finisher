// 6F Task 17: Lottie layers through dotlottie-web in the Lottie worker. The shipped worker (its
// module, the main wasm build and dotlottie-web vendored beside it, loaded by relative URLs) draws
// a template generated on the page (`lottie-rows.ts`: a rectangle moving across 200 × 120, its
// fill a colour slot) at three times, with client Lottie forced on for the row (independent of
// the switch, `lottie/client.json`, on since Task 18's T2 measurement). Parity with native thorvg is
// Task 18's (`t2.spec.ts`); this row proves the path: frames drawn, non-empty, exactly the ladder
// size, the slot applied and the frame rule moving the picture.
import type {} from "../harness.ts";
import { expect, test } from "../fixtures.ts";

test.describe("lottie worker", () => {
  test("lottie_worker_renders_frames", async ({ opened }) => {
    const { page } = opened;
    const scale = 1.5;
    const report = await page.evaluate(([s, times]) => window.__harness.lottie.workerFrames(s, times), [scale, ["0", "1/2", "29/30"]] as const);
    // The ladder size of 1.5 over 200 × 120: n = ⌈log 1.5 / log 1.1⌉ = 5, ⌈200 × 1.1⁵⌉ × ⌈120 × 1.1⁵⌉.
    expect(report.raster).toEqual({ width: 323, height: 194 });
    expect(report.frames.map((f) => [f.ok, f.error ?? null])).toEqual(report.frames.map(() => [true, null]));
    for (const f of report.frames) {
      expect([f.width, f.height, f.bytes]).toEqual([323, 194, 323 * 194 * 4]);
      // The 30 × 30 rectangle at 1.61× covers about 48 × 48 px: drawn, and only it.
      expect(f.drawn).toBeGreaterThan(40 * 40);
      expect(f.drawn).toBeLessThan(56 * 56);
      // The colour slot (blue) is what is drawn, opaque.
      expect(f.first).toEqual([0, 0, 255, 255]);
    }
    // The frame rule: 0 s → frame 0, ½ s → 15, 29/30 s → 29; the rectangle moves right.
    expect(report.frames.map((f) => f.frame)).toEqual([0, 15, 29]);
    const [a, b, c] = report.frames.map((f) => f.meanX) as [number, number, number];
    expect(a).toBeLessThan(b);
    expect(b).toBeLessThan(c);
    expect(Math.abs(a - 20 * 1.61051)).toBeLessThan(3);
    expect(Math.abs(c - 180 * 1.61051)).toBeLessThan(3);
  });
});
