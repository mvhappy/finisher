import { test } from "node:test";
import assert from "node:assert/strict";
import { checkCorpora, checkLock, checkOrtPin, setDigest } from "./check-model-pins.mjs";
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

test("a staged package's lock is checked too, against a bundled manifest of the same name once one exists", () => {
  const files = (dir, l) => ({
    [`${dir}/models.lock.json`]: JSON.stringify(l),
    [`${dir}/cards/silero-vad.md`]: "# Silero VAD\n",
    [`${dir}/cards/parakeet-tdt-0.6b-v2.md`]: "# Parakeet\n",
    "third_party/onnxruntime.json": JSON.stringify(ortPin()),
    "Cargo.toml": CARGO,
    "testdata/speech-gate/corpora.json": JSON.stringify(corpora()),
  });
  const ok = fixtureRoot(files("resources/plugins/staged/speech", lock(upstreamRow(), pendingRow())));
  assert.equal(runGate("./check-model-pins.mjs", ["--root", ok]).code, 0);
  const bad = upstreamRow();
  bad.files[0].url = bad.files[0].url.replace(C1, "master");
  const r = runGate("./check-model-pins.mjs", ["--root", fixtureRoot(files("resources/plugins/staged/speech", lock(bad)))]);
  assert.equal(r.code, 1);
  assert.match(r.out, /MODEL_PIN_URL: silero-vad: .*\(resources\/plugins\/staged\/speech\/models\.lock\.json\)/);
  // A shipping manifest beside the lock makes the pending row refused.
  const shipping = files("resources/plugins/bundled/speech", lock(upstreamRow(), pendingRow()));
  shipping["resources/plugins/bundled/speech/finisher-plugin.json"] = JSON.stringify(manifest(["en"]));
  assert.match(runGate("./check-model-pins.mjs", ["--root", fixtureRoot(shipping)]).out, /MODEL_PIN_UNPUBLISHED: parakeet-tdt-0.6b-v2/);
});
