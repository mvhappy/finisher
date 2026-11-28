// `build:test`: the test addon (feature `test-hooks`) into `test/native/`, then its worker and
// launcher binaries (`copy-workers.mjs --test`). Local builds are incremental (#852): after a
// fin-core edit the addon's cargo calls drop from about 2 min to under 30 s, for about 5.5 GB of
// release incremental data in the target dir. `CARGO_BUILD_INCREMENTAL` turns it on over a cargo
// config's `[build] incremental = false`, which beats every profile. Not `CARGO_INCREMENTAL`: build
// scripts inherit that one, and sccache then fails every C compile it wraps ("incremental
// compilation is prohibited"). An exported `RUSTC_WRAPPER` is kept: sccache passes incremental Rust
// compiles through uncached, while clearing it changes the build inputs cargo and the C crates'
// build scripts track, so every C crate shared with a plain release build (`build`, land-check)
// would rebuild each time the two alternate (#852). CI starts from a cold target dir each run,
// where incremental data only costs, so it keeps the default.
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const env = process.env.CI ? process.env : { ...process.env, CARGO_BUILD_INCREMENTAL: "true" };
const cliPkg = createRequire(join(pkg, "package.json")).resolve("@napi-rs/cli/package.json");
const napi = join(dirname(cliPkg), "dist", "cli.js");

function run(args) {
  const r = spawnSync(process.execPath, args, { cwd: pkg, env, stdio: "inherit" });
  if (r.error || r.status !== 0) {
    console.error(`build-test: ${args.join(" ")} failed${r.error ? `: ${r.error.message}` : ""}`);
    process.exit(r.status ?? 1);
  }
}

run([napi, "build", "--platform", "--release", "--manifest-path", "../../crates/fin-node/Cargo.toml", "--output-dir", "test/native", "--no-js", "--features", "test-hooks"]);
run([join(pkg, "scripts", "copy-workers.mjs"), "--test"]);
