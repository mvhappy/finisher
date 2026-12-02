import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";
import { alone, manifest, modLines } from "./check-test-binaries.mjs";

const gate = (root) => runGate("./check-test-binaries.mjs", ["--root", root]);
const repo = fileURLToPath(new URL("..", import.meta.url));

const toml = (...targets) =>
  `[package]\nname = "x"\nautotests = false\n\n[dependencies]\n` + targets.map((t) => `\n[[test]]\nname = "${t}"\npath = "tests/${t}.rs"\n`).join("");
const all = (...files) => "//! One binary.\n#[allow(dead_code)]\nmod common;\n" + files.map((f) => `#[path = "${f}.rs"] mod ${f};\n`).join("");

test("test_binaries_cover_every_test_file", () => {
  const real = gate(repo);
  assert.equal(real.code, 0, real.out);

  const ok = fixtureRoot({
    "crates/x/Cargo.toml": toml("all", "alone"),
    "crates/x/tests/all.rs": all("a", "b"),
    "crates/x/tests/a.rs": "",
    "crates/x/tests/b.rs": "",
    "crates/x/tests/alone.rs": "",
    "crates/x/tests/common/mod.rs": "",
    // A crate that keeps autodiscovery is not checked.
    "crates/y/Cargo.toml": '[package]\nname = "y"\n',
    "crates/y/tests/z.rs": "",
  });
  assert.equal(gate(ok).code, 0, gate(ok).out);
});

test("a_test_file_no_binary_compiles_fails", () => {
  // Another branch adds tests/c.rs and never lists it: without autodiscovery it would never run.
  const root = fixtureRoot({
    "crates/x/Cargo.toml": toml("all"),
    "crates/x/tests/all.rs": all("a"),
    "crates/x/tests/a.rs": "",
    "crates/x/tests/c.rs": "",
  });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /TEST_BINARIES crates\/x: tests\/c\.rs is in no test binary/);
});

test("a_mod_line_for_a_missing_file_fails", () => {
  const root = fixtureRoot({
    "crates/x/Cargo.toml": toml("all"),
    "crates/x/tests/all.rs": all("a", "gone"),
    "crates/x/tests/a.rs": "",
  });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /#\[path = "gone\.rs"\] names no file/);
});

test("a_file_in_two_binaries_or_listed_twice_fails", () => {
  const root = fixtureRoot({
    "crates/x/Cargo.toml": toml("all", "a"),
    "crates/x/tests/all.rs": all("a", "b", "b"),
    "crates/x/tests/a.rs": "",
    "crates/x/tests/b.rs": "",
  });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /tests\/a\.rs is compiled by 2 test binaries/);
  assert.match(r.out, /b\.rs is listed twice/);
});

test("the_shared_binary_holds_only_mod_lines", () => {
  const root = fixtureRoot({
    "crates/x/Cargo.toml": toml("all"),
    "crates/x/tests/all.rs": all("a") + "#[test]\nfn stray() {}\n",
    "crates/x/tests/a.rs": "",
  });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /tests\/all\.rs holds only mod lines; line \d+: fn stray\(\) \{\}/);
});

test("manifest_and_mod_lines_parse", () => {
  assert.deepEqual(manifest('[package]\nname = "x"\nautotests = false\n[[test]]\nname = "all"\n[[test]]\nname = "w"\npath = "tests/w.rs"\n'), {
    autotests: false,
    tests: ["tests/all.rs", "tests/w.rs"],
  });
  // `autotests` under another table is not the package's.
  assert.equal(manifest('[package]\nname = "x"\n[lib]\nautotests = false\n').autotests, true);
  assert.deepEqual(modLines('#[path = "a.rs"] mod a;\n#[path="b.rs"]  pub mod b; // why\nmod common;\nfn f() {}\n'), {
    files: ["a.rs", "b.rs"],
    other: ["4: fn f() {}"],
  });
  // rustfmt's form: the attribute on its own line, its mod on the next.
  assert.deepEqual(modLines('#[path = "a.rs"]\nmod a;\n#[path = "b.rs"]\n\nmod b;\n#[path = "c.rs"]\n'), {
    files: ["a.rs"],
    other: ['3: #[path = "b.rs"] with no mod after it', '6: #[path = "c.rs"] with no mod after it'],
  });
});

test("a_path_outside_the_tests_directory_fails", () => {
  const root = fixtureRoot({
    "crates/x/Cargo.toml": toml("all"),
    "crates/x/tests/all.rs": '#[path = "../src/a.rs"] mod a;\n',
    "crates/x/src/a.rs": "",
  });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /must name a \.rs file beside it/);
});

test("a_multi_file_test_no_binary_compiles_fails", () => {
  const files = {
    "crates/x/tests/all.rs": all("a"),
    "crates/x/tests/a.rs": "",
    "crates/x/tests/multi/main.rs": "mod part;\n",
    "crates/x/tests/multi/part.rs": "",
    "crates/x/tests/common/mod.rs": "",
  };
  const r = gate(fixtureRoot({ ...files, "crates/x/Cargo.toml": toml("all") }));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /tests\/multi\/main\.rs is in no test binary/);
  assert.doesNotMatch(r.out, /common/);
  const ok = fixtureRoot({ ...files, "crates/x/Cargo.toml": toml("all") + '\n[[test]]\nname = "multi"\npath = "tests/multi/main.rs"\n' });
  assert.equal(gate(ok).code, 0, gate(ok).out);
});

test("a_file_that_runs_its_own_binary_stays_out_of_the_shared_one", () => {
  const child = 'fn t() { std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "t"]); }\n';
  const shared = fixtureRoot({ "crates/x/Cargo.toml": toml("all"), "crates/x/tests/all.rs": all("a"), "crates/x/tests/a.rs": child });
  const r = gate(shared);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /tests\/a\.rs runs its own binary again \(current_exe\)/);
  const alone = fixtureRoot({ "crates/x/Cargo.toml": toml("all", "a"), "crates/x/tests/all.rs": all(), "crates/x/tests/a.rs": child });
  assert.equal(gate(alone).code, 0, gate(alone).out);
});

test("process_wide_state_needs_its_own_binary", () => {
  assert.equal(alone("#[global_allocator]\nstatic A: Peak = Peak;\n").length, 1);
  assert.equal(alone("unsafe { std::env::set_var(\"X\", \"1\") };\n").length, 1);
  assert.equal(alone("std::env::set_current_dir(&d).unwrap();\n").length, 1);
  assert.deepEqual(alone("let v = std::env::var(\"X\");\n"), []);
  const root = fixtureRoot({ "crates/x/Cargo.toml": toml("all"), "crates/x/tests/all.rs": all("a"), "crates/x/tests/a.rs": "#[global_allocator]\nstatic A: P = P;\n" });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /tests\/a\.rs installs a #\[global_allocator\]/);
});
