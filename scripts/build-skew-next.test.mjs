import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { buildSkewNext, parseClass, shellArg } from "./build-skew-next.mjs";

const EXE = process.platform === "win32" ? ".exe" : "";

/** A stub build: records each step and writes what the real one would (the addon, the two
 * binaries under the step's own target dir). */
function stubRun(calls) {
  return (cwd, env, cmd, args) => {
    calls.push({ cwd, cmd, args, target: env.CARGO_TARGET_DIR });
    const at = args.indexOf("--output-dir");
    if (at !== -1) {
      mkdirSync(args[at + 1], { recursive: true });
      writeFileSync(join(args[at + 1], "fin-node.stub.node"), "addon");
    }
    const release = join(env.CARGO_TARGET_DIR, "release");
    mkdirSync(release, { recursive: true });
    if (args.includes("fin-workers")) writeFileSync(join(release, `fin-workers${EXE}`), "w");
    if (args.includes("fin-sandbox-exec")) writeFileSync(join(release, `fin-sandbox-exec${EXE}`), "s");
  };
}

const quiet = () => {};
const env = (target) => ({ ...(target === undefined ? {} : { CARGO_TARGET_DIR: target }), FIN_SKEW_MIN_FREE_GB: "0" });

test("refuses_default_target_dirs", async () => {
  const root = fixtureRoot({ "Cargo.toml": "[workspace]\n" });
  const outside = fixtureRoot({});
  for (const target of [undefined, join(outside, "release"), join(outside, "debug"), join(root, "target")]) {
    const calls = [];
    await assert.rejects(
      buildSkewNext({ root, argv: ["--class", "additive"], env: env(target), run: stubRun(calls), log: quiet }),
      /^Error: SKEW_NEXT_TARGET: /,
      String(target),
    );
    assert.deepEqual(calls, [], "nothing built");
  }
  // A good target: every step builds under <target>/skew-next/<class>/, never a default dir.
  const calls = [];
  const lines = [];
  const addon = await buildSkewNext({ root, argv: ["--class", "breaking"], env: env(outside), run: stubRun(calls), log: (l) => lines.push(l) });
  const out = join(outside, "skew-next", "breaking");
  assert.equal(addon, join(out, "addon"));
  assert.equal(lines.at(-1), addon, "the addon dir is the last line printed");
  assert.equal(calls.length, 3);
  for (const c of calls) {
    assert.equal(c.target, join(out, "target"));
    assert.ok(c.args.some((a) => /(?:^|\/)test-skew-breaking$/.test(a)), c.args.join(" "));
    assert.ok(!c.args.some((a) => /test-skew-additive/.test(a)), c.args.join(" "));
  }
  assert.ok(calls[0].args.includes("napi") && calls[0].args.includes("--release"));
  for (const name of ["fin-workers", "fin-sandbox-exec"]) assert.equal(readFileSync(join(addon, `${name}${EXE}`), "utf8"), name === "fin-workers" ? "w" : "s");
  assert.ok(!existsSync(join(root, "packages")), "nothing under the checkout");
});

test("refuses_both_classes", async () => {
  for (const argv of [["--class", "additive", "--class", "breaking"], ["--class", "additive,breaking"], ["--class", "both"], ["--class"], []]) {
    assert.throws(() => parseClass(argv), /^Error: SKEW_NEXT_CLASS: /, argv.join(" "));
    const calls = [];
    await assert.rejects(
      buildSkewNext({ root: fixtureRoot({}), argv, env: env(fixtureRoot({})), run: stubRun(calls), log: quiet }),
      /^Error: SKEW_NEXT_CLASS: /,
    );
    assert.deepEqual(calls, []);
  }
  assert.equal(parseClass(["--class", "additive"]), "additive");
  assert.equal(parseClass(["--class", "breaking"]), "breaking");
});

test("a_failed_step_removes_the_class_dir", async () => {
  const target = fixtureRoot({});
  const run = (cwd, e, cmd, args) => {
    mkdirSync(e.CARGO_TARGET_DIR, { recursive: true });
    if (args.includes("fin-workers")) throw new Error("SKEW_NEXT_FAILED: cargo build failed (exit 101)");
  };
  await assert.rejects(
    buildSkewNext({ root: fixtureRoot({}), argv: ["--class", "additive"], env: env(target), run, log: quiet }),
    /SKEW_NEXT_FAILED/,
  );
  assert.ok(!existsSync(join(target, "skew-next", "additive")));
});

test("a shell argument with a space or a shell character is quoted, a plain one is not (#738)", () => {
  assert.equal(shellArg("--release"), "--release");
  assert.equal(shellArg("C:\\Users\\a b\\Cargo.toml"), '"C:\\Users\\a b\\Cargo.toml"');
  assert.equal(shellArg("x&y"), '"x&y"');
  assert.equal(shellArg('say "hi"'), '"say ""hi"""');
});
