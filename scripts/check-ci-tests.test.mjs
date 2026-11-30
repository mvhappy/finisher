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

test("a continued line keeps its --exclude (review: continuations lost exclusions)", () => {
  const text = ["      - run: |", "          cargo test --workspace \\", "            --exclude d", "          cargo test -p a"].join("\n");
  assert.deepEqual(cargoTestInvocations(text), [["--workspace", "--exclude", "d"], ["-p", "a"]]);
  assert.deepEqual(findings(text, WS), ["CI_TESTS d: no `cargo test` line of .github/workflows/ci.yml runs its tests (add `-p d` to one)"]);
  // A continuation of a comment is no command.
  assert.deepEqual(cargoTestInvocations(["# cargo test -p a \\", "cargo test -p b"].join("\n")), [["-p", "b"]]);
  // `--no-fail-fast` changes when cargo stops, not what it runs: dropped, as land-plan adds it.
  assert.deepEqual(cargoTestInvocations("run: cargo test --release --no-fail-fast"), [["--release"]]);
});

test("a filtered run covers nothing (review: filters counted as full coverage)", () => {
  const uncovered = (...runs) => findings(ci(...runs), WS).map((f) => f.split(":")[0]);
  const all = ["CI_TESTS a", "CI_TESTS b", "CI_TESTS c", "CI_TESTS d"];
  // A positional test-name filter, before or after `--`, or after a valued flag.
  assert.deepEqual(uncovered("cargo test --workspace some_name"), all);
  assert.deepEqual(uncovered("cargo test --workspace --features testing some_name"), all);
  assert.deepEqual(uncovered("cargo test --workspace -- some_name"), all);
  assert.deepEqual(uncovered("cargo test --workspace -- --test-threads 2 some_name"), all);
  // Harness args that narrow the run.
  assert.deepEqual(uncovered("cargo test --workspace -- --ignored"), all);
  assert.deepEqual(uncovered("cargo test --workspace -- --exact x"), all);
  assert.deepEqual(uncovered("cargo test --workspace -- --skip slow"), all);
  assert.deepEqual(uncovered("cargo test --workspace -- --some-new-flag"), all);
  // Harness args that do not.
  assert.deepEqual(uncovered("cargo test --workspace --features testing -- --nocapture --test-threads 2"), []);
  assert.deepEqual(uncovered("cargo test --workspace -- --test-threads=2 --include-ignored --show-output"), []);
  assert.deepEqual(uncovered("FIN_X=1 cargo test --release -p a -p b --package=c -F testing -pd -- --nocapture"), []);
});
