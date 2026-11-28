// 6F Task 25: the audio clock on the host (arch §27.2: "the player interpolates the audio clock
// between render callbacks (Windows steps it every 10 ms)"; the unit test is Task 15's
// `audio_clock_interpolated_between_callbacks`). A real AudioContext's `getOutputTimestamp()` is
// read beside the shipped `AudioClock` (`clock-rows.ts`); the row records the raw step and both
// clocks' distance from the line through the step points, and gates that the interpolated clock
// never runs backwards and carries no staircase: within 2 ms of the line at p99 everywhere, and
// under a third of the raw clock's p99 where the raw clock steps in 5 ms or more.
import type {} from "../harness.ts";
import { expect, test } from "../fixtures.ts";

test.describe("audio clock", () => {
  test("audio_clock_steps_interpolated", async ({ opened, shell }, info) => {
    const r = await opened.page.evaluate(() => window.__harness.clock.steps(5));
    info.annotations.push({ type: "audio-clock", description: JSON.stringify({ shell, platform: `${process.platform}-${process.arch}`, ...r }) });
    console.log(`audio clock [${shell}] ${JSON.stringify(r)}`);
    expect(r.steps, "the context's clock advanced").toBeGreaterThan(50);
    expect(r.monotonic, "the interpolated clock never runs backwards").toBe(true);
    expect(Math.abs(r.slope - 1), "the context clock keeps performance time").toBeLessThan(0.01);
    expect(r.interpolatedResidualMs.p99, "interpolated clock within 2 ms of the line (p99)").toBeLessThanOrEqual(2);
    if (r.stepIntervalMs.p50 >= 5) expect(r.interpolatedResidualMs.p99, `no staircase: raw p99 ${r.rawResidualMs.p99} ms`).toBeLessThan(r.rawResidualMs.p99 / 3);
  });
});
