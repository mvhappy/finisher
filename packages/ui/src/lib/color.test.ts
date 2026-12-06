import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { readColorTokens } from "../../test/support/tokens.ts";
import { contrastRatio, oklchToSrgb, parseOklch, toHex } from "./color.ts";

describe("parseOklch", () => {
  it("reads lightness, chroma, hue and alpha", () => {
    expect(parseOklch("oklch(0.83 0.155 82)")).toEqual({ l: 0.83, c: 0.155, h: 82, alpha: 1 });
    expect(parseOklch("oklch(0.83 0.155 82 / 0.12)")).toEqual({ l: 0.83, c: 0.155, h: 82, alpha: 0.12 });
    expect(parseOklch("oklch(60% 0.1 200 / 50%)")).toEqual({ l: 0.6, c: 0.1, h: 200, alpha: 0.5 });
  });

  it("reads black and white hex", () => {
    expect(parseOklch("#000")).toEqual({ l: 0, c: 0, h: 0, alpha: 1 });
    expect(parseOklch("#ffffff")).toEqual({ l: 1, c: 0, h: 0, alpha: 1 });
  });

  it("returns undefined for what it cannot read", () => {
    expect(parseOklch("var(--color-master)")).toBeUndefined();
    expect(parseOklch("rebeccapurple")).toBeUndefined();
  });
});

describe("oklchToSrgb", () => {
  it("maps the ends of the grey axis", () => {
    expect(toHex(oklchToSrgb({ l: 0, c: 0, h: 0, alpha: 1 }))).toBe("#000000");
    expect(toHex(oklchToSrgb({ l: 1, c: 0, h: 0, alpha: 1 }))).toBe("#ffffff");
  });

  it("matches a known conversion", () => {
    // oklch(0.627955 0.257683 29.2339) is sRGB red.
    expect(toHex(oklchToSrgb({ l: 0.627955, c: 0.257683, h: 29.2339, alpha: 1 }))).toBe("#ff0000");
  });

  it("clips colours outside sRGB instead of overflowing", () => {
    const { r, g, b } = oklchToSrgb({ l: 0.9, c: 0.4, h: 150, alpha: 1 });
    for (const channel of [r, g, b]) {
      expect(channel).toBeGreaterThanOrEqual(0);
      expect(channel).toBeLessThanOrEqual(1);
    }
  });
});

describe("contrastRatio", () => {
  it("is 21 for white on black and 1 for a colour on itself", () => {
    expect(contrastRatio("#fff", "#000")).toBeCloseTo(21, 5);
    expect(contrastRatio("oklch(0.5 0.1 200)", "oklch(0.5 0.1 200)")).toBeCloseTo(1, 5);
  });

  it("does not depend on the order", () => {
    expect(contrastRatio("#000", "#fff")).toBeCloseTo(21, 5);
  });

  it("is undefined when a colour cannot be read", () => {
    expect(contrastRatio("var(--x)", "#000")).toBeUndefined();
  });
});

describe("the tokens", () => {
  const tokens = readColorTokens(readFileSync(new URL("../styles/tokens.css", import.meta.url), "utf8"));
  const ratio = (fg: string, bg: string): number => {
    const value = contrastRatio(tokens[fg] ?? "", tokens[bg] ?? "");
    if (value === undefined) throw new Error(`cannot read ${fg} on ${bg}`);
    return value;
  };

  it("resolves tokens that point at another token", () => {
    expect(tokens["ok"]).toBe(tokens["branch-green"]);
    expect(tokens["warn"]).toBe(tokens["master"]);
  });

  it("keeps ink and muted ink at 4.5:1 or better on every room surface", () => {
    for (const bg of ["room-950", "room-900", "room-850", "room-800", "room-700", "room-600"]) {
      for (const fg of ["ink", "ink-muted"]) expect(ratio(fg, bg)).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("keeps faint ink readable on the two darkest surfaces, the only ones it is used on", () => {
    expect(ratio("ink-faint", "room-950")).toBeGreaterThanOrEqual(4.5);
    expect(ratio("ink-faint", "room-900")).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps the master and every branch hue readable as text on the room and the screen", () => {
    for (const fg of ["master", "branch-cyan", "branch-magenta", "branch-green", "branch-violet", "branch-red"]) {
      for (const bg of ["room-950", "room-900", "room-850", "room-800", "screen"]) {
        expect(ratio(fg, bg)).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it("keeps text on the primary action readable", () => {
    expect(ratio("on-master", "master")).toBeGreaterThanOrEqual(4.5);
    expect(ratio("on-master", "master-bright")).toBeGreaterThanOrEqual(4.5);
  });
});
