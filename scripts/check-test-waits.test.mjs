import { test } from "node:test";
import assert from "node:assert/strict";
import { countWaits, testLanguage } from "./check-test-waits.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const gate = (root, ...args) => runGate("./check-test-waits.mjs", ["--root", root, ...args]);
const baseline = (counts) => ({ "scripts/test-waits-baseline.json": JSON.stringify(counts) });

test("a sleep, a deadline, an elapsed budget and vi.waitFor count in a TS test", () => {
  const text = [
    "await new Promise((r) => setTimeout(r, 20));",
    "await sleep(1_500);",
    "const end = Date.now() + 5_000;",
    "expect(performance.now() - t0).toBeLessThan(50);",
    "await vi.waitFor(() => expect(x).toBe(1));",
    "setTimeout(() => done(), 10);", // a callback timer, not a sleep
  ].join("\n");
  assert.equal(countWaits(text, "ts"), 5);
});

test("thread::sleep, an Instant deadline and elapsed() count in a Rust test", () => {
  const text = ["std::thread::sleep(Duration::from_millis(20));", "let end = Instant::now() + WAIT;", "assert!(t.elapsed() < Duration::from_secs(2));"].join("\n");
  assert.equal(countWaits(text, "rs"), 3);
});

test("comments and a marked wall-clock wait do not count", () => {
  const text = [
    "// await sleep(20) would race here",
    " * Date.now() + 5 in a doc comment",
    "await sleep(2_000); // wall-clock: the stall this test provokes",
    "// wall-clock: the timer under test",
    "const end = Date.now() + 100;",
  ].join("\n");
  assert.equal(countWaits(text, "ts"), 0);
});

test("only test files are read", () => {
  assert.equal(testLanguage("apps/finisherd/test/support/jobs.ts"), "ts");
  assert.equal(testLanguage("packages/preview/src/player.test.ts"), "ts");
  assert.equal(testLanguage("scripts/gates.test.mjs"), "ts");
  assert.equal(testLanguage("crates/fin-jobs/tests/support/mod.rs"), "rs");
  assert.equal(testLanguage("crates/fin-jobs/src/host.rs"), undefined);
  assert.equal(testLanguage("apps/finisherd/src/jobs/engine.ts"), undefined);
  assert.equal(testLanguage("apps/finisherd/test/support/hang-guard.ts"), undefined);
});

test("a new wait in a test file fails, naming the file and its allowance", () => {
  const r = gate(fixtureRoot({ ...baseline({}), "apps/a/test/x.test.ts": "await sleep(20);\n" }));
  assert.equal(r.code, 1);
  assert.match(r.out, /apps\/a\/test\/x\.test\.ts: 1 wall-clock waits > 0 allowed/);
  assert.match(r.out, /wall-clock: <why>/);
});

test("a file at or under its baseline passes, a file above it fails", () => {
  const files = { "apps/a/test/x.test.ts": "await sleep(1);\nawait sleep(2);\n", "crates/c/tests/t.rs": "thread::sleep(D);\n" };
  assert.equal(gate(fixtureRoot({ ...baseline({ "apps/a/test/x.test.ts": 2, "crates/c/tests/t.rs": 3 }), ...files })).code, 0);
  const r = gate(fixtureRoot({ ...baseline({ "apps/a/test/x.test.ts": 1, "crates/c/tests/t.rs": 1 }), ...files }));
  assert.equal(r.code, 1);
  assert.match(r.out, /x\.test\.ts: 2 wall-clock waits > 1 allowed/);
  assert.doesNotMatch(r.out, /t\.rs/);
});

test("--update writes the current counts as the baseline", () => {
  const root = fixtureRoot({ "scripts/.keep": "", "apps/a/test/x.test.ts": "await sleep(1);\n", "apps/a/src/y.ts": "await sleep(1);\n" });
  const r = gate(root, "--update");
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /1 files, 1 waits/);
  assert.equal(gate(root).code, 0);
});
