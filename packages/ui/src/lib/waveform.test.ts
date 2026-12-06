import { describe, expect, it } from "vitest";
import { resamplePeaks, waveformPath } from "./waveform.ts";

describe("resamplePeaks", () => {
  it("keeps the loudest peak of each bucket when shrinking", () => {
    expect(resamplePeaks([0.1, 0.9, 0.2, 0.3, 0.5, 0.4], 3)).toEqual([0.9, 0.3, 0.5]);
  });

  it("repeats peaks when stretching", () => {
    expect(resamplePeaks([0.2, 0.8], 4)).toEqual([0.2, 0.2, 0.8, 0.8]);
  });

  it("clamps to 0..1 and treats bad values as silence", () => {
    expect(resamplePeaks([-1, 2, Number.NaN], 3)).toEqual([0, 1, 0]);
  });

  it("returns silence when there is nothing to read", () => {
    expect(resamplePeaks([], 3)).toEqual([0, 0, 0]);
    expect(resamplePeaks([0.5], 0)).toEqual([]);
  });
});

describe("waveformPath", () => {
  it("draws a closed shape mirrored about the centre line", () => {
    expect(waveformPath([1, 0.5], 20, 10)).toBe("M0 5L5 0L15 2.5L20 5L15 7.5L5 10Z");
  });

  it("keeps silence visible as a thin line", () => {
    expect(waveformPath([0], 10, 10, 1)).toBe("M0 5L5 4.5L10 5L5 5.5Z");
  });

  it("is empty without peaks or without room", () => {
    expect(waveformPath([], 10, 10)).toBe("");
    expect(waveformPath([1], 0, 10)).toBe("");
  });
});
