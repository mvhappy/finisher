import { test } from "node:test";
import assert from "node:assert/strict";
import { KEEP, trim } from "./trim-cros-codecs.mjs";

const TESTS = "\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";
const upstream = () =>
  new Map(
    KEEP.map((p) => [
      p,
      {
        "src/codec.rs": "//! See [crate::decoder] module.\npub mod av1;\npub mod h264;\npub mod h265;\npub mod vp8;\npub mod vp9;\n",
        "src/codec/av1.rs": "mod helpers;\npub mod parser;\npub mod reader;\npub mod synthesizer;\npub mod writer;\n",
        "src/bitstream_utils.rs":
          "use crate::codec::h264::parser::Nalu as H264Nalu;\nuse crate::codec::h265::parser::Nalu as H265Nalu;\nuse std::borrow::Cow;\nuse std::marker::PhantomData;\n/// Iterator NALUs in a bitstream.\npub struct NalIterator;\n#[derive(Debug)]\npub enum BitWriterError {}\n" + TESTS,
        "src/codec/vp9/parser.rs": "pub struct Parser;\n" + TESTS,
        "src/codec/av1/parser.rs": "pub struct Parser;\n" + TESTS,
      }[p] ?? "// kept\n",
    ]),
  );

test("the trim keeps the VP9 and AV1 files, drops the other codecs, tests and features", () => {
  const out = trim(upstream());
  assert.equal(out.get("src/codec.rs"), "//! See decoder module (not part of this copy).\npub mod av1;\npub mod vp9;\n");
  assert.equal(out.get("src/codec/av1.rs"), "mod helpers;\npub mod parser;\npub mod reader;\n");
  assert.doesNotMatch(out.get("src/bitstream_utils.rs"), /NalIterator|H264|Cow|cfg\(test\)/);
  assert.match(out.get("src/bitstream_utils.rs"), /BitWriterError/);
  assert.equal(out.get("src/codec/vp9/parser.rs"), "pub struct Parser;\n");
  assert.match(out.get("Cargo.toml"), /^log = "0\.4"$/m);
  assert.doesNotMatch(out.get("Cargo.toml").replace(/^#.*$/gm, ""), /features|release_max_level|dev-dependencies|\[lints/);
  assert.match(out.get("src/lib.rs"), /pub mod bitstream_utils;\npub mod codec;/);
});

test("an upstream that moved stops the trim instead of silently differing", () => {
  const moved = upstream();
  moved.set("src/codec.rs", "pub mod av1;\npub mod vp9;\n");
  assert.throws(() => trim(moved), /expected exactly one occurrence/);
  const notLast = upstream();
  notLast.set("src/codec/vp9/parser.rs", "pub struct Parser;\n" + TESTS + "pub fn after() {}\n");
  assert.throws(() => trim(notLast), /not the last item/);
  const missing = upstream();
  missing.delete("src/codec/av1/helpers.rs");
  assert.throws(() => trim(missing), /missing from the upstream crate/);
});
