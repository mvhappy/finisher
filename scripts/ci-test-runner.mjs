// The Windows runner of the Rust tests' binaries (ci.yml "Rust tests", as
// CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER): fin-compositor's `all` test binary runs one test at
// a time, every other binary as cargo would run it. WARP (`FIN_GPU=software` on Windows) crashes
// its process (STATUS_ACCESS_VIOLATION inside d3d10warp.dll) when several of its devices are used
// at once in one process, and `all` opens a device per test on libtest's parallel threads (spec 6
// §5.2, #823). A product process holds one device at a time.
//
//   node scripts/ci-test-runner.mjs <test binary> [args...]
//
// Cargo runs the runner with the binary's path first and CARGO_PKG_NAME set to its package.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

/** fin-compositor's test binaries that run one test at a time, by target name. */
export const SERIAL = new Map([["fin-compositor", new Set(["all"])]]);

/** The arguments `binary` (of package `pkg`) runs with: `--test-threads=1` added for a SERIAL one. */
export function testArgs(pkg, binary, args) {
  const file = binary.split(/[\\/]/).pop() ?? "";
  const target = file.replace(/\.exe$/i, "").replace(/-[0-9a-f]{16}$/, "");
  const serial = SERIAL.get(pkg)?.has(target) === true;
  return serial && !args.some((a) => a.startsWith("--test-threads")) ? [...args, "--test-threads=1"] : args;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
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
