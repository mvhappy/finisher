// The injected inputs a key's score reads beside the snapshot (plan 7H Decision 16): the word
// table and the reference carry the project's tag (`a1_<tag>`) as the task does (Task 12).
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { MET_NEEDS } from "./drive.ts";
import { writeReference, writeWords } from "./inputs.ts";

const dir = () => mkdtempSync(join(tmpdir(), "fe-inputs-"));
const read = (f: string) => JSON.parse(readFileSync(f, "utf8")) as unknown;

describe("a key's word table and reference", () => {
  const table = [{ asset: "a1_<tag>", id: "u-0000", startUs: 0, endUs: 1_500_000, text: "HELLO <tag> THERE" }];
  const reference = { keep: [{ asset: "a1_<tag>", ranges: [[0, 1_500_000]] }] };

  it("words_and_reference_take_the_key_tag: every <tag> in a string becomes the project's", () => {
    const src = dir();
    writeFileSync(join(src, "words.json"), JSON.stringify(table));
    writeFileSync(join(src, "reference.json"), JSON.stringify(reference));
    const out = dir();
    expect(read(writeWords(out, join(src, "words.json"), "k7q2"))).toEqual([{ ...table[0], asset: "a1_k7q2", text: "HELLO k7q2 THERE" }]);
    expect(read(writeReference(out, join(src, "reference.json"), "k7q2"))).toEqual({ keep: [{ asset: "a1_k7q2", ranges: [[0, 1_500_000]] }] });
    expect(writeReference(out, join(src, "reference.json"), "k7q2")).toBe(join(out, "reference.json"));
  });

  it("without a tag (a task that names none) both are copied as they are", () => {
    const src = dir();
    writeFileSync(join(src, "w.json"), JSON.stringify(table));
    writeFileSync(join(src, "r.json"), JSON.stringify(reference));
    const out = dir();
    expect(read(writeWords(out, join(src, "w.json"), undefined))).toEqual(table);
    expect(read(writeReference(out, join(src, "r.json"), undefined))).toEqual(reference);
  });

  it("8C is met: the speech tasks run (Task 12)", () => {
    expect(MET_NEEDS.has("8C")).toBe(true);
  });
});
