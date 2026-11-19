import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const gate = (root) => runGate("./check-fuzz-targets.mjs", ["--root", root]);
const repo = fileURLToPath(new URL("..", import.meta.url));

const manifest = (...bins) =>
  `[package]\nname = "x-fuzz"\n\n[package.metadata]\ncargo-fuzz = true\n\n[dependencies]\nlibfuzzer-sys = "0.4"\n` +
  bins.map((b) => `\n[[bin]]\nname = "${b}"\npath = "fuzz_targets/${b}.rs"\ntest = false\n`).join("") +
  "\n[workspace]\n";
const lock = '[[package]]\nname = "libfuzzer-sys"\nversion = "0.4.13"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\n';
const step = (crate, bin) =>
  `      - name: Fuzz ${crate} (${bin})\n        working-directory: crates/${crate}/fuzz\n        run: cargo fuzz run ${bin} -s none -- -max_total_time="$FUZZ_SECONDS" -timeout=10 -rss_limit_mb=2048\n`;
const nightly = (crates, steps) =>
  "jobs:\n  fuzz:\n    steps:\n      - name: Check the fuzz lockfiles are committed and current\n        run: |\n" +
  crates.map((c) => `          cargo fetch --locked --manifest-path crates/${c}/fuzz/Cargo.toml\n`).join("") +
  steps.join("") +
  "      - name: Print the crashing inputs\n        if: failure()\n        run: |\n          for f in " +
  crates.map((c) => `crates/${c}/fuzz/artifacts/*/crash-*`).join(" ") +
  '; do\n            base64 "$f"\n          done\n';

test("fuzz_targets_listed_in_nightly", () => {
  // The real tree: every target of every fuzz crate runs in the nightly job.
  const real = gate(repo);
  assert.equal(real.code, 0, real.out);

  const ok = fixtureRoot({
    "crates/a/fuzz/Cargo.toml": manifest("one", "two"),
    "crates/a/fuzz/Cargo.lock": lock,
    ".github/workflows/nightly.yml": nightly(["a"], [step("a", "one"), step("a", "two")]),
  });
  assert.equal(gate(ok).code, 0, gate(ok).out);

  // A target with no step, a step for a target that is not there, a step run from another
  // crate's directory.
  const bad = fixtureRoot({
    "crates/a/fuzz/Cargo.toml": manifest("one", "two"),
    "crates/a/fuzz/Cargo.lock": lock,
    "crates/b/fuzz/Cargo.toml": manifest("three"),
    "crates/b/fuzz/Cargo.lock": lock,
    ".github/workflows/nightly.yml": nightly(["a", "b"], [step("a", "one"), step("a", "gone"), step("a", "three")]),
  });
  const r = gate(bad);
  assert.equal(r.code, 1);
  assert.match(r.out, /FUZZ crates\/a\/fuzz: target two has no `cargo fuzz run two` step/);
  assert.match(r.out, /FUZZ crates\/a\/fuzz: `cargo fuzz run gone` runs no target of this crate/);
  assert.match(r.out, /FUZZ crates\/b\/fuzz: target three has no `cargo fuzz run three` step/);
  assert.match(r.out, /FUZZ crates\/a\/fuzz: `cargo fuzz run three` runs no target of this crate/);
});

test("a fuzz crate's lockfile is fetched, its crashes printed and its runs bounded", () => {
  const bare = (s) => s.replace(/ -timeout=10/, "");
  const unbounded = (s) => s.replace(/ -rss_limit_mb=2048/, "");
  const r = gate(
    fixtureRoot({
      "crates/a/fuzz/Cargo.toml": manifest("one"),
      "crates/b/fuzz/Cargo.toml": manifest("two"),
      "crates/b/fuzz/Cargo.lock": lock,
      ".github/workflows/nightly.yml": nightly(["b"], [unbounded(step("a", "one")), bare(step("b", "two"))]).replace(
        /cargo fetch --locked --manifest-path crates\/b\/fuzz\/Cargo.toml\n/,
        "",
      ),
    }),
  );
  assert.equal(r.code, 1);
  assert.match(r.out, /FUZZ crates\/a\/fuzz: no committed Cargo.lock/);
  assert.match(r.out, /FUZZ crates\/a\/fuzz: the lockfile is not fetched with `cargo fetch --locked --manifest-path crates\/a\/fuzz\/Cargo.toml`/);
  assert.match(r.out, /FUZZ crates\/b\/fuzz: the lockfile is not fetched/);
  assert.match(r.out, /FUZZ crates\/a\/fuzz: its crashes are not printed \(crates\/a\/fuzz\/artifacts\/\)/);
  assert.match(r.out, /FUZZ crates\/b\/fuzz: `cargo fuzz run two` has no -timeout=/);
  // The memory bound of the plan's Global Constraints (untrusted bitstreams), on every target.
  assert.match(r.out, /FUZZ crates\/a\/fuzz: `cargo fuzz run one` has no -rss_limit_mb=2048/);
  assert.doesNotMatch(r.out, /`cargo fuzz run two` has no -rss_limit_mb/);
});

test("a fuzz crate takes cros-codecs from the trimmed copy, never crates.io", () => {
  const files = (src) => ({
    "crates/a/fuzz/Cargo.toml": manifest("one"),
    "crates/a/fuzz/Cargo.lock": `${lock}\n[[package]]\nname = "cros-codecs"\nversion = "0.0.6"\n${src}`,
    ".github/workflows/nightly.yml": nightly(["a"], [step("a", "one")]),
  });
  assert.equal(gate(fixtureRoot(files(""))).code, 0);
  const r = gate(fixtureRoot(files('source = "registry+https://github.com/rust-lang/crates.io-index"\n')));
  assert.equal(r.code, 1);
  assert.match(r.out, /FUZZ crates\/a\/fuzz: Cargo.lock takes cros-codecs from a registry/);
});
