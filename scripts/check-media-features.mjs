// Feature gate for the 6D layer crates (plan 6D Global Constraints, Decision 25), over
// `cargo tree -e normal,build,features --prefix depth` of each root crate (dev-dependencies are free):
// - no `zeno/std` in the closure of `fin-captions`: the caption raster is cross-architecture T0
//   and the only crate with a non-trivial float path, so zeno takes `libm`, never the platform's
//   transcendentals;
// - no SIMD feature in the closure of `fin-captions`, `fin-compositor` (the reference) or
//   `fin-graphics` beyond the known ones: `zune-jpeg/x86|neon` (JPEG) and `tiny-skia/simd`
//   (SVG) under `fin-graphics`, whose rasters are hashed per architecture, informational only.
// - no `usvg/system-fonts|memmap-fonts` nor `fontdb/fs|fontconfig|memmap` in the closure of
//   `fin-node` or `fin-probe` (6D Task 14): they link no usvg since the conversion moved into
//   `media.svgCheck`'s worker (`check-crate-deps.mjs`), and this stays as the backstop should usvg
//   (or another fontdb user) come back there;
// - no `zeno/std` anywhere in the tree of `fin-workers` (nor `fin-wasm`, when it exists): another
//   crate of the worker may merge it in, which the per-root tree of `fin-captions` cannot see.
// Every tree is taken with `--target all`, so target-specific features (aarch64, wasm) show up.
// A root that does not exist yet is skipped, so the gate passes vacuously until the crates use
// the features.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

/** Root crates and the SIMD features each may hold (package -> feature names). */
export const ROOTS = {
  "fin-captions": {
    known: {
      // owner, 2026-11-16 (6D Task 21's colour emoji): png 0.18 always turns on miniz_oxide's
      // `simd`, which turns on `simd-adler32`, the zlib checksum in integer arithmetic, so the
      // decoded pixels are the same on every architecture (as for fin-graphics below). A root's
      // entry replaces the common one for the same package, so `simd` is repeated.
      miniz_oxide: ["simd", "simd-adler32"],
    },
  },
  "fin-compositor": { known: {} },
  "fin-graphics": {
    known: {
      "zune-jpeg": ["x86", "neon"],
      "tiny-skia": ["simd"],
      // Exact features, known only here because only fin-graphics pulls them in (6D Tasks 13, 14;
      // checked in the crates' sources, 2026-11-14). A root's entry replaces the common one for the
      // same package, so `simd` is repeated.
      // miniz_oxide 0.8.9/0.9.1: `simd-adler32` is the optional dependency that `simd` turns on
      // (png 0.18 always turns on `simd`): the zlib Adler-32 checksum, integer arithmetic, so every
      // engine gives the same bits.
      miniz_oxide: ["simd", "simd-adler32"],
      // base64 0.23.1: `simd-unsafe` (a default) adds runtime-detected AVX2/NEON engines; base64 is
      // a bit-exact encoding, and usvg 0.49 only uses it to write SVG (`writer.rs`), never on the
      // raster path.
      base64: ["simd-unsafe"],
      // bytemuck 1.25.2: `aarch64_simd` (tiny-skia's defaults) only adds `Pod`/`Zeroable` marker
      // impls for the `core::arch::aarch64` vector types (`pod.rs`, `zeroable.rs`; its only other
      // use is the `use core::arch::aarch64` in `lib.rs`): no code path.
      bytemuck: ["aarch64_simd"],
    },
  },
};
/** Known SIMD features every root may hold: zerocopy's `simd` only implements its marker traits
 * for the `core::arch` vector types (wgpu's tree), no code path. */
const COMMON_KNOWN = {
  zerocopy: ["simd"],
  // correctly rounded hardware sqrt/rint, already on the existing T0 paths
  libm: ["arch"],
  // simd-adler32 checksum: integer and deterministic; png's default pulls it in (Task 13)
  miniz_oxide: ["simd"],
};
/** Packages that hold the SVG sanitiser's pre-pass (6D Task 14): nothing in their closure may load
 * system fonts or font files (they link no usvg; this is the backstop). */
const PROBE_PACKAGES = ["fin-node", "fin-probe"];
const PROBE_FORBIDDEN = { usvg: ["system-fonts", "memmap-fonts"], fontdb: ["fs", "fontconfig", "memmap"] };
/** Packages whose whole tree must hold no `zeno/std` (the SIMD check is only for the roots). */
const WORKER_PACKAGES = ["fin-workers", "fin-wasm"];
const SIMD = /(^|[-_])(simd\d*|sse\d*|ssse\d*|avx\w*|neon|x86|asm|fma|arch|portable-simd)([-_]|$)/;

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
        if (PROBE_PACKAGES.includes(root) && (PROBE_FORBIDDEN[pkg] ?? []).includes(f))
          out.push(`MEDIA_FEATURE: ${at} (the SVG sanitiser lays text out against an empty font database: no system fonts, no font files)`);
        else if (pkg === "zeno" && f === "std" && (root === "fin-captions" || WORKER_PACKAGES.includes(root)))
          out.push(`MEDIA_FEATURE: ${at} (zeno/std calls platform float functions; the caption raster is cross-architecture T0, use zeno with libm)`);
        else if (!WORKER_PACKAGES.includes(root) && !PROBE_PACKAGES.includes(root) && SIMD.test(f) && !(known[pkg] ?? []).includes(f))
          out.push(`MEDIA_FEATURE: ${at} (an unlisted SIMD feature: its output can differ per architecture; list it as known or drop it)`);
      }
  }
  return out;
}

/** Arguments of the `cargo tree` for `crate` (all targets). */
export function treeArgs(root, crate) {
  return ["tree", "-q", "-e", "normal,build,features", "--prefix", "depth", "--target", "all", "-p", crate, "--manifest-path", join(root, "Cargo.toml")];
}

function cargoTree(args) {
  const r = spawnSync("cargo", args, { encoding: "utf8", maxBuffer: 1 << 26 });
  if (r.error || r.status !== 0) throw new Error(`cargo ${args.join(" ")} failed: ${r.stderr ?? r.error?.message}`);
  return r.stdout;
}

/** crate -> tree text for every root and worker package that exists (`exists(crate)`); `run(args)` gives the text. */
export function collect(root, run = cargoTree, exists = (crate) => existsSync(join(root, "crates", crate, "Cargo.toml"))) {
  const trees = {};
  for (const crate of [...Object.keys(ROOTS), ...WORKER_PACKAGES, ...PROBE_PACKAGES]) if (exists(crate)) trees[crate] = run(treeArgs(root, crate));
  return trees;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  try {
    report(check(collect(root)));
  } catch (e) {
    report([`MEDIA_FEATURE: ${e.message}`]);
    process.exitCode = 1;
  }
}
