import { test } from "node:test";
import assert from "node:assert/strict";
import { check } from "./check-royalty-free.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const files = (o) => Object.entries(o).map(([path, text]) => ({ path, text }));

test("h264_module_reference_refused: shipped Rust never names cros-codecs' H.264 or HEVC modules (6B-2 OD1)", () => {
  for (const name of ["h264", "h265"]) {
    const out = check(files({ "crates/fin-codecs/src/x.rs": `use cros_codecs::codec::${name}::parser::Parser;\n` }));
    assert.equal(out.length, 1, out.join("\n"));
    assert.match(out[0], /^ROYALTY_FREE: crates\/fin-codecs\/src\/x\.rs:1 names cros_codecs::codec::/);
  }
  // Brace imports and spaced paths too.
  assert.equal(check(files({ "crates/a/src/x.rs": "use cros_codecs::codec::{h264, vp9};\n" })).length, 1);
  assert.equal(check(files({ "crates/a/src/x.rs": "use cros_codecs ::\n codec::h265::Sps;\n" })).length, 1);
});

test("d3d11va_h264_profile_refused: d3d11va names no H.264 or HEVC decoder profile", () => {
  for (const name of ["D3D11_DECODER_PROFILE_H264_VLD_NOFGT", "D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10"]) {
    const out = check(files({ "crates/fin-codecs/src/d3d11va/profiles.rs": `let g = ${name};\n` }));
    assert.equal(out.length, 1, out.join("\n"));
    assert.match(out[0], /d3d11va\/profiles\.rs:1 names D3D11_DECODER_PROFILE_(H264|HEVC)_/);
  }
});

test("d3d11va_hevc_picparams_refused: no H.264 or HEVC DXVA structure, matrix or slice type (and no VA-API one, idle until #18)", () => {
  for (const name of ["DXVA_PicParams_HEVC", "DXVA_PicParams_H264", "DXVA_Qmatrix_H264", "DXVA_Qmatrix_HEVC", "DXVA_Slice_H264_Short", "DXVA_Slice_HEVC_Long"]) {
    const out = check(files({ "crates/fin-codecs/src/d3d11va/dxva/x.rs": `struct S(${name});\n` }));
    assert.equal(out.length, 1, `${name}: ${out.join("\n")}`);
  }
  for (const name of ["VAProfileH264High", "VAProfileHEVCMain", "VAPictureParameterBufferH264", "VASliceParameterBufferHEVC", "VAIQMatrixBufferH264"]) {
    assert.equal(check(files({ "crates/fin-codecs/src/vaapi/x.rs": `let a = ${name};\n` })).length, 1, name);
  }
});

test("mf_capability_query_exempt: Media Foundation's capability query may name the GUIDs", () => {
  const text = "use windows::Win32::Media::MediaFoundation::{D3D11_DECODER_PROFILE_H264_VLD_NOFGT, D3D11_DECODER_PROFILE_HEVC_VLD_MAIN};\n";
  assert.deepEqual(check(files({ "crates/fin-codecs/src/mf/dxva.rs": text })), []);
  // Only that file: the same text anywhere else is refused.
  assert.equal(check(files({ "crates/fin-codecs/src/mf/other.rs": text })).length, 2);
});

test("tests_exempt: tests, test modules and test support name them freely; comments too", () => {
  const text = "const BAD: &str = \"D3D11_DECODER_PROFILE_H264_VLD_NOFGT\";\nuse cros_codecs::codec::h264::Sps;\n";
  for (const path of [
    "crates/fin-codecs/tests/d3d11va_probe.rs",
    "crates/fin-codecs/src/d3d11va/probe_test.rs",
    "crates/fin-codecs/src/d3d11va/tests.rs",
    "crates/fin-codecs/src/testing/x.rs",
    "crates/fin-codecs/fuzz/fuzz_targets/x.rs",
  ])
    assert.deepEqual(check(files({ [path]: text })), [], path);
  const inline = "pub fn ok() {}\n\n#[cfg(test)]\nmod tests {\n    const X: &str = \"DXVA_PicParams_H264\";\n}\n";
  assert.deepEqual(check(files({ "crates/fin-codecs/src/d3d11va/mod.rs": inline })), []);
  const comment = "// never D3D11_DECODER_PROFILE_H264_VLD_NOFGT or cros_codecs::codec::h264\n/// DXVA_PicParams_HEVC is not used\npub fn ok() {}\n";
  assert.deepEqual(check(files({ "crates/fin-codecs/src/d3d11va/mod.rs": comment })), []);
  // Code before an inline test module is still checked.
  assert.equal(check(files({ "crates/a/src/x.rs": "let a = DXVA_PicParams_H264;\n#[cfg(test)]\nmod tests {}\n" })).length, 1);
});

test("vp9_and_av1_pass: the VP9 and AV1 profiles, structures and parsers are free", () => {
  const text = [
    "use cros_codecs::codec::vp9::parser::Parser;",
    "use cros_codecs::codec::av1::parser::ObuParser;",
    "let a = D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0;",
    "let b = D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2;",
    "let c = D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0;",
    "struct P(DXVA_PicParams_VP9, DXVA_PicParams_AV1, DXVA_Slice_VPx_Short, DXVA_Tile_AV1);",
    "",
  ].join("\n");
  assert.deepEqual(check(files({ "crates/fin-codecs/src/d3d11va/dxva/vp9.rs": text })), []);
});

test("third_party and non-Rust files are not this gate's", () => {
  const text = "use cros_codecs::codec::h264::Sps;\n";
  assert.deepEqual(check(files({ "third_party/cros-codecs/src/x.rs": text, "docs/x.md": text, "scripts/x.mjs": text })), []);
});

test("the CLI walks a checkout: a breach fails, a clean tree passes", () => {
  const bad = runGate("./check-royalty-free.mjs", ["--root", fixtureRoot({ "crates/a/src/x.rs": "use cros_codecs::codec::h264::Sps;\n" })]);
  assert.equal(bad.code, 1);
  assert.match(bad.out, /ROYALTY_FREE: crates\/a\/src\/x\.rs:1/);
  const ok = runGate("./check-royalty-free.mjs", ["--root", fixtureRoot({ "crates/a/src/x.rs": "pub fn f() {}\n" })]);
  assert.equal(ok.code, 0, ok.out);
});
