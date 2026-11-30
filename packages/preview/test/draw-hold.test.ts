import { describe, expect, it } from "vitest";
import { DrawHold } from "../src/clock/draw-hold.ts";

describe("DrawHold (spec 6 §30.7)", () => {
  it("with_no_draw_yet_the_whole_hold_is_waited_in_whole_ms_rounded_up", () => {
    const h = new DrawHold();
    expect(h.waitMs(1007.87, 1000)).toBe(8);
    expect(h.waitMs(1000.2, 1000)).toBe(1);
    expect(h.waitMs(999, 1000)).toBe(0);
  });

  it("the_send_moves_ahead_by_the_fastest_of_the_last_8_draws", () => {
    const h = new DrawHold();
    for (const ms of [12, 5, 9]) h.drew(ms);
    // The commit (send + at least 5 ms) still lands after the hold.
    expect(h.waitMs(1007.87, 1000)).toBe(3);
    // A draw slower than the hold needs none.
    h.drew(4);
    expect(h.waitMs(1003.5, 1000)).toBe(0);
    // Only the last 8 count: the 4 ms draw falls out after 8 more.
    for (let i = 0; i < 8; i++) h.drew(6);
    expect(h.waitMs(1007.87, 1000)).toBe(2);
    // A negative time (a clock step) counts as 0, never as a longer send-ahead.
    h.drew(-3);
    expect(h.waitMs(1007.87, 1000)).toBe(8);
  });
});
