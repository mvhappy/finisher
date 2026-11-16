import { test } from "node:test";
import assert from "node:assert/strict";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";
import { check } from "./check-lottie-pair.mjs";

const TAG = "v1.1.0";
const LOCK = {
  native: { tag: TAG, commit: "a".repeat(40) },
  dotlottieWeb: { version: "0.82.1", thorvgCommit: "b".repeat(40), dotlottieRsCommit: "c".repeat(40) },
  measured: { minPsnrDb: 61.5, frames: 120, date: "2026-11-20", corpusVersion: 3 },
};

/** A fixture repository: `enabled`, a lock (or none), and the three things the lock pins. */
function repo({ enabled = false, lock = LOCK, tag = TAG, version = "0.82.1", corpus = 3, native = true, t2 = true } = {}) {
  const files = {
    "packages/preview/src/lottie/client.json": JSON.stringify({ enabled }),
    "packages/preview/package.json": JSON.stringify({ name: "@finisher/preview", dependencies: version ? { "@lottiefiles/dotlottie-web": version } : {} }),
  };
  if (lock) files["third_party/lottie-pair.json"] = JSON.stringify(lock);
  if (native) files["third_party/native.json"] = JSON.stringify({ libraries: [{ name: "SQLite", tag: "x" }, { name: "ThorVG", package: "fin-thorvg-sys", tag, commit: "a".repeat(40) }] });
  if (t2) files["crates/fin-graphics/src/lottie/t2.rs"] = `//! T2 corpus.\npub const T2_CORPUS_VERSION: u32 = ${corpus};\n`;
  return fixtureRoot(files);
}

test("no_pair_file_passes_while_client_disabled", () => {
  assert.deepEqual(check(repo({ lock: null })), []);
  // Whatever else is or is not there: no native entry, no T2 file, no dotlottie dependency.
  assert.deepEqual(check(repo({ lock: null, native: false, t2: false, version: "" })), []);
});

test("client_enabled_without_lock_fails", () => {
  const out = check(repo({ enabled: true, lock: null }));
  assert.equal(out.length, 1, out.join("\n"));
  assert.match(out[0], /^LOTTIE_PAIR: client Lottie is enabled .*third_party\/lottie-pair\.json/);
});

test("native_tag_moved_fails", () => {
  const out = check(repo({ tag: "v1.2.0" }));
  assert.equal(out.length, 1, out.join("\n"));
  assert.match(out[0], /LOTTIE_PAIR: third_party\/native\.json's thorvg is v1\.2\.0, the lock pins v1\.1\.0/);
});

test("dotlottie_version_moved_fails", () => {
  const out = check(repo({ version: "0.83.0" }));
  assert.equal(out.length, 1, out.join("\n"));
  assert.match(out[0], /LOTTIE_PAIR: @lottiefiles\/dotlottie-web is 0\.83\.0, the lock pins 0\.82\.1/);
});

test("corpus_version_moved_fails", () => {
  const out = check(repo({ corpus: 4 }));
  assert.equal(out.length, 1, out.join("\n"));
  assert.match(out[0], /LOTTIE_PAIR: T2_CORPUS_VERSION is 4, the lock measured 3/);
});

test("matching_pair_passes", () => {
  assert.deepEqual(check(repo({ enabled: true })), []);
  assert.deepEqual(check(repo({ enabled: false })), []);
});

test("a lock pins what is present only: an absent native entry, dependency or T2 file is not a move", () => {
  assert.deepEqual(check(repo({ native: false, t2: false, version: "" })), []);
});

test("a malformed lock or switch is one failure, and the script exits 1 on a breach", () => {
  assert.match(check(repo({ lock: { native: {} } })).join("\n"), /LOTTIE_PAIR: third_party\/lottie-pair\.json lacks/);
  const root = repo({ enabled: true, lock: null });
  const r = runGate("./check-lottie-pair.mjs", ["--root", root]);
  assert.equal(r.code, 1);
  assert.match(r.out, /LOTTIE_PAIR/);
  assert.equal(runGate("./check-lottie-pair.mjs", ["--root", repo({ enabled: true })]).code, 0);
});
