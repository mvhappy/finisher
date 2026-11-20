import { readFileSync } from "node:fs";
import { join } from "node:path";
import { report, rootArg, walk } from "./walk.mjs";

const SOURCE = /\.(rs|ts|tsx|mts|cts|js|mjs|cjs|py)$/;
const TEST = /(\.test\.|_test\.|(^|\/)tests\/)/;
// Vendored upstream code (6B-2 Task 2: the trimmed cros-codecs parsers, one 4,000-line file) is not
// ours to split; scripts/check-cros-codecs-trim.mjs guards its contents.
const VENDORED = ["third_party/cros-codecs/"];
const SOURCE_LIMIT = 600;
const TEST_LIMIT = 1500;

const root = rootArg();
const violations = [];
for (const path of walk(root)) {
  if (!SOURCE.test(path) || path.split("/").includes("generated") || VENDORED.some((v) => path.startsWith(v))) continue;
  const count = readFileSync(join(root, path), "utf8").split("\n").length - 1;
  const limit = TEST.test(path) ? TEST_LIMIT : SOURCE_LIMIT;
  if (count > limit) violations.push(`${path}: ${count} lines > ${limit}`);
}
report(violations);
