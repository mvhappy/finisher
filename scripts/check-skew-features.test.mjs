import { test } from "node:test";
import assert from "node:assert/strict";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const CORE_TOML = `[features]
test-skew-additive = []
test-skew-breaking = []

[dev-dependencies]
fin-core = { path = ".", features = ["test-hooks"] }
`;
const NODE_TOML = `[features]
test-skew-additive = ["fin-core/test-skew-additive"]
test-skew-breaking = ["fin-core/test-skew-breaking"]
`;

/** The places the features may be named: fin-core, fin-node's manifest, the build script and
 * this gate, the skew specs. Docs are not manifests, scripts or workflows. */
function allowed(extra = {}) {
  return {
    "crates/fin-core/Cargo.toml": CORE_TOML,
    "crates/fin-core/src/model/mod.rs": '#[cfg(feature = "test-skew-additive")]\npub const X: u32 = 1;\n',
    "crates/fin-node/Cargo.toml": NODE_TOML,
    "scripts/build-skew-next.mjs": 'const f = `test-skew-${cls}`; // test-skew-additive\n',
    "scripts/build-skew-next.test.mjs": '"test-skew-breaking"\n',
    "packages/preview/harness/specs/skew.spec.ts": "// test-skew-additive\n",
    "docs/specs/a.md": "test-skew-additive and test-skew-breaking\n",
    ...extra,
  };
}

test("passes_for_the_allowed_places", () => {
  const { code, out } = runGate("./check-skew-features.mjs", ["--root", fixtureRoot(allowed())]);
  assert.equal(code, 0, out);
});

test("feature_named_elsewhere_fails", () => {
  const cases = {
    "crates/fin-store/Cargo.toml": '[dependencies]\nfin-core = { path = "../fin-core", features = ["test-skew-additive"] }\n',
    "crates/fin-node/src/lib.rs": '#[cfg(feature = "test-skew-breaking")]\nfn x() {}\n',
    "packages/fin-node/package.json": '{ "scripts": { "build": "napi build --features test-skew-additive" } }\n',
    ".github/workflows/ci.yml": "run: cargo build --features fin-core/test-skew-breaking\n",
    "scripts/e2e.mjs": 'spawn("cargo", ["--features", "fin-core/test-skew-additive"]);\n',
    ".cargo/config.toml": '[build]\nrustflags = ["--cfg", "feature=\\"test-skew-additive\\""]\n',
  };
  for (const [path, text] of Object.entries(cases)) {
    const { code, out } = runGate("./check-skew-features.mjs", ["--root", fixtureRoot(allowed({ [path]: text }))]);
    assert.equal(code, 1, `${path}: ${out}`);
    assert.match(out, new RegExp(`SKEW_FEATURE_OUTSIDE: ${path.replace(/[.]/g, "\\.")}:\\d+`), out);
  }
});

test("allowed_manifest_enables_feature_by_default_fails", () => {
  const cases = {
    "crates/fin-core/Cargo.toml": CORE_TOML.replace("[features]\n", '[features]\ndefault = ["test-skew-additive"]\n'),
    "crates/fin-node/Cargo.toml": NODE_TOML + 'default = ["test-skew-breaking"]\n',
    // fin-core's self dev-dependency would turn it on for every `cargo test -p fin-core`.
    "crates/fin-core/Cargo.toml#dev": CORE_TOML.replace('features = ["test-hooks"]', 'features = ["test-hooks", "test-skew-breaking"]'),
  };
  for (const [key, text] of Object.entries(cases)) {
    const path = key.split("#")[0];
    const { code, out } = runGate("./check-skew-features.mjs", ["--root", fixtureRoot(allowed({ [path]: text }))]);
    assert.equal(code, 1, `${key}: ${out}`);
    assert.match(out, new RegExp(`SKEW_FEATURE_ENABLED: ${path.replace(/[.]/g, "\\.")}:\\d+`), out);
  }
});
