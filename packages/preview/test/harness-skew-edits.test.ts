// `harness/skew-edits.json` (the skew rows' edits, #317): it must name this tree's model and the
// synthetic step one above it (`NEXT`, the skew-next builds), or every row that writes a step
// ahead fails with "no plain edit for model N" (seen when the real step to 14 left NEXT at 15).
import { readFileSync } from "node:fs";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { describe, expect, it } from "vitest";

interface EditFile {
  bySchema: Record<string, { plain: unknown[] | null; new: unknown[] | null }>;
}
const file = JSON.parse(readFileSync(new URL("../harness/skew-edits.json", import.meta.url), "utf8")) as EditFile;
const NEXT = SCHEMA_VERSION + 1;

describe("skew-edits.json", () => {
  it("has a plain edit for this tree's model and the step ahead", () => {
    for (const v of [SCHEMA_VERSION, NEXT]) expect(file.bySchema[String(v)]?.plain, `model ${v}`).toEqual(expect.arrayContaining([expect.anything()]));
  });

  it("puts the synthetic skew.probe step at NEXT and nowhere below it", () => {
    expect(file.bySchema[String(NEXT)]?.new).toEqual([{ op: "skew.probe", value: "seen" }]);
    const below = Object.entries(file.bySchema).filter(([v, e]) => Number(v) < NEXT && JSON.stringify(e.new ?? null).includes("skew.probe"));
    expect(below.map(([v]) => v)).toEqual([]);
  });

  it("names no model above NEXT", () => {
    expect(Object.keys(file.bySchema).map(Number).filter((v) => v > NEXT)).toEqual([]);
  });
});
