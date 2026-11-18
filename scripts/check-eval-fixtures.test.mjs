import { test } from "node:test";
import assert from "node:assert/strict";
import { checkEvalFixtures, checkManifest } from "./check-eval-fixtures.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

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
