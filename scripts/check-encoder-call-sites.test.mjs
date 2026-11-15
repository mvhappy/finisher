import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const gate = (root) => runGate("./check-encoder-call-sites.mjs", ["--root", root]);
const repo = fileURLToPath(new URL("..", import.meta.url));

test("a bare VTCompressionSessionCreate in fin-workers is one failure", () => {
  const r = gate(fixtureRoot({ "crates/fin-workers/src/media/proxy.rs": "fn f() {\n    unsafe { VTCompressionSessionCreate(a, b) };\n}\n" }));
  assert.equal(r.code, 1, r.out);
  assert.equal(r.out.trim().split("\n").filter((l) => l.startsWith("ENCODER_CALL_SITE")).length, 1, r.out);
  assert.match(r.out, /ENCODER_CALL_SITE crates\/fin-workers\/src\/media\/proxy\.rs:2: VTCompressionSessionCreate/);
});

test("each encoder primitive is allowed only in its backend's file", () => {
  const ok = fixtureRoot({
    "crates/fin-codecs/src/apple/encode.rs": "fn f() { VTCompressionSessionCreate(a); }\n",
    "crates/fin-codecs/src/mf/encode.rs": "const C: GUID = CLSID_MSH264EncoderMFT; const K: GUID = MFT_CATEGORY_VIDEO_ENCODER;\n",
    "crates/fin-codecs/src/mf/codecapi.rs": "fn g() { api.SetValue(&CODECAPI_AVEncMPVGOPSize, &v); }\n",
    "crates/fin-codecs/src/av1/svt_ffi.rs": "use fin_svt_sys::Encoder;\n",
    "crates/fin-codecs/src/av1/svt.rs": "use super::svt_ffi::Encoder;\n",
    "crates/fin-svt-sys/src/lib.rs": "pub fn svt_av1_enc_init() {}\n",
  });
  assert.equal(gate(ok).code, 0, gate(ok).out);
  const bad = fixtureRoot({
    "crates/fin-codecs/src/mf/decode.rs": "const C: GUID = CLSID_MSH264EncoderMFT;\n",
    "crates/fin-codecs/src/probe/mf.rs": "fn g() { api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &v); }\n",
    "crates/fin-codecs/src/reader.rs": "use fin_svt_sys::Encoder;\n",
    "crates/fin-workers/src/media/x.rs": "use fin_codecs::av1::svt_ffi::Encoder;\n",
    "crates/fin-codecs/src/fixture.rs": "fn f() { open_av1_encoder(&c); }\n",
  });
  const r = gate(bad);
  assert.equal(r.code, 1);
  assert.equal(r.out.trim().split("\n").filter((l) => l.startsWith("ENCODER_CALL_SITE")).length, 5, r.out);
});

test("open_encoder callers name an EncodePurpose", () => {
  const ok = fixtureRoot({
    "crates/fin-codecs/src/registry.rs": "pub fn open_encoder(cfg: &EncoderConfig) {}\n",
    "crates/fin-workers/src/media/proxy.rs": "fn f() { let cfg = EncoderConfig { purpose: EncodePurpose::Proxy, ..x }; open_encoder(&cfg, &caps); }\n",
  });
  assert.equal(gate(ok).code, 0, gate(ok).out);
  const r = gate(fixtureRoot({ "crates/fin-workers/src/media/proxy.rs": "fn f(cfg: &EncoderConfig) {\n    fin_codecs::open_encoder(cfg, &caps);\n}\n" }));
  assert.equal(r.code, 1);
  assert.match(r.out, /ENCODER_CALL_SITE crates\/fin-workers\/src\/media\/proxy\.rs:2: open_encoder without an EncodePurpose/);
});

test("renamed, value-taken and multi-line open_encoder calls are caught", () => {
  const cases = {
    renamed: ["use fin_codecs::open_encoder as oe;\nfn f() { oe(&c); }\n", /:1: open_encoder renamed/],
    value: ["fn f() {\n    let o = fin_codecs::open_encoder;\n    o(&c);\n}\n", /:2: open_encoder taken as a value/],
    multiline: ["fn f() {\n    open_encoder\n        (&c, &caps);\n}\n", /:2: open_encoder without an EncodePurpose/],
  };
  for (const [name, [src, re]] of Object.entries(cases)) {
    const r = gate(fixtureRoot({ "crates/fin-workers/src/a.rs": src }));
    assert.equal(r.code, 1, `${name}: ${r.out}`);
    assert.match(r.out, re, name);
  }
  const ok = "use fin_codecs::{open_encoder, EncodePurpose};\nuse fin_codecs::open_encoder;\nfn f() { open_encoder(&EncoderConfig { purpose: EncodePurpose::Proxy }, &caps); }\n";
  assert.equal(gate(fixtureRoot({ "crates/fin-workers/src/a.rs": ok })).code, 0);
});

test("EncoderConfig may not have a Default", () => {
  for (const src of ["#[derive(Debug, Clone, Default)]\npub struct EncoderConfig { pub purpose: EncodePurpose }\n", "impl Default for EncoderConfig { fn default() -> Self { todo!() } }\n"]) {
    const r = gate(fixtureRoot({ "crates/fin-codecs/src/config.rs": src }));
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, /EncoderConfig with a Default/);
  }
});

test("audio/registry.rs is the only audio encoder opener", () => {
  const ok = fixtureRoot({
    "crates/fin-codecs/src/audio/registry.rs": "pub fn open_audio_encoder(cfg: &AudioEncoderConfig, purpose: EncodePurpose) {\n    b.open(cfg, AudioOpenToken(()));\n}\n",
    "crates/fin-codecs/src/audio/opus.rs": "fn open(&self, cfg: &AudioEncoderConfig, _: AudioOpenToken) -> R { todo!() }\n",
  });
  assert.equal(gate(ok).code, 0, gate(ok).out);
  const r = gate(fixtureRoot({ "crates/fin-codecs/src/audio/opus.rs": "fn f() {\n    backend.open(&cfg, AudioOpenToken(()));\n}\n" }));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /ENCODER_CALL_SITE crates\/fin-codecs\/src\/audio\/opus\.rs:2: the audio encoder token/);
});

test("open_audio_encoder callers name an EncodePurpose and call it by name", () => {
  const ok = "use fin_codecs::open_audio_encoder;\nfn f() { open_audio_encoder(&cfg, EncodePurpose::Proxy); }\n";
  assert.equal(gate(fixtureRoot({ "crates/fin-workers/src/media/proxy.rs": ok })).code, 0);
  const cases = {
    purpose: ["fn f(p: EP) {\n    fin_codecs::open_audio_encoder(&cfg, p);\n}\n", /:2: open_audio_encoder without an EncodePurpose/],
    renamed: ["use fin_codecs::open_audio_encoder as oae;\nfn f() { oae(&c, EncodePurpose::Proxy); }\n", /:1: open_audio_encoder renamed/],
    value: ["fn f() {\n    let o = fin_codecs::open_audio_encoder;\n}\n", /:2: open_audio_encoder taken as a value/],
  };
  for (const [name, [src, re]] of Object.entries(cases)) {
    const r = gate(fixtureRoot({ "crates/fin-workers/src/a.rs": src }));
    assert.equal(r.code, 1, `${name}: ${r.out}`);
    assert.match(r.out, re, name);
  }
});

test("comments and strings are ignored", () => {
  const r = gate(fixtureRoot({ "crates/fin-workers/src/a.rs": '// VTCompressionSessionCreate is not called here\nconst S: &str = "CLSID_MSH264EncoderMFT open_encoder(";\n' }));
  assert.equal(r.code, 0, r.out);
});

// The distributed purposes (6E plan Task 1): a non-test source file that opens an encoder for
// `Export`, `QaRender` or `Matte` is one of `DISTRIBUTED_CALLERS`; a `render_*.rs` never names `Proxy`.
const MEDIA = "crates/fin-workers/src/media/";
const openFor = (p) => `fn f() {\n    open_encoder(&EncoderConfig { purpose: EncodePurpose::${p} }, &caps);\n}\n`;
const openAudioFor = (p) => `fn f() {\n    open_audio_encoder(&cfg, EncodePurpose::${p});\n}\n`;

test("render_encode_may_open_for_export", () => {
  const r = gate(
    fixtureRoot({
      [`${MEDIA}render_encode.rs`]: openFor("Export") + "fn g() { let p = EncodePurpose::QaRender; }\n",
      [`${MEDIA}render_audio.rs`]: openAudioFor("Export"),
    }),
  );
  assert.equal(r.code, 0, r.out);
});

test("render_may_not_open_for_proxy", () => {
  const r = gate(fixtureRoot({ [`${MEDIA}render_encode.rs`]: openFor("Proxy") }));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /ENCODER_CALL_SITE crates\/fin-workers\/src\/media\/render_encode\.rs:2: EncodePurpose::Proxy in a render file/);
  // Any render file, opener or not; the proxy pipeline keeps naming Proxy.
  const other = gate(
    fixtureRoot({
      [`${MEDIA}render_video.rs`]: "fn f() {\n    let p = EncodePurpose::Proxy;\n}\n",
      [`${MEDIA}encode_pipeline.rs`]: openFor("Proxy"),
    }),
  );
  assert.equal(other.code, 1, other.out);
  assert.equal(other.out.trim().split("\n").filter((l) => l.startsWith("ENCODER_CALL_SITE")).length, 1, other.out);
  assert.match(other.out, /render_video\.rs:2: EncodePurpose::Proxy in a render file/);
});

test("export_call_outside_listed_files_refused", () => {
  const r = gate(
    fixtureRoot({
      [`${MEDIA}other.rs`]: openFor("Export"),
      "crates/fin-workers/src/qa.rs": openAudioFor("QaRender"),
      "apps/finisherd/native/src/matte.rs": openFor("Matte"),
      // Naming the purpose without opening is not a call site (the policy's own tables).
      "crates/fin-media/src/backend.rs": "const P: [EncodePurpose; 1] = [EncodePurpose::Export];\n",
    }),
  );
  assert.equal(r.code, 1, r.out);
  const lines = r.out.trim().split("\n").filter((l) => l.startsWith("ENCODER_CALL_SITE"));
  assert.equal(lines.length, 3, r.out);
  assert.match(r.out, /media\/other\.rs:2: open_encoder for EncodePurpose::Export outside /);
  assert.match(r.out, /fin-workers\/src\/qa\.rs:2: open_audio_encoder for EncodePurpose::QaRender outside /);
  assert.match(r.out, /native\/src\/matte\.rs:2: open_encoder for EncodePurpose::Matte outside /);
});

test("export_in_tests_and_fakes_allowed", () => {
  const inline = `fn real() {}\n#[cfg(test)]\nmod tests {\n    fn t() {\n        ${openFor("Export").replace(/\n/g, " ")}\n    }\n}\n`;
  const r = gate(
    fixtureRoot({
      "crates/fin-codecs/tests/export.rs": openFor("Export"),
      "crates/fin-codecs/src/testing/fake.rs": openAudioFor("Export"),
      "crates/fin-codecs/examples/fixture.rs": openFor("QaRender"),
      "crates/fin-codecs/benches/encode.rs": openFor("Matte"),
      [`${MEDIA}inline.rs`]: inline,
      // A `#[cfg(test)]` module in its own file, by its default path and by `#[path]`.
      [`${MEDIA}pipe.rs`]: '#[cfg(test)]\n#[path = "pipe_tests.rs"]\nmod tests;\n#[cfg(test)]\nmod more;\n',
      [`${MEDIA}pipe_tests.rs`]: openFor("Export"),
      [`${MEDIA}pipe/more.rs`]: openFor("Export"),
    }),
  );
  assert.equal(r.code, 0, r.out);
  // Outside the test module the same file is checked.
  const leak = gate(fixtureRoot({ [`${MEDIA}inline.rs`]: openFor("Export") + inline.replace("fn real() {}\n", "") }));
  assert.equal(leak.code, 1, leak.out);
  assert.match(leak.out, /media\/inline\.rs:2: open_encoder for EncodePurpose::Export outside /);
});

test("export_purpose_by_import_or_alias_refused", () => {
  const open = "fn f(c: &Caps) {\n    let _ = open_encoder(&EncoderConfig { purpose: Export }, c);\n    let _ = EncodePurpose::Proxy;\n}\n";
  const forms = [
    "use fin_media::backend::EncodePurpose::*;\n",
    "use fin_media::backend::EncodePurpose::{Export};\n",
    "use fin_media::backend::EncodePurpose as P;\n",
    "type P = fin_media::backend::EncodePurpose;\n",
    "impl EncodePurpose { fn x() -> Self { Self::Export } }\n",
  ];
  for (const form of forms) {
    const r = gate(fixtureRoot({ [`${MEDIA}x.rs`]: form + open }));
    assert.equal(r.code, 1, `${form}: ${r.out}`);
    assert.match(r.out, /media\/x\.rs:1: EncodePurpose imported, renamed or aliased/, form);
  }
  // A render file importing the variants to hide `Proxy` is caught the same way.
  const r = gate(fixtureRoot({ [`${MEDIA}render_encode.rs`]: forms[0] + "fn g(c: &Caps) { let _ = EncodePurpose::Export; open_encoder(&EncoderConfig { purpose: Proxy }, c); }\n" }));
  assert.equal(r.code, 1, r.out);
  // The policy's own file names the type without opening: not a call site.
  assert.equal(gate(fixtureRoot({ "crates/fin-media/src/backend.rs": forms[4] })).code, 0);
});

test("tests_dir_inside_src_is_checked", () => {
  const r = gate(fixtureRoot({ "crates/fin-workers/src/tests/real.rs": openFor("Export"), [`${MEDIA}examples/real.rs`]: openFor("Export") }));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /src\/tests\/real\.rs:2: open_encoder for EncodePurpose::Export outside /);
  assert.match(r.out, /media\/examples\/real\.rs:2: open_encoder for EncodePurpose::Export outside /);
  // Loaded by a `#[cfg(test)] mod tests;` it is test code again.
  const ok = gate(fixtureRoot({ "crates/fin-workers/src/lib.rs": "#[cfg(test)]\nmod tests;\n", "crates/fin-workers/src/tests/mod.rs": openFor("Export") }));
  assert.equal(ok.code, 0, ok.out);
});

test("matte_caller_listed", async () => {
  const { DISTRIBUTED_CALLERS } = await import("./check-encoder-call-sites.mjs");
  assert.deepEqual(DISTRIBUTED_CALLERS, [`${MEDIA}render_encode.rs`, `${MEDIA}render_audio.rs`, `${MEDIA}matte_encode.rs`]);
  const r = gate(fixtureRoot({ [`${MEDIA}matte_encode.rs`]: openFor("Matte") }));
  assert.equal(r.code, 0, r.out);
});

test("passes on the real tree", () => {
  const r = gate(repo);
  assert.equal(r.code, 0, r.out);
});
