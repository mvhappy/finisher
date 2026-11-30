// #860: the composite GPU times a provider keeps (`gpu-time.ts`): nearest-rank percentiles over
// every frame timed, bounded, summarised only when asked.
import { describe, expect, it } from "vitest";
import { GpuTimes } from "../src/gpu-time.ts";

describe("gpu times", () => {
  it("summary_is_nearest_rank_over_every_time", () => {
    const t = new GpuTimes();
    expect(t.summary()).toEqual({ available: true, frames: 0 });
    t.add(Float64Array.from([4, 1, 3, 2]));
    t.add([5]);
    expect(t.summary()).toEqual({ available: true, frames: 5, p50Ms: 3, p95Ms: 5, maxMs: 5 });
    // Times are rounded to the microsecond.
    t.add([0.1234567]);
    expect(t.summary()).toMatchObject({ p50Ms: 2 });
    expect(Math.min(...t.values())).toBe(0.123);
  });

  it("keeps_the_last_times_past_its_bound", () => {
    const t = new GpuTimes(3);
    t.add([9, 9, 9, 1, 2, 3]);
    expect(t.summary()).toEqual({ available: true, frames: 3, p50Ms: 2, p95Ms: 3, maxMs: 3 });
  });

  it("not_available_is_its_reason", () => {
    const t = new GpuTimes();
    t.unavailable("noTimestampQuery");
    t.add([1]);
    expect(t.summary()).toEqual({ available: false, reason: "noTimestampQuery" });
    // A device opened again that offers timestamps: measured again.
    t.available();
    t.add([2]);
    expect(t.summary()).toEqual({ available: true, frames: 1, p50Ms: 2, p95Ms: 2, maxMs: 2 });
  });
});
