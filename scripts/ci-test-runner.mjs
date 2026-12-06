// The Windows runner of the Rust tests' binaries (ci.yml "Rust tests", as
// CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER): fin-compositor's test binaries with more than one
// GPU test run one test at a time, every other binary as cargo would run it. WARP
// (`FIN_GPU=software` on Windows) crashes its process (STATUS_ACCESS_VIOLATION inside
// d3d10warp.dll) when several of its devices are used at once in one process, and those binaries
// open a device per GPU test on libtest's parallel threads (spec 6 §5.2, #823). A product process
// holds one device at a time.
//
//   node scripts/ci-test-runner.mjs <test binary> [args...]
//
// Cargo runs the runner with the binary's path first and CARGO_PKG_NAME set to its package.
import { spawnSync } from "node:child_process";
import { existsSync, realpathSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** The test binaries that run one test at a time, by package and target name: fin-compositor's with
 * more than one GPU test (`caption` has one; `reference`, `geometry`, `corpus_layers` and the lib none). */
export const SERIAL = new Map([["fin-compositor", new Set(["all", "gpu", "mask", "group", "frame_blend", "adjust"])]]);

/** The arguments `binary` (of package `pkg`) runs with: `--test-threads=1` added for a SERIAL one. */
export function testArgs(pkg, binary, args) {
  const file = binary.split(/[\\/]/).pop() ?? "";
  const target = file.replace(/\.exe$/i, "").replace(/-[0-9a-f]{16}$/, "");
  const serial = SERIAL.get(pkg)?.has(target) === true;
  return serial && !args.some((a) => a.startsWith("--test-threads")) ? ["--test-threads=1", ...args] : args;
}

// Node runs the main module by its real path, so a script reached through a link or a differently
// cased path compares its real path, or it would exit 0 having run no test.
if (process.argv[1] !== undefined && existsSync(process.argv[1]) && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  const [binary, ...args] = process.argv.slice(2);
  if (binary === undefined) {
    console.error("usage: node scripts/ci-test-runner.mjs <test binary> [args...]");
    process.exit(2);
  }
  const r = spawnSync(binary, testArgs(process.env.CARGO_PKG_NAME, binary, args), { stdio: "inherit" });
  if (r.error) {
    console.error(`${binary}: ${r.error.message}`);
    process.exit(1);
  }
  // A crash's NTSTATUS (0xC0000005) comes back as the exit status; a signal (not on Windows) is 1.
  process.exit(r.status ?? 1);
}
