// `@finisher/preview`'s browser build (6F Decision 30): no bundler and no bare specifiers. `tsc`
// emits ES modules into packages/preview/dist/ (relative imports only, `.ts` rewritten to `.js`)
// and the data files next to the code are copied as they are. The wasm half is build-wasm.mjs
// (dist/wasm/); Task 20 adds the harness page (index.html, harness.js, smoke/) at the root of dist/, which
// `finisherd --preview-harness` serves at /harness/; Tasks 17 and 21 add the vendored dotlottie-web.
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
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

/**
 * The harness page (6F Task 20): `harness.ts` and the page modules it loads (`client-path.ts`,
 * #317) compiled beside `index.html` and the smoke fixtures. A page module imports `src/`'s
 * modules as its neighbours (`./rpc/…`, the `rootDirs` only tsconfig.harness.json sets, #594), so the harness program holds both halves; it
 * is emitted into a scratch folder and only the `.js` files under `harness/` (any depth) are kept: `dist/` already has `src/`'s.
 */
export function buildHarness({ root, pkg, dist }) {
  const out = mkdtempSync(join(tmpdir(), "fin-harness-build-"));
  try {
    const tsc = spawnSync("pnpm", ["exec", "tsc", "-p", join(pkg, "tsconfig.harness.build.json"), "--outDir", out], { stdio: "inherit", cwd: root, shell: process.platform === "win32" });
    if (tsc.status !== 0) throw new Error("tsc failed (harness)");
    // Recursively, so a page module in a subfolder lands at the path its importer names.
    cpSync(join(out, "harness"), dist, { recursive: true, filter: (src) => statSync(src).isDirectory() || src.endsWith(".js") });
  } finally {
    rmSync(out, { recursive: true, force: true });
  }
  cpSync(join(pkg, "harness/index.html"), join(dist, "index.html"));
  cpSync(join(pkg, "harness/smoke"), join(dist, "smoke"), { recursive: true });
}

// Node runs the main module by its real path, so a script reached through a link (macOS `/tmp`,
// `/var` → `/private/…`) compares its real path, or it would exit 0 having done nothing.
if (process.argv[1] !== undefined && existsSync(process.argv[1]) && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  try {
    console.log(`build-preview: ${buildPreview()}`);
  } catch (e) {
    console.error(`build-preview: ${e.message}`);
    process.exitCode = 1;
  }
}
