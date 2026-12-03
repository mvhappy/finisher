import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, watch, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { CacheFault } from "./land-skew-cache.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";
import {
  acceptEntry, checkLibs, exportFingerprint, landedEntry, writesCache, freeDisk, gatesEnv, gatesTarget, lacksMessage, lavapipeFound, MachineLacks, missingLibs, prepare, projectTimes, RUN_ENV, run, runEnv, runGates, verdict,
} from "./land-client-gates.mjs";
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

test("runGates: a failing spec fails the step whatever the report check says; no report fails; no retries are asked for", () => {
  const cache = fixtureRoot({});
  const calls = [];
  const gates = (pwStatus, { writeReport = true, checkStatus = 0 } = {}) =>
    runGates({
      cache, env: { PATH: process.env.PATH, DISPLAY: ":0" },
      pw: (args, opts) => {
        calls.push({ args, env: opts.env });
        if (writeReport) writeFileSync(opts.env.PLAYWRIGHT_JSON_OUTPUT_NAME, "{}");
        return { status: pwStatus };
      },
      check: () => ({ status: checkStatus }),
    });
  assert.equal(gates(1), 1, "a red client-path spec: Playwright exits 1, the step fails even if the report check passed");
  assert.equal(gates(0, { checkStatus: 1 }), 1, "a skip or a flaky test: the report check fails the step");
  assert.equal(gates(0, { writeReport: false }), 1, "no report: fails");
  assert.equal(gates(0), 0);
  for (const { args, env } of calls) {
    assert.deepEqual(args.slice(-3), ["client-path", "skew", "--reporter=list,json"]);
    assert.ok(!args.some((a) => /retries|--pass-with-no-tests|--last-failed|--grep/.test(a)), args.join(" "));
    assert.equal(env.FIN_REQUIRE_BROWSER, "1");
    assert.equal(env.DISPLAY, undefined);
  }
});

test("the step fails when Playwright fails or the report check fails", () => {
  assert.equal(verdict(0, 0), 0);
  assert.equal(verdict(1, 0), 1);
  assert.equal(verdict(0, 1), 1);
  assert.equal(verdict(3, 1), 3);
});

test("checkLibs: a missing library is the machine's (MachineLacks), an unreadable shell or a failed ldd is not a pass", () => {
  const exe = join(fixtureRoot({ "shell": "" }), "shell");
  const ldd = (out, status = 0) => () => ({ stdout: out, stderr: "", status });
  assert.doesNotThrow(() => checkLibs("x", exe, ldd("\tlibc.so.6 => /lib/libc.so.6 (0x1)\n")));
  assert.throws(() => checkLibs("x", exe, ldd("\tlibgtk-3.so.0 => not found\n", 1)), (e) => e instanceof MachineLacks && /libgtk-3-0t64/.test(e.message));
  assert.throws(() => checkLibs("x", exe, ldd("\tnot a dynamic executable\n", 1)), (e) => !(e instanceof MachineLacks) && /ldd .* failed/.test(e.message));
  assert.throws(() => checkLibs("x", join(exe, "..", "missing"), ldd("")), (e) => !(e instanceof MachineLacks) && /is not at/.test(e.message));
});

test("the run drops any display (as CI: Electron on headless Ozone) and sets CI's REQUIRE variables", () => {
  const env = runEnv({ DISPLAY: ":0", WAYLAND_DISPLAY: "wayland-0", PATH: "/bin" }, "cache", "r.json");
  assert.equal(env.DISPLAY, undefined);
  assert.equal(env.WAYLAND_DISPLAY, undefined);
  assert.deepEqual([env.PATH, env.PLAYWRIGHT_BROWSERS_PATH, env.PLAYWRIGHT_JSON_OUTPUT_NAME, env.FIN_REQUIRE_BROWSER, env.FIN_REQUIRE_BROWSER_GPU], ["/bin", join(resolve("cache"), "ms-playwright"), "r.json", "1", "1"]);
});

test("freeDisk fails below the skew builds' floor, naming the machine", () => {
  const dir = fixtureRoot({});
  const fs = (gb) => () => ({ bavail: gb * 4, bsize: 2 ** 28 });
  assert.doesNotThrow(() => freeDisk(join(dir, "not", "made"), {}, fs(30)));
  assert.throws(() => freeDisk(dir, {}, fs(10)), (e) => e instanceof MachineLacks && /only 10 GB free .*need 25.*not this branch's fault/.test(e.message));
  assert.doesNotThrow(() => freeDisk(dir, { FIN_SKEW_MIN_FREE_GB: "8" }, fs(10)));
});

test("a child that exits 75 (build-skew-next's disk floor) is the machine's: MachineLacks, so the step exits 75; any other failure is the step's", () => {
  const node = (code) => run(process.execPath, ["-e", `process.exit(${code})`], { stdio: "ignore" });
  assert.throws(() => node(75), (e) => e instanceof MachineLacks && /not fit.*not this branch's fault/.test(e.message));
  assert.throws(() => node(1), (e) => !(e instanceof MachineLacks) && /failed \(exit 1\)/.test(e.message));
  assert.doesNotThrow(() => node(0));
});

test("the step's builds use their own target dir inside the check's, and LAND_CLIENT_GATES_JOBS of the cores", () => {
  const env = gatesEnv({ CARGO_TARGET_DIR: "target", PATH: "/bin" });
  assert.deepEqual([env.CARGO_TARGET_DIR, env.CARGO_BUILD_JOBS, env.PATH, gatesTarget({ CARGO_TARGET_DIR: "target" })], [join(resolve("target"), "client-gates"), "4", "/bin", join(resolve("target"), "client-gates")]);
  assert.equal(gatesEnv({ CARGO_TARGET_DIR: "target", LAND_CLIENT_GATES_JOBS: "6" }).CARGO_BUILD_JOBS, "6");
  assert.throws(() => gatesEnv({ CARGO_TARGET_DIR: "target", LAND_CLIENT_GATES_JOBS: "0" }), /positive integer/);
  assert.throws(() => gatesEnv({}), /CARGO_TARGET_DIR is not set/);
});

test("prepare: fin linked from the check's target, every build in the step's own, the skew builds from the cache (a miss builds them online)", { skip: SKIP }, () => {
  const main = fixtureRoot({ "release/fin": "bin" });
  const cache = fixtureRoot({});
  const calls = [];
  const runStep = (cmd, args, { env }) => calls.push({ cmd: `${cmd.endsWith("node") || cmd === process.execPath ? "node" : cmd} ${args.join(" ")}`, target: env.CARGO_TARGET_DIR, jobs: env.CARGO_BUILD_JOBS, online: env.FIN_SKEW_CLIENT_ONLINE });
  let given;
  const skew = (o) => {
    given = o;
    o.buildClient();
    o.buildNext();
    o.cleanup();
    return { hit: false };
  };
  prepare({ cache, env: { CARGO_TARGET_DIR: main, PATH: process.env.PATH, FIN_SKEW_MIN_FREE_GB: "0" }, runStep, skew });
  const own = join(main, "client-gates");
  assert.equal(readFileSync(join(own, "release/fin"), "utf8"), "bin", "fin is the check's own build");
  assert.deepEqual(calls.map((c) => c.cmd), [
    "cargo build --release -p fin-codecs --features testing --example make_fixture",
    "node scripts/build-preview.mjs",
    "node scripts/build-skew-client.mjs --clean",
    "node scripts/build-skew-client.mjs",
    "node scripts/build-skew-next.mjs --class additive",
    "node scripts/build-skew-next.mjs --class breaking",
    "node scripts/build-skew-client.mjs --clean",
  ]);
  assert.ok(calls.every((c) => c.target === own && c.jobs === "4"), "never the check's target dir, never all the cores");
  assert.deepEqual(calls.map((c) => c.online ?? "-"), ["-", "-", "-", "1", "-", "-", "-"], "only the old tree's install is online");
  assert.deepEqual([given.target, given.cacheDir, given.commit], [own, join(cache, "skew3"), JSON.parse(readFileSync(new URL("../third_party/skew-client.json", import.meta.url), "utf8")).commit]);
  assert.throws(() => prepare({ cache, env: { CARGO_TARGET_DIR: fixtureRoot({}) }, runStep, skew }), /release\/fin is missing/);
});

/** A repository with land-check.sh and a fake land-client-gates.mjs whose `tools` exits `code`; a fake pnpm. */
function shellRepo(code) {
  const root = fixtureRoot({
    "scripts/land-check.sh": readFileSync(new URL("./land-check.sh", import.meta.url), "utf8"),
    "scripts/land-target-root.sh": readFileSync(new URL("./land-target-root.sh", import.meta.url), "utf8"),
    "scripts/land-client-gates.mjs": `import { writeFileSync } from "node:fs";\nwriteFileSync(process.argv.at(-1) + "/../tools.ran", process.argv.slice(2).join(" "));\nif (${code}) console.error("land-check: the queue machine lacks libgtk-3.so.0");\nprocess.exit(${code});\n`,
    "scripts/land-submodules.sh": "exit 0\n",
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
    env: { ...baseEnv, PATH: `${join(root, "bin")}:${process.env.PATH}`, LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHECK_STEPS: file, LAND_CACHE_DIR: cache, LAND_CARGO_TARGET_DIR: fixtureRoot({}), LAND_MIN_FREE_GB: "0", FIN_SKEW_MIN_FREE_GB: "0", LAND_BUILD_GROWTH_GB: "0", LAND_TARGET_MAX_GB: "1000", ...env },
  });
  return { ...r, toolsRan: existsSync(join(cache, "..", "tools.ran")) ? readFileSync(join(cache, "..", "tools.ran"), "utf8") : null };
};

/** shellRepo(0) with a `df` that reports `gb` GB free at the checkout (".") and `target` GB elsewhere (POSIX -Pk output, the 4th column in KiB). */
function diskRepo(gb, target = gb) {
  const root = shellRepo(0);
  writeFileSync(join(root, "bin/df"), `#!/bin/sh\nif [ "$2" = . ]; then kb=${gb * 1048576}; else kb=${target * 1048576}; fi\necho "Filesystem 1024-blocks Used Available Capacity Mounted"\necho "fake 0 0 $kb 0% /"\n`);
  chmodSync(join(root, "bin/df"), 0o755);
  return root;
}
const GATES = [["first", "-", "true"], ["client gates", "tests", "true", "-"]];
const DISK = { FIN_SKEW_MIN_FREE_GB: undefined, LAND_BUILD_GROWTH_GB: undefined };

test("a plan with client gates needs the skew builds' floor plus the build growth free up front: the whole check passes at it, exits 75 one GB under", { skip: SKIP }, () => {
  const at = runShell(diskRepo(45), GATES, DISK);
  assert.equal(at.status, 0, at.stdout + at.stderr);
  assert.match(at.stdout, /^free: 45 GB here, 45 GB at the target dir \(need 45\);/m);
  assert.match(at.stdout, /^land-check: free at the end: 45 GB at the target dir$/m);
  // The need is the target dir's (the skew builds'), not the checkout's.
  const under = runShell(diskRepo(45, 44), GATES, DISK);
  assert.equal(under.status, 75, under.stdout + under.stderr);
  assert.match(under.stderr, /^land-check: the machine has only 44 GB free at the target dir, needed 45 for a check with client gates \(the skew builds' 25 after the check's builds grow it by about 20, LAND_BUILD_GROWTH_GB\): .*the landing itself is not at fault$/m);
  assert.match(under.stdout, /disk +FAILED \(exit 75\)/);
  assert.equal(under.toolsRan, null, "no later step ran");
  // Without client gates in the plan only LAND_MIN_FREE_GB applies.
  const plain = runShell(diskRepo(44), [["first", "-", "true"]], DISK);
  assert.equal(plain.status, 0, plain.stdout + plain.stderr);
  assert.match(plain.stdout, /\(need 0\);/);
});

test("the up-front need: decimal settings (never octal), empty skew floor 0 as the skew builds read it, the greater of it and LAND_MIN_FREE_GB logged", { skip: SKIP }, () => {
  // 010 + 20 is 30 (octal would make it 28 and pass at 29).
  const octal = runShell(diskRepo(29), GATES, { FIN_SKEW_MIN_FREE_GB: "010", LAND_BUILD_GROWTH_GB: "20" });
  assert.equal(octal.status, 75, octal.stdout + octal.stderr);
  assert.match(octal.stderr, /needed 30 for a check with client gates/);
  const lead = runShell(diskRepo(30), GATES, { FIN_SKEW_MIN_FREE_GB: "08", LAND_BUILD_GROWTH_GB: "022" });
  assert.equal(lead.status, 0, lead.stdout + lead.stderr);
  const empty = runShell(diskRepo(20), GATES, { FIN_SKEW_MIN_FREE_GB: "", LAND_BUILD_GROWTH_GB: undefined });
  assert.equal(empty.status, 0, empty.stdout + empty.stderr);
  assert.match(empty.stdout, /\(need 20\);/);
  const min = runShell(diskRepo(60), GATES, { ...DISK, LAND_MIN_FREE_GB: "50" });
  assert.equal(min.status, 0, min.stdout + min.stderr);
  assert.match(min.stdout, /\(need 50\);/);
  for (const bad of ["20GB", "-1", "1234567"]) {
    const r = runShell(diskRepo(100), GATES, { ...DISK, LAND_BUILD_GROWTH_GB: bad });
    assert.equal(r.status, 75, `${bad}: ${r.stdout}${r.stderr}`);
    assert.match(r.stderr, /must be whole GB \(at most 6 digits\): fix the host's settings/);
  }
});

test("a df that fails at the end leaves no free-at-end line and keeps the check's verdict", { skip: SKIP }, () => {
  const root = diskRepo(45);
  // A failing df that still prints a usable-looking row and an error (DF_BROKEN, split in the step's
  // own logged command): neither is logged.
  const broken = `#!/bin/sh\\necho "Filesystem 1024-blocks Used Available Capacity Mounted"\\necho "fake 0 0 99999999 0%% /"\\necho DF_BRO""KEN >&2\\nexit 1\\n`;
  const r = runShell(root, [["first", "-", `printf '${broken}' > ${join(root, "bin/df")}`]], DISK);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(readFileSync(join(root, "bin/df"), "utf8"), /DF_BRO""KEN/, "the step replaced df");
  assert.doesNotMatch(r.stdout + r.stderr, /free at the end|DF_BROKEN/);
  assert.match(r.stdout, /^land-check: passed in/m);
});

test("land-check.sh sets the client gates' tools up before any step when the plan runs them; a machine without one exits 75", { skip: SKIP }, () => {
  const marker = join(fixtureRoot({}), "ran");
  const steps = [["first", "-", `touch ${marker}`], ["client gates", "tests", "true", "-"]];
  const bad = runShell(shellRepo(75), steps);
  assert.equal(bad.status, 75, bad.stdout + bad.stderr);
  assert.match(bad.toolsRan ?? "", /^tools --cache .*cache$/);
  assert.equal(existsSync(marker), false, "no step ran after the tools failed");
  assert.match(bad.stdout, /client-gates tools +FAILED \(exit 75\)/);
  assert.match(bad.stderr + bad.stdout, /lacks libgtk-3\.so\.0/);

  const ok = runShell(shellRepo(0), steps);
  assert.equal(ok.status, 0, ok.stdout + ok.stderr);
  assert.equal(existsSync(marker), true);

  const without = runShell(shellRepo(75), [["first", "-", "true"]]);
  assert.equal(without.status, 0, without.stdout + without.stderr);
  assert.equal(without.toolsRan, null, "no client gates in the plan: no tools step");
});

test("a failed client-gates run is never rerun, alone or in the tests group: the check fails", { skip: SKIP }, () => {
  const count = join(fixtureRoot({}), "count");
  const r = runShell(shellRepo(0), [["client gates", "tests", `echo x >> ${count}; exit 1`, "-"], ["other", "tests", "true", "-"]], { LAND_CHECK_SKIP_SETUP: "1" });
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.equal(readFileSync(count, "utf8"), "x\n");
  assert.match(r.stdout, /client gates +FAILED/);
});

test("a step of a parallel group killed by a signal, its row never written, fails the check and is named", { skip: SKIP }, () => {
  // Kills the group's job that runs the step (the parent of the step's own shell), as a signal would. `exec sh`
  // takes over the step's process, so sh's $PPID is that job; no $BASHPID, which macOS's bash 3.2 lacks.
  const kill = "exec sh -c 'kill -TERM $PPID; sleep 1'";
  const r = runShell(shellRepo(0), [["client gates", "tests", kill, "-"], ["vitest", "tests", "true", "-"]], { LAND_CHECK_SKIP_SETUP: "1" });
  assert.notEqual(r.status, 0, r.stdout + r.stderr);
  const summary = r.stdout.slice(r.stdout.indexOf("land-check summary"));
  assert.match(summary, /client gates +FAILED: killed before it finished/);
  assert.match(summary, /vitest +ok/);
  assert.match(summary, /land-check: FAILED/);
  assert.doesNotMatch(r.stdout, /land-check: passed/);
});

/** Resolves once `file` exists: an event of its directory, no timer (a file made between the check and the watch is caught by the second check). */
function appears(file) {
  return new Promise((resolve) => {
    const w = watch(dirname(file), () => { if (existsSync(file)) { w.close(); resolve(); } });
    if (existsSync(file)) { w.close(); resolve(); }
  });
}

test("a signal to the whole check (a timeout, a watchdog) fails it with 128+n, naming the steps it cut short", { skip: SKIP }, async () => {
  const root = shellRepo(0);
  const started = join(fixtureRoot({}), "started");
  const file = join(fixtureRoot({ "steps.tsv": `client gates\ttests\tuntil grep -qs '^vitest' "$(dirname "$LAND_FAILED_FILE")"/*.line; do sleep 0.05; done; touch ${started}; sleep 30\t-\nvitest\ttests\ttrue\t-\n` }), "steps.tsv");
  const child = spawn("bash", ["-e", "-o", "pipefail", "scripts/land-check.sh"], {
    cwd: root, detached: true,
    env: { ...baseEnv, PATH: `${join(root, "bin")}:${process.env.PATH}`, LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHECK_STEPS: file, LAND_CHECK_SKIP_SETUP: "1", LAND_CACHE_DIR: join(fixtureRoot({}), "cache"), LAND_CARGO_TARGET_DIR: fixtureRoot({}) },
  });
  let out = "";
  child.stdout.on("data", (d) => (out += d));
  child.stderr.on("data", (d) => (out += d));
  const done = new Promise((resolve) => child.on("close", (code) => resolve(code)));
  await Promise.race([appears(started), done]); // (a check that ended first fails the assertion below)
  // the client gates step sees vitest's row written, then signals
  assert.ok(existsSync(started), out);
  process.kill(-child.pid, "SIGTERM");
  assert.equal(await done, 143, out);
  const summary = out.slice(out.indexOf("land-check summary"));
  assert.match(summary, /client gates +FAILED: killed before it finished/);
  assert.match(summary, /vitest +ok/);
  assert.match(out, /killed by SIGTERM/);
  assert.match(out, /=== land-check: cut short, the log so far:\n\n=== land-check: client gates: until /, "the killed group's logs are printed");
  assert.match(summary, /land-check: FAILED \(exit 143\)/);
  assert.doesNotMatch(out, /land-check: passed/);
});

test("only the merge runner writes the skew cache; the export fingerprint names both surfaces", () => {
  assert.equal(writesCache({ LAND_ENTRIES: "a b" }), true);
  assert.equal(writesCache({ LAND_ENTRIES: "a", LAND_PRESUBMIT_RESULT: "/tmp/r" }), false, "a presubmit reads only");
  assert.equal(writesCache({}), false, "a check by hand reads only");
  const root = fixtureRoot({ "packages/fin-node/fin.node": "x", "packages/preview/dist/wasm/fin_wasm.js": "export function a() {}\n" });
  const fp = exportFingerprint({ root, surface: () => ["ingest", "plan"] });
  assert.equal(fp, "addon ingest plan\nwasm a");
  assert.notEqual(exportFingerprint({ root, surface: () => ["ingest", "plan", "measure"] }), fp);
});

test("landedEntry: an entry counts as landed only when built from LAND_BASE or an ancestor of it, not from a pending batch HEAD descends from (#1047 review 4)", () => {
  // Integration at A; a batch B being checked; a later check C on top of B (B has not landed).
  const repo = fixtureRoot({ "f.txt": "a\n" });
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...a], { cwd: repo, encoding: "utf8" });
  git("init", "-q");
  const commit = (msg) => {
    writeFileSync(join(repo, "f.txt"), `${msg}\n`);
    git("add", "-A");
    assert.equal(git("commit", "-qm", msg).status, 0, msg);
    return git("rev-parse", "HEAD").stdout.trim();
  };
  const A = commit("A");
  const B = commit("B");
  const C = commit("C");
  const landed = landedEntry({ root: repo, base: A });
  assert.deepEqual([landed({ builtFrom: A }), landed({ builtFrom: B }), landed({ builtFrom: C })], [true, false, false], "B is an ancestor of HEAD but has not landed");
  const accept = acceptEntry({ root: repo, base: A, surface: () => [] });
  assert.match(accept(repo, { builtFrom: B }), /has not landed/);
  assert.deepEqual([landedEntry({ root: repo, base: "" })({ builtFrom: A }), landed({}), landed(null)], [false, false, false], "no base: nothing has landed");
});

test("prepare: a fault of the skew cache's disk or lock is the machine's (MachineLacks, exit 75), a failed build is not", { skip: SKIP }, () => {
  const main = fixtureRoot({ "release/fin": "bin" });
  const env = { CARGO_TARGET_DIR: main, PATH: process.env.PATH, FIN_SKEW_MIN_FREE_GB: "0" };
  const runStep = () => {};
  assert.throws(() => prepare({ cache: fixtureRoot({}), env, runStep, skew: () => { throw new CacheFault("land-skew-cache: storing x: ENOSPC"); } }), (e) => e instanceof MachineLacks && /ENOSPC/.test(e.message));
  assert.throws(() => prepare({ cache: fixtureRoot({}), env, runStep, skew: () => { throw new Error("cargo failed"); } }), (e) => !(e instanceof MachineLacks) && /cargo failed/.test(e.message));
});

test("acceptEntry: a cache entry serves only when built from a landed commit and exporting what this tree's builds export", () => {
  const glue = "export class Session {\n    apply(tx) {}\n}\n";
  const root = fixtureRoot({ "packages/fin-node/fin-node.linux-x64-gnu.node": "own", "packages/preview/dist/wasm/fin_wasm.js": glue });
  const entry = fixtureRoot({
    "skew-next/additive/addon/fin-node.linux-x64-gnu.node": "cached",
    "skew-next/breaking/addon/fin-node.linux-x64-gnu.node": "cached",
    "skew-next/additive/client/wasm/fin_wasm.js": glue,
    "skew-next/breaking/client/wasm/fin_wasm.js": glue,
  });
  const surfaces = { own: ["Engine", "Engine.bind"], cached: ["Engine", "Engine.bind"] };
  const surface = (f) => surfaces[readFileSync(f, "utf8")];
  const accept = acceptEntry({ root, isAncestor: (c) => c === "landed", surface });
  assert.equal(accept(entry, { builtFrom: "landed" }), null);
  assert.match(accept(entry, { builtFrom: null }), /names no commit/);
  assert.match(accept(entry, { builtFrom: "rejected" }), /has not landed/);
  surfaces.own = ["Engine", "Engine.bind", "Engine.lease"];
  assert.match(accept(entry, { builtFrom: "landed" }), /addon exports differ .*\+Engine\.lease/);
  surfaces.own = surfaces.cached;
  writeFileSync(join(entry, "skew-next/breaking/client/wasm/fin_wasm.js"), "export class Session {\n}\n");
  assert.match(accept(entry, { builtFrom: "landed" }), /breaking wasm bindings differ .*Session\.apply/);
});

test("projectTimes sums each project's test time per spec file of a Playwright JSON report", () => {
  const t = (projectName, ...durations) => ({ projectName, results: durations.map((duration) => ({ duration })) });
  const report = { suites: [
    { file: "client-path.spec.ts", specs: [{ file: "client-path.spec.ts", tests: [t("chromium", 1500), t("electron", 2000)] }] },
    { file: "skew.spec.ts", specs: [], suites: [{ specs: [{ file: "skew.spec.ts", tests: [t("chromium", 1000), t("chromium", 500, 250)] }] }] },
  ] };
  assert.deepEqual(projectTimes(report), [
    "chromium client-path.spec.ts: 1 tests, 1.5s",
    "chromium skew.spec.ts: 2 tests, 1.8s",
    "electron client-path.spec.ts: 1 tests, 2.0s",
  ]);
  assert.deepEqual(projectTimes({}), []);
});
