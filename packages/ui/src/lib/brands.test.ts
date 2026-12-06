import { describe, expect, it } from "vitest";
import { BRAND_NAMES, BRANDS } from "./brands.ts";

describe("brand logos", () => {
  it("names the agents Finisher runs and its first-party providers", () => {
    expect(BRAND_NAMES).toEqual(["claude", "codex", "openai", "fal", "openrouter"]);
  });

  it.each(BRAND_NAMES)("%s has a title and one closed path", (name) => {
    const brand = BRANDS[name];
    expect(brand.title.length).toBeGreaterThan(0);
    expect(brand.path).toMatch(/^M/);
    expect(brand.path).toMatch(/z$/i);
    // Path data only: nothing that could close the attribute or start a tag.
    expect(brand.path).toMatch(/^[\dMmLlHhVvCcSsQqTtAaZz .,-]+$/);
  });

  it("gives a colour only where the brand has one", () => {
    expect(BRANDS.claude.color).toBe("#D97757");
    expect(BRANDS.codex.color).toBeUndefined();
  });
});
