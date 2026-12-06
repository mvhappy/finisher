import { describe, expect, it } from "vitest";
import { edgeIndex } from "./keys.ts";

describe("edgeIndex", () => {
  it("sends Home to the first item and End to the last", () => {
    expect(edgeIndex("Home", 6)).toBe(0);
    expect(edgeIndex("End", 6)).toBe(5);
    expect(edgeIndex("End", 1)).toBe(0);
  });

  it("leaves every other key alone", () => {
    expect(edgeIndex("ArrowRight", 6)).toBeUndefined();
    expect(edgeIndex("PageDown", 6)).toBeUndefined();
    expect(edgeIndex("h", 6)).toBeUndefined();
  });

  it("has nowhere to go in an empty row", () => {
    expect(edgeIndex("Home", 0)).toBeUndefined();
    expect(edgeIndex("End", 0)).toBeUndefined();
  });
});
