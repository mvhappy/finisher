import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { buildSkewNext, MACHINE_FAULT_EXIT, MachineFault, parseClass } from "./build-skew-next.mjs";

const EXE = process.platform === "win32" ? ".exe" : "";

/** A stub build: records each step and writes what the real one would (the addon, the two
 * binaries under the step's own target dir, the client's bindgen output). */
function stubRun(calls) {
  return (cwd, env, cmd, args) => {
    calls.push({ cwd, cmd, args, target: env.CARGO_TARGET_DIR });
    if (cmd === BINDGEN) {
      const dir = args[args.indexOf("--out-dir") + 1];
      mkdirSync(dir, { recursive: true });
      for (const f of ["fin_wasm.js", "fin_wasm_bg.wasm"]) writeFileSync(join(dir, f), "client");
      return;
    }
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
/** The wasm-bindgen CLI the stub build "finds" (the real one is located and version-checked). */
const BINDGEN = "/tools/bin/wasm-bindgen";
const bindgen = () => BINDGEN;
/** Where the script builds for `target`: it resolves real paths, and a temp dir may sit under a
 * link (macOS's `/var` is `/private/var`), so the expected paths are the real ones too (#780). */
const real = (dir) => realpathSync.native(dir);
const env = (target) => ({ ...(target === undefined ? {} : { CARGO_TARGET_DIR: target }), FIN_SKEW_MIN_FREE_GB: "0" });

test("refuses_default_target_dirs", async () => {
  const root = fixtureRoot({ "Cargo.toml": "[workspace]\n" });
  const outside = fixtureRoot({});
  for (const target of [undefined, join(outside, "release"), join(outside, "debug"), join(root, "target")]) {
    const calls = [];
    await assert.rejects(
      buildSkewNext({ root, argv: ["--class", "additive"], env: env(target), run: stubRun(calls), bindgen, log: quiet }),
      /^Error: SKEW_NEXT_TARGET: /,
      String(target),
    );
    assert.deepEqual(calls, [], "nothing built");
  }
  // A good target: every step builds under <target>/skew-next/<class>/, never a default dir.
  const calls = [];
  const lines = [];
  const addon = await buildSkewNext({ root, argv: ["--class", "breaking"], env: env(outside), run: stubRun(calls), bindgen, log: (l) => lines.push(l) });
  const out = join(real(outside), "skew-next", "breaking");
  assert.equal(addon, join(out, "addon"));
  assert.equal(lines.at(-1), addon, "the addon dir is the last line printed");
  assert.equal(calls.length, 5);
  for (const c of calls.filter((c) => c.cmd !== BINDGEN)) {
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
      buildSkewNext({ root: fixtureRoot({}), argv, env: env(fixtureRoot({})), run: stubRun(calls), bindgen, log: quiet }),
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
    buildSkewNext({ root: fixtureRoot({}), argv: ["--class", "additive"], env: env(target), run, bindgen, log: quiet }),
    /SKEW_NEXT_FAILED/,
  );
  assert.ok(!existsSync(join(target, "skew-next", "additive")));
});

test("builds_the_client_one_step_ahead", async () => {
  const root = fixtureRoot({ "Cargo.toml": "[workspace]\n" });
  const target = fixtureRoot({});
  const calls = [];
  const lines = [];
  await buildSkewNext({ root, argv: ["--class", "additive"], env: env(target), run: stubRun(calls), bindgen, log: (l) => lines.push(l) });
  const out = join(real(target), "skew-next", "additive");
  // The WASM client (fin-wasm's main build) with the feature, under the class's own target dir…
  const wasm = calls.find((c) => c.args.includes("fin-wasm"));
  assert.ok(wasm, "a fin-wasm build step");
  assert.equal(wasm.cmd, "cargo");
  assert.equal(wasm.target, join(out, "target"));
  for (const a of ["build", "--release", "--locked", "--target", "wasm32-unknown-unknown", "-p", "fin-wasm", "fin-core/test-skew-additive"]) assert.ok(wasm.args.includes(a), `${a} in ${wasm.args.join(" ")}`);
  assert.ok(!wasm.args.includes("--no-default-features"), "the main build, not the worklet");
  // …then bound for the web into <class>/client/wasm/, after the cargo step.
  const bind = calls.findIndex((c) => c.cmd === BINDGEN);
  assert.ok(bind > calls.indexOf(wasm), "wasm-bindgen runs after the wasm build");
  const args = calls[bind].args;
  assert.deepEqual(args.slice(0, 6), ["--target", "web", "--out-dir", join(out, "client", "wasm"), "--out-name", "fin_wasm"]);
  assert.equal(args.at(-1), join(out, "target", "wasm32-unknown-unknown", "release", "fin_wasm.wasm"));
  for (const f of ["fin_wasm.js", "fin_wasm_bg.wasm"]) assert.ok(existsSync(join(out, "client", "wasm", f)), f);
  assert.ok(lines.some((l) => l.includes(join(out, "client"))), "the client dir is printed");
  assert.equal(lines.at(-1), join(out, "addon"), "the addon dir stays the last line");
  assert.ok(!existsSync(join(root, "packages")), "nothing under the checkout");
});

test("a_missing_wasm_bindgen_builds_nothing", async () => {
  const target = fixtureRoot({});
  const calls = [];
  const missing = () => {
    throw new Error("wasm-bindgen 0.2.129 not found at /x/bin/wasm-bindgen. Fix: cargo install wasm-bindgen-cli");
  };
  await assert.rejects(
    buildSkewNext({ root: fixtureRoot({}), argv: ["--class", "additive"], env: env(target), run: stubRun(calls), bindgen: missing, log: quiet }),
    /wasm-bindgen .* not found/,
  );
  assert.deepEqual(calls, [], "nothing built");
  assert.ok(!existsSync(join(target, "skew-next", "additive")));
});

test("a_full_disk_is_the_machines_fault_and_exits_75", async () => {
  // A floor no disk meets stands for a full one (the floor is the seam: no disk is filled).
  const target = fixtureRoot({});
  const calls = [];
  await assert.rejects(
    buildSkewNext({ root: fixtureRoot({}), argv: ["--class", "additive"], env: { CARGO_TARGET_DIR: target, FIN_SKEW_MIN_FREE_GB: "999999999" }, run: stubRun(calls), bindgen, log: quiet }),
    (e) => e instanceof MachineFault && /^SKEW_NEXT_DISK: .* below the 999999999 GB floor/.test(e.message),
  );
  assert.deepEqual(calls, [], "nothing built");
  // The CLI exits 75 for it, never 1; a refusal that is the caller's (a bad class, a target) and a failed build stay 1.
  const script = fileURLToPath(new URL("./build-skew-next.mjs", import.meta.url));
  const root = fixtureRoot({});
  const cli = (args, env) => spawnSync(process.execPath, [script, "--root", root, ...args], { encoding: "utf8", env: { ...process.env, ...env } });
  const full = cli(["--class", "additive"], { CARGO_TARGET_DIR: target, FIN_SKEW_MIN_FREE_GB: "999999999" });
  assert.equal(MACHINE_FAULT_EXIT, 75);
  assert.equal(full.status, 75, full.stdout + full.stderr);
  assert.match(full.stdout, /^SKEW_NEXT_DISK: /);
  assert.equal(cli(["--class", "both"], { CARGO_TARGET_DIR: target }).status, 1, "a bad class is the caller's");
  const noTarget = { ...process.env };
  delete noTarget.CARGO_TARGET_DIR;
  assert.equal(spawnSync(process.execPath, [script, "--root", root, "--class", "additive"], { encoding: "utf8", env: noTarget }).status, 1, "an unset target is the caller's");
});

test("stamps_the_addon_with_the_sources_taken_before_the_build", async () => {
  const root = fixtureRoot({ "Cargo.toml": "[workspace]\n" });
  const target = fixtureRoot({});
  const calls = [];
  const order = [];
  const sources = (at) => {
    order.push(`sources ${at === root}`);
    return { fp: { fingerprint: "f".repeat(64), dirty: true }, commit: "c".repeat(40) };
  };
  const run = stubRun(calls);
  const addon = await buildSkewNext({ root, argv: ["--class", "additive"], env: env(target), run: (...a) => (order.push("step"), run(...a)), bindgen, sources, log: quiet });
  assert.equal(order[0], "sources true", "taken from the checkout, before any build step");
  const stamp = JSON.parse(readFileSync(join(addon, ".fin-node.sources.json"), "utf8"));
  assert.equal(stamp.fingerprint, "f".repeat(64));
  assert.equal(stamp.commit, "c".repeat(40));
  assert.equal(stamp.dirty, true);
});
