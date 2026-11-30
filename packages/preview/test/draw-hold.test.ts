import { describe, expect, it } from "vitest";
import { DrawHold, WINDOW } from "../src/clock/draw-hold.ts";

describe("DrawHold (spec 6 §30.7)", () => {
  it("with_no_draw_yet_the_whole_hold_is_waited_in_whole_ms_rounded_up", () => {
    const h = new DrawHold();
    expect(h.waitMs(1007.87, 1000)).toBe(8);
    expect(h.waitMs(1000.2, 1000)).toBe(1);
    expect(h.waitMs(999, 1000)).toBe(0);
  });

  it("the_send_moves_ahead_by_the_workers_fastest_draw_of_the_window", () => {
    expect(WINDOW).toBe(32);
    const h = new DrawHold();
    for (const ms of [12, 5, 9]) h.drew(ms);
    // The commit (send + at least 5 ms of the worker's own time) still lands after the hold.
    expect(h.waitMs(1007.87, 1000)).toBe(3);
    // A draw slower than the hold needs none.
    h.drew(4);
    expect(h.waitMs(1003.5, 1000)).toBe(0);
    // A bimodal provider (a cached frame in 1 ms among 10 ms misses): one fast draw in the last
    // 32 keeps the estimate at it, so the fast path is not sent early.
    const b = new DrawHold();
    b.drew(1);
    for (let i = 0; i < WINDOW - 1; i++) b.drew(10);
    expect(b.waitMs(1007.87, 1000)).toBe(7);
    // Out of the window it no longer counts.
    b.drew(10);
    expect(b.waitMs(1007.87, 1000)).toBe(0);
    // A negative time (a clock step) counts as 0, never as a longer send-ahead.
    h.drew(-3);
    expect(h.waitMs(1007.87, 1000)).toBe(8);
  });
});
