import { readFileSync } from "node:fs";
import { join } from "node:path";
import { report, rootArg, walk } from "./walk.mjs";

const SOURCE = /\.(rs|ts|tsx|mts|cts|js|mjs|cjs|py)$/;
// Hand-written C and C++ live only in the -sys crates' shims; third_party/ submodules are upstream's.
const NATIVE_SOURCE = /^crates\/.*\.(c|h|cc|cpp|hpp)$/;
const TEST = /(\.test\.|_test\.|(^|\/)tests\/)/;
// Upstream code and upstream's generated output are not ours to split:
// - third_party/cros-codecs/: the trimmed cros-codecs parsers (6B-2 Task 2, one 4,000-line file);
//   scripts/check-cros-codecs-trim.mjs guards its contents.
// - crates/fin-vpx-sys/config/: libvpx's configure and rtcd output per target (6B-2 Task 9,
//   vpx_dsp_rtcd.h is 953 lines), written by scripts/gen-vpx-config.mjs.
// - third_party/wgpu-hal/: crates.io's wgpu-hal 30.0.1 with Finisher's Metal shader archive patch
//   (7C Task 21; its UPSTREAM.md and PATCHES.md say what differs).
const VENDORED = ["third_party/cros-codecs/", "crates/fin-vpx-sys/config/", "third_party/wgpu-hal/"];
const SOURCE_LIMIT = 600;
const TEST_LIMIT = 1500;

const root = rootArg();
const violations = [];
for (const path of walk(root)) {
  if (!(SOURCE.test(path) || NATIVE_SOURCE.test(path)) || path.split("/").includes("generated") || VENDORED.some((v) => path.startsWith(v))) continue;
  const count = readFileSync(join(root, path), "utf8").split("\n").length - 1;
  const limit = TEST.test(path) ? TEST_LIMIT : SOURCE_LIMIT;
  if (count > limit) violations.push(`${path}: ${count} lines > ${limit}`);
}
report(violations);
