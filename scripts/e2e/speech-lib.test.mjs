// The "speech" e2e scenario's helpers (8C Task 22): the A1 comparison of two transcripts, the
// fork's manifest edit and the model store's seeding and lock.
import assert from "node:assert/strict";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { A1_MS, STORE_LOCK, compareTranscripts, lockStore, needlesOf, seedModels, speechReadiness, testLanguages, widenLanguages, wordRecall } from "./speech-lib.mjs";

const word = (text, startMs, endMs, extra = {}) => ({ text, startMs, endMs, conf: 0.9, timing: "aligned", filler: false, ...extra });
const transcript = (words, extra = {}) => ({
  language: "en",
  models: { asr: "parakeet-tdt-0.6b-v2", aligner: "wav2vec2-base-960h", corrector: "none" },
  words,
  segments: [{ startMs: words[0].startMs, endMs: words.at(-1).endMs, words: [0, words.length] }],
  silences: [{ startMs: 0, endMs: words[0].startMs }],
  ...extra,
});
const base = () => transcript([word("He", 400, 560), word("hoped", 560, 900), word("stew.", 900, 1300)]);
const shift = (t, ms) => ({ ...t, words: t.words.map((w, i) => (i === 1 ? { ...w, startMs: w.startMs + ms } : w)) });

test("compare_transcripts_within_a1", () => {
  assert.equal(A1_MS, 10);
  assert.deepEqual(compareTranscripts(base(), base()), [], "a transcript equals itself");
  assert.deepEqual(compareTranscripts(base(), shift(base(), 10)), [], "10 ms is within A1");
  assert.deepEqual(compareTranscripts(base(), shift(base(), -10)), [], "-10 ms is within A1");
  const late = compareTranscripts(base(), shift(base(), 11));
  assert.equal(late.length, 1);
  assert.match(late[0], /words\/1\/startMs: 560 vs 571/);
  // conf is not compared (four intra-op threads may move floats); everything else of a word is.
  const conf = base();
  conf.words[0].conf = 0.1;
  assert.deepEqual(compareTranscripts(base(), conf), []);
  const text = base();
  text.words[2].text = "stew";
  assert.match(compareTranscripts(base(), text).join("\n"), /words\/2\/text: "stew\." vs "stew"/);
  for (const [field, value] of [["timing", "interpolated"], ["filler", true], ["spoken", "he"], ["speaker", "s1"]]) {
    const t = base();
    t.words[0][field] = value;
    assert.equal(compareTranscripts(base(), t).length, 1, `a different ${field}`);
  }
  const fewer = base();
  fewer.words.pop();
  assert.match(compareTranscripts(base(), fewer).join("\n"), /words: 3 vs 2/);
  assert.match(compareTranscripts(base(), { ...base(), language: "de" }).join("\n"), /language: "en" vs "de"/);
  assert.match(compareTranscripts(base(), { ...base(), models: { ...base().models, asr: "whisper-large-v3-turbo" } }).join("\n"), /models/);
  const seg = base();
  seg.segments[0].words = [0, 2];
  assert.match(compareTranscripts(base(), seg).join("\n"), /segments\/0\/words/);
  const segTime = base();
  segTime.segments[0].endMs += 11;
  assert.match(compareTranscripts(base(), segTime).join("\n"), /segments\/0\/endMs/);
  const sil = base();
  sil.silences.push({ startMs: 1300, endMs: 2000 });
  assert.match(compareTranscripts(base(), sil).join("\n"), /silences: 1 vs 2/);
  const silTime = base();
  silTime.silences[0].endMs += 10;
  assert.deepEqual(compareTranscripts(base(), silTime), [], "a silence 10 ms off is within A1");
});

test("widen_languages_edits_every_analyzer", () => {
  assert.equal(widenLanguages(undefined), undefined, "no hook, no edit");
  const m = { id: "@e2e/speech", contributes: { analyzers: [{ id: "speech", appliesTo: { languages: [], media: ["audio"] } }, { id: "other" }] } };
  widenLanguages(["en", "de"])(m);
  assert.deepEqual(m.contributes.analyzers[0].appliesTo, { languages: ["en", "de"], media: ["audio"] });
  assert.deepEqual(m.contributes.analyzers[1].appliesTo, { languages: ["en", "de"] });
  widenLanguages(["en"])({ id: "@e2e/none" });
  // A model serving none of them is dropped (8C Task 29: a model's languages lie within its
  // analyzer's): whisper serves uk, de, es, fr and pt, so an en-only fork names it nowhere; one
  // serving some keeps those (an `en-US` model under `en`).
  const all = ["silero-vad", "parakeet-tdt-0.6b-v2", "whisper-large-v3-turbo", "wav2vec2-base-960h"];
  const speech = () => ({
    id: "@e2e/speech",
    contributes: { analyzers: [{ id: "speech", appliesTo: { languages: [] }, models: [...all] }] },
    models: [{ id: "silero-vad" }, { id: "parakeet-tdt-0.6b-v2", languages: ["en-US"] }, { id: "whisper-large-v3-turbo", languages: ["uk", "de", "es", "fr", "pt"] }, { id: "wav2vec2-base-960h" }],
  });
  const en = speech();
  widenLanguages(["en"])(en);
  assert.deepEqual(en.models.map((x) => x.id), ["silero-vad", "parakeet-tdt-0.6b-v2", "wav2vec2-base-960h"]);
  assert.deepEqual(en.contributes.analyzers[0].models, ["silero-vad", "parakeet-tdt-0.6b-v2", "wav2vec2-base-960h"]);
  assert.deepEqual(en.models[1].languages, ["en-US"]);
  const de = speech();
  widenLanguages(["de", "en"])(de);
  assert.deepEqual(de.contributes.analyzers[0].models, all, "every model serves one of them");
  assert.deepEqual(de.models[2].languages, ["de"], "whisper keeps only de");
});

test("seed_models_links_each_model_read_only", () => {
  const tmp = mkdtempSync(join(tmpdir(), "speech-lib-"));
  try {
    const store = join(tmp, "store");
    const lock = { models: [{ id: "m", sha256: "b".repeat(64), files: [{ name: "a.onnx", sha256: "c".repeat(64), bytes: 3 }] }] };
    mkdirSync(join(store, "b".repeat(64)), { recursive: true });
    writeFileSync(join(store, "b".repeat(64), "a.onnx"), "abc");
    const to = join(tmp, "sd", "plugins", "models");
    const source = join(store, "b".repeat(64), "a.onnx");
    chmodSync(source, 0o444);
    const how = seedModels(store, to, lock);
    assert.equal(how, "linked");
    const placed = join(to, "b".repeat(64), "a.onnx");
    assert.equal(statSync(placed).ino, statSync(source).ino);
    assert.equal(statSync(placed).mode & 0o777, 0o444, "the store's own mode");
    // Across filesystems: a copy, made read-only, unless copies are refused.
    const exdev = () => {
      throw Object.assign(new Error("cross-device link"), { code: "EXDEV" });
    };
    const copied = join(tmp, "sd-copy");
    assert.equal(seedModels(store, copied, lock, { link: exdev }), "copied");
    assert.equal(statSync(join(copied, "b".repeat(64), "a.onnx")).mode & 0o777, 0o444);
    assert.throws(() => seedModels(store, join(tmp, "sd-nocopy"), lock, { link: exdev, allowCopy: false }), /put TMPDIR on the filesystem/);
    rmSync(join(store, "b".repeat(64), "a.onnx"));
    assert.throws(() => seedModels(store, join(tmp, "sd2"), lock), /lacks a\.onnx/);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("readiness_names_the_missing_piece", () => {
  assert.deepEqual(speechReadiness({ env: {}, ortLib: undefined }), { ready: false, missing: "FIN_MODELS_DIR is not set" });
  assert.deepEqual(speechReadiness({ env: { FIN_MODELS_DIR: "rel/store" }, ortLib: "/x" }), { ready: false, missing: "FIN_MODELS_DIR is not an absolute path" });
  assert.deepEqual(speechReadiness({ env: { FIN_MODELS_DIR: "/nowhere-at-all" }, ortLib: undefined }), { ready: false, missing: "no ONNX Runtime library (node scripts/fetch-onnxruntime.mjs)" });
  assert.equal(speechReadiness({ env: { FIN_MODELS_DIR: "/nowhere-at-all" }, ortLib: "/x" }).ready, true);
});

test("needles_are_the_transcripts_own_distinctive_words", () => {
  const t = transcript([word("He", 0, 1), word("hoped", 1, 2), word("turnips,", 2, 3), word("and", 3, 4), word("carrots.", 4, 5)]);
  // Words of at least five letters, without punctuation, lower-cased: an English stop word or a
  // short word could appear in a model name or a code and would match vacuously.
  assert.deepEqual(needlesOf([t]), ["carrots", "hoped", "turnips"]);
});

test("word_recall_is_the_reference_in_order", () => {
  const t = transcript([word("He", 0, 1), word("hoped", 1, 2), word("there", 2, 3), word("would", 3, 4), word("be", 4, 5), word("stew.", 5, 6)]);
  assert.equal(wordRecall("HE HOPED THERE WOULD BE STEW", t), 1);
  assert.equal(wordRecall("HE HOPED THERE WOULD BE STEW FOR DINNER", t), 0.75);
  assert.equal(wordRecall("STEW BE WOULD", t), 1 / 3);
  assert.equal(wordRecall("LOVE MAKING", transcript([word("love-making", 0, 1)])), 1, "a hyphenated compound is its words");
});

test("store_lock_one_run_at_a_time", () => {
  const tmp = mkdtempSync(join(tmpdir(), "speech-lib-"));
  try {
    const release = lockStore(tmp, { pid: 111, alive: () => true });
    assert.equal(readFileSync(join(tmp, STORE_LOCK, "pid"), "utf8"), "111");
    assert.throws(() => lockStore(tmp, { pid: 222, alive: (p) => p === 111 }), /another speech run \(pid 111\)/);
    // A lock whose owner is gone is taken over.
    const again = lockStore(tmp, { pid: 333, alive: () => false });
    assert.equal(readFileSync(join(tmp, STORE_LOCK, "pid"), "utf8"), "333");
    again();
    release();
    assert.deepEqual(readdirSync(tmp), []);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("test_languages_default_en_and_empty_is_none", () => {
  assert.deepEqual(testLanguages(undefined), ["en"]);
  assert.equal(testLanguages(""), undefined);
  assert.equal(testLanguages(" , "), undefined);
  assert.deepEqual(testLanguages("en, de"), ["en", "de"]);
});
