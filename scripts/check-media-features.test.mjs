import { test } from "node:test";
import assert from "node:assert/strict";
import { check, collect, featuresOf, treeArgs } from "./check-media-features.mjs";

/** `cargo tree -e features --prefix depth` text from [depth, line] pairs. */
const tree = (...rows) => rows.map(([d, l]) => `${d}${l}`).join("\n") + "\n";

const CAPTIONS_STD = tree(
  [0, "fin-captions v0.0.0 (/w/crates/fin-captions)"],
  [1, 'swash feature "default"'],
  [2, "swash v0.2.0"],
  [1, 'zeno feature "std"'],
  [2, "zeno v0.3.3"],
);

test("zeno_std_refused: zeno/std in the closure of fin-captions", () => {
  assert.deepEqual(check({ "fin-captions": CAPTIONS_STD }), [
    'MEDIA_FEATURE: zeno feature "std" is in the closure of fin-captions (zeno/std calls platform float functions; the caption raster is cross-architecture T0, use zeno with libm)',
  ]);
  assert.deepEqual(featuresOf(CAPTIONS_STD).get("zeno"), new Set(["std"]));
});

test("zeno_libm_passes: zeno with libm and no std", () => {
  const ok = tree([0, "fin-captions v0.0.0 (/w)"], [1, 'zeno feature "libm"'], [2, "zeno v0.3.3"]);
  assert.deepEqual(check({ "fin-captions": ok }), []);
});

test("known_simd_allowed: zune-jpeg x86/neon and tiny-skia simd under fin-graphics", () => {
  const graphics = tree(
    [0, "fin-graphics v0.0.0 (/w)"],
    [1, 'zune-jpeg feature "x86"'],
    [2, "zune-jpeg v0.5.0"],
    [1, 'zune-jpeg feature "neon"'],
    [1, 'tiny-skia feature "simd"'],
    [2, "tiny-skia v0.11.4"],
    [1, 'tiny-skia feature "std"'],
  );
  assert.deepEqual(check({ "fin-graphics": graphics }), []);
  // zerocopy's `simd` (wgpu's tree) only implements marker traits for vector types.
  assert.deepEqual(check({ "fin-compositor": tree([0, "fin-compositor v0.0.0 (/w)"], [1, 'zerocopy feature "simd"']) }), []);
});

test("unknown_simd_refused: any other SIMD feature, and known ones in a crate that may use none", () => {
  const graphics = tree([0, "fin-graphics v0.0.0 (/w)"], [1, 'flate2 feature "simd128"'], [1, 'png feature "avx2"'], [1, 'zune-jpeg feature "x86"']);
  assert.deepEqual(check({ "fin-graphics": graphics }), [
    'MEDIA_FEATURE: flate2 feature "simd128" is in the closure of fin-graphics (an unlisted SIMD feature: its output can differ per architecture; list it as known or drop it)',
    'MEDIA_FEATURE: png feature "avx2" is in the closure of fin-graphics (an unlisted SIMD feature: its output can differ per architecture; list it as known or drop it)',
  ]);
  const captions = tree([0, "fin-captions v0.0.0 (/w)"], [1, 'zune-jpeg feature "x86"']);
  assert.equal(check({ "fin-captions": captions }).length, 1);
  const comp = tree([0, "fin-compositor v0.0.0 (/w)"], [1, 'tiny-skia feature "simd"']);
  assert.equal(check({ "fin-compositor": comp }).length, 1);
});

test("exact_simd_known_under_fin_graphics: simd-adler32, base64 simd-unsafe, bytemuck aarch64_simd", () => {
  const rows = [
    ["miniz_oxide", "simd-adler32"],
    ["base64", "simd-unsafe"],
    ["bytemuck", "aarch64_simd"],
  ];
  for (const [pkg, f] of rows) {
    const row = `${pkg} feature "${f}"`;
    // with the common `miniz_oxide/simd` beside it: the root's list must not drop the common one
    const graphics = tree([0, "fin-graphics v0.0.0 (/w)"], [1, row], [1, 'miniz_oxide feature "simd"']);
    assert.deepEqual(check({ "fin-graphics": graphics }), [], pkg);
    // known only where it is pulled in: the other roots still refuse it (fin-captions knows
    // only simd-adler32, owner 2026-11-16: see simd_adler32_known_under_fin_captions)
    for (const other of ["fin-captions", "fin-compositor"].filter((o) => !(o === "fin-captions" && f === "simd-adler32")))
      assert.deepEqual(check({ [other]: tree([0, `${other} v0.0.0 (/w)`], [1, row]) }), [
        `MEDIA_FEATURE: ${row} is in the closure of ${other} (an unlisted SIMD feature: its output can differ per architecture; list it as known or drop it)`,
      ], `${pkg} under ${other}`);
  }
});

test("simd_adler32_known_under_fin_captions: png's checksum for 6D Task 21's emoji (owner, 2026-11-16)", () => {
  // png 0.18 always turns on miniz_oxide's `simd`, which turns on `simd-adler32`: an integer
  // checksum, so the decoded pixels are the same on every architecture.
  const row = 'miniz_oxide feature "simd-adler32"';
  const captions = tree([0, "fin-captions v0.0.0 (/w)"], [1, row], [1, 'miniz_oxide feature "simd"']);
  assert.deepEqual(check({ "fin-captions": captions }), []);
  // fin-compositor still refuses it, and fin-captions still refuses the other exact features.
  assert.equal(check({ "fin-compositor": tree([0, "fin-compositor v0.0.0 (/w)"], [1, row]) }).length, 1);
  for (const other of ['base64 feature "simd-unsafe"', 'bytemuck feature "aarch64_simd"'])
    assert.equal(check({ "fin-captions": tree([0, "fin-captions v0.0.0 (/w)"], [1, other]) }).length, 1, other);
});

test("a crate without the roots, or whose closure holds no media features, passes vacuously", () => {
  assert.deepEqual(check({}), []);
  assert.deepEqual(check({ "fin-captions": tree([0, "fin-captions v0.0.0 (/w)"], [1, "libm v0.2.16"]) }), []);
});

test("zeno_std_refused_in_worker_tree: zeno/std merged in elsewhere in fin-workers", () => {
  const workers = tree([0, "fin-workers v0.0.0 (/w)"], [1, 'zeno feature "std"'], [1, 'tiny-skia feature "simd"']);
  assert.deepEqual(check({ "fin-workers": workers }), [
    'MEDIA_FEATURE: zeno feature "std" is in the closure of fin-workers (zeno/std calls platform float functions; the caption raster is cross-architecture T0, use zeno with libm)',
  ]);
  assert.deepEqual(check({ "fin-workers": tree([0, "fin-workers v0.0.0 (/w)"], [1, 'zeno feature "libm"']) }), []);
});

test("extended SIMD names are refused unless known", () => {
  for (const f of ["simd128", "avx512f", "asm", "fma", "arch", "portable-simd"])
    assert.equal(check({ "fin-graphics": tree([0, "fin-graphics v0.0.0 (/w)"], [1, `foo feature "${f}"`]) }).length, 1, f);
  const known = tree([0, "fin-graphics v0.0.0 (/w)"], [1, 'libm feature "arch"'], [1, 'miniz_oxide feature "simd"']);
  assert.deepEqual(check({ "fin-graphics": known }), []);
});

test("tree_args: every cargo tree covers all targets and names the package", () => {
  const args = treeArgs("/r", "fin-workers");
  assert.deepEqual(args.slice(0, 2), ["tree", "-q"]);
  assert.equal(args[args.indexOf("--target") + 1], "all");
  assert.equal(args[args.indexOf("-p") + 1], "fin-workers");
  assert.equal(args[args.indexOf("-e") + 1], "normal,build,features");
});

test("collect: runs the tree per existing root and worker package, skipping a missing one", () => {
  const calls = [];
  const run = (args) => (calls.push(args), "out:" + args[args.indexOf("-p") + 1]);
  const present = new Set(["fin-captions", "fin-graphics", "fin-workers"]);
  const trees = collect("/r", run, (crate) => present.has(crate));
  assert.deepEqual(Object.keys(trees).sort(), ["fin-captions", "fin-graphics", "fin-workers"]);
  assert.equal(trees["fin-workers"], "out:fin-workers");
  assert.equal(calls.length, 3);
  assert.ok(calls.every((a) => a.includes("--target") && a[a.indexOf("--target") + 1] === "all"));
  assert.ok(!calls.some((a) => a.includes("fin-wasm")));
});

test("probe_system_fonts_refused: usvg and fontdb never reach system fonts in fin-node or fin-probe (6D Task 14)", () => {
  const node = tree(
    [0, "fin-node v0.0.0 (/w/crates/fin-node)"],
    [1, 'usvg feature "text"'],
    [2, "usvg v0.49.0"],
    [1, 'usvg feature "system-fonts"'],
    [1, 'fontdb feature "fs"'],
    [1, 'fontdb feature "fontconfig"'],
    [2, "fontdb v0.24.0"],
  );
  assert.deepEqual(check({ "fin-node": node }), [
    'MEDIA_FEATURE: fontdb feature "fontconfig" is in the closure of fin-node (the SVG sanitiser lays text out against an empty font database: no system fonts, no font files)',
    'MEDIA_FEATURE: fontdb feature "fs" is in the closure of fin-node (the SVG sanitiser lays text out against an empty font database: no system fonts, no font files)',
    'MEDIA_FEATURE: usvg feature "system-fonts" is in the closure of fin-node (the SVG sanitiser lays text out against an empty font database: no system fonts, no font files)',
  ]);
  // `text` alone (an empty database, no face ever selected) passes.
  assert.deepEqual(check({ "fin-probe": tree([0, "fin-probe v0.0.0"], [1, 'usvg feature "text"'], [2, "usvg v0.49.0"]) }), []);
});
