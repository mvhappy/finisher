import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { mkdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { checkEvalFixtures, checkManifest } from "./check-eval-fixtures.mjs";
import { fixtureRoot, runGate, NO_LINKS } from "./gate-helpers.mjs";

const H = (c) => c.repeat(64);

function source(over = {}) {
  return {
    id: "film-source",
    source: "Example open film",
    release: "2019 release, 1080p",
    url: "https://example.org/film-1080p.mp4",
    file: "film-1080p.mp4",
    sha256: H("a"),
    bytes: 1000,
    licence: "CC-BY-4.0",
    licenceUrl: "https://example.org/film/licensing",
    licenceReadAt: "2026-11-18",
    attribution: "(c) Example Foundation | example.org",
    ...over,
  };
}

function excerpt(over = {}) {
  return {
    id: "film-excerpt",
    source: "Example open film",
    release: "2019 release, 1080p",
    file: "film-excerpt.mp4",
    sha256: H("b"),
    bytes: 100,
    licence: "CC-BY-4.0",
    licenceUrl: "https://example.org/film/licensing",
    licenceReadAt: "2026-11-18",
    attribution: "(c) Example Foundation | example.org; excerpt cut by Finisher",
    segment: { startUs: 1_000_000, endUs: 5_000_000 },
    derived: { from: "film-source", recipe: { kind: "segment", method: "wav" } },
    ...over,
  };
}

const manifest = (...items) => ({ v: 1, items });
const errorsOf = (m) => checkManifest(m, { today: "2026-11-18" });

test("a well-formed manifest passes", () => {
  assert.deepEqual(errorsOf(manifest(source(), excerpt())), []);
  assert.deepEqual(errorsOf(manifest()), []);
});

test("gate_refuses_nc_nd_sa: NC, ND and SA licences are refused, by id and by licence URL", () => {
  for (const licence of ["CC-BY-NC-4.0", "CC-BY-ND-4.0", "CC-BY-SA-4.0", "CC-BY-NC-SA-3.0"]) {
    const errs = errorsOf(manifest(source({ licence })));
    assert.ok(errs.some((e) => /NC, ND or SA/.test(e) && e.includes(licence)), `${licence}: ${errs.join("; ")}`);
  }
  for (const url of ["https://creativecommons.org/licenses/by-nc/4.0/", "https://creativecommons.org/licenses/by-sa/3.0/", "https://creativecommons.org/licenses/by-nd/2.5/"]) {
    const errs = errorsOf(manifest(source({ licenceUrl: url })));
    assert.ok(errs.some((e) => /NC, ND or SA/.test(e)), `${url}: ${errs.join("; ")}`);
  }
  // Spelled-out terms count too, and a licence off the allow-list is refused on its own.
  assert.ok(errorsOf(manifest(source({ licence: "LicenseRef-ShareAlike" }))).some((e) => /NC, ND or SA/.test(e)));
  assert.ok(errorsOf(manifest(source({ licence: "MIT" }))).some((e) => /not on the allow-list/.test(e)));
  for (const licence of ["CC0-1.0", "CC-BY-2.5", "CC-BY-3.0", "CC-BY-4.0", "LicenseRef-PublicDomain"]) {
    assert.deepEqual(errorsOf(manifest(source({ licence }))), [], licence);
  }
});

test("gate_refuses_missing_licence_url_or_date", () => {
  const cases = [
    [{ licenceUrl: undefined }, /licenceUrl/],
    [{ licenceUrl: "" }, /licenceUrl/],
    [{ licenceUrl: "http://example.org/licence" }, /licenceUrl/],
    [{ licenceReadAt: undefined }, /licenceReadAt/],
    [{ licenceReadAt: "2026-13-01" }, /licenceReadAt/],
    [{ licenceReadAt: "18.11.2026" }, /licenceReadAt/],
    [{ licenceReadAt: "2026-11-19" }, /licenceReadAt .*future/],
    [{ attribution: "" }, /attribution/],
  ];
  for (const [over, re] of cases) {
    const errs = errorsOf(manifest(source(over)));
    assert.ok(errs.some((e) => re.test(e)), `${JSON.stringify(over)}: ${errs.join("; ")}`);
  }
});

test("items are checked field by field: ids, hashes, sizes, names, unknown keys", () => {
  const cases = [
    [{ id: "Film Source" }, /id/],
    [{ sha256: "abc" }, /sha256/],
    [{ bytes: 0 }, /bytes/],
    [{ file: "../film.mp4" }, /file/],
    [{ file: "a/film.mp4" }, /file/],
    [{ url: undefined }, /url or derived/],
    [{ url: "ftp://example.org/x" }, /url/],
    [{ extra: 1 }, /unknown key extra/],
  ];
  for (const [over, re] of cases) {
    const errs = errorsOf(manifest(source(over)));
    assert.ok(errs.some((e) => re.test(e)), `${JSON.stringify(over)}: ${errs.join("; ")}`);
  }
  assert.ok(errorsOf(manifest(source(), source())).some((e) => /listed twice/.test(e)));
  assert.ok(errorsOf({ v: 2, items: [] }).some((e) => /v must be 1/.test(e)));
});

test("derived items: known sources, a known recipe, the source's licence, no cycle", () => {
  const cases = [
    [excerpt({ derived: { from: "nope", recipe: { kind: "segment", method: "wav" } } }), /unknown item nope/],
    [excerpt({ derived: { from: "film-source", recipe: { kind: "magic" } } }), /recipe kind magic/],
    [excerpt({ licence: "CC-BY-3.0" }), /licence .* differs from its source/],
    [excerpt({ segment: undefined }), /segment/],
    [excerpt({ segment: { startUs: 5, endUs: 5 } }), /segment/],
    [excerpt({ url: "https://example.org/x" }), /both url and derived/],
  ];
  for (const [item, re] of cases) {
    const errs = errorsOf(manifest(source(), item));
    assert.ok(errs.some((e) => re.test(e)), `${JSON.stringify(item)}: ${errs.join("; ")}`);
  }
  const a = excerpt({ id: "a", derived: { from: "b", recipe: { kind: "concat" } }, segment: undefined });
  const b = excerpt({ id: "b", derived: { from: "a", recipe: { kind: "concat" } }, segment: undefined });
  assert.ok(errorsOf(manifest(a, b)).some((e) => /cycle/.test(e)));
});

const goodManifest = JSON.stringify(manifest(source(), excerpt()));
const member = (over = {}) =>
  source({ id: "corpus-utt", url: "https://example.org/corpus/test.tar.gz", file: "utt-0001.flac", member: { path: "corpus/test/utt-0001.flac", within: 4_000_000 }, ...over });
const trans = (over = {}) => member({ id: "corpus-trans", file: "utt.trans.txt", member: { path: "corpus/test/utt.trans.txt", within: 4_000_000 }, ...over });

test("member items: a plain path inside a .tar.gz or .zip url, read at most `within` bytes", () => {
  assert.deepEqual(errorsOf(manifest(member(), member({ id: "z", url: "https://example.org/a.zip", member: { path: "w/x.xml", within: 1000 } }))), []);
  const cases = [
    [member({ member: { path: "../etc/x", within: 4_000_000 } }), /member path/],
    [member({ member: { path: "/abs/x", within: 4_000_000 } }), /member path/],
    [member({ member: { path: "a/x", within: 10 } }), /within/],
    [member({ member: { path: "a/x" } }), /within/],
    [member({ member: { path: "a/x", within: 4_000_000, extra: 1 } }), /member has an unknown key extra/],
    [member({ url: "https://example.org/corpus/test.flac" }), /member.*\.tar\.gz/],
    [excerpt({ member: { path: "a/x", within: 4_000_000 } }), /member.*only with a url/],
  ];
  for (const [item, re] of cases) {
    const errs = errorsOf(manifest(source(), item));
    assert.ok(errs.some((e) => re.test(e)), `${JSON.stringify(item.member)}: ${errs.join("; ")}`);
  }
});

const words = (recipe, over = {}) => ({ ...excerpt({ id: "words", file: "words.json", segment: undefined, derived: { from: ["corpus-trans", "corpus-utt"], recipe } }), ...over });

test("utterances and amiWords recipes: a transcript among the sources, an asset id (a task's <tag> allowed), segments", () => {
  const ok = [
    words({ kind: "utterances", transcript: "corpus-trans", asset: "a1_<tag>" }),
    words({ kind: "utterances", transcript: "corpus-trans", assets: ["a2_<tag>"] }),
    words({ kind: "amiWords", asset: "a1_<tag>", speakers: { "corpus-trans": "PM", "corpus-utt": "ID" } }, { segment: { startUs: 0, endUs: 120_000_000 } }),
    words({ kind: "amiWords", asset: "a1_<tag>", meetings: "corpus-trans" }),
    words({ kind: "srt" }, { file: "cues.srt", derived: { from: "corpus-trans", recipe: { kind: "srt" } } }),
  ];
  for (const w of ok) assert.deepEqual(errorsOf(manifest(member(), trans(), w)), [], JSON.stringify(w.derived.recipe));
  const cases = [
    [words({ kind: "utterances", transcript: "nope", asset: "a1" }), /transcript must be one of its sources/],
    [words({ kind: "utterances", transcript: "corpus-trans" }), /exactly one of asset or assets/],
    [words({ kind: "utterances", transcript: "corpus-trans", asset: "a1", assets: ["a1"] }), /exactly one of asset or assets/],
    [words({ kind: "utterances", transcript: "corpus-trans", assets: ["a1", "a2"] }), /one asset per utterance/],
    [words({ kind: "utterances", transcript: "corpus-trans", asset: "a1 <x>" }), /asset/],
    [words({ kind: "amiWords", asset: "a1_<tag>x", speakers: { "corpus-trans": "PM", "corpus-utt": "ID" } }), /asset/],
    [words({ kind: "concat" }, { segment: { startUs: 0, endUs: 1 } }), /segment is only for/],
    [words({ kind: "amiWords", asset: "a1_<tag>", meetings: "nope" }), /amiWords.meetings must be one of its sources/],
    [words({ kind: "amiWords", asset: "a1_<tag>", meetings: "corpus-trans", speakers: { "corpus-trans": "PM", "corpus-utt": "ID" } }), /exactly one of speakers or meetings/],
    [words({ kind: "amiWords", asset: "a1_<tag>" }), /exactly one of speakers or meetings/],
    [words({ kind: "srt" }), /srt is made from one word table/],
    [words({ kind: "srt", asset: "a1" }), /unknown key asset/],
  ];
  for (const [w, re] of cases) {
    const errs = errorsOf(manifest(member(), trans(), w));
    assert.ok(errs.some((e) => re.test(e)), `${JSON.stringify(w.derived.recipe)}: ${errs.join("; ")}`);
  }
});

test("a task's word table must be a manifest item too", () => {
  const root = fixtureRoot({
    "evals/fixtures.json": goodManifest,
    "evals/tasks/w/task.json": JSON.stringify({ v: 1, id: "w", fixtures: [], words: { source: "fixture", fixture: "no-words" } }),
  });
  assert.deepEqual(checkEvalFixtures(root, { today: "2026-11-18" }), ["evals/tasks/w/task.json: word table no-words is not in evals/fixtures.json"]);
});


const task = (refs) => JSON.stringify({ v: 1, id: "t", fixtures: refs.map((ref) => ({ ref, as: `${ref}.mp4` })) });

test("gate_refuses_task_fixture_not_in_manifest", () => {
  const root = fixtureRoot({
    "evals/fixtures.json": goodManifest,
    "evals/tasks/reframe/task.json": task(["film-excerpt"]),
    "evals/tasks/broken/task.json": task(["film-excerpt", "not-pinned"]),
  });
  const errs = checkEvalFixtures(root, { today: "2026-11-18" });
  assert.deepEqual(errs, ["evals/tasks/broken/task.json: fixture not-pinned is not in evals/fixtures.json"]);
  const bad = fixtureRoot({ "evals/fixtures.json": goodManifest, "evals/tasks/x/task.json": "{" });
  assert.ok(checkEvalFixtures(bad, { today: "2026-11-18" }).some((e) => /evals\/tasks\/x\/task.json: not JSON/.test(e)));
});

test("gate_refuses_media_in_tree: media and corpus files in a tracked path fail, archive/ is fine", () => {
  const root = fixtureRoot({
    "evals/fixtures.json": goodManifest,
    "evals/tasks/reframe/clip.MP4": "x",
    "testdata/tone.wav": "x",
    "testdata/speech.flac": "x",
    "testdata/LibriSpeech.tar.gz": "x",
    "testdata/ES2002a.A.words.xml": "<w/>",
    "testdata/1089-134686.trans.txt": "x",
    "packages/eval/src/fixtures.ts": "export {};",
    "docs/notes.md": "mp4",
    "archive/evals/cache/clip.mp4": "x",
  });
  const errs = checkEvalFixtures(root, { today: "2026-11-18" });
  assert.deepEqual(errs.sort(), [
    "evals/tasks/reframe/clip.MP4: media or corpus file in a tracked path (fixtures live in the cache, FIN_MEDIA_FIXTURES)",
    "testdata/1089-134686.trans.txt: media or corpus file in a tracked path (fixtures live in the cache, FIN_MEDIA_FIXTURES)",
    "testdata/ES2002a.A.words.xml: media or corpus file in a tracked path (fixtures live in the cache, FIN_MEDIA_FIXTURES)",
    "testdata/LibriSpeech.tar.gz: media or corpus file in a tracked path (fixtures live in the cache, FIN_MEDIA_FIXTURES)",
    "testdata/speech.flac: media or corpus file in a tracked path (fixtures live in the cache, FIN_MEDIA_FIXTURES)",
    "testdata/tone.wav: media or corpus file in a tracked path (fixtures live in the cache, FIN_MEDIA_FIXTURES)",
  ]);
});

test("a missing manifest fails; the CLI exits 1 with the errors and 0 when clean", () => {
  assert.deepEqual(checkEvalFixtures(fixtureRoot({ "README.md": "x" })), ["evals/fixtures.json: missing"]);
  const clean = runGate("check-eval-fixtures.mjs", ["--root", fixtureRoot({ "evals/fixtures.json": goodManifest })]);
  assert.equal(clean.code, 0, clean.out);
  const dirty = runGate("check-eval-fixtures.mjs", ["--root", fixtureRoot({ "evals/fixtures.json": goodManifest, "a.mov": "x" })]);
  assert.equal(dirty.code, 1);
  assert.match(dirty.out, /a\.mov: media or corpus file/);
});

test("gate_refuses_more_media: ogv, mpg, mpeg, 3gp and the corpus text files MLS and AMI ship", () => {
  const root = fixtureRoot({
    "evals/fixtures.json": goodManifest,
    "testdata/a.ogv": "x",
    "testdata/b.MPG": "x",
    "testdata/c.mpeg": "x",
    "testdata/d.3gp": "x",
    "testdata/mls/train/transcripts.txt": "x",
    "testdata/mls/train/segments.txt": "x",
    "testdata/ami/ES2002a.A.words.xml": "<w/>",
    "docs/transcripts.md": "x",
    "archive/mls/transcripts.txt": "x",
  });
  const flagged = checkEvalFixtures(root, { today: "2026-11-18" }).map((e) => e.split(":")[0]);
  assert.deepEqual(flagged.sort(), ["testdata/a.ogv", "testdata/ami/ES2002a.A.words.xml", "testdata/b.MPG", "testdata/c.mpeg", "testdata/d.3gp", "testdata/mls/train/segments.txt", "testdata/mls/train/transcripts.txt"]);
});

test("gate_refuses_large_file: a tracked file over 5 MB fails outside archive/, 5 MB itself and archive/ pass", () => {
  const MB5 = 5 * 1024 * 1024;
  const root = fixtureRoot({
    "evals/fixtures.json": goodManifest,
    "data/blob.bin": Buffer.alloc(MB5 + 1),
    "data/exactly.bin": Buffer.alloc(MB5),
    "archive/big.bin": Buffer.alloc(MB5 + 1),
  });
  const errs = checkEvalFixtures(root, { today: "2026-11-18" });
  assert.equal(errs.length, 1);
  assert.match(errs[0], /^data\/blob\.bin: .*over 5 MB/);
});

test("gate_allows_declaration_files: .d.mts is TypeScript, an .mts transport stream is still media", () => {
  const root = fixtureRoot({ "evals/fixtures.json": goodManifest, "scripts/check-eval-fixtures.d.mts": "export {};", "testdata/clip.mts": "x" });
  assert.deepEqual(checkEvalFixtures(root, { today: "2026-11-18" }).map((e) => e.split(":")[0]), ["testdata/clip.mts"]);
});

// Codec conformance vectors: the one folder where committed media is allowed (owner decision
// 2026-11-19), listed in its MANIFEST.json under a per-file and a total cap.
const VEC = "crates/fin-codecs/tests/data/vp9";
const KIB = 1024;
const sha = (buf) => createHash("sha256").update(buf).digest("hex");
const entry = (file, buf, over = {}) => ({
  file,
  url: `https://storage.googleapis.com/downloads.webmproject.org/test_data/libvpx/${file}`,
  licence: "BSD-3-Clause",
  licensor: "libvpx (WebM project)",
  sha256: sha(buf),
  bytes: buf.length,
  ...over,
});
/** A tree with `media` ({name: Buffer}) in `dir`, a manifest listing `entries` (default: all of them) and `extra` files. */
function vectorTree(media, { entries, dir = VEC, extra = {}, rawManifest } = {}) {
  const listed = entries ?? Object.entries(media).map(([f, b]) => entry(f, b));
  const files = { "evals/fixtures.json": goodManifest, ...extra };
  for (const [f, b] of Object.entries(media)) files[`${dir}/${f}`] = b;
  files[`${VEC}/MANIFEST.json`] = rawManifest ?? JSON.stringify({ v: 1, vectors: listed });
  return fixtureRoot(files);
}
const gate = (root) => checkEvalFixtures(root, { today: "2026-11-18" });
const clip = Buffer.from("vp9 clip bytes");

test("conformance_vector_with_manifest_entry_passes", () => {
  const media = { "a.webm": clip, "b.webm": Buffer.alloc(256 * KIB, 7) }; // exactly the per-file cap
  assert.deepEqual(gate(vectorTree(media, { extra: { [`${VEC}/a.webm.md5`]: "x", [`${VEC}/SHA1SUMS`]: "x", [`${VEC}/README.md`]: "x" } })), []);
});

test("conformance_vector_without_entry_refused: a media file with no entry, and a missing or malformed manifest", () => {
  const unlisted = gate(vectorTree({ "a.webm": clip, "b.webm": Buffer.from("other") }, { entries: [entry("a.webm", clip)] }));
  assert.deepEqual(unlisted, [`${VEC}/b.webm: conformance vector has no entry in ${VEC}/MANIFEST.json`]);
  const none = gate(fixtureRoot({ "evals/fixtures.json": goodManifest, [`${VEC}/a.webm`]: clip }));
  assert.ok(none.some((e) => e.startsWith(`${VEC}/MANIFEST.json: missing`)), none.join("; "));
  assert.ok(none.some((e) => e === `${VEC}/a.webm: conformance vector has no entry in ${VEC}/MANIFEST.json`), none.join("; "));
  for (const raw of ["{", JSON.stringify({ v: 2, vectors: [] }), JSON.stringify({ v: 1 }), JSON.stringify({ v: 1, vectors: [null] }), "[]"]) {
    const errs = gate(vectorTree({ "a.webm": clip }, { rawManifest: raw }));
    assert.ok(errs.some((e) => e.startsWith(`${VEC}/MANIFEST.json: `)), `${raw}: ${errs.join("; ")}`);
    assert.ok(errs.length > 0);
  }
});

test("conformance_vector_hash_or_size_mismatch_refused: also an off-list licence, a bad url or a stray key", () => {
  const bad = (over) => gate(vectorTree({ "a.webm": clip }, { entries: [entry("a.webm", clip, over)] }));
  assert.ok(bad({ sha256: sha(Buffer.from("tampered")) }).some((e) => /a\.webm: sha256 does not match/.test(e)));
  assert.ok(bad({ bytes: clip.length + 1 }).some((e) => /a\.webm: bytes .* does not match/.test(e)));
  assert.ok(bad({ sha256: "abc" }).some((e) => /sha256/.test(e)));
  for (const licence of ["MIT", "CC-BY-4.0", "BSD-2-Clause", "GPL-2.0-only"]) {
    assert.ok(bad({ licence }).some((e) => /a\.webm: licence .* not on the allow-list \(BSD-3-Clause\)/.test(e)), licence);
  }
  assert.ok(bad({ licensor: "" }).some((e) => /licensor/.test(e)));
  assert.ok(bad({ url: "http://example.org/a.webm" }).some((e) => /url/.test(e)));
  assert.ok(bad({ extra: 1 }).some((e) => /unknown key extra/.test(e)));
  assert.ok(gate(vectorTree({ "a.webm": clip }, { entries: [entry("a.webm", clip), entry("a.webm", clip)] })).some((e) => /listed twice/.test(e)));
  assert.deepEqual(bad({}), []);
});

test("conformance_vector_over_cap_refused: per file (256 KiB) and in total (2 MiB)", () => {
  const big = Buffer.alloc(256 * KIB + 1, 1);
  const one = gate(vectorTree({ "big.webm": big }));
  assert.deepEqual(one, [`${VEC}/big.webm: ${big.length} bytes is over the 256 KiB cap for a conformance vector`]);
  // Nine files of 256 KiB are 2.25 MiB: each is within its cap, the sum is not.
  const nine = Object.fromEntries(Array.from({ length: 9 }, (_, i) => [`v${i}.webm`, Buffer.alloc(256 * KIB, i)]));
  const total = gate(vectorTree(nine));
  assert.deepEqual(total, [`${VEC}: 9 conformance vectors total ${9 * 256 * KIB} bytes, over the 2 MiB cap`]);
  const eight = Object.fromEntries(Object.entries(nine).slice(0, 8)); // exactly 2 MiB
  assert.deepEqual(gate(vectorTree(eight)), []);
});

test("conformance_manifest_entry_without_file_refused", () => {
  const errs = gate(vectorTree({ "a.webm": clip }, { entries: [entry("a.webm", clip), entry("gone.webm", Buffer.from("gone"))] }));
  assert.deepEqual(errs, [`${VEC}/MANIFEST.json: gone.webm is listed but ${VEC}/gone.webm does not exist`]);
  const empty = gate(fixtureRoot({ "evals/fixtures.json": goodManifest, [`${VEC}/MANIFEST.json`]: JSON.stringify({ v: 1, vectors: [entry("gone.webm", clip)] }) }));
  assert.equal(empty.length, 1);
  assert.match(empty[0], /gone\.webm is listed but/);
});

test("media_elsewhere_still_refused: other folders, subfolders and lookalike paths, listed or not", () => {
  const refused = (f) => `${f}: media or corpus file in a tracked path (fixtures live in the cache, FIN_MEDIA_FIXTURES)`;
  const elsewhere = [
    "crates/fin-codecs/tests/data/a.webm",
    `${VEC}/sub/a.webm`,
    `${VEC}/nested/deeper/a.webm`,
    "crates/fin-codecs/tests/data/vp9x/a.webm",
    "crates/other/tests/data/vp9/a.webm",
    "crates/fin-codecs/tests/data/VP9/a.webm",
    "crates/fin-codecs/tests/data/vp9-extra/a.webm",
    "vp9/a.webm",
    "a.webm",
  ];
  for (const f of elsewhere) {
    // Even with a matching entry in the real folder's manifest, a copy elsewhere is refused.
    const root = fixtureRoot({ "evals/fixtures.json": goodManifest, [f]: clip, [`${VEC}/MANIFEST.json`]: JSON.stringify({ v: 1, vectors: [entry("a.webm", clip)] }) });
    const errs = gate(root).filter((e) => e.startsWith(f));
    assert.deepEqual(errs, [refused(f)], f);
  }
  // Other media types in the allowed folder are listed the same way; a non-listed one is still refused.
  assert.ok(gate(vectorTree({ "a.mp4": clip }, { entries: [] })).some((e) => e.startsWith(`${VEC}/a.mp4: conformance vector has no entry`)));
  // The manifest and the text files are not media.
  assert.deepEqual(gate(vectorTree({}, { entries: [], extra: { [`${VEC}/README.md`]: "x", [`${VEC}/SHA1SUMS`]: "x" } })), []);
});

/** `root` as a git checkout, archive/ ignored, every other file staged (symlinks as links); `force`: archive/ too. */
function gitTree(root, force = false) {
  const git = (...a) => assert.equal(spawnSync("git", a, { cwd: root, encoding: "utf8" }).status, 0, a.join(" "));
  git("init", "-q");
  writeFileSync(join(root, ".gitignore"), "archive/\n");
  git("add", "-A", ...(force ? ["-f"] : []));
  return root;
}

test("conformance_vector_symlink_refused: a vector or the manifest that is a link, not a regular file", { skip: NO_LINKS }, () => {
  const root = vectorTree({ "a.webm": clip });
  // The link's target is local scratch (ignored): a clean checkout has a dangling link.
  mkdirSync(join(root, "archive"));
  writeFileSync(join(root, "archive/b.webm"), clip);
  symlinkSync("../../../../../archive/b.webm", join(root, `${VEC}/b.webm`));
  writeFileSync(join(root, `${VEC}/MANIFEST.json`), JSON.stringify({ v: 1, vectors: [entry("a.webm", clip), entry("b.webm", clip)] }));
  const errs = gate(gitTree(root));
  assert.ok(errs.includes(`${VEC}/b.webm: conformance vector is not a regular file`), errs.join("\n"));
  const linked = vectorTree({ "a.webm": clip }, { rawManifest: "{}" });
  mkdirSync(join(linked, "archive"));
  writeFileSync(join(linked, "archive/real.json"), JSON.stringify({ v: 1, vectors: [entry("a.webm", clip)] }));
  const m = join(linked, `${VEC}/MANIFEST.json`);
  rmSync(m);
  symlinkSync("../../../../../archive/real.json", m);
  assert.deepEqual(gate(gitTree(linked)), [`${VEC}/MANIFEST.json: not a regular file`]);
});

test("tracked_archive_media_refused: archive/ is exempt only while it is not tracked", () => {
  const root = fixtureRoot({ "evals/fixtures.json": goodManifest, "archive/clip.webm": clip });
  assert.deepEqual(gate(root), []); // a plain folder: archive/ is scratch
  assert.deepEqual(gate(gitTree(root, true)), ["archive/clip.webm: media or corpus file in a tracked path (fixtures live in the cache, FIN_MEDIA_FIXTURES)"]);
});

test("the real tree passes the gate, vectors included", () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  assert.deepEqual(checkEvalFixtures(root), []);
});
