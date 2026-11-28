import { test } from "node:test";
import assert from "node:assert/strict";
import { checkCorpora, checkLock, checkOrtPin, pinnedUrl, setDigest } from "./check-model-pins.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const C1 = "1".repeat(40);
const C2 = "2".repeat(40);
const C3 = "3".repeat(40);
const H = (c) => c.repeat(64);
const hasCard = () => true;
const at = (v) => (Array.isArray(v) ? v.join("\n") : v);

function upstreamRow() {
  return {
    id: "silero-vad",
    purpose: "vad",
    source: "upstream",
    upstream: { host: "github", repo: "snakers4/silero-vad", commit: C1, tag: "v6.2.3" },
    licenceReadAt: { commit: C1, date: "2026-11-16", licence: "MIT" },
    license: "MIT",
    attribution: "Silero VAD, Copyright (c) 2020-present Silero Team",
    card: "cards/silero-vad.md",
    neededFor: "all",
    form: "url",
    sha256: H("a"),
    bytes: 10,
    files: [{ name: "silero_vad.onnx", url: `https://raw.githubusercontent.com/snakers4/silero-vad/${C1}/src/silero_vad/data/silero_vad.onnx`, sha256: H("a"), bytes: 10 }],
    commitDate: "2026-09-23T11:31:26Z",
  };
}

const upstreamNemo = () => [{ name: "parakeet-tdt-0.6b-v2.nemo", url: `https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2/resolve/${C2}/parakeet-tdt-0.6b-v2.nemo`, sha256: H("b"), bytes: 99 }];

function pendingRow() {
  return {
    id: "parakeet-tdt-0.6b-v2",
    purpose: "asr:en",
    source: "converted",
    upstream: { host: "huggingface", repo: "nvidia/parakeet-tdt-0.6b-v2", commit: C2 },
    licenceReadAt: { commit: C2, date: "2026-11-16", licence: "CC-BY-4.0" },
    license: "CC-BY-4.0",
    attribution: "Parakeet-TDT 0.6B v2 by NVIDIA, CC-BY-4.0; converted to ONNX by Finisher",
    card: "cards/parakeet-tdt-0.6b-v2.md",
    neededFor: ["en"],
    sha256: null,
    bytes: null,
    files: [],
    commitDate: null,
    conversion: {
      state: "pendingPublication",
      upstreamCommit: C2,
      upstreamFiles: upstreamNemo(),
      script: { path: "scripts/models/convert/convert.py", commit: null },
      tools: null,
      outputs: null,
      published: null,
    },
  };
}

function publishedRow() {
  const outputs = [
    { name: "encoder.onnx", sha256: H("c"), bytes: 5 },
    { name: "decoder_joint.onnx", sha256: H("d"), bytes: 7 },
  ];
  const repo = "finisher-models/parakeet-tdt-0.6b-v2-onnx";
  const files = outputs.map((o) => ({ ...o, url: `https://huggingface.co/${repo}/resolve/${C3}/${o.name}` }));
  return {
    ...pendingRow(),
    form: "files",
    sha256: setDigest(files),
    bytes: 12,
    files,
    commitDate: "2026-11-20T10:00:00Z",
    conversion: {
      state: "published",
      upstreamCommit: C2,
      upstreamFiles: upstreamNemo(),
      script: { path: "scripts/models/convert/convert.py", commit: C1 },
      tools: { torch: "2.9.1", nemo_toolkit: "2.6.0", onnx: "1.19.1" },
      outputs,
      published: { host: "huggingface", repo, commit: C3 },
    },
  };
}

const lock = (...models) => ({ lockVersion: 1, models });
const check = (l, opts = {}) => checkLock(l, { hasCard, manifest: null, ...opts });

test("accepts_the_lock: an upstream row, a pending conversion and a published conversion pass", () => {
  assert.deepEqual(check(lock(upstreamRow(), pendingRow(), { ...publishedRow(), id: "parakeet-2" })), []);
});

test("refuses_unpinned_url: a branch, a short commit, another commit, another repository or plain http", () => {
  for (const url of [
    "https://raw.githubusercontent.com/snakers4/silero-vad/master/src/silero_vad/data/silero_vad.onnx",
    `https://raw.githubusercontent.com/snakers4/silero-vad/${C1.slice(0, 8)}/silero_vad.onnx`,
    `https://raw.githubusercontent.com/snakers4/silero-vad/${C2}/silero_vad.onnx`,
    `https://raw.githubusercontent.com/someone/silero-vad/${C1}/silero_vad.onnx`,
    `http://raw.githubusercontent.com/snakers4/silero-vad/${C1}/silero_vad.onnx`,
    `https://example.com/snakers4/silero-vad/${C1}/silero_vad.onnx`,
  ]) {
    const r = upstreamRow();
    r.files[0].url = url;
    assert.match(at(check(lock(r))), /MODEL_PIN_URL/, url);
  }
  const p = publishedRow();
  p.files[0].url = p.files[0].url.replace(C3, "main");
  assert.match(at(check(lock(p))), /MODEL_PIN_URL/);
});

test("refuses_short_sha: a file or row SHA-256 that is not 64 lower-case hex, and bytes that are not positive", () => {
  const r = upstreamRow();
  r.files[0].sha256 = "abc123";
  assert.match(at(check(lock(r))), /MODEL_PIN_SHA/);
  const u = upstreamRow();
  u.upstream.commit = u.licenceReadAt.commit = "1234567";
  assert.match(at(check(lock(u))), /MODEL_PIN_COMMIT/);
  const b = upstreamRow();
  b.files[0].bytes = b.bytes = 0;
  assert.match(at(check(lock(b))), /MODEL_PIN_BYTES/);
  const d = upstreamRow();
  d.sha256 = H("f");
  assert.match(at(check(lock(d))), /MODEL_PIN_SHA: silero-vad: the row's sha256/);
  const s = publishedRow();
  s.sha256 = H("e");
  assert.match(at(check(lock(s))), /MODEL_PIN_SHA: parakeet-tdt-0.6b-v2: the row's sha256/);
});

test("refuses_licence_off_list: CC-BY-NC-4.0 and OpenRAIL are refused, so is a missing licence", () => {
  for (const lic of ["CC-BY-NC-4.0", "OpenRAIL", "other", ""]) {
    const r = upstreamRow();
    r.license = r.licenceReadAt.licence = lic;
    assert.match(at(check(lock(r))), /MODEL_PIN_LICENCE/, lic);
  }
});

test("refuses_cc_by_without_attribution", () => {
  const r = pendingRow();
  r.attribution = "";
  assert.match(at(check(lock(r))), /MODEL_PIN_ATTRIBUTION/);
  delete r.attribution;
  assert.match(at(check(lock(r))), /MODEL_PIN_ATTRIBUTION/);
});

test("refuses_missing_card", () => {
  const out = check(lock(upstreamRow()), { hasCard: (p) => p !== "cards/silero-vad.md" });
  assert.match(at(out), /MODEL_PIN_CARD: silero-vad/);
  const r = upstreamRow();
  r.card = "../../../etc/passwd";
  assert.match(at(check(lock(r))), /MODEL_PIN_CARD/);
});

test("licence_read_at_upstream_commit: a licence read at another commit, a converted row's included, is refused", () => {
  const r = upstreamRow();
  r.licenceReadAt.commit = C2;
  assert.match(at(check(lock(r))), /MODEL_PIN_LICENCE_READ: silero-vad/);
  const p = publishedRow();
  p.licenceReadAt.commit = C3; // the published repository's commit, not the upstream one
  assert.match(at(check(lock(p))), /MODEL_PIN_LICENCE_READ: parakeet-tdt-0.6b-v2/);
  const l = upstreamRow();
  l.licenceReadAt.licence = "Apache-2.0";
  assert.match(at(check(lock(l))), /MODEL_PIN_LICENCE_READ/);
  const d = upstreamRow();
  delete d.licenceReadAt.date;
  assert.match(at(check(lock(d))), /MODEL_PIN_LICENCE_READ/);
});

test("converted_row_needs_its_conversion_record: upstream commit and SHA-256, the script commit and the published commit", () => {
  const cases = [
    (r) => delete r.conversion,
    (r) => (r.conversion.upstreamCommit = C1),
    (r) => (r.conversion.upstreamFiles = []),
    (r) => (r.conversion.upstreamFiles[0].sha256 = "x"),
    (r) => (r.conversion.script.commit = null),
    (r) => (r.conversion.script.path = "archive/convert.py"),
    (r) => (r.conversion.tools = null),
    (r) => (r.conversion.published = null),
    (r) => (r.conversion.published.commit = "main"),
    (r) => (r.conversion.outputs[0].sha256 = H("9")),
    (r) => (r.conversion.state = "done"),
    (r) => (r.commitDate = null),
  ];
  for (const [i, mutate] of cases.entries()) {
    const r = publishedRow();
    mutate(r);
    assert.match(at(check(lock(r))), /MODEL_PIN_(CONVERSION|URL|SHA|COMMIT)/, `case ${i}`);
  }
  // An upstream row carries no conversion record.
  const u = upstreamRow();
  u.conversion = pendingRow().conversion;
  assert.match(at(check(lock(u))), /MODEL_PIN_CONVERSION/);
});

test("a pending conversion is half-filled never: no files, digest or published repository before publication", () => {
  for (const mutate of [
    (r) => (r.files = publishedRow().files),
    (r) => (r.sha256 = H("a")),
    (r) => (r.conversion.published = publishedRow().conversion.published),
  ]) {
    const r = pendingRow();
    mutate(r);
    assert.match(at(check(lock(r))), /MODEL_PIN_CONVERSION/);
  }
});

const manifest = (languages, models = ["silero-vad", "parakeet-tdt-0.6b-v2"]) => ({
  contributes: { analyzers: [{ id: "transcript", models, appliesTo: languages === undefined ? { media: ["audio"] } : { languages, media: ["audio"] } }] },
});

test("pending_conversion_ships_nothing: allowed with no manifest, an empty language list or languages it is not needed for", () => {
  const l = lock(upstreamRow(), pendingRow());
  assert.deepEqual(check(l, { manifest: null }), []);
  assert.deepEqual(check(l, { manifest: manifest([]) }), []);
  assert.deepEqual(check(l, { manifest: manifest(["uk", "de"]) }), [], "Parakeet is needed for en only");
  assert.deepEqual(check(l, { manifest: manifest(["en"], ["silero-vad"]) }), [], "no analyzer lists it");
});

test("pending_conversion_refused_once_shipped: a language that needs it, or languages absent (any language)", () => {
  const l = lock(upstreamRow(), pendingRow());
  assert.match(at(check(l, { manifest: manifest(["en"]) })), /MODEL_PIN_UNPUBLISHED: parakeet-tdt-0.6b-v2/);
  assert.match(at(check(l, { manifest: manifest(undefined) })), /MODEL_PIN_UNPUBLISHED: parakeet-tdt-0.6b-v2/);
  const w = { ...pendingRow(), id: "whisper", neededFor: { except: ["en"] } };
  assert.deepEqual(check(lock(w), { manifest: manifest(["en"], ["whisper"]) }), []);
  assert.match(at(check(lock(w), { manifest: manifest(["en", "uk"], ["whisper"]) })), /MODEL_PIN_UNPUBLISHED: whisper/);
  const a = { ...pendingRow(), id: "aligner", neededFor: "all" };
  assert.match(at(check(lock(a), { manifest: manifest(["uk"], ["aligner"]) })), /MODEL_PIN_UNPUBLISHED: aligner/);
  // A manifest analyzer naming a model the lock does not pin is refused too.
  assert.match(at(check(lock(upstreamRow()), { manifest: manifest([], ["nope"]) })), /MODEL_PIN_UNKNOWN: nope/);
});

test("manifest_model_languages_match_needed_for (8C Task 29): all is absent, a list the same list, except the rest", () => {
  const only = (out) => out.filter((m) => m.startsWith("MODEL_PIN_LANGUAGES"));
  const l = lock({ ...upstreamRow(), id: "vad", neededFor: "all" }, { ...upstreamRow(), id: "asr-en", neededFor: ["en"] }, { ...upstreamRow(), id: "asr", neededFor: { except: ["en"] } });
  const m = (vad, en, rest) => ({ models: [{ id: "vad", ...vad }, { id: "asr-en", ...en }, { id: "asr", ...rest }], contributes: { analyzers: [] } });
  assert.deepEqual(only(check(l, { manifest: m({}, { languages: ["en"] }, { languages: ["uk", "de"] }) })), []);
  // "all" lists none; a list is the same list; except is every other language the package names.
  assert.match(at(only(check(l, { manifest: m({ languages: ["en"] }, { languages: ["en"] }, { languages: ["uk"] }) }))), /MODEL_PIN_LANGUAGES: vad/);
  assert.match(at(only(check(l, { manifest: m({}, { languages: ["en", "de"] }, { languages: ["uk", "de"] }) }))), /MODEL_PIN_LANGUAGES: asr-en/);
  assert.match(at(only(check(l, { manifest: m({}, {}, { languages: ["uk"] }) }))), /MODEL_PIN_LANGUAGES: asr-en/);
  assert.match(at(only(check(l, { manifest: m({}, { languages: ["en"] }, { languages: ["en", "uk"] }) }))), /MODEL_PIN_LANGUAGES: asr/);
  assert.match(at(only(check(l, { manifest: m({}, { languages: ["en"] }, {}) }))), /MODEL_PIN_LANGUAGES: asr/);
  // A language an analyzer offers is in the package's languages too: the except row must list it.
  const offered = { ...m({}, { languages: ["en"] }, { languages: ["uk"] }), contributes: { analyzers: [{ id: "s", models: [], appliesTo: { languages: ["en", "uk", "fr"], media: ["audio"] } }] } };
  assert.match(at(only(check(l, { manifest: offered }))), /MODEL_PIN_LANGUAGES: asr.*fr/);
});

test("an except row is checked against the package's other models and analyzers (8C Task 29 re-check O1)", async () => {
  const { readFileSync } = await import("node:fs");
  const { join } = await import("node:path");
  const dir = join(import.meta.dirname, "..", "resources", "plugins", "bundled", "speech");
  const shippedLock = JSON.parse(readFileSync(join(dir, "models.lock.json"), "utf8"));
  const shipped = JSON.parse(readFileSync(join(dir, "finisher-plugin.json"), "utf8"));
  const only = (out) => out.filter((m) => m.startsWith("MODEL_PIN_LANGUAGES"));
  const run = (manifest) => only(checkLock(shippedLock, { hasCard: () => true, manifest }));
  // The shipped package passes as it is (its analyzer offers no language yet, so whisper's list
  // is checked only for not naming the excepted en).
  assert.deepEqual(run(shipped), []);
  // Once its analyzer offers the six (as Task 25's pass will), whisper must list the other five.
  const offering = (whisper) => ({
    ...shipped,
    contributes: { analyzers: shipped.contributes.analyzers.map((a) => ({ ...a, appliesTo: { ...a.appliesTo, languages: ["en", "uk", "de", "es", "fr", "pt"] } })) },
    models: shipped.models.map((m) => (m.id === "whisper-large-v3-turbo" ? { ...m, languages: whisper } : m)),
  });
  assert.deepEqual(run(offering(["uk", "de", "es", "fr", "pt"])), []);
  assert.match(at(run(offering(["uk"]))), /MODEL_PIN_LANGUAGES: whisper-large-v3-turbo/);
  assert.match(at(run(offering(["uk", "de", "es", "fr", "pt", "it"]))), /MODEL_PIN_LANGUAGES: whisper-large-v3-turbo/);
  // Naming the excepted language is refused even while nothing else names one.
  const named = { ...shipped, models: shipped.models.map((m) => (m.id === "whisper-large-v3-turbo" ? { ...m, languages: ["en", "uk"] } : m)) };
  assert.match(at(run(named)), /MODEL_PIN_LANGUAGES: whisper-large-v3-turbo/);
});

test("duplicate ids, a bad neededFor and an unknown source are refused", () => {
  assert.match(at(check(lock(upstreamRow(), upstreamRow()))), /MODEL_PIN_ID/);
  const n = upstreamRow();
  n.neededFor = "en";
  assert.match(at(check(lock(n))), /MODEL_PIN_NEEDED_FOR/);
  const s = upstreamRow();
  s.source = "thirdParty";
  assert.match(at(check(lock(s))), /MODEL_PIN_SOURCE/);
});

const CARGO = 'ort = { version = "=2.0.0-rc.15", default-features = false, features = ["std", "load-dynamic", "api-31"] }\n';
function ortPin() {
  const plat = (p, archive, lib) => ({
    archive,
    url: `https://github.com/microsoft/onnxruntime/releases/download/v1.31.0/${archive}`,
    sha256: H("1"),
    bytes: 100,
    lib,
    libSha256: H("2"),
    libBytes: 50,
    notices: { [`${lib.split("/")[0]}/LICENSE`]: H("3"), [`${lib.split("/")[0]}/ThirdPartyNotices.txt`]: H("4") },
  });
  return {
    name: "ONNX Runtime",
    version: "1.31.0",
    apiVersion: 31,
    ortCrate: "=2.0.0-rc.15",
    license: "MIT",
    releaseDate: "2026-10-09T04:51:32Z",
    platforms: {
      "darwin-arm64": plat("darwin-arm64", "onnxruntime-osx-arm64-1.31.0.tgz", "onnxruntime-osx-arm64-1.31.0/lib/libonnxruntime.1.31.0.dylib"),
      "linux-arm64": plat("linux-arm64", "onnxruntime-linux-aarch64-1.31.0.tgz", "onnxruntime-linux-aarch64-1.31.0/lib/libonnxruntime.so.1.31.0"),
      "linux-x64": plat("linux-x64", "onnxruntime-linux-x64-1.31.0.tgz", "onnxruntime-linux-x64-1.31.0/lib/libonnxruntime.so.1.31.0"),
      "win32-x64": plat("win32-x64", "onnxruntime-win-x64-1.31.0.zip", "onnxruntime-win-x64-1.31.0/lib/onnxruntime.dll"),
    },
  };
}

test("the ORT pin names all four platforms, Microsoft's release URLs, and the exact ort crate pin", () => {
  assert.deepEqual(checkOrtPin(ortPin(), CARGO), []);
  const p = ortPin();
  delete p.platforms["linux-arm64"];
  assert.match(at(checkOrtPin(p, CARGO)), /ORT_PIN: linux-arm64/);
  const u = ortPin();
  u.platforms["linux-x64"].url = "https://cdn.pyke.io/0/pyke:ort-rs/ms@1.31.0/x86_64-unknown-linux-gnu.tgz";
  assert.match(at(checkOrtPin(u, CARGO)), /ORT_PIN: linux-x64: url/);
  const s = ortPin();
  s.platforms["win32-x64"].libSha256 = "x";
  assert.match(at(checkOrtPin(s, CARGO)), /ORT_PIN: win32-x64/);
  assert.match(at(checkOrtPin(ortPin(), CARGO.replace("rc.15", "rc.14"))), /ORT_PIN: Cargo.toml/);
  assert.match(at(checkOrtPin(ortPin(), CARGO.replace('"api-31"', '"download-binaries"'))), /ORT_PIN: Cargo.toml.*download-binaries/);
  assert.match(at(checkOrtPin(ortPin(), CARGO.replace("default-features = false, ", ""))), /ORT_PIN: Cargo.toml.*default-features/);
  assert.match(at(checkOrtPin({ ...ortPin(), license: "Proprietary" }, CARGO)), /ORT_PIN: licence/);
  // Backups (#791): a template whose host comes from the environment, naming the archive.
  assert.deepEqual(checkOrtPin({ ...ortPin(), backups: ["${FIN_ORT_BACKUP}/onnxruntime/${version}/${archive}"] }, CARGO), []);
  assert.match(at(checkOrtPin({ ...ortPin(), backups: ["https://forge.example/x/${archive}"] }, CARGO)), /ORT_PIN: backups/);
  assert.match(at(checkOrtPin({ ...ortPin(), backups: ["${FIN_ORT_BACKUP}/onnxruntime/1.31.0"] }, CARGO)), /ORT_PIN: backups/);
  assert.match(at(checkOrtPin({ ...ortPin(), backups: "${FIN_ORT_BACKUP}/${archive}" }, CARGO)), /ORT_PIN: backups/);
  assert.match(at(checkOrtPin({ ...ortPin(), backups: null }, CARGO)), /ORT_PIN: backups/);
  assert.match(at(checkOrtPin({ ...ortPin(), backups: ["${FIN_ORT_BACKUP}/${constructor}/${archive}"] }, CARGO)), /ORT_PIN: backups/);
  assert.match(at(checkOrtPin({ ...ortPin(), tag: "v1.30.0" }, CARGO)), /ORT_PIN: tag must be v/);
  assert.match(at(checkOrtPin({ ...ortPin(), backups: ["${FIN_ORT_BACKUP}/${ver-sion}/${archive}"] }, CARGO)), /ORT_PIN: backups/);
});

function corpora() {
  return {
    corpora: [
      {
        id: "librispeech",
        licence: "CC-BY-4.0",
        releaseDate: "2015-04-19",
        archives: [{ name: "test-clean.tar.gz", url: "https://openslr.trmal.net/resources/12/test-clean.tar.gz", sha256: H("5"), md5: "3".repeat(32), bytes: 10 }],
      },
      {
        id: "musan",
        licence: "CC-BY-4.0",
        releaseDate: "2015-10-28",
        archives: [{ name: "musan.tar.gz", url: "https://openslr.trmal.net/resources/17/musan.tar.gz", sha256: null, sha256Owed: "Task 24 hashes it on first fetch", md5: null, bytes: 10 }],
        files: [{ path: "music/fma/x.wav", licence: "CC-BY-4.0" }],
      },
    ],
  };
}

test("corpora: no NC, ND or SA anywhere, a pinned or owed SHA-256 per archive, a release date", () => {
  assert.deepEqual(checkCorpora(corpora()), []);
  for (const lic of ["CC-BY-NC-4.0", "CC-BY-SA-4.0", "CC-BY-ND-4.0", "CC-BY-NC-SA-3.0"]) {
    const c = corpora();
    c.corpora[1].files[0].licence = lic;
    assert.match(at(checkCorpora(c)), /CORPUS_PIN: musan: music\/fma\/x.wav/, lic);
    const d = corpora();
    d.corpora[0].licence = lic;
    assert.match(at(checkCorpora(d)), /CORPUS_PIN: librispeech: licence/, lic);
  }
  const o = corpora();
  delete o.corpora[1].archives[0].sha256Owed;
  assert.match(at(checkCorpora(o)), /CORPUS_PIN: musan: musan.tar.gz/);
  const r = corpora();
  delete r.corpora[0].releaseDate;
  assert.match(at(checkCorpora(r)), /CORPUS_PIN: librispeech: releaseDate/);
});

test("the gate passes on the repository's own lock, ORT pin and corpus list", () => {
  const r = runGate("./check-model-pins.mjs", []);
  assert.equal(r.code, 0, r.out);
});

test("the gate script reads a fixture tree and fails on a bad lock", () => {
  const bad = upstreamRow();
  bad.license = "CC-BY-NC-4.0";
  const root = fixtureRoot({
    "resources/plugins/bundled/speech/models.lock.json": JSON.stringify(lock(bad)),
    "resources/plugins/bundled/speech/cards/silero-vad.md": "# Silero VAD\n",
    "third_party/onnxruntime.json": JSON.stringify(ortPin()),
    "Cargo.toml": CARGO,
    "testdata/speech-gate/corpora.json": JSON.stringify(corpora()),
  });
  const r = runGate("./check-model-pins.mjs", ["--root", root]);
  assert.equal(r.code, 1);
  assert.match(r.out, /MODEL_PIN_LICENCE: silero-vad/);
});

const treeFiles = (dir, l) => ({
  [`${dir}/models.lock.json`]: JSON.stringify(l),
  [`${dir}/cards/silero-vad.md`]: "# Silero VAD\n",
  [`${dir}/cards/parakeet-tdt-0.6b-v2.md`]: "# Parakeet\n",
  "third_party/onnxruntime.json": JSON.stringify(ortPin()),
  "Cargo.toml": CARGO,
  "testdata/speech-gate/corpora.json": JSON.stringify(corpora()),
});
const MANIFEST = "resources/plugins/bundled/speech/finisher-plugin.json";

test("a staged package's lock is checked too", () => {
  const ok = fixtureRoot(treeFiles("resources/plugins/staged/speech", lock(upstreamRow(), pendingRow())));
  assert.equal(runGate("./check-model-pins.mjs", ["--root", ok]).code, 0);
  const bad = upstreamRow();
  bad.files[0].url = bad.files[0].url.replace(C1, "master");
  const r = runGate("./check-model-pins.mjs", ["--root", fixtureRoot(treeFiles("resources/plugins/staged/speech", lock(bad)))]);
  assert.equal(r.code, 1);
  assert.match(r.out, /MODEL_PIN_URL: silero-vad: .*\(resources\/plugins\/staged\/speech\/models\.lock\.json\)/);
});

test("the bundled manifest is read for a bundled lock and for a staged one: offering en ships a pending row", () => {
  for (const dir of ["resources/plugins/bundled/speech", "resources/plugins/staged/speech"]) {
    const tree = treeFiles(dir, lock(upstreamRow(), pendingRow()));
    tree[MANIFEST] = JSON.stringify(manifest(["en"]));
    const r = runGate("./check-model-pins.mjs", ["--root", fixtureRoot(tree)]);
    assert.equal(r.code, 1, dir);
    assert.match(r.out, /MODEL_PIN_UNPUBLISHED: parakeet-tdt-0.6b-v2/, dir);
    tree[MANIFEST] = JSON.stringify(manifest([]));
    assert.equal(runGate("./check-model-pins.mjs", ["--root", fixtureRoot(tree)]).code, 0, dir);
  }
});

test("a bundled manifest with analyzers or models but no lock anywhere is refused; a lock in both places too", () => {
  const tree = treeFiles("resources/plugins/staged/other", lock(upstreamRow()));
  tree[MANIFEST] = JSON.stringify(manifest([]));
  const r = runGate("./check-model-pins.mjs", ["--root", fixtureRoot(tree)]);
  assert.equal(r.code, 1);
  assert.match(r.out, /MODEL_PIN_NO_LOCK: resources\/plugins\/bundled\/speech/);
  const noModels = treeFiles("resources/plugins/staged/other", lock(upstreamRow()));
  noModels[MANIFEST] = JSON.stringify({ contributes: { styles: [] } });
  assert.equal(runGate("./check-model-pins.mjs", ["--root", fixtureRoot(noModels)]).code, 0, "a manifest without analyzers or models needs no lock");
  const both = { ...treeFiles("resources/plugins/staged/speech", lock(upstreamRow())), ...treeFiles("resources/plugins/bundled/speech", lock(upstreamRow())) };
  assert.match(runGate("./check-model-pins.mjs", ["--root", fixtureRoot(both)]).out, /MODEL_PIN_DUPLICATE_LOCK: speech/);
});

const ref = (r) => ({ id: r.id, url: r.files[0].url, sha256: r.sha256, bytes: r.bytes, license: r.license, attribution: r.attribution, purpose: "models.silero.purpose" });

test("the manifest's ModelRefs equal their lock rows: url or file set, sha256, bytes and licence", () => {
  const up = upstreamRow();
  const pub = { ...publishedRow(), id: "parakeet-2" };
  const setRef = { id: pub.id, files: pub.files.map(({ name, url, sha256, bytes }) => ({ name, url, sha256, bytes })), sha256: pub.sha256, bytes: pub.bytes, license: pub.license, attribution: pub.attribution, purpose: "p", languages: pub.neededFor };
  const m = (models) => ({ ...manifest([], [up.id]), models });
  assert.deepEqual(check(lock(up, pub), { manifest: m([ref(up), setRef]) }), []);
  const cases = [
    [(x) => (x.url = x.url.replace(C1, "master")), /MODEL_PIN_MANIFEST: silero-vad: url/],
    [(x) => (x.sha256 = H("f")), /MODEL_PIN_MANIFEST: silero-vad: sha256/],
    [(x) => (x.bytes = 11), /MODEL_PIN_MANIFEST: silero-vad: bytes/],
    [(x) => (x.license = "CC-BY-NC-4.0"), /MODEL_PIN_MANIFEST: silero-vad: license/],
    [(x) => (x.id = "nope"), /MODEL_PIN_UNKNOWN: nope/],
    [(x) => { x.files = [{ name: "silero_vad.onnx", url: x.url, sha256: x.sha256, bytes: x.bytes }]; delete x.url; }, /MODEL_PIN_MANIFEST: silero-vad: a single-file model uses the url form/],
  ];
  for (const [mutate, want] of cases) {
    const x = ref(up);
    mutate(x);
    assert.match(at(check(lock(up, pub), { manifest: m([x, setRef]) })), want, String(want));
  }
  const s = structuredClone(setRef);
  s.files[0].sha256 = H("9");
  assert.match(at(check(lock(up, pub), { manifest: m([ref(up), s]) })), /MODEL_PIN_MANIFEST: parakeet-2: files/);
  const u = { ...setRef, url: setRef.files[0].url };
  delete u.files;
  assert.match(at(check(lock(up, pub), { manifest: m([ref(up), u]) })), /MODEL_PIN_MANIFEST: parakeet-2: a file set uses the files form/);
  // A ModelRef for a model not yet published is refused whatever the languages.
  const p = pendingRow();
  const pref = { id: p.id, url: `https://huggingface.co/x/y/resolve/${C3}/m.onnx`, sha256: H("1"), bytes: 1, license: p.license, purpose: "p" };
  assert.match(at(check(lock(up, p), { manifest: m([ref(up), pref]) })), /MODEL_PIN_UNPUBLISHED: parakeet-tdt-0.6b-v2: the manifest fetches/);
});

test("pinnedUrl: plain path segments only, no traversal, query or fragment", () => {
  const base = `https://huggingface.co/a/b/resolve/${C1}/`;
  const pin = (u) => pinnedUrl(u, "huggingface", "a/b", C1);
  assert.equal(pin(`${base}model.onnx`), true);
  assert.equal(pin(`${base}onnx/model_q.onnx`), true);
  for (const u of [`${base}../x.onnx`, `${base}a/../../x`, `${base}./x`, `${base}m.onnx?download=1`, `${base}m.onnx#x`, `${base}%2e%2e/x`, `${base}a//b`, `${base}`, `${base}m onnx`])
    assert.equal(pin(u), false, u);
  assert.equal(pinnedUrl(`https://huggingface.co/a/../resolve/${C1}/m`, "huggingface", "a/..", C1), false);
});

test("corpora: an empty document, an empty list or a corpus without archives is refused", () => {
  assert.match(at(checkCorpora({})), /CORPUS_PIN: .*no corpora/);
  assert.match(at(checkCorpora({ corpora: [] })), /CORPUS_PIN: .*no corpora/);
  const c = corpora();
  c.corpora[0].archives = [];
  assert.match(at(checkCorpora(c)), /CORPUS_PIN: librispeech: no archives/);
});

test("the ORT line's default-features and features are read without its comment", () => {
  const line = 'ort = { version = "=2.0.0-rc.15", features = ["load-dynamic"] } # default-features = false\n';
  assert.match(at(checkOrtPin(ortPin(), line)), /ORT_PIN: Cargo.toml.*default-features/);
  const commented = 'ort = { version = "=2.0.0-rc.15", default-features = false, features = ["load-dynamic"] } # not "download-binaries"\n';
  assert.deepEqual(checkOrtPin(ortPin(), commented), []);
  assert.match(at(checkOrtPin(ortPin(), CARGO.replace('"api-31"', '"tls-rustls"'))), /ORT_PIN: Cargo.toml: ort enables tls-rustls/);
});

test("setDigest of a one-file set is its canonical list's digest, never the file's hash (Decision 10; the Rust vector)", () => {
  const one = [{ name: "a.onnx", sha256: "0".repeat(64), bytes: 7 }];
  // The same vector `fin_plugin_api::validate::models::set_digest` gives (tests/models_gate.rs).
  assert.equal(setDigest(one), "67c923c658292d1cf4d7a1a03fdd896873addfd59260537877cb844630f45c12");
  assert.notEqual(setDigest(one), one[0].sha256);
  assert.notEqual(setDigest([{ ...one[0], name: "b.onnx" }]), setDigest(one));
});

test("a lock row names its form: url (one file, the file's own hash) or files (the canonical-list digest, even for one file)", () => {
  // No form, or an unknown one, on a row with files.
  for (const form of [undefined, "set", null]) {
    const r = upstreamRow();
    if (form === undefined) delete r.form;
    else r.form = form;
    assert.match(at(check(lock(r))), /MODEL_PIN_FORM: silero-vad: form is url or files/, String(form));
  }
  // The url form holds exactly one file.
  const two = { ...publishedRow(), id: "parakeet-2", form: "url" };
  assert.match(at(check(lock(two))), /MODEL_PIN_FORM: parakeet-2: the url form is one file/);
  // A one-file set: its sha256 is the canonical list's digest, never the file's own hash.
  const one = upstreamRow();
  one.form = "files";
  assert.match(at(check(lock(one))), /MODEL_PIN_SHA: silero-vad: the row's sha256 is not the set digest of its files/);
  one.sha256 = setDigest(one.files);
  assert.deepEqual(check(lock(one)), []);
  // ...and the manifest's ModelRef for it uses the files form, not url.
  const m = (models) => ({ ...manifest([], [one.id]), models });
  const setRef = { id: one.id, files: one.files.map(({ name, url, sha256, bytes }) => ({ name, url, sha256, bytes })), sha256: one.sha256, bytes: one.bytes, license: one.license, attribution: one.attribution, purpose: "p" };
  assert.deepEqual(check(lock(one), { manifest: m([setRef]) }), []);
  assert.match(at(check(lock(one), { manifest: m([ref(one)]) })), /MODEL_PIN_MANIFEST: silero-vad: a file set uses the files form/);
  // A pending conversion has no form yet (nothing is published).
  const p = pendingRow();
  p.form = "files";
  assert.match(at(check(lock(p))), /MODEL_PIN_CONVERSION: parakeet-tdt-0.6b-v2: a pending conversion has no form/);
});
