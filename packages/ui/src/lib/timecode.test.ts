import { describe, expect, it } from "vitest";
import { formatDuration, framesToShortTimecode, framesToTimecode, secondsToTimecode } from "./timecode.ts";
import { hueForBranch } from "./hue.ts";

describe("framesToTimecode", () => {
  it("formats frames at 24 fps", () => {
    expect(framesToTimecode(0)).toBe("00:00:00:00");
    expect(framesToTimecode(23)).toBe("00:00:00:23");
    expect(framesToTimecode(24)).toBe("00:00:01:00");
    expect(framesToTimecode(24 * 3661 + 5)).toBe("01:01:01:05");
  });

  it("honours the frame rate", () => {
    expect(framesToTimecode(30, 30)).toBe("00:00:01:00");
    expect(framesToTimecode(59, 60)).toBe("00:00:00:59");
  });

  it("clamps bad input instead of printing NaN", () => {
    expect(framesToTimecode(-5)).toBe("00:00:00:00");
    expect(framesToTimecode(Number.NaN)).toBe("00:00:00:00");
    expect(framesToTimecode(10, 0)).toBe("00:00:00:00");
    expect(framesToTimecode(12.9)).toBe("00:00:00:12");
  });
});

describe("secondsToTimecode", () => {
  it("rounds to the nearest frame", () => {
    expect(secondsToTimecode(1.5)).toBe("00:00:01:12");
    expect(secondsToTimecode(0.999, 24)).toBe("00:00:01:00");
  });
});

describe("formatDuration", () => {
  it("prints minutes and hours only when needed", () => {
    expect(formatDuration(7)).toBe("0:07");
    expect(formatDuration(95)).toBe("1:35");
    expect(formatDuration(3723)).toBe("1:02:03");
    expect(formatDuration(Number.POSITIVE_INFINITY)).toBe("0:00");
  });
});

describe("framesToShortTimecode", () => {
  it("drops the leading units that are zero", () => {
    expect(framesToShortTimecode(0)).toBe("0:00");
    expect(framesToShortTimecode(100)).toBe("4:04");
    expect(framesToShortTimecode(24 * 75 + 3)).toBe("1:15:03");
    expect(framesToShortTimecode(24 * 3600)).toBe("1:00:00:00");
    expect(framesToShortTimecode(45, 30)).toBe("1:15");
  });
});

describe("hueForBranch", () => {
  it("is stable for a name and never returns the master hue", () => {
    const hue = hueForBranch("agent/rough-cut");
    expect(hueForBranch("agent/rough-cut")).toBe(hue);
    expect(["cyan", "magenta", "green", "violet", "red"]).toContain(hue);
  });
});
