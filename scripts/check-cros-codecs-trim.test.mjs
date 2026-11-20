import { test } from "node:test";
import assert from "node:assert/strict";
import { ALLOWED, check, formatManifest, manifestOf, parseManifest, parsePatches } from "./check-cros-codecs-trim.mjs";
import { KEEP } from "./trim-cros-codecs.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const COPY = {
  "Cargo.toml": '[package]\nname = "cros-codecs"\n',
  LICENSE: "BSD\n",
  "src/lib.rs": "pub mod bitstream_utils;\npub mod codec;\n",
  "src/bitstream_utils.rs": "pub struct BitReader;\n",
  "src/codec.rs": "pub mod av1;\npub mod vp9;\n",
  "src/codec/vp9.rs": "pub mod parser;\n",
  "src/codec/vp9/parser.rs": "pub struct Parser;\n",
  "src/codec/av1.rs": "pub mod parser;\n",
  "src/codec/av1/parser.rs": "pub struct Parser;\n",
};
const PATCHES = (...paths) => `# Patches\n\nintro\n\n## Patches\n\n${paths.map((p) => `- \`${p}\`: why\n`).join("") || "None.\n"}\n## Scripted edits\n\n- \`src/lib.rs\`: written by the trim script\n`;
const tree = (o = COPY) => new Map(Object.entries(o).map(([p, t]) => [p, Buffer.from(t)]));
const run = (files, { patches = PATCHES(), manifest } = {}) => {
  const t = tree(files);
  return check({ tree: t, manifest: manifest ?? manifestOf(tree(COPY)), patchesMd: patches });
};

test("matching_tree_passes: the tree is the manifest's, with the docs beside it", () => {
  assert.deepEqual(run(COPY), []);
  assert.deepEqual(run({ ...COPY, "UPSTREAM.md": "x", "PATCHES.md": "y", MANIFEST: "z" }), []);
});

test("h264_file_refused: a file or directory named for H.264, H.265, HEVC or VP8 fails, even listed", () => {
  for (const p of ["src/codec/h264.rs", "src/codec/h264/parser.rs", "src/codec/h265/dpb.rs", "src/codec/hevc.rs", "src/codec/vp8/parser.rs", "src/codec/H264.rs"]) {
    const files = { ...COPY, [p]: "x\n" };
    const out = run(files, { patches: PATCHES(p), manifest: manifestOf(tree(files)) });
    assert.ok(out.some((l) => l.startsWith(`CROS_TRIM: ${p} is named for a refused codec`)), `${p}: ${out.join("\n")}`);
  }
  // `vp9` and `av1` are fine, and so is a name that merely contains the letters.
  assert.deepEqual(run({ ...COPY, "src/codec/vp90.rs": "x\n" }, { patches: PATCHES("src/codec/vp90.rs") }), []);
});

test("h265_mod_line_refused: a `mod` line (any visibility, a #[path] too) naming those codecs fails", () => {
  for (const line of ["pub mod h265;", "mod h264;", "pub(crate) mod hevc;", "pub mod vp8 {", '#[path = "h264/parser.rs"]']) {
    const files = { ...COPY, "src/codec.rs": `pub mod av1;\n${line}\npub mod vp9;\n` };
    const out = run(files, { patches: PATCHES("src/codec.rs"), manifest: manifestOf(tree(files)) });
    assert.ok(out.some((l) => l.startsWith("CROS_TRIM: src/codec.rs:2 names a refused codec")), `${line}: ${out.join("\n")}`);
  }
});

test("edited_file_without_patch_entry_refused: a changed, added or removed file must be listed", () => {
  const edited = run({ ...COPY, "src/codec/vp9/parser.rs": "pub struct Parser; // edited\n" });
  assert.deepEqual(edited, ["CROS_TRIM: src/codec/vp9/parser.rs differs from the trim script's output and has no entry in PATCHES.md"]);
  const added = run({ ...COPY, "src/extra.rs": "x\n" });
  assert.deepEqual(added, ["CROS_TRIM: src/extra.rs is not in MANIFEST and has no entry in PATCHES.md"]);
  const { LICENSE, ...rest } = COPY;
  assert.deepEqual(run(rest), ["CROS_TRIM: LICENSE is in MANIFEST but missing from the tree (and has no entry in PATCHES.md)"]);
});

test("listed_patch_passes: a listed file may differ, be new or be gone; a stale entry for a file that never existed fails", () => {
  const edited = { ...COPY, "src/codec/vp9/parser.rs": "pub struct Parser; // patched\n" };
  assert.deepEqual(run(edited, { patches: PATCHES("src/codec/vp9/parser.rs") }), []);
  assert.deepEqual(run({ ...COPY, "src/new.rs": "x\n" }, { patches: PATCHES("src/new.rs") }), []);
  const { "src/codec/vp9/parser.rs": _gone, ...removed } = COPY;
  assert.deepEqual(run(removed, { patches: PATCHES("src/codec/vp9/parser.rs") }), []);
  assert.deepEqual(run(COPY, { patches: PATCHES("src/nowhere.rs") }), ["CROS_TRIM: PATCHES.md lists src/nowhere.rs, which is neither in the tree nor in MANIFEST"]);
  // The scripted-edits section is not a patch list.
  assert.deepEqual(parsePatches(PATCHES("a.rs", "b.rs")), ["a.rs", "b.rs"]);
  assert.deepEqual(parsePatches(PATCHES()), []);
});

test("the manifest round-trips: sorted `<blake3>  <path>` lines", () => {
  const m = manifestOf(tree(COPY));
  const text = formatManifest(m);
  const parsed = parseManifest(text);
  assert.deepEqual([...parsed], [...m].sort(([a], [b]) => (a < b ? -1 : 1)));
  assert.match([...parsed.values()][0], /^[0-9a-f]{64}$/);
  const paths = text.trim().split("\n").map((l) => l.slice(66));
  assert.deepEqual(paths, [...paths].sort());
});

test("the CLI reads the committed copy: a clean one passes, a stray file fails, no copy fails", () => {
  const t = tree(COPY);
  const base = Object.fromEntries([...t].map(([p, b]) => [`third_party/cros-codecs/${p}`, b.toString()]));
  const withDocs = { ...base, "third_party/cros-codecs/MANIFEST": formatManifest(manifestOf(t)), "third_party/cros-codecs/PATCHES.md": PATCHES(), "third_party/cros-codecs/UPSTREAM.md": "u\n" };
  assert.equal(runGate("./check-cros-codecs-trim.mjs", ["--root", fixtureRoot(withDocs)]).code, 0);
  const bad = runGate("./check-cros-codecs-trim.mjs", ["--root", fixtureRoot({ ...withDocs, "third_party/cros-codecs/src/codec/h264.rs": "x\n" })]);
  assert.equal(bad.code, 1);
  assert.match(bad.out, /CROS_TRIM: src\/codec\/h264\.rs is named for a refused codec/);
  const none = runGate("./check-cros-codecs-trim.mjs", ["--root", fixtureRoot({ x: "y" })]);
  assert.equal(none.code, 1);
  assert.match(none.out, /CROS_TRIM: third_party\/cros-codecs\/MANIFEST is missing/);
});

test("refused_name_prefix: any path segment starting with a refused codec's name fails, listed or not", () => {
  for (const p of ["src/codec/h264parser.rs", "src/codec/h265_sps.rs", "src/codec/hevcdpb.rs", "src/codec/vp8dec/mod.rs", "src/h264parser/x.rs", "h264.txt"]) {
    const files = { ...COPY, [p]: "x\n" };
    const out = run(files, { patches: PATCHES(p), manifest: manifestOf(tree(files)) });
    assert.ok(out.some((l) => l.startsWith(`CROS_TRIM: ${p} is named for a refused codec`)), `${p}: ${out.join("\n")}`);
  }
  // A name that merely contains the letters, or another codec, is fine.
  assert.deepEqual(run({ ...COPY, "src/codec/vp9/vp90.rs": "x\n", "src/codec/av1/avh264x.rs": "x\n" }, { patches: PATCHES("src/codec/vp9/vp90.rs", "src/codec/av1/avh264x.rs") }), []);
});

test("manifest_listing_unreachable_paths_refused: a MANIFEST entry no trim allow-list path permits fails, even with a matching file", () => {
  const files = { ...COPY, "src/codec/vp9/extra.rs": "pub struct Extra;\n" };
  // A self-consistent edit: the file is in the tree and its hash is in MANIFEST.
  const out = run(files, { manifest: manifestOf(tree(files)) });
  assert.deepEqual(out, ["CROS_TRIM: MANIFEST lists src/codec/vp9/extra.rs, which no path of the trim script's allow-list permits (the CI --verify step compares MANIFEST with the pinned tarball)"]);
  // A hash for a path that is gone from the tree is reported once as unreachable and once as missing.
  const m = manifestOf(tree(COPY));
  m.set("src/backend.rs", "0".repeat(64));
  const gone = run(COPY, { manifest: m });
  assert.ok(gone.some((l) => l.includes("MANIFEST lists src/backend.rs, which no path")), gone.join("\n"));
});

test("the allow-list is the trim script's: KEEP plus the two files it writes fresh", () => {
  assert.deepEqual([...ALLOWED].sort(), [...KEEP, "src/lib.rs", "Cargo.toml"].sort());
});
