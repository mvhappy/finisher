import { test } from "node:test";
import assert from "node:assert/strict";
import { check, featuresOf } from "./check-media-features.mjs";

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
  const graphics = tree([0, "fin-graphics v0.0.0 (/w)"], [1, 'miniz_oxide feature "simd"'], [1, 'png feature "avx2"'], [1, 'zune-jpeg feature "x86"']);
  assert.deepEqual(check({ "fin-graphics": graphics }), [
    'MEDIA_FEATURE: miniz_oxide feature "simd" is in the closure of fin-graphics (an unlisted SIMD feature: its output can differ per architecture; list it as known or drop it)',
    'MEDIA_FEATURE: png feature "avx2" is in the closure of fin-graphics (an unlisted SIMD feature: its output can differ per architecture; list it as known or drop it)',
  ]);
  const captions = tree([0, "fin-captions v0.0.0 (/w)"], [1, 'zune-jpeg feature "x86"']);
  assert.equal(check({ "fin-captions": captions }).length, 1);
  const comp = tree([0, "fin-compositor v0.0.0 (/w)"], [1, 'tiny-skia feature "simd"']);
  assert.equal(check({ "fin-compositor": comp }).length, 1);
});

test("a crate without the roots, or whose closure holds no media features, passes vacuously", () => {
  assert.deepEqual(check({}), []);
  assert.deepEqual(check({ "fin-captions": tree([0, "fin-captions v0.0.0 (/w)"], [1, "libm v0.2.16"]) }), []);
});
