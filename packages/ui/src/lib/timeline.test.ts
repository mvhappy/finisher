import { describe, expect, it } from "vitest";
import {
  clipBox,
  framesToPx,
  layoutClips,
  pxToFrames,
  rulerTicks,
  seekByKey,
  tickStep,
  timelineEnd,
  transitionBox,
  type TimeScale,
} from "./timeline.ts";

const scale: TimeScale = { fps: 24, pxPerSecond: 48 };

describe("framesToPx / pxToFrames", () => {
  it("maps frames to pixels through the frame rate", () => {
    expect(framesToPx(0, scale)).toBe(0);
    expect(framesToPx(24, scale)).toBe(48);
    expect(framesToPx(12, scale)).toBe(24);
    expect(framesToPx(36, { fps: 30, pxPerSecond: 100 })).toBe(120);
  });

  it("maps pixels back to the nearest whole frame", () => {
    expect(pxToFrames(48, scale)).toBe(24);
    expect(pxToFrames(49, scale)).toBe(25);
    expect(pxToFrames(48.9, scale)).toBe(24);
    expect(pxToFrames(-20, scale)).toBe(0);
  });

  it("returns 0 for a scale that cannot map anything", () => {
    expect(framesToPx(24, { fps: 0, pxPerSecond: 48 })).toBe(0);
    expect(framesToPx(Number.NaN, scale)).toBe(0);
    expect(pxToFrames(48, { fps: 24, pxPerSecond: 0 })).toBe(0);
  });
});

describe("clipBox", () => {
  it("places a clip by its start and duration", () => {
    expect(clipBox({ start: 24, duration: 48 }, scale)).toEqual({ x: 48, width: 96 });
  });

  it("never returns a negative position or width", () => {
    expect(clipBox({ start: -10, duration: -5 }, scale)).toEqual({ x: 0, width: 0 });
  });
});

describe("layoutClips", () => {
  it("returns the clips in time order with their boxes", () => {
    const clips = [
      { id: "b", start: 48, duration: 24 },
      { id: "a", start: 0, duration: 48 },
    ];
    const laid = layoutClips(clips, scale);
    expect(laid.map((l) => l.clip.id)).toEqual(["a", "b"]);
    expect(laid[0]).toMatchObject({ x: 0, width: 96 });
    expect(laid[1]).toMatchObject({ x: 96, width: 48 });
  });

  it("keeps a very short clip visible", () => {
    const [only] = layoutClips([{ start: 0, duration: 1 }], { fps: 24, pxPerSecond: 12 }, 4);
    expect(only?.width).toBe(4);
  });

  it("does not change the list it was given", () => {
    const clips = [
      { start: 10, duration: 1 },
      { start: 0, duration: 1 },
    ];
    layoutClips(clips, scale);
    expect(clips[0]?.start).toBe(10);
  });
});

describe("timelineEnd", () => {
  it("is the last frame any clip reaches", () => {
    expect(
      timelineEnd([
        { clips: [{ start: 0, duration: 100 }] },
        { clips: [{ start: 90, duration: 40 }, { start: 10, duration: 5 }] },
      ]),
    ).toBe(130);
  });

  it("is 0 for an empty timeline", () => {
    expect(timelineEnd([])).toBe(0);
    expect(timelineEnd([{ clips: [] }])).toBe(0);
  });
});

describe("tickStep", () => {
  it("picks whole seconds when a second is wide enough", () => {
    expect(tickStep({ fps: 24, pxPerSecond: 120 }, 96)).toEqual({ major: 24, minor: 6 });
  });

  it("widens the step as the timeline zooms out", () => {
    expect(tickStep({ fps: 24, pxPerSecond: 48 }, 96).major).toBe(48);
    expect(tickStep({ fps: 24, pxPerSecond: 12 }, 96).major).toBe(240);
    expect(tickStep({ fps: 24, pxPerSecond: 2 }, 96).major).toBe(24 * 60);
  });

  it("goes below a second when zoomed far in", () => {
    const step = tickStep({ fps: 24, pxPerSecond: 600 }, 96);
    expect(step.major).toBeLessThan(24);
    expect(framesToPx(step.major, { fps: 24, pxPerSecond: 600 })).toBeGreaterThanOrEqual(96);
  });

  it("uses a minor step that divides the major one", () => {
    for (const pxPerSecond of [2, 7, 12, 48, 120, 333, 600, 2400]) {
      const { major, minor } = tickStep({ fps: 30, pxPerSecond }, 80);
      expect(major % minor).toBe(0);
      expect(minor).toBeGreaterThan(0);
    }
  });

  it("falls back to one second for a bad scale", () => {
    expect(tickStep({ fps: 0, pxPerSecond: 48 })).toEqual({ major: 1, minor: 1 });
  });
});

describe("rulerTicks", () => {
  it("lists every minor tick in the range and marks the major ones", () => {
    const ticks = rulerTicks(0, 48, { fps: 24, pxPerSecond: 120 }, 96);
    expect(ticks.map((t) => t.frame)).toEqual([0, 6, 12, 18, 24, 30, 36, 42, 48]);
    expect(ticks.filter((t) => t.major).map((t) => t.frame)).toEqual([0, 24, 48]);
    expect(ticks[4]).toEqual({ frame: 24, x: 120, major: true, labelled: true });
  });

  it("starts on the first tick at or after the range start", () => {
    const ticks = rulerTicks(10, 30, { fps: 24, pxPerSecond: 120 }, 96);
    expect(ticks.map((t) => t.frame)).toEqual([12, 18, 24, 30]);
  });

  it("returns nothing for an empty or inverted range", () => {
    expect(rulerTicks(48, 0, scale)).toEqual([]);
  });
});

describe("transitionBox", () => {
  it("centres the transition on its cut", () => {
    expect(transitionBox(48, 24, scale)).toEqual({ x: 72, width: 48 });
  });

  it("does not start before the timeline does", () => {
    expect(transitionBox(6, 24, scale)).toEqual({ x: 0, width: 36 });
  });
});

describe("seekByKey", () => {
  const at = { frame: 240, duration: 672, fps: 24 };

  it("moves a frame with an arrow and a second with Shift", () => {
    expect(seekByKey("ArrowRight", at)).toBe(241);
    expect(seekByKey("ArrowLeft", at)).toBe(239);
    expect(seekByKey("ArrowRight", { ...at, shift: true })).toBe(264);
    expect(seekByKey("ArrowLeft", { ...at, shift: true })).toBe(216);
  });

  it("treats up as forward and down as back, as a slider does", () => {
    expect(seekByKey("ArrowUp", at)).toBe(241);
    expect(seekByKey("ArrowDown", at)).toBe(239);
  });

  it("moves five seconds with the page keys", () => {
    expect(seekByKey("PageUp", at)).toBe(360);
    expect(seekByKey("PageDown", at)).toBe(120);
  });

  it("jumps to the ends with Home and End", () => {
    expect(seekByKey("Home", at)).toBe(0);
    expect(seekByKey("End", at)).toBe(672);
  });

  it("never leaves the timeline", () => {
    expect(seekByKey("ArrowLeft", { ...at, frame: 0 })).toBe(0);
    expect(seekByKey("PageDown", { ...at, frame: 30 })).toBe(0);
    expect(seekByKey("PageUp", { ...at, frame: 660 })).toBe(672);
    expect(seekByKey("ArrowRight", { ...at, frame: 672 })).toBe(672);
  });

  it("swaps left and right when the timeline runs right to left", () => {
    expect(seekByKey("ArrowLeft", { ...at, rtl: true })).toBe(241);
    expect(seekByKey("ArrowRight", { ...at, rtl: true })).toBe(239);
    expect(seekByKey("ArrowUp", { ...at, rtl: true })).toBe(241);
  });

  it("ignores keys that do not move the playhead", () => {
    expect(seekByKey("Enter", at)).toBeUndefined();
    expect(seekByKey("a", at)).toBeUndefined();
    expect(seekByKey("Tab", at)).toBeUndefined();
  });
});

describe("rulerTicks labels", () => {
  it("marks a major tick whose label would run past the end", () => {
    const ticks = rulerTicks(0, 300, scale, 96, 80);
    const majors = ticks.filter((t) => t.major);
    expect(majors.map((t) => t.frame)).toEqual([0, 48, 96, 144, 192, 240, 288]);
    expect(majors.map((t) => t.labelled)).toEqual([true, true, true, true, true, true, false]);
  });

  it("labels every major tick when no label width is given", () => {
    expect(rulerTicks(0, 300, scale).filter((t) => t.major).every((t) => t.labelled)).toBe(true);
    expect(rulerTicks(0, 300, scale).filter((t) => !t.major).some((t) => t.labelled)).toBe(false);
  });
});
