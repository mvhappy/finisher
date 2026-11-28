import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { lacksMessage, lavapipeFound, missingLibs, RUN_ENV, SKEW_NEXT_INPUTS, skewNextKey, verdict } from "./land-client-gates.mjs";
import { REQUIRE_VARS } from "./check-client-gates.mjs";

// The runner exports its LAND_* settings (land.env) into the check, and so into these tests: drop them, so a
// setting such as LAND_CHECK_SERIAL=1 on the queue host cannot change what a test asserts.
const baseEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_")));
const SKIP = process.platform === "win32" && "bash runner";

test("the run carries CI's REQUIRE variables, every one check-client-gates.mjs requires of the job", () => {
  assert.deepEqual(Object.keys(RUN_ENV).sort(), [...REQUIRE_VARS].sort());
  for (const v of REQUIRE_VARS) assert.equal(RUN_ENV[v], "1");
});

test("missingLibs reads ldd's not-found lines, once each", () => {
  const out = [
    "\tlinux-vdso.so.1 (0x00007ffd)",
    "\tlibgtk-3.so.0 => not found",
    "\tlibnss3.so => /lib/x86_64-linux-gnu/libnss3.so (0x00007f)",
    "\tlibasound.so.2 => not found",
    "\tlibgtk-3.so.0 => not found",
  ].join("\n");
  assert.deepEqual(missingLibs(out), ["libasound.so.2", "libgtk-3.so.0"]);
  assert.deepEqual(missingLibs("\tlibc.so.6 => /lib/libc.so.6 (0x1)\n"), []);
});

test("lacksMessage names the apt packages and says the branch is not at fault", () => {
  const m = lacksMessage("Electron", ["libgtk-3.so.0", "libasound.so.2", "libweird.so.9"]);
  assert.match(m, /lacks libgtk-3\.so\.0, libasound\.so\.2, libweird\.so\.9 \(Electron loads them\)/);
  assert.match(m, /sudo apt-get install libasound2t64 libgtk-3-0t64/);
  assert.match(m, /whatever ships libweird\.so\.9/);
  assert.match(m, /not this branch's fault/);
});

test("lavapipeFound looks for Mesa's lvp ICD file", () => {
  const none = fixtureRoot({ "icd.d/intel_icd.json": "{}" });
  const lvp = fixtureRoot({ "icd.d/lvp_icd.x86_64.json": "{}" });
  assert.equal(lavapipeFound([join(none, "icd.d"), join(none, "missing")]), false);
  assert.equal(lavapipeFound([join(none, "icd.d"), join(lvp, "icd.d")]), true);
});

test("skewNextKey follows CI's cache key inputs, changes with any of them, and refuses a dirty tree", () => {
  const ids = Object.fromEntries(SKEW_NEXT_INPUTS.map((p, i) => [p, `id${i}`]));
  const git = (status) => (_root, args) => (args[0] === "status" ? status : `${ids[args[1].slice(5)]}\n`);
  const a = skewNextKey("/r", git(""));
  assert.match(a, /^[0-9a-f]{64}$/);
  assert.equal(skewNextKey("/r", git("")), a);
  ids.crates = "other";
  assert.notEqual(skewNextKey("/r", git("")), a);
  assert.equal(skewNextKey("/r", git(" M crates/fin-core/src/lib.rs\n")), null);
  assert.equal(skewNextKey("/r", () => null), null);
  assert.ok(SKEW_NEXT_INPUTS.includes("crates") && SKEW_NEXT_INPUTS.includes("Cargo.lock"));
});

test("the step fails when Playwright fails or the report check fails", () => {
  assert.equal(verdict(0, 0), 0);
  assert.equal(verdict(1, 0), 1);
  assert.equal(verdict(0, 1), 1);
  assert.equal(verdict(3, 1), 3);
});

test("preview.yml's skew-next cache key names the inputs the land key hashes", () => {
  const yml = readFileSync(new URL("../.github/workflows/preview.yml", import.meta.url), "utf8");
  const key = /key: skew-next-\$\{\{ runner\.os \}\}-\$\{\{ hashFiles\(([^)]*)\) \}\}/.exec(yml)?.[1];
  assert.ok(key, "the skew-next cache key in preview.yml");
  const paths = [...key.matchAll(/'([^']+)'/g)].map((m) => m[1].replace(/\/\*\*$/, ""));
  assert.deepEqual([...paths].sort(), [...SKEW_NEXT_INPUTS].sort());
});

/** A repository with land-check.sh and a fake land-client-gates.mjs whose `tools` exits `code`; a fake pnpm. */
function shellRepo(code) {
  const root = fixtureRoot({
    "scripts/land-check.sh": readFileSync(new URL("./land-check.sh", import.meta.url), "utf8"),
    "scripts/land-client-gates.mjs": `import { writeFileSync } from "node:fs";\nwriteFileSync(process.argv.at(-1) + "/../tools.ran", process.argv.slice(2).join(" "));\nif (${code}) console.error("land-check: the queue machine lacks libgtk-3.so.0");\nprocess.exit(${code});\n`,
    "bin/pnpm": "#!/bin/sh\nexit 0\n",
  });
  chmodSync(join(root, "bin/pnpm"), 0o755);
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd: root, encoding: "utf8" });
  git("init", "-q");
  git("add", "-A");
  git("commit", "-q", "-m", "x");
  return root;
}
const runShell = (root, steps, env = {}) => {
  const file = join(fixtureRoot({ "steps.tsv": `${steps.map((s) => s.join("\t")).join("\n")}\n` }), "steps.tsv");
  const cache = join(fixtureRoot({}), "cache");
  const r = spawnSync("bash", ["-e", "-o", "pipefail", "scripts/land-check.sh"], {
    cwd: root, encoding: "utf8",
    env: { ...baseEnv, PATH: `${join(root, "bin")}:${process.env.PATH}`, LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHECK_STEPS: file, LAND_CACHE_DIR: cache, LAND_CARGO_TARGET_DIR: fixtureRoot({}), LAND_MIN_FREE_GB: "0", LAND_TARGET_MAX_GB: "1000", ...env },
  });
  return { ...r, toolsRan: existsSync(join(cache, "..", "tools.ran")) ? readFileSync(join(cache, "..", "tools.ran"), "utf8") : null };
};

test("land-check.sh sets the client gates' tools up before any step when the plan runs them; a machine without one exits 2", { skip: SKIP }, () => {
  const marker = join(fixtureRoot({}), "ran");
  const steps = [["first", "-", `touch ${marker}`], ["client gates", "tests", "true", "-"]];
  const bad = runShell(shellRepo(2), steps);
  assert.equal(bad.status, 2, bad.stdout + bad.stderr);
  assert.match(bad.toolsRan ?? "", /^tools --cache .*cache$/);
  assert.equal(existsSync(marker), false, "no step ran after the tools failed");
  assert.match(bad.stdout, /client-gates tools +FAILED \(exit 2\)/);
  assert.match(bad.stderr + bad.stdout, /lacks libgtk-3\.so\.0/);

  const ok = runShell(shellRepo(0), steps);
  assert.equal(ok.status, 0, ok.stdout + ok.stderr);
  assert.equal(existsSync(marker), true);

  const without = runShell(shellRepo(2), [["first", "-", "true"]]);
  assert.equal(without.status, 0, without.stdout + without.stderr);
  assert.equal(without.toolsRan, null, "no client gates in the plan: no tools step");
});

test("a failed client-gates run is never rerun: the check fails", { skip: SKIP }, () => {
  const count = join(fixtureRoot({}), "count");
  const r = runShell(shellRepo(0), [["client gates", "tests", `echo x >> ${count}; exit 1`, "-"], ["other", "tests", "true", "-"]], { LAND_CHECK_SKIP_SETUP: "1" });
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.equal(readFileSync(count, "utf8"), "x\n");
  assert.match(r.stdout, /client gates +FAILED/);
});
