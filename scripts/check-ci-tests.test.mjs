import { test } from "node:test";
import assert from "node:assert/strict";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";
import { cargoTestInvocations, coverage, findings } from "./check-ci-tests.mjs";

const WS = { members: ["a", "b", "c", "d"], defaultMembers: ["a", "b"], testable: ["a", "b", "c", "d"] };
const ci = (...runs) => `jobs:\n  ci:\n    steps:\n${runs.map((r) => `      - run: ${r}\n`).join("")}`;

test("a bare cargo test covers the default members only", () => {
  assert.deepEqual(findings(ci("cargo test --release"), WS), [
    "CI_TESTS c: no `cargo test` line of .github/workflows/ci.yml runs its tests (add `-p c` to one)",
    "CI_TESTS d: no `cargo test` line of .github/workflows/ci.yml runs its tests (add `-p d` to one)",
  ]);
});

test("explicit -p lists cover the rest", () => {
  assert.deepEqual(findings(ci("cargo test --release", "cargo test --release -p c --package=d -- --nocapture"), WS), []);
});

test("--workspace covers every member but its excludes", () => {
  assert.deepEqual([...coverage([["--workspace", "--exclude", "d"]], WS)].sort(), ["a", "b", "c"]);
  assert.deepEqual(findings(ci("cargo test --workspace"), WS), []);
});

test("a build-only or target-picking line covers nothing", () => {
  const f = findings(ci("cargo test --release", "cargo test -p c --test one", "cargo test -p d --tests --no-run"), WS);
  assert.equal(f.length, 2);
  assert.match(f[0], /^CI_TESTS c:/);
  assert.match(f[1], /^CI_TESTS d:/);
});

test("a member without a test target needs no line", () => {
  assert.deepEqual(findings(ci("cargo test"), { ...WS, testable: ["a", "b"] }), []);
});

test("block scalars, chained commands and comments are read; step names are not", () => {
  const text = [
    "      - name: covers e (cargo test -p e in its name only)",
    "        run: |",
    "          node build.mjs && cargo test --release -p c -p d",
    "          # cargo test -p e (a comment)",
    "          cargo test -p fin-core --target wasm32-wasip1 --test eval_corpus",
  ].join("\n");
  assert.deepEqual(cargoTestInvocations(text), [["--release", "-p", "c", "-p", "d"], ["-p", "fin-core", "--target", "wasm32-wasip1", "--test", "eval_corpus"]]);
});

test("the gate runs over a real workspace's metadata", () => {
  const crate = (name, extra = "") => ({
    [`crates/${name}/Cargo.toml`]: `[package]\nname = "${name}"\nversion = "0.0.0"\nedition = "2021"\n${extra}`,
    [`crates/${name}/src/lib.rs`]: "",
  });
  const files = {
    "Cargo.toml": '[workspace]\nresolver = "2"\nmembers = ["crates/*"]\ndefault-members = ["crates/a"]\n',
    ...crate("a"),
    ...crate("b"),
    // No test target: nothing to cover.
    ...crate("x", "[lib]\ntest = false\ndoctest = false\n"),
  };
  const uncovered = runGate("./check-ci-tests.mjs", ["--root", fixtureRoot({ ...files, ".github/workflows/ci.yml": ci("cargo test") })]);
  assert.equal(uncovered.code, 1, uncovered.out);
  assert.match(uncovered.out, /CI_TESTS b: /);
  assert.doesNotMatch(uncovered.out, /CI_TESTS (a|x):/);
  const covered = runGate("./check-ci-tests.mjs", ["--root", fixtureRoot({ ...files, ".github/workflows/ci.yml": ci("cargo test", "cargo test -p b") })]);
  assert.equal(covered.code, 0, covered.out);
});
