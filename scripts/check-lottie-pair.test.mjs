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

/** pnpm-lock.yaml with a `packages/preview` importer that resolves dotlottie-web to `v`. */
const pnpm = (v) =>
  `importers:\n\n  .: {}\n\n  packages/preview:\n    dependencies:\n      '@lottiefiles/dotlottie-web':\n        specifier: 0.82.1\n        version: ${v}\n    devDependencies:\n      electron:\n        specifier: 1.0.0\n        version: 1.0.0\n\n  packages/zzz:\n    dependencies:\n      '@lottiefiles/dotlottie-web':\n        specifier: 9.9.9\n        version: 9.9.9\n\npackages:\n`;

/** A fixture repository: `enabled` (or a raw client file), a lock (or none), and the things the lock pins. */
function repo({
  enabled = false, client, lock = LOCK, tag = TAG, commit = "a".repeat(40), version = "0.82.1", pkg, resolved = "0.82.1",
  corpus = 3, native = true, t2, pnpmLock = true,
} = {}) {
  const dep = version ? { "@lottiefiles/dotlottie-web": version } : {};
  const files = {
    "packages/preview/package.json": JSON.stringify({ name: "@finisher/preview", dependencies: dep, ...pkg }),
  };
  if (client !== null) files["packages/preview/src/lottie/client.json"] = client ?? JSON.stringify({ enabled });
  if (pnpmLock) files["pnpm-lock.yaml"] = pnpm(resolved);
  if (lock) files["third_party/lottie-pair.json"] = JSON.stringify(lock);
  if (native === true) files["third_party/native.json"] = JSON.stringify({ libraries: [{ name: "SQLite", tag: "x" }, { name: "ThorVG", package: "fin-thorvg-sys", tag, commit }] });
  else if (native) files["third_party/native.json"] = JSON.stringify(native);
  if (t2 !== null) files["crates/fin-graphics/src/lottie/t2.rs"] = t2 ?? `//! T2 corpus.\npub const T2_CORPUS_VERSION: u32 = ${corpus};\n`;
  return fixtureRoot(files);
}
const msgs = (root) => check(root).join("\n");

test("no_pair_file_passes_while_client_disabled", () => {
  assert.deepEqual(check(repo({ lock: null })), []);
  // Whatever else is or is not there: no native entry, no T2 file, no dotlottie dependency.
  assert.deepEqual(check(repo({ lock: null, native: false, t2: null, version: "", pnpmLock: false })), []);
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

test("with a lock, an absent native file, thorvg entry, dependency, pnpm entry or T2 file fails (no fail-open)", () => {
  assert.match(msgs(repo({ native: false })), /third_party\/native\.json does not exist/);
  assert.match(msgs(repo({ native: { libraries: [{ name: "SQLite", tag: "x" }] } })), /third_party\/native\.json has no thorvg entry/);
  assert.match(msgs(repo({ version: "" })), /@lottiefiles\/dotlottie-web is not declared in packages\/preview\/package\.json/);
  assert.match(msgs(repo({ pnpmLock: false })), /pnpm-lock\.yaml does not resolve/);
  assert.match(msgs(repo({ t2: null })), /crates\/fin-graphics\/src\/lottie\/t2\.rs does not exist/);
});

test("the corpus constant must match exactly once, outside comments", () => {
  assert.match(msgs(repo({ t2: "//! no constant here\npub const OTHER: u32 = 3;\n" })), /holds 0 mentions of `pub const T2_CORPUS_VERSION`/);
  assert.match(msgs(repo({ t2: "// pub const T2_CORPUS_VERSION: u32 = 3;\n" })), /holds 0 mentions of `pub const T2_CORPUS_VERSION`/);
  assert.match(msgs(repo({ t2: "pub const T2_CORPUS_VERSION: u32 = 3;\npub const T2_CORPUS_VERSION: u32 = 3;\n" })), /holds 2 mentions of `pub const T2_CORPUS_VERSION`/);
  // A commented-out stale value next to the live one is not a second declaration.
  assert.deepEqual(check(repo({ t2: "// pub const T2_CORPUS_VERSION: u32 = 2;\npub const T2_CORPUS_VERSION: u32 = 3;\n" })), []);
});

test("anything but one plain declaration fails closed", () => {
  // Re-check bypasses: a stale value in a block comment, an indented live declaration, a raw string
  // holding a fake declaration, a char literal, a cfg(test) module. Each is an extra or unreadable
  // mention, so the gate fails instead of guessing which value is live.
  const cases = [
    "/*\npub const T2_CORPUS_VERSION: u32 = 3;\n*/\n pub const T2_CORPUS_VERSION: u32 = 4;\n",
    'const S: &str = r#"pub const T2_CORPUS_VERSION: u32 = 3; "/*"#;\npub const T2_CORPUS_VERSION: u32 = 4;\n',
    "const Q: char = '\"';\npub const T2_CORPUS_VERSION: u32 = 3;\n/* pub const T2_CORPUS_VERSION: u32 = 4; */\n",
    "    pub const T2_CORPUS_VERSION: u32 = 3;\n",
    "pub(crate) const T2_CORPUS_VERSION: u32 = 3;\n",
    "#[cfg(test)]\nmod t {\n    pub const T2_CORPUS_VERSION: u32 = 3;\n}\n",
    "pub const T2_CORPUS_VERSION: u32 = 3; pub const T2_CORPUS_VERSION: u32 = 3;\n",
    'pub const T2_CORPUS_VERSION: &str = "3";\n',
  ];
  for (const t2 of cases) assert.match(msgs(repo({ t2 })), /mentions of `pub const T2_CORPUS_VERSION`/, t2);
  // The plain form with a stale value noted in a line comment passes.
  assert.deepEqual(check(repo({ t2: "//! T2 corpus.\n// was: pub const T2_CORPUS_VERSION: u32 = 2;\npub const T2_CORPUS_VERSION: u32 = 3;\n" })), []);
});

test("the native commit is compared as well as the tag", () => {
  const out = check(repo({ commit: "d".repeat(40) }));
  assert.equal(out.length, 1, out.join("\n"));
  assert.match(out[0], /thorvg commit is d{40}, the lock pins a{40}/);
});

test("the client switch must exist and `enabled` be a boolean", () => {
  assert.match(msgs(repo({ client: null })), /client\.json does not exist/);
  for (const raw of ['{"enabled":"true"}', '{"enabled":1}', "{}"]) assert.match(msgs(repo({ client: raw })), /"enabled" to be a boolean/, raw);
  assert.match(msgs(repo({ client: null, lock: null })), /client\.json does not exist/);
});

test("the dotlottie-web version is exact x.y.z on both sides and cannot hide in another field or in pnpm", () => {
  assert.match(msgs(repo({ version: "^0.82.1" })), /\^0\.82\.1 in dependencies, not an exact x\.y\.z/);
  assert.match(msgs(repo({ lock: { ...LOCK, dotlottieWeb: { ...LOCK.dotlottieWeb, version: "^0.82.1" } } })), /an exact dotlottieWeb\.version/);
  // Any declaration that differs fails, in every field.
  for (const f of ["devDependencies", "optionalDependencies", "peerDependencies"])
    assert.match(msgs(repo({ pkg: { [f]: { "@lottiefiles/dotlottie-web": "0.83.0" } } })), new RegExp(`0\\.83\\.0, the lock pins 0\\.82\\.1`), f);
  // Declared only in a non-default field is still a declaration.
  assert.deepEqual(check(repo({ version: "", pkg: { devDependencies: { "@lottiefiles/dotlottie-web": "0.82.1" } } })), []);
  // pnpm.overrides cannot move it: the resolved version of the importer is compared (another importer is not).
  const out = check(repo({ resolved: "0.83.0", pkg: { pnpm: { overrides: { "@lottiefiles/dotlottie-web": "0.83.0" } } } }));
  assert.equal(out.length, 1, out.join("\n"));
  assert.match(out[0], /pnpm-lock\.yaml resolves @lottiefiles\/dotlottie-web to 0\.83\.0, the lock pins 0\.82\.1/);
  assert.deepEqual(check(repo({ resolved: "0.82.1(peer@1.0.0)" })), []);
});

test("a malformed lock or switch is one failure, and the script exits 1 on a breach", () => {
  assert.match(check(repo({ lock: { native: {} } })).join("\n"), /LOTTIE_PAIR: third_party\/lottie-pair\.json lacks/);
  const root = repo({ enabled: true, lock: null });
  const r = runGate("./check-lottie-pair.mjs", ["--root", root]);
  assert.equal(r.code, 1);
  assert.match(r.out, /LOTTIE_PAIR/);
  assert.equal(runGate("./check-lottie-pair.mjs", ["--root", repo({ enabled: true })]).code, 0);
});
