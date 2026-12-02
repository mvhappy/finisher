import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { denyPlan, parseArgs, selectSteps, steps, summary } from "./gates.mjs";

const yes = () => true;
const no = () => false;
const DENY = ["cargo", ["deny", "check", "advisories", "licenses", "sources", "bans"]];

test("cargo deny runs off Windows when installed", () => {
  assert.deepEqual(denyPlan({ platform: "darwin", env: {}, installed: yes }), { step: DENY });
  assert.deepEqual(denyPlan({ platform: "linux", env: { FIN_DENY_OFFLINE: "1" }, installed: yes }).step, ["cargo", ["deny", "--offline", ...DENY[1].slice(1)]]);
});

test("a missing cargo-deny fails the gates off Windows (XCUT-14)", () => {
  for (const platform of ["darwin", "linux"]) {
    const plan = denyPlan({ platform, env: {}, installed: no });
    assert.equal(plan.step, undefined);
    assert.match(plan.fail, /cargo deny is not installed: .*FIN_SKIP_DENY=1/);
  }
});

test("FIN_SKIP_DENY=1 skips it on purpose, installed or not", () => {
  for (const installed of [yes, no]) {
    assert.deepEqual(denyPlan({ platform: "linux", env: { FIN_SKIP_DENY: "1" }, installed }), { skip: "cargo deny (FIN_SKIP_DENY=1)" });
  }
});

test("Windows skips it without asking whether it is installed", () => {
  const plan = denyPlan({ platform: "win32", env: {}, installed: () => assert.fail("not asked on Windows") });
  assert.match(plan.skip, /^cargo deny \(Windows/);
});

test("the summary names every skip", () => {
  assert.equal(summary(0, 3, []), "gates: all 3 passed");
  assert.equal(summary(1, 3, ["cargo deny (FIN_SKIP_DENY=1)"]), "gates: 1 of 3 failed; skipped: cargo deny (FIN_SKIP_DENY=1)");
});

test("--fast selects exactly the read-only (`ro`) steps, nothing that builds or tests", () => {
  const fast = selectSteps(steps, { fast: true });
  // The oracle is the list as written: every `ro("…")` line of gates.mjs, in order.
  const source = readFileSync(new URL("./gates.mjs", import.meta.url), "utf8");
  const written = [...source.matchAll(/^\s*ro\("([^"]+)"(?:, \{[^}]*\})?\),$/gm)].map((m) => m[1]);
  assert.deepEqual(fast.map(([, a]) => a[0]), written);
  assert.ok(fast.length > 0 && fast.length < steps.length);
  for (const [cmd, args] of fast) {
    assert.equal(cmd, "node", `${cmd} ${args.join(" ")} runs in --fast`);
    assert.doesNotMatch(args[0], /typecheck|envelopes|test-secrets/, `${args[0]} runs tsc or vitest`);
  }
});

test("without --fast the run is every step, unchanged", () => {
  assert.equal(selectSteps(steps, { fast: false }), steps);
  assert.ok(steps.some(([cmd]) => cmd === "cargo"));
  assert.ok(steps.some(([, a]) => a[0] === "scripts/check-typecheck.mjs"));
});

test("arguments: --fast, or --scope diff|full with --crates, --ts and --deny", () => {
  const none = { fast: false, scope: "full", crates: [], ts: false, deny: false };
  assert.deepEqual(parseArgs([]), none);
  assert.deepEqual(parseArgs(["--fast"]), { ...none, fast: true });
  assert.deepEqual(parseArgs(["--scope", "diff", "--crates", "fin-core,fin", "--ts", "--deny"]), { ...none, scope: "diff", crates: ["fin-core", "fin"], ts: true, deny: true });
  assert.deepEqual(parseArgs(["--scope", "diff", "--crates", ""]).crates, []);
  assert.throws(() => parseArgs(["--fsat"]), /unknown argument "--fsat"/);
  assert.throws(() => parseArgs(["--scope", "some"]), /unknown argument "--scope"/);
});

test("--scope diff: every node check, the typecheck only with --ts, the cargo steps of the picked crates only", () => {
  const nodeSteps = steps.filter(([c]) => c === "node");
  const none = selectSteps(steps, { scope: "diff", crates: [], ts: false });
  assert.deepEqual(none, nodeSteps.filter(([, a]) => a[0] !== "scripts/check-typecheck.mjs"), "no crate, no TypeScript: the node checks bar typecheck");
  assert.ok(selectSteps(steps, { scope: "diff", crates: [], ts: true }).some(([, a]) => a[0] === "scripts/check-typecheck.mjs"));
  const wasm = selectSteps(steps, { scope: "diff", crates: ["fin-wasm"] }).filter(([c]) => c === "cargo");
  assert.ok(wasm.length >= 4 && wasm.every(([, a]) => a.includes("fin-wasm")), "fin-wasm's wasm32 builds and clippy lines");
  // A multi-crate line keeps only its picked crates.
  const multi = selectSteps(steps, { scope: "diff", crates: ["fin-media"] }).filter(([c]) => c === "cargo");
  assert.deepEqual(multi.map(([, a]) => a.join(" ")), [
    "clippy -q -p fin-media --all-targets -- -D clippy::disallowed_methods", // the library-reader line, narrowed to fin-media
    "build -q -p fin-media --target wasm32-unknown-unknown", // fin-media and fin-container's line, narrowed
  ]);
  assert.equal(selectSteps(steps, { scope: "full" }), steps, "the runner's run is every step");
});
