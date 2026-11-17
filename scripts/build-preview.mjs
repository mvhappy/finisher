// `@finisher/preview`'s browser build (6F Decision 30): no bundler and no bare specifiers. `tsc`
// emits ES modules into packages/preview/dist/ (relative imports only, `.ts` rewritten to `.js`)
// and the data files next to the code are copied as they are. The wasm half is build-wasm.mjs
// (dist/wasm/); Task 20 adds the harness page (index.html, harness.js, smoke/) at the root of dist/, which
// `finisherd --preview-harness` serves at /harness/; Tasks 17 and 21 add the vendored dotlottie-web.
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, readdirSync, rmSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const repoRoot = () => resolve(dirname(fileURLToPath(import.meta.url)), "..");
export const packageDir = (root = repoRoot()) => join(root, "packages/preview");

/** Every file under `dir` whose name ends with one of `suffixes`. */
export function filesWithSuffix(dir, suffixes) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const path = join(dir, e.name);
    if (e.isDirectory()) return filesWithSuffix(path, suffixes);
    return suffixes.some((s) => e.name.endsWith(s)) ? [path] : [];
  });
}

export function buildPreview({ root = repoRoot() } = {}) {
  const pkg = packageDir(root);
  const dist = join(pkg, "dist");
  mkdirSync(dist, { recursive: true });
  // Only the compiled half is replaced: dist/wasm/ belongs to build-wasm.mjs.
  for (const e of readdirSync(dist, { withFileTypes: true }).filter((e) => e.name !== "wasm")) rmSync(join(dist, e.name), { recursive: true, force: true });
  const tsc = spawnSync("pnpm", ["exec", "tsc", "-p", join(pkg, "tsconfig.build.json")], { stdio: "inherit", cwd: root, shell: process.platform === "win32" });
  if (tsc.status !== 0) throw new Error("tsc failed");
  for (const file of filesWithSuffix(join(pkg, "src"), [".json"])) {
    const to = join(dist, relative(join(pkg, "src"), file));
    mkdirSync(dirname(to), { recursive: true });
    cpSync(file, to);
  }
  buildHarness({ root, pkg, dist });
  return dist;
}

/** The harness page (6F Task 20): `harness.ts` compiled beside `index.html` and the smoke fixtures. */
export function buildHarness({ root, pkg, dist }) {
  const tsc = spawnSync("pnpm", ["exec", "tsc", "-p", join(pkg, "tsconfig.harness.json")], { stdio: "inherit", cwd: root, shell: process.platform === "win32" });
  if (tsc.status !== 0) throw new Error("tsc failed (harness)");
  cpSync(join(pkg, "harness/index.html"), join(dist, "index.html"));
  cpSync(join(pkg, "harness/smoke"), join(dist, "smoke"), { recursive: true });
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    console.log(`build-preview: ${buildPreview()}`);
  } catch (e) {
    console.error(`build-preview: ${e.message}`);
    process.exitCode = 1;
  }
}
