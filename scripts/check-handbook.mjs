// Drift gate for the plugin handbook (P0 Task 6, fc §2.4 gate 4): `docs/plugins/host-features.md`
// is the page `crates/fin-plugin-api/examples/export_handbook.rs` renders from `HOST_FEATURES` and
// the doc comments of the types it names. This re-renders it and compares (HANDBOOK_DRIFT); the
// fix is always `pnpm regen`. It runs cargo, so it is a serial step of `pnpm gates`, not a `ro` one.
// `--renderer <module.mjs>` replaces the cargo run by that module's `render(root)` (the tests' stub).
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { report, rootArg } from "./walk.mjs";

export const PAGE = "docs/plugins/host-features.md";
const FIX = "run pnpm regen";

/** The page as the example renders it from the sources under `root`. */
export function cargoRender(root) {
  const run = spawnSync("cargo", ["run", "--locked", "-q", "-p", "fin-plugin-api", "--example", "export_handbook", "--", "--stdout"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (run.status !== 0) throw new Error(`export_handbook failed:\n${run.stdout}${run.stderr}`);
  return run.stdout;
}

export function check(root, render = cargoRender) {
  let want;
  try {
    want = render(root);
  } catch (e) {
    return [`HANDBOOK_DRIFT: cannot render the handbook: ${e.message}`];
  }
  if (!existsSync(join(root, PAGE))) return [`HANDBOOK_DRIFT: ${PAGE} is missing; ${FIX}`];
  if (readFileSync(join(root, PAGE), "utf8") !== want) return [`HANDBOOK_DRIFT: ${PAGE} differs from the rows of HOST_FEATURES; ${FIX}`];
  return [];
}

if (import.meta.main) {
  // The repository holding this script unless `--root` says otherwise (not the cwd).
  const here = join(dirname(fileURLToPath(import.meta.url)), "..");
  const root = resolve(process.argv.includes("--root") ? rootArg() : here);
  const i = process.argv.indexOf("--renderer");
  const render = i === -1 ? cargoRender : (await import(pathToFileURL(resolve(process.argv[i + 1])).href)).render;
  report(check(root, render));
}
