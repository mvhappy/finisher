// 6F Task 25: the audio clock on the host (arch §27.2: "the player interpolates the audio clock
// between render callbacks (Windows steps it every 10 ms)"; the unit test is Task 15's
// `audio_clock_interpolated_between_callbacks`). A real AudioContext's `getOutputTimestamp()` is
// read beside the shipped `AudioClock` (`clock-rows.ts`); the row records the raw step, both
// clocks' distance from the line through the step points and the timestamp pairs' own jitter
// (`audio-clock.json`), and gates that the interpolated clock never runs backwards and, where the
// raw clock steps in 5 ms or more, carries no staircase (under half the raw clock's p99).
import type {} from "../harness.ts";
import { expect, test } from "../fixtures.ts";

test.describe("audio clock", () => {
  test("audio_clock_steps_interpolated", async ({ opened, shell }, info) => {
    const r = await opened.page.evaluate(() => window.__harness.clock.steps(5));
    const { points, ...summary } = r;
    await info.attach("audio-clock.json", { body: JSON.stringify({ shell, platform: `${process.platform}-${process.arch}`, ...r }), contentType: "application/json" });
    info.annotations.push({ type: "audio-clock", description: JSON.stringify({ shell, platform: `${process.platform}-${process.arch}`, ...summary }) });
    console.log(`audio clock [${shell}] ${JSON.stringify(summary)} (${points.length} step points attached)`);
    expect(r.steps, "the context's clock advanced").toBeGreaterThan(50);
    expect(r.monotonic, "the interpolated clock never runs backwards").toBe(true);
    expect(Math.abs(r.slope - 1), "the context clock keeps performance time").toBeLessThan(0.01);
    if (r.stepIntervalMs.p50 >= 5) expect(r.interpolatedResidualMs.p99, `no staircase: raw p99 ${r.rawResidualMs.p99} ms`).toBeLessThan(r.rawResidualMs.p99 / 2);
  });
});
