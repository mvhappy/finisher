// Feature gate for the 6D layer crates (plan 6D Global Constraints, Decision 25), over
// `cargo tree -e normal,build,features --prefix depth` of each root crate (dev-dependencies are free):
// - no `zeno/std` in the closure of `fin-captions`: the caption raster is cross-architecture T0
//   and the only crate with a non-trivial float path, so zeno takes `libm`, never the platform's
//   transcendentals;
// - no SIMD feature in the closure of `fin-captions`, `fin-compositor` (the reference) or
//   `fin-graphics` beyond the known ones: `zune-jpeg/x86|neon` (JPEG) and `tiny-skia/simd`
//   (SVG) under `fin-graphics`, whose rasters are hashed per architecture, informational only.
// A root that does not exist yet is skipped, so the gate passes vacuously until the crates use
// the features.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

/** Root crates and the SIMD features each may hold (package -> feature names). */
export const ROOTS = {
  "fin-captions": { known: {} },
  "fin-compositor": { known: {} },
  "fin-graphics": { known: { "zune-jpeg": ["x86", "neon"], "tiny-skia": ["simd"] } },
};
/** Known SIMD features every root may hold: zerocopy's `simd` only implements its marker traits
 * for the `core::arch` vector types (wgpu's tree), no code path. */
const COMMON_KNOWN = { zerocopy: ["simd"] };
const SIMD = /(^|[-_])(simd|sse\d*|ssse\d*|avx\d*|neon|x86|wasm-simd|portable-simd)([-_]|$)/;

/** package -> set of features named in `cargo tree -e features --prefix depth` text. */
export function featuresOf(text) {
  const out = new Map();
  for (const line of text.split("\n")) {
    const m = line.match(/^\d+(\S+) feature "([^"]+)"/);
    if (m) out.set(m[1], (out.get(m[1]) ?? new Set()).add(m[2]));
  }
  return out;
}

/** Violation lines for `trees` (root crate -> tree text). */
export function check(trees) {
  const out = [];
  for (const [root, text] of Object.entries(trees)) {
    const known = { ...COMMON_KNOWN, ...(ROOTS[root]?.known ?? {}) };
    for (const [pkg, features] of [...featuresOf(text)].sort(([a], [b]) => a.localeCompare(b)))
      for (const f of [...features].sort()) {
        const at = `${pkg} feature "${f}" is in the closure of ${root}`;
        if (root === "fin-captions" && pkg === "zeno" && f === "std")
          out.push(`MEDIA_FEATURE: ${at} (zeno/std calls platform float functions; the caption raster is cross-architecture T0, use zeno with libm)`);
        else if (SIMD.test(f) && !(known[pkg] ?? []).includes(f))
          out.push(`MEDIA_FEATURE: ${at} (an unlisted SIMD feature: its output can differ per architecture; list it as known or drop it)`);
      }
  }
  return out;
}

function tree(root, crate) {
  const r = spawnSync("cargo", ["tree", "-q", "-e", "normal,build,features", "--prefix", "depth", "-p", crate, "--manifest-path", join(root, "Cargo.toml")], { encoding: "utf8", maxBuffer: 1 << 26 });
  if (r.error || r.status !== 0) throw new Error(`cargo tree -p ${crate} failed: ${r.stderr ?? r.error?.message}`);
  return r.stdout;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  try {
    const trees = {};
    for (const crate of Object.keys(ROOTS)) if (existsSync(join(root, "crates", crate, "Cargo.toml"))) trees[crate] = tree(root, crate);
    report(check(trees));
  } catch (e) {
    report([`MEDIA_FEATURE: ${e.message}`]);
    process.exitCode = 1;
  }
}
