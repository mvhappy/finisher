import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { listedCrates } from "./check-clippy-config.mjs";
import { useCache } from "./gate-cache.mjs";
import { jobsFrom, runSteps } from "./gate-runner.mjs";

/** A light read-only check, run beside the others (gate-runner.mjs): it writes nothing in the tree
 * (at most its own temp dir) and never spawns cargo, itself or through a helper (it may run git or
 * pnpm). A new check joins only once that is read in it. Every other step runs one at a time on
 * one lane: the cargo steps and every check that runs cargo (`cargo run`, `metadata`, `tree`,
 * `fmt`, also through cargo-graph.mjs), so two never fight over the cargo lock. Typecheck (~4 GB
 * per tsc) runs `alone`, before the rest. */
function ro(script, extra = {}) {
  return ["node", [script], { parallel: true, ...extra }];
}

export const steps = [
  ro("scripts/check-file-size.mjs"),
  ro("scripts/check-cloud-imports.mjs"),
  ro("scripts/check-action-pins.mjs"),
  // Every workspace member with tests is run by some `cargo test` line of ci.yml (audit XCUT-3).
  ["node", ["scripts/check-ci-tests.mjs"]],
  // Every fuzz target has its nightly step, lockfile fetch and crash printout (6B-2 Task 8).
  ro("scripts/check-fuzz-targets.mjs"),
  // A crate with one shared test binary (autotests = false) leaves no tests/*.rs out of it (#1047).
  ro("scripts/check-test-binaries.mjs"),
  ro("scripts/check-js-licenses.mjs"),
  ro("scripts/check-font-catalog.mjs"),
  ro("scripts/check-eval-floats.mjs"),
  // An A0 hash never moves without an AUDIO_VERSION bump (6C Task 11), over the whole history.
  ro("scripts/check-a0-history.mjs"),
  // The N-1 client pin moves with every model schema step (arch D49, #317): build-skew-client.mjs builds it.
  ro("scripts/check-skew-pin.mjs"),
  // fin-core's test-only skew features (a server one synthetic model step newer) are built only by build-skew-next.mjs (#317).
  ro("scripts/check-skew-features.mjs"),
  // The client-path and skew runs are gates (arch D49, #317): both specs whole, no skip, and a CI
  // job that runs them with the REQUIRE variables and checks their report (`--report` there).
  ro("scripts/check-client-gates.mjs"),
  // Conventional Commits subjects and no `wip` commit in the commits not yet landed (audit XCUT-12, D7).
  ro("scripts/check-commit-messages.mjs"),
  ["node", ["scripts/check-wasm-deps.mjs"]],
  // Neither Lottie renderer, nor the T2 corpus, moves without a new T2 run (6F Decision 21).
  ro("scripts/check-lottie-pair.mjs"),
  ["node", ["scripts/check-generated-types.mjs"]],
  // The exported command registry (7B Decision 1): regenerated with `fin schema --registry`.
  ["node", ["scripts/check-registry.mjs"]],
  // The plugin handbook's page is the one `export_handbook` renders from HOST_FEATURES (fc §2.4 gate 4). Serial: it runs cargo.
  ["node", ["scripts/check-handbook.mjs"]],
  // Registry indexes and mirrors (#230): `scripts/registries/*.mjs` regenerated into a temp copy.
  ro("scripts/check-registries.mjs"),
  ["node", ["scripts/check-typecheck.mjs"], { alone: true, inputs: "not-rust" }],
  // The contracts' runtime envelope schemas against the generated Rust types.
  // Serial: vitest writes its results cache under node_modules/.vite.
  ["node", ["scripts/check-envelopes.mjs"]],
  // The fin-node tarball carries the runtime files, not its tests or the test-hooks binaries.
  // Never cached (gate-cache.mjs): `pnpm pack` lists the ignored build outputs on disk too.
  ro("scripts/check-pack-files.mjs", { cache: false }),
  ro("scripts/check-strip-types.mjs"),
  // The Rust SDK's recorded public set only grows by new entries (arch D45, #311).
  ro("scripts/check-sdk-surface.mjs"),
  // Error codes are append-only (arch D51, #323): against the merge base, no code changes class
  // or goes, and none becomes untyped, unless scripts/error-ledger-breaks.json lists it.
  ro("scripts/check-error-ledger.mjs"),
  ["node", ["scripts/check-rust-fmt.mjs"], { inputs: "rust-fmt" }],
  ["node", ["scripts/check-test-hooks.mjs"]],
  // Workers never start processes (5C-1 plan Decision 24).
  ro("scripts/check-worker-spawn.mjs"),
  // Test servers keep their secrets in files, never the OS keychain (6F Task 25).
  // Serial: it reads vitest configs (gate-runner.test.mjs keeps any script naming vitest out of the parallel ones).
  ["node", ["scripts/check-test-secrets.mjs"]],
  // No new wall-clock waits in tests: a per-file ratchet (owner 2026-11-30, no flaky tests).
  ro("scripts/check-test-waits.mjs"),
  // The flaky-test quarantine list is well formed and each entry's issue is open and titled `Flaky:` (offline: warns, passes).
  ro("scripts/check-flaky-quarantine.mjs"),
  ro("scripts/check-agent-spawn.mjs"),
  // The pinned Codex keeps only Apache-2.0 files (never bwrap) and its committed schema is the pin's (7E Task 2).
  ro("scripts/check-codex-pin.mjs"),
  // The Codex protocol's Effect Schemas are the pinned schema's, and rpc.ts sends only its allow-list (7E Task 3).
  ro("scripts/check-codex-protocol.mjs"),
  // No hand-loaded `fs`/`child_process` under apps/finisherd/src (the store spy's blind spot, 7D Task 11).
  ro("scripts/check-module-escapes.mjs"),
  // Who a principal is is asked through principal-is.ts' predicates, not by reading its kind (arch D53, #309).
  ro("scripts/check-principal-kind.mjs"),
  ro("scripts/check-private-door.mjs"),
  // The language gate (sp9 spec §11.1, O18): no literal a person reads and no joined message in the client,
  // the desktop app and the design system; keys, arguments and catalogue files agree; every error code
  // has its words or its line in scripts/i18n-error-ledger.json.
  ro("scripts/check-i18n.mjs"),
  // Layout mirrors for right-to-left languages: no physical CSS in the client and the design system (sp9 spec §11.1).
  ro("scripts/check-logical-css.mjs"),
  // The page loads no effect: the client imports the contracts' page-safe exports only (sp9 spec X1, plan Task 5).
  ro("scripts/check-client-imports.mjs"),
  // One function decides which encoder a purpose may use; encoders open only through
  // fin_codecs::open_encoder (6B-1 plan Decision 2).
  ro("scripts/check-encoder-call-sites.mjs"),
  ["node", ["scripts/check-native-deps.mjs"]],
  ["node", ["scripts/check-notices.mjs"]],
  // What the vendored dotlottie-web bundles has its notice (6F Task 17 review B3).
  ro("scripts/check-vendored-notices.mjs"),
  ["node", ["scripts/check-runtime-libs.mjs"]],
  // Model locks, the ONNX Runtime pin and the corpus list (8C Task 1): commit-pinned, licence read
  // at the upstream commit; an unpublished model ships only while no analyzer offers a language
  // it covers. Ages are check-model-age.mjs (network).
  ro("scripts/check-model-pins.mjs"),
  ["node", ["scripts/check-crate-deps.mjs"]],
  // No H.264 or HEVC code in Finisher's Rust (6B-2 OD1); the shipped binaries are check-release-binaries.mjs's (CI).
  ro("scripts/check-royalty-free.mjs"),
  // The trimmed cros-codecs copy is the trim script's output plus the listed patches, with no H.264/HEVC/VP8 (6B-2 Task 2).
  ro("scripts/check-cros-codecs-trim.mjs"),
  // The patched wgpu-hal copy is the locked version's tarball outside src/metal/ and Cargo.toml (7C Task 21).
  ro("scripts/check-wgpu-hal-copy.mjs"),
  // No zeno/std in the caption raster's closure, no unlisted SIMD feature in the layer rasters (6D Task 1).
  ["node", ["scripts/check-media-features.mjs"]],
  ro("scripts/check-clippy-config.mjs"),
  // The library-reader gate (plan 5D Decision 21): the crates that handle library paths, with
  // `disallowed-methods` denied (the unlisted `allow`s are check-clippy-config's).
  ["cargo", ["clippy", "-q", ...listedCrates(".").flatMap((c) => ["-p", c]), "--all-targets", "--", "-D", "clippy::disallowed_methods"]],
  ["cargo", ["build", "-q", "-p", "fin-core", "--target", "wasm32-unknown-unknown"]],
  // The error catalogue builds for the browser too (arch D51, #323).
  ["cargo", ["build", "-q", "-p", "fin-errors", "--target", "wasm32-unknown-unknown"]],
  ["cargo", ["build", "-q", "-p", "fin-text", "--target", "wasm32-unknown-unknown"]],
  ["cargo", ["build", "-q", "-p", "fin-plugin-api", "--target", "wasm32-unknown-unknown"]],
  // The manifest freeze (#742): a manifest field added after the first release has a `field:`
  // feature id, so an older host refuses it as PLUGIN_HOST_API, not as a schema error.
  ["cargo", ["test", "-q", "-p", "fin-plugin-api", "--test", "manifest_freeze"]],
  ["cargo", ["build", "-q", "-p", "fin-media", "-p", "fin-container", "--target", "wasm32-unknown-unknown"]],
  // The audio crate: mixer, resampler, effects and limiter build for the browser too (6C).
  ["cargo", ["build", "-q", "-p", "fin-audio", "--target", "wasm32-unknown-unknown"]],
  // The speech stages are pure and wasm32-clean (8C Task 5): A0 runs them on wasm32-wasip1.
  ["cargo", ["build", "-q", "-p", "fin-speech", "--target", "wasm32-unknown-unknown"]],
  // The compositor builds for the browser too (spec §5.3); 6A checks it, fin-wasm (6F) links it.
  ["cargo", ["check", "-q", "-p", "fin-compositor", "--features", "reference", "--target", "wasm32-unknown-unknown"]],
  // The browser's engine (6F Decision 2): the render-worker build and the import-free worklet build.
  ["cargo", ["build", "-q", "-p", "fin-wasm", "--target", "wasm32-unknown-unknown"]],
  ["cargo", ["build", "-q", "-p", "fin-wasm", "--target", "wasm32-unknown-unknown", "--no-default-features", "--features", "worklet"]],
  // Lints for both feature sets (the browser's code is only compiled on wasm32).
  ["cargo", ["clippy", "-q", "-p", "fin-wasm", "--target", "wasm32-unknown-unknown", "--", "-D", "warnings"]],
  ["cargo", ["clippy", "-q", "-p", "fin-wasm", "--target", "wasm32-unknown-unknown", "--no-default-features", "--features", "worklet", "--", "-D", "warnings"]],
  // Eval fixtures (7H Task 2): permissive licences with URL and read date, task refs pinned, no media in the tree.
  ro("scripts/check-eval-fixtures.mjs"),
];
// The licence, advisory, source and ban gate (cargo-deny). Off Windows a missing cargo-deny fails
// the gates (audit XCUT-14) unless FIN_SKIP_DENY=1 skips it on purpose; a skip is named in the
// summary either way. Advisories (review #46) need the RustSec database: fetched (or updated) into
// ~/.cargo/advisory-dbs, or with FIN_DENY_OFFLINE=1 (`--offline`) only the cached copy is used.
export function denyPlan({ platform = process.platform, env = process.env, installed }) {
  if (platform === "win32") return { skip: "cargo deny (Windows: run on macOS and Linux)" };
  if (env.FIN_SKIP_DENY === "1") return { skip: "cargo deny (FIN_SKIP_DENY=1)" };
  if (!installed()) return { fail: "cargo deny is not installed: `cargo install cargo-deny --locked`, or FIN_SKIP_DENY=1 to skip it" };
  const offline = env.FIN_DENY_OFFLINE === "1" ? ["--offline"] : [];
  return { step: ["cargo", ["deny", ...offline, "check", "advisories", "licenses", "sources", "bans"]] };
}

/** `--fast` (land submit's presubmit, scripts/land-presubmit.sh): only the `ro` checks, so
 * nothing builds or runs cargo, tsc or vitest (no cargo deny either). Any other argument is refused. */
export const FAST_SKIP = "cargo deny and every step that builds or runs cargo, tsc or vitest (--fast)";
/**
 * `--scope diff` (land submit's presubmit check, through land-plan.mjs and LAND_CHECK_SCOPE): every
 * node check, but the typecheck only with `--ts` (the range selects a TypeScript package), the cargo
 * steps only for the crates of `--crates a,b` (the range's selection; the library-reader clippy line
 * narrowed to those of its crates), and cargo deny only with `--deny` (Cargo.lock or deny.toml
 * changed). The merge queue's runner runs every step; only the presubmit check takes this scope.
 */
export function parseArgs(argv) {
  const opts = { fast: false, scope: "full", crates: [], ts: false, deny: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--fast") opts.fast = true;
    else if (a === "--scope" && (argv[i + 1] === "diff" || argv[i + 1] === "full")) opts.scope = argv[++i];
    else if (a === "--crates" && i + 1 < argv.length) opts.crates = argv[++i].split(",").filter(Boolean);
    else if (a === "--ts") opts.ts = true;
    else if (a === "--deny") opts.deny = true;
    else throw new Error(`gates: unknown argument ${JSON.stringify(a)} (--fast, or --scope diff|full [--crates a,b] [--ts] [--deny])`);
  }
  return opts;
}

/** The crates a cargo step names with `-p`. */
const crateArgs = (args) => args.flatMap((a, i) => (args[i - 1] === "-p" ? [a] : []));

/** The steps a run takes: every one; with `fast` only the light read-only ones; with scope diff, see parseArgs. */
export function selectSteps(all, { fast = false, scope = "full", crates = [], ts = false } = {}) {
  if (fast) return all.filter(([, , o]) => o?.parallel === true);
  if (scope !== "diff") return all;
  const picked = new Set(crates);
  const out = [];
  for (const step of all) {
    const [cmd, args, o] = step;
    if (cmd === "node") {
      if (args[0] === "scripts/check-typecheck.mjs" && !ts) continue;
      out.push(step);
      continue;
    }
    const named = crateArgs(args);
    const kept = named.filter((c) => picked.has(c));
    if (kept.length === 0) continue;
    // A multi-crate line keeps only the picked crates (the library-reader clippy), the rest as it is.
    if (kept.length === named.length) out.push(step);
    else out.push([cmd, args.filter((a, i) => !(a === "-p" && !picked.has(args[i + 1])) && !(args[i - 1] === "-p" && !picked.has(a))), o]);
  }
  return out;
}

/** The closing line: how many steps failed, and every gate that did not run. */
export function summary(failed, total, skipped) {
  const head = failed ? `gates: ${failed} of ${total} failed` : `gates: all ${total} passed`;
  return skipped.length ? `${head}; skipped: ${skipped.join(", ")}` : head;
}

async function main() {
  const skipped = [];
  let failed = 0;
  let opts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (e) {
    console.error(e.message);
    process.exitCode = 2;
    return;
  }
  const jobs = jobsFrom();
  const { fast } = opts;
  const selected = [...selectSteps(steps, opts)];
  const omitted = steps.length - selected.length; // the static steps left out, before cargo deny is added
  const diff = opts.scope === "diff";
  // Steps green at this exact state are not run again (gate-cache.mjs); never in CI, the land check,
  // --fast or --scope (the presubmit check's scope runs every selected step).
  const cache = useCache(selected, opts);
  const run = cache.run;
  if (cache.note) skipped.push(cache.note);
  const plan = fast || (diff && !opts.deny) ? {} : denyPlan({ installed: () => spawnSync("cargo", ["deny", "--version"], { stdio: "ignore" }).status === 0 });
  if (plan.step) run.push(plan.step);
  if (plan.skip) skipped.push(plan.skip);
  if (plan.fail) {
    console.log(`gates: ${plan.fail}`);
    failed++;
  }
  await runSteps(run, {
    jobs,
    print: (step, { status, output }) => {
      const [cmd, args] = step;
      process.stdout.write(output);
      if (status !== 0) {
        console.log(`gates: ${cmd} ${args.join(" ")} failed`);
        failed++;
      } else cache.passed(step);
    },
  });
  cache.finish();
  if (fast) skipped.push(`${steps.length - run.length + 1} steps: ${FAST_SKIP}`);
  else if (diff) {
    const n = omitted + (opts.deny ? 0 : 1);
    if (n > 0) skipped.push(`${n} steps for what the range does not touch (--scope diff${opts.deny ? "" : ", cargo deny: Cargo.lock and deny.toml unchanged"}; the merge queue runs them)`);
  }
  console.log(summary(failed, run.length + (plan.fail ? 1 : 0), skipped));
  process.exitCode = failed ? 1 : 0;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await main();
