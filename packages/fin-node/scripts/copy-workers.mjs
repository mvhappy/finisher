// Builds `fin-workers` and the 7C launcher `fin-sandbox-exec` (release) and copies them beside
// the fin-node `.node` file (5C-1 plan, Decision 2; plan 7C Task 5): `packages/fin-node/` for `build`, `packages/fin-node/test/native/` with the
// test families (`--test`, feature `test-hooks`) for `build:test`. The cargo target directory
// comes from `cargo metadata`, so `CARGO_TARGET_DIR` is honoured. Needs no network.
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, mkdirSync, renameSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { sweepTemps, tempPath } from "./addon-copy.mjs";

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repo = resolve(pkg, "../..");
const test = process.argv.includes("--test");

function run(cmd, args) {
  const r = spawnSync(cmd, args, { cwd: repo, stdio: ["ignore", "pipe", "inherit"], encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  if (r.error || r.status !== 0) {
    console.error(`copy-workers: ${cmd} ${args.join(" ")} failed${r.error ? `: ${r.error.message}` : ""}`);
    process.exit(r.status ?? 1);
  }
  return r.stdout;
}

// The 7C launcher (plan 7C Task 5) ships beside the workers. Test builds honour the status stub.
if (test) {
  // One call for both (#852): built apart, the two graphs resolve a few third-party crates with
  // different features, so fin-core and every crate between it and the launcher compiled twice
  // after a fin-core edit (the launcher's call alone took 27-34 s). Unified, fin-workers' features
  // do not change; the launcher gains fin-jobs' `test-hooks` (test-only APIs it never calls),
  // `serde_json/raw_value` and `memchr/default`. A plain `test-hooks` names both packages' own
  // feature: `fin-workers/test-hooks` would name their self dev-dependencies and enable nothing.
  run("cargo", ["build", "--release", "-p", "fin-workers", "-p", "fin-sandbox", "--bin", "fin-workers", "--bin", "fin-sandbox-exec", "--features", "test-hooks"]);
} else {
  // Shipped builds stay one `-p` each: ci.yml's release-binary check reads each as built alone.
  run("cargo", ["build", "--release", "-p", "fin-workers"]);
  run("cargo", ["build", "--release", "-p", "fin-sandbox", "--bin", "fin-sandbox-exec"]);
}
const target = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--no-deps"])).target_directory;
const out = test ? join(pkg, "test", "native") : pkg;
mkdirSync(out, { recursive: true });
const names = ["fin-workers", "fin-sandbox-exec"];
sweepTemps(out, names);
for (const name of names) {
  const exe = process.platform === "win32" ? `${name}.exe` : name;
  // Copy then rename, through a temp name unique to this process: a running test never sees a
  // half-written binary, and two builds at once never write the same temp file.
  const tmp = tempPath(join(out, exe));
  try {
    copyFileSync(join(target, "release", exe), tmp);
    if (process.platform !== "win32") chmodSync(tmp, 0o755);
    renameSync(tmp, join(out, exe));
  } finally {
    rmSync(tmp, { force: true });
  }
}
