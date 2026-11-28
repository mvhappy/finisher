// The "speech" e2e scenario's helpers (8C Task 22): the A1 comparison of two transcripts and the
// fork of the bundled package under another id.
import assert from "node:assert/strict";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { A1_MS, STORE_LOCK, compareTranscripts, forkTree, lockStore, needlesOf, seedModels, speechReadiness, testLanguages, wordRecall } from "./speech-lib.mjs";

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

/** A package tree like the bundled one: manifest, messages, lock, cards and an executable. */
function packageTree(dir) {
  mkdirSync(join(dir, "cards"), { recursive: true });
  mkdirSync(join(dir, "i18n"), { recursive: true });
  mkdirSync(join(dir, "bin", "linux-x64"), { recursive: true });
  const manifest = {
    id: "@finisher/speech",
    version: "0.1.0",
    kind: "code",
    publisher: { name: "Finisher" },
    contributes: { analyzers: [{ id: "speech", appliesTo: { languages: [], media: ["audio", "video"] }, models: ["silero-vad", "parakeet-tdt-0.6b-v2", "whisper-large-v3-turbo", "wav2vec2-base-960h"], stage: { library: true, default: true } }] },
    // The four models with their languages (8C Task 29): parakeet en, whisper the others.
    models: [
      { id: "silero-vad", sha256: "a".repeat(64) },
      { id: "parakeet-tdt-0.6b-v2", sha256: "b".repeat(64), languages: ["en"] },
      { id: "whisper-large-v3-turbo", sha256: "c".repeat(64), languages: ["uk", "de", "es", "fr", "pt"] },
      { id: "wav2vec2-base-960h", sha256: "d".repeat(64) },
    ],
  };
  writeFileSync(join(dir, "finisher-plugin.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  writeFileSync(join(dir, "i18n", "en.json"), '{"name": "Speech"}\n');
  writeFileSync(join(dir, "models.lock.json"), '{"models": [{"id": "silero-vad", "sha256": "aaaa"}]}\n');
  writeFileSync(join(dir, "cards", "silero-vad.md"), "- **What:** `@finisher/speech` cuts audio into regions; finisher/speech names it.\n");
  const exec = join(dir, "bin", "linux-x64", "fin-analyze");
  writeFileSync(exec, Buffer.from([0x7f, 0x45, 0x4c, 0x46, 0x00, 0xff, 0x40, 0x66]));
  chmodSync(exec, 0o755);
  return manifest;
}

const filesOf = (dir, at = "") =>
  readdirSync(join(dir, at), { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? filesOf(dir, join(at, e.name)) : [join(at, e.name)])).sort();

test("fork_rewrites_id_everywhere", () => {
  const tmp = mkdtempSync(join(tmpdir(), "speech-lib-"));
  try {
    const src = join(tmp, "src");
    const original = packageTree(src);
    const dest = join(tmp, "fork");
    const out = forkTree(src, dest, { from: "@finisher/speech", to: "@e2e/speech" });
    assert.deepEqual(filesOf(dest), filesOf(src), "the same files");
    for (const f of filesOf(dest)) {
      const text = readFileSync(join(dest, f), "latin1");
      assert.ok(!text.includes("@finisher/speech") && !text.includes("finisher/speech"), `${f} still names the bundled id`);
    }
    const m = JSON.parse(readFileSync(join(dest, "finisher-plugin.json"), "utf8"));
    assert.equal(m.id, "@e2e/speech");
    // Without languages the manifest differs only in its id.
    assert.deepEqual({ ...m, id: original.id }, original, "nothing but the id changed");
    assert.deepEqual(out.changed, ["cards/silero-vad.md", "finisher-plugin.json"]);
    assert.match(readFileSync(join(dest, "cards", "silero-vad.md"), "utf8"), /`@e2e\/speech` cuts audio into regions; e2e\/speech names it/);
    // The lock, the messages and the executable are byte for byte the original's.
    for (const f of ["models.lock.json", "i18n/en.json", "bin/linux-x64/fin-analyze"]) assert.deepEqual(readFileSync(join(dest, f)), readFileSync(join(src, f)), f);
    assert.equal(statSync(join(dest, "bin", "linux-x64", "fin-analyze")).mode & 0o111, 0o111, "still executable");

    // With the test hook's languages, the analyzers' languages are the one other change.
    const withLangs = join(tmp, "fork-en");
    forkTree(src, withLangs, { from: "@finisher/speech", to: "@e2e/speech", languages: ["en"] });
    const ml = JSON.parse(readFileSync(join(withLangs, "finisher-plugin.json"), "utf8"));
    assert.deepEqual(ml.contributes.analyzers[0].appliesTo, { languages: ["en"], media: ["audio", "video"] });
    // A model serving none of them is dropped (8C Task 29: a model's languages lie within its
    // analyzer's): whisper serves uk, de, es, fr and pt, so an en-only fork names it nowhere.
    assert.deepEqual(ml.models.map((x) => x.id), ["silero-vad", "parakeet-tdt-0.6b-v2", "wav2vec2-base-960h"]);
    assert.deepEqual(ml.contributes.analyzers[0].models, ["silero-vad", "parakeet-tdt-0.6b-v2", "wav2vec2-base-960h"]);
    ml.contributes.analyzers[0].appliesTo.languages = [];
    ml.contributes.analyzers[0].models = original.contributes.analyzers[0].models;
    ml.models = original.models;
    assert.deepEqual({ ...ml, id: original.id }, original, "the id, the languages and the models serving none of them only");

    assert.throws(() => forkTree(src, dest, { from: "@finisher/speech", to: "@e2e/speech" }), /not empty/);
    // A file that is not text yet names the id cannot be rewritten: the fork is refused.
    writeFileSync(join(src, "bin", "linux-x64", "fin-analyze"), Buffer.concat([Buffer.from([0x7f, 0x45, 0x4c, 0x46, 0x00]), Buffer.from("@finisher/speech")]));
    assert.throws(() => forkTree(src, join(tmp, "fork-bin"), { from: "@finisher/speech", to: "@e2e/speech" }), /bin\/linux-x64\/fin-analyze names @finisher\/speech and is not text/);
    assert.throws(() => forkTree(src, join(tmp, "x"), { from: "@finisher/speech", to: "e2e" }), /plugin id/);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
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
