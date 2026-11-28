// MFA seeds for the labelling page (8C Task 23, owner decision 2026-11-28): MFA's word times,
// mapped onto the reference words, as starting marks the owner corrects. Never labels.
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { build, check, parseTextGrid, seedWords, validateSeed } from "./speech-seeds.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";

/** A long-format TextGrid with a words tier of [xmin, xmax, text] and a phones tier. */
function textGrid(words, xmax = 10) {
  const tier = (name, items) =>
    [
      `    item [${name === "words" ? 1 : 2}]:`,
      '        class = "IntervalTier"',
      `        name = "${name}"`,
      "        xmin = 0",
      `        xmax = ${xmax}`,
      `        intervals: size = ${items.length}`,
      ...items.flatMap(([a, b, t], i) => [
        `        intervals [${i + 1}]:`,
        `            xmin = ${a}`,
        `            xmax = ${b}`,
        `            text = "${t.replaceAll('"', '""')}"`,
      ]),
    ].join("\n");
  return [
    'File type = "ooTextFile"',
    'Object class = "TextGrid"',
    "",
    "xmin = 0",
    `xmax = ${xmax}`,
    "tiers? <exists>",
    "size = 2",
    "item []:",
    tier("words", words),
    tier("phones", [[0, 0.5, "x"]]),
    "",
  ].join("\n");
}

const iv = (startMs, endMs, text) => ({ startMs, endMs, text });

test("parse_textgrid_reads_the_words_tier_only", () => {
  const got = parseTextGrid(textGrid([[0, 0.31, ""], [0.31, 0.6604, "ми"], [0.6604, 1.2, 'a"b']]));
  assert.deepEqual(got, [iv(0, 310, ""), iv(310, 660, "ми"), iv(660, 1200, 'a"b')]);
});

test("seed_words_one_to_one_with_punctuation_and_case", () => {
  const got = seedWords(["Ми", "зрозуміли:", "стан"], [iv(0, 300, ""), iv(300, 500, "ми"), iv(500, 900, "зрозуміли"), iv(950, 1200, "стан")], 5000);
  assert.deepEqual(got, [
    { text: "Ми", startMs: 300, endMs: 500 },
    { text: "зрозуміли:", startMs: 500, endMs: 900 },
    { text: "стан", startMs: 950, endMs: 1200 },
  ]);
});

test("seed_words_a_word_mfa_splits_spans_its_pieces", () => {
  const got = seedWords(["l'homme", "part"], [iv(100, 180, "l'"), iv(180, 500, "homme"), iv(500, 800, "part")], 5000);
  assert.deepEqual(got[0], { text: "l'homme", startMs: 100, endMs: 500 });
  assert.deepEqual(got[1], { text: "part", startMs: 500, endMs: 800 });
});

test("seed_words_unknown_or_missing_words_stay_unmarked", () => {
  const unk = seedWords(["one", "zork", "three"], [iv(0, 200, "one"), iv(200, 400, "<unk>"), iv(400, 700, "three")], 5000);
  assert.deepEqual(unk, [{ text: "one", startMs: 0, endMs: 200 }, { text: "zork" }, { text: "three", startMs: 400, endMs: 700 }]);
  const missing = seedWords(["one", "two", "three"], [iv(0, 200, "one"), iv(400, 700, "three")], 5000);
  assert.deepEqual(missing, [{ text: "one", startMs: 0, endMs: 200 }, { text: "two" }, { text: "three", startMs: 400, endMs: 700 }]);
});

test("seed_words_a_token_without_letters_is_never_a_piece", () => {
  const got = seedWords(["word", "b"], [iv(0, 100, "-"), iv(100, 300, "word"), iv(300, 400, "b")], 5000);
  assert.deepEqual(got, [{ text: "word", startMs: 100, endMs: 300 }, { text: "b", startMs: 300, endMs: 400 }]);
});

test("the_committed_seeds_match_clips_json", () => {
  assert.deepEqual(check(fileURLToPath(new URL("..", import.meta.url))), []);
});

test("seed_words_a_token_across_two_words_marks_neither", () => {
  const got = seedWords(["ice", "cream", "now"], [iv(0, 600, "icecream"), iv(600, 900, "now")], 5000);
  assert.deepEqual(got, [{ text: "ice" }, { text: "cream" }, { text: "now", startMs: 600, endMs: 900 }]);
});

test("seed_words_partly_matched_word_stays_unmarked", () => {
  const got = seedWords(["twenty", "dollars"], [iv(0, 300, "twen"), iv(300, 700, "dollars")], 5000);
  assert.deepEqual(got, [{ text: "twenty" }, { text: "dollars", startMs: 300, endMs: 700 }]);
});

test("seed_words_inside_the_clip", () => {
  const got = seedWords(["a", "b", "c"], [iv(0, 100, "a"), iv(4900, 5100, "b"), iv(5000, 5200, "c")], 5000);
  assert.deepEqual(got, [{ text: "a", startMs: 0, endMs: 100 }, { text: "b", startMs: 4900, endMs: 5000 }, { text: "c" }]);
  const zero = seedWords(["a"], [iv(100, 100, "a")], 5000);
  assert.deepEqual(zero, [{ text: "a" }]);
});

const CLIP = { id: "ls-1-2-3", durationMs: 5000, text: "One, two — three." };
const SOURCE = "mfa-3.4.4/english_mfa-v3.1.0";

test("validate_seed_accepts_a_seed_and_refuses_label_fields", () => {
  const ok = { clip: CLIP.id, source: SOURCE, words: [{ text: "One," }, { text: "two", startMs: 300, endMs: 500 }, { text: "three.", startMs: 500, endMs: 900 }] };
  assert.deepEqual(validateSeed(ok, CLIP), []);
  const bad = (seed) => validateSeed({ ...ok, ...seed }, CLIP);
  assert.match(bad({ labeller: "owner" }).join("\n"), /unknown field labeller/);
  assert.match(bad({ source: "owner" }).join("\n"), /source/);
  assert.match(bad({ words: ok.words.slice(1) }).join("\n"), /2 words; the clip has 3/);
  assert.match(bad({ words: [{ text: "One," }, { text: "two", startMs: 300, endMs: 500 }, { text: "three.", startMs: 400, endMs: 900 }] }).join("\n"), /overlaps/);
  assert.match(bad({ words: [{ text: "One," }, { text: "two", skip: true, reason: "noise" }, { text: "three." }] }).join("\n"), /unknown field skip/);
  assert.match(bad({ words: [{ text: "One," }, { text: "two" }, { text: "three.", startMs: 500, endMs: 5001 }] }).join("\n"), /past the clip/);
});

function clipsDoc() {
  const clip = (id, text, durationMs = 5000) => ({ id, corpus: "librispeech", speaker: "1", durationMs, words: text.split(" ").length, text, half: "select", role: "draw", order: 0 });
  return {
    languages: {
      en: { clips: [clip("ls-1-1-1", "hello world"), clip("ls-1-1-2", "no grid here")] },
      de: { clips: [clip("mls-de-1", "guten tag")] },
    },
  };
}

const MODELS = {
  aligner: { name: "Montreal Forced Aligner", version: "3.4.4" },
  languages: { en: { source: SOURCE }, de: { source: "mfa-3.4.4/german_mfa-v3.0.0" } },
};

test("build_writes_one_valid_seed_per_clip_and_never_touches_labels", () => {
  const root = fixtureRoot({
    "testdata/speech-gate/clips.json": JSON.stringify(clipsDoc()),
    "testdata/speech-gate/seeds/MODELS.json": JSON.stringify(MODELS),
    "testdata/speech-gate/labels/en/ls-1-1-1.json": "{\"owner\":true}",
    "aligned/en/1/ls-1-1-1.TextGrid": textGrid([[0.1, 0.4, "hello"], [0.4, 0.9, "world"]]),
    "aligned/de/1/mls-de-1.TextGrid": textGrid([[0.2, 0.5, "guten"], [0.5, 0.8, "<unk>"]]),
  });
  const stats = build({ root, aligned: join(root, "aligned") });
  const read = (lang, id) => JSON.parse(readFileSync(join(root, "testdata/speech-gate/seeds", lang, `${id}.json`), "utf8"));
  assert.deepEqual(read("en", "ls-1-1-1"), { clip: "ls-1-1-1", source: SOURCE, words: [{ text: "hello", startMs: 100, endMs: 400 }, { text: "world", startMs: 400, endMs: 900 }] });
  assert.deepEqual(read("en", "ls-1-1-2").words, [{ text: "no" }, { text: "grid" }, { text: "here" }]);
  assert.deepEqual(read("de", "mls-de-1").words, [{ text: "guten", startMs: 200, endMs: 500 }, { text: "tag" }]);
  assert.equal(readFileSync(join(root, "testdata/speech-gate/labels/en/ls-1-1-1.json"), "utf8"), "{\"owner\":true}");
  assert.deepEqual(stats.en, { clips: 2, unaligned: 1, words: 5, timed: 2 });
  assert.deepEqual(stats.de, { clips: 1, unaligned: 0, words: 2, timed: 1 });
  assert.ok(!existsSync(join(root, "testdata/speech-gate/seeds/fr")));
});

test("build_refuses_a_language_without_a_model_row", () => {
  const root = fixtureRoot({
    "testdata/speech-gate/clips.json": JSON.stringify(clipsDoc()),
    "testdata/speech-gate/seeds/MODELS.json": JSON.stringify({ ...MODELS, languages: { en: MODELS.languages.en } }),
  });
  assert.throws(() => build({ root, aligned: join(root, "aligned") }), /de: no model row/);
});
