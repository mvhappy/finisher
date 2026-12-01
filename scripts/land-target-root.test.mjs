// land-target-root.sh: the host's root for cargo target dirs (the Mac's is on another volume), and
// land-check.sh's default target dir under it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";

const SKIP = process.platform === "win32" && "bash runner";
const src = (f) => readFileSync(new URL(`./${f}`, import.meta.url), "utf8");
const baseEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_") && k !== "CARGO_TARGET_DIR" && k !== "XDG_CONFIG_HOME"));

function root(env, file) {
  const dir = fixtureRoot({ "land-target-root.sh": src("land-target-root.sh"), ...(file === undefined ? {} : { "home/.config/lanes/presubmit.env": file }) });
  const r = spawnSync("bash", ["-c", ". ./land-target-root.sh && land_target_root"], { cwd: dir, encoding: "utf8", env: { ...baseEnv, HOME: join(dir, "home"), ...env } });
  assert.equal(r.status, 0, r.stderr);
  return { out: r.stdout.trim(), home: join(dir, "home") };
}

test("LAND_PRESUBMIT_TARGET_ROOT wins over the host file", { skip: SKIP }, () => {
  assert.equal(root({ LAND_PRESUBMIT_TARGET_ROOT: "/vol/targets" }, "LAND_PRESUBMIT_TARGET_ROOT=/elsewhere\n").out, "/vol/targets");
});

test("unset, the host's presubmit.env names it: quotes, export, comments, ~/ and CRLF as land reads them", { skip: SKIP }, () => {
  assert.equal(root({}, "CARGO_BUILD_JOBS=4\nexport LAND_PRESUBMIT_TARGET_ROOT=/Volumes/Storage/fin-targets  # the big disk\r\n").out, "/Volumes/Storage/fin-targets");
  assert.equal(root({}, "LAND_PRESUBMIT_TARGET_ROOT=\"/a b/t\"\n").out, "/a b/t");
  const r = root({}, "LAND_PRESUBMIT_TARGET_ROOT=~/big\n");
  assert.equal(r.out, `${r.home}/big`);
  // LAND_PRESUBMIT_ENV_FILE names another file; a missing one gives the default.
  const other = join(fixtureRoot({ "p.env": "LAND_PRESUBMIT_TARGET_ROOT=/other\n" }), "p.env");
  assert.equal(root({ LAND_PRESUBMIT_ENV_FILE: other }, "LAND_PRESUBMIT_TARGET_ROOT=/not-this\n").out, "/other");
});

test("as land reads the file: the first line of the key wins; a caller's empty value stands (the default then)", { skip: SKIP }, () => {
  assert.equal(root({}, "LAND_PRESUBMIT_TARGET_ROOT=/first\nLAND_PRESUBMIT_TARGET_ROOT=/second\n").out, "/first");
  const r = root({ LAND_PRESUBMIT_TARGET_ROOT: "" }, "LAND_PRESUBMIT_TARGET_ROOT=/from-file\n");
  assert.equal(r.out, `${r.home}/.cache/fin-targets`);
});

test("with neither, ~/.cache/fin-targets", { skip: SKIP }, () => {
  const r = root({});
  assert.equal(r.out, `${r.home}/.cache/fin-targets`);
  const e = root({}, "CARGO_BUILD_JOBS=4\n");
  assert.equal(e.out, `${e.home}/.cache/fin-targets`);
});

test("land-check.sh's default target dir is under the host's root", { skip: SKIP }, () => {
  const dir = fixtureRoot({
    "scripts/land-check.sh": src("land-check.sh"), "scripts/land-target-root.sh": src("land-target-root.sh"), "tracked.txt": "x\n",
    "steps.tsv": "show\t-\techo \"target=$CARGO_TARGET_DIR\"\n",
    "home/.config/lanes/presubmit.env": "LAND_PRESUBMIT_TARGET_ROOT=/Volumes/Storage/fin-targets\n",
  });
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd: dir, encoding: "utf8" });
  git("init", "-q"); git("add", "tracked.txt", "scripts"); git("commit", "-q", "-m", "x");
  const r = spawnSync("bash", ["-e", "-o", "pipefail", "scripts/land-check.sh"], {
    cwd: dir, encoding: "utf8",
    env: { ...baseEnv, HOME: join(dir, "home"), LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHECK_STEPS: join(dir, "steps.tsv"), LAND_CHECK_SKIP_SETUP: "1" },
  });
  assert.match(r.stdout, /^target=\/Volumes\/Storage\/fin-targets\/land-check-[0-9a-f]{12}$/m, r.stdout + r.stderr);
});
