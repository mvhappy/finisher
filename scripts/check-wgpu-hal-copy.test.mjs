import { test } from "node:test";
import assert from "node:assert/strict";
import { cargoVersion, check, formatManifest, lockedVersions, manifestOf, parseManifest, patched } from "./check-wgpu-hal-copy.mjs";

const TARBALL = {
  "Cargo.toml": '[package]\nname = "wgpu-hal"\nversion = "30.0.1"\nlicense = "MIT OR Apache-2.0"\n\n[[example]]\nname = "halmark"\npath = "examples/halmark/main.rs"\n\n[deps]\nf = [\n    "MTLAllocation",\n    "MTLBuffer",\n]\ng = [\n    "std",\n    "NSError",\n    "NSProcessInfo",\n    "NSRange",\n    "NSString",\n]\n',
  "Cargo.toml.orig": "orig\n",
  "Cargo.lock": "lock\n",
  ".cargo_vcs_info.json": "{}\n",
  "examples/halmark/main.rs": "fn main() {}\n",
  "LICENSE.MIT": "MIT\n",
  "src/lib.rs": "pub mod metal;\n",
  "src/vulkan/descriptor.rs": "fn a() {}\r\nfn b() {}\r\n",
  "src/metal/device.rs": "upstream\n",
};
const tree = (o) => new Map(Object.entries(o).map(([p, t]) => [p, Buffer.from(t)]));
const COPY = {
  "Cargo.toml": '[package]\nname = "wgpu-hal"\nversion = "30.0.1"\nlicense = "MIT OR Apache-2.0"\n\n\n[deps]\nf = [\n    "MTLAllocation",\n    "MTLBinaryArchive",\n    "MTLBuffer",\n]\ng = [\n    "std",\n    "NSArray",\n    "NSError",\n    "NSProcessInfo",\n    "NSRange",\n    "NSString",\n    "NSURL",\n]\n',
  "LICENSE.MIT": "MIT\n",
  "src/lib.rs": "pub mod metal;\n",
  // Git stores the copy with LF.
  "src/vulkan/descriptor.rs": "fn a() {}\nfn b() {}\n",
  "src/metal/device.rs": "patched\n",
  "src/metal/archive.rs": "new\n",
  "MANIFEST": "x",
  "UPSTREAM.md": "x",
  "PATCHES.md": "x",
};
const MANIFEST = parseManifest(formatManifest(manifestOf(tree(TARBALL), "30.0.1")));
const run = (copy = COPY, { manifest = MANIFEST, copyVersion = "30.0.1", locked = ["30.0.1"] } = {}) => check({ tree: tree(copy), manifest, copyVersion, locked });

test("the_copy_passes: dropped files gone, the patched area free, CRLF normalised", () => {
  assert.deepEqual(run(), []);
  assert.equal(MANIFEST.version, "30.0.1");
  assert.deepEqual([...MANIFEST.hashes.keys()].sort(), ["Cargo.toml", "LICENSE.MIT", "src/lib.rs", "src/vulkan/descriptor.rs"]);
});

test("a_one_byte_edit_outside_the_patch_fails", () => {
  const out = run({ ...COPY, "src/lib.rs": "pub mod metal; \n" });
  assert.equal(out.length, 1);
  assert.match(out[0], /src\/lib\.rs differs from the tarball/);
});

test("cargo_toml_beyond_the_listed_edits_fails", () => {
  const relicensed = { ...COPY, "Cargo.toml": COPY["Cargo.toml"].replace("MIT OR Apache-2.0", "MIT") };
  assert.match(run(relicensed)[0], /Cargo\.toml differs from the tarball/);
});

test("an_added_or_missing_file_fails", () => {
  assert.match(run({ ...COPY, "src/vulkan/extra.rs": "x" })[0], /extra\.rs is not in the 30\.0\.1 tarball/);
  const { "LICENSE.MIT": _, ...gone } = COPY;
  assert.match(run(gone)[0], /LICENSE\.MIT is in MANIFEST but missing/);
});

test("a_manifest_entry_in_the_patched_area_fails", () => {
  const hashes = new Map([...MANIFEST.hashes, ["src/metal/device.rs", "0".repeat(64)]]);
  assert.match(run(COPY, { manifest: { version: "30.0.1", hashes } }).join("\n"), /lists src\/metal\/device\.rs, which is in the patched area/);
});

test("versions_must_agree_with_cargo_lock", () => {
  assert.match(run(COPY, { locked: ["30.0.2"] })[0], /Cargo\.lock locks wgpu-hal 30\.0\.2, the copy is 30\.0\.1/);
  assert.match(run(COPY, { locked: [] })[0], /locks wgpu-hal nowhere/);
  assert.match(run(COPY, { copyVersion: "30.0.2", locked: ["30.0.2"] })[0], /Cargo\.toml is 30\.0\.2, MANIFEST is 30\.0\.1/);
});

test("parsers", () => {
  assert.equal(cargoVersion('[package]\nname = "wgpu-hal"\nversion = "30.0.1"\n[dependencies]\nversion = "9"\n'), "30.0.1");
  assert.deepEqual(lockedVersions('[[package]]\nname = "wgpu-hal"\nversion = "30.0.1"\ndependencies = []\n\n[[package]]\nname = "wgpu-types"\nversion = "30.0.1"\n'), ["30.0.1"]);
  assert.equal(patched("src/metal/archive.rs"), true);
  assert.equal(patched("src/vulkan/mod.rs"), false);
});
