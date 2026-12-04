// M2 parity (spec fc §6.3 M2, 8J Task 15): the host's strictest scrubber (`stripDataPaths`) and
// fin-plugin-test's scanner (`scan.rs` `has_data_path`) agree on one table of cases, which the
// Rust tests run too, so the two cannot drift apart unnoticed.
import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { stripDataPaths } from "../src/plugins/scrub.ts";

const TABLE = new URL("../../../crates/fin-plugin-test/tests/data/m2-parity.json", import.meta.url);
const { cases } = JSON.parse(readFileSync(TABLE, "utf8")) as { cases: Array<{ text: string; path: boolean }> };

describe("M2 parity table", () => {
  test.each(cases)("$text: path $path", ({ text, path }) => {
    expect(stripDataPaths(text) !== text).toBe(path);
  });
});
