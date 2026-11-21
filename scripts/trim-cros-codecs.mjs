// Writes Finisher's trimmed copy of `cros-codecs` (6B-2 plan Task 2, OD1/OD2/OD10) from the
// pinned crates.io tarball into `third_party/cros-codecs/`, reproducibly:
//   node scripts/trim-cros-codecs.mjs [--tarball <path>] [--verify]
// The tarball (downloaded into `archive/`, git-ignored, when not there) is checked against its
// pinned SHA-256 first. The copy keeps the VP9 and AV1 parsers and the bit readers they use and
// nothing else: no H.264, HEVC or VP8 module, no stateless decoder, VA-API or V4L2 backend, no
// encoder, no test (their data is of unclear provenance), no features. The scripted edits are
// listed in `third_party/cros-codecs/PATCHES.md` ("Scripted edits"); each is asserted to apply
// exactly once, so a changed upstream stops the script instead of silently differing.
// `--verify` writes nothing: it compares the script's output with the committed `MANIFEST`
// (hand patches listed in PATCHES.md differ on purpose and are reported, not failed).
// The script keeps `UPSTREAM.md` and `PATCHES.md` and rewrites everything else in the copy.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { COPY_DIR, formatManifest, parseManifest, parsePatches } from "./check-cros-codecs-trim.mjs";
import { blake3 } from "./blake3.mjs";

export const VERSION = "0.0.6";
export const SHA256 = "80f7441b4f31c17b6b6b7f57f6c202944aad11d0ab23739a9ff88d8d34dec621";
export const download = (v) => `https://crates.io/api/v1/crates/cros-codecs/${v}/download`;

/** Upstream files the copy keeps (paths inside the crate root). */
export const KEEP = [
  "LICENSE",
  "rustfmt.toml",
  "src/bitstream_utils.rs",
  "src/codec.rs",
  "src/codec/vp9.rs",
  "src/codec/vp9/lookups.rs",
  "src/codec/vp9/parser.rs",
  "src/codec/av1.rs",
  "src/codec/av1/helpers.rs",
  "src/codec/av1/parser.rs",
  "src/codec/av1/reader.rs",
];

const CARGO_TOML = `# Finisher's trimmed copy of cros-codecs ${VERSION} (BSD-3-Clause): the VP9 and AV1 parsers and the
# bit readers they use, nothing else (6B-2 OD1, OD10). Written by scripts/trim-cros-codecs.mjs;
# see UPSTREAM.md. No features, no dev-dependencies, and \`log\` without release_max_level_debug,
# so the log level is Finisher's own.
[package]
edition = "2021"
name = "cros-codecs"
version = "${VERSION}"
authors = ["The ChromiumOS Authors"]
description = "Trimmed copy of cros-codecs: the VP9 and AV1 bitstream parsers only"
license = "BSD-3-Clause"
repository = "https://github.com/chromeos/cros-codecs"
publish = false

[dependencies]
log = "0.4"

[lints.rust.unexpected_cfgs]
level = "warn"
priority = 0
`;

const LIB_RS = `// Copyright 2022 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Finisher's trimmed copy of \`cros-codecs\` ${VERSION}: the VP9 and AV1 bitstream parsers and the
//! bit readers they use. The decoders, backends, encoders, the H.264, HEVC and VP8 parsers and
//! the tests of the upstream crate are not part of this copy (see \`UPSTREAM.md\`).

// Upstream's bit reader and writer carry helpers for the H.264/HEVC parsers and the encoders
// that are not part of this copy; Finisher uses what the VP9 and AV1 parsers use.
#![allow(dead_code)]

pub mod bitstream_utils;
pub mod codec;
`;

/** Replaces \`from\` (exactly one occurrence) in \`text\`; throws when upstream moved. */
function replaceOnce(path, text, from, to) {
  const at = text.indexOf(from);
  if (at === -1 || text.indexOf(from, at + 1) !== -1) throw new Error(`${path}: expected exactly one occurrence of ${JSON.stringify(from.slice(0, 60))}`);
  return text.slice(0, at) + to + text.slice(at + from.length);
}

/** Drops the trailing `#[cfg(test)] mod …` block: it must be the last item of the file. */
function cutTests(path, text) {
  const marks = [...text.matchAll(/^#\[cfg\(test\)\]\n/gm)];
  if (marks.length !== 1) throw new Error(`${path}: expected one #[cfg(test)] block, found ${marks.length}`);
  const tail = text.slice(marks[0].index);
  if (!/^#\[cfg\(test\)\]\nmod tests \{\n[\s\S]*\n\}\n$/.test(tail)) throw new Error(`${path}: the #[cfg(test)] block is not the last item`);
  return text.slice(0, marks[0].index).trimEnd() + "\n";
}

/** `upstream`: `Map<path, string>` of the crate root's files (at least {@link KEEP}) → the copy's files. */
export function trim(upstream) {
  const out = new Map();
  for (const p of KEEP) {
    if (!upstream.has(p)) throw new Error(`${p} is missing from the upstream crate`);
    out.set(p, upstream.get(p));
  }
  const edit = (p, f) => out.set(p, f(out.get(p), p));
  edit("src/codec.rs", (t, p) => {
    for (const m of ["h264", "h265", "vp8"]) t = replaceOnce(p, t, `pub mod ${m};\n`, "");
    return replaceOnce(p, t, "[crate::decoder] module", "decoder module (not part of this copy)");
  });
  edit("src/codec/av1.rs", (t, p) => replaceOnce(p, replaceOnce(p, t, "pub mod synthesizer;\n", ""), "pub mod writer;\n", ""));
  edit("src/bitstream_utils.rs", (t, p) => {
    for (const l of ["use crate::codec::h264::parser::Nalu as H264Nalu;\n", "use crate::codec::h265::parser::Nalu as H265Nalu;\n", "use std::borrow::Cow;\n", "use std::marker::PhantomData;\n"]) t = replaceOnce(p, t, l, "");
    const a = t.indexOf("/// Iterator NALUs in a bitstream.\n");
    const b = t.indexOf("#[derive(Debug)]\npub enum BitWriterError");
    if (a === -1 || b < a) throw new Error(`${p}: the NalIterator block moved`);
    return cutTests(p, t.slice(0, a) + t.slice(b));
  });
  edit("src/codec/vp9/parser.rs", cutTestsOf);
  edit("src/codec/av1/parser.rs", cutTestsOf);
  out.set("src/lib.rs", LIB_RS);
  out.set("Cargo.toml", CARGO_TOML);
  for (const [p, t] of out) if (/cfg\(test\)|include_bytes|h26[45]|\bvp8\b/i.test(t.replace(/^\s*\/\/.*$/gm, "")) && p.endsWith(".rs")) throw new Error(`${p}: still names a test, test data or a refused codec after the trim`);
  return out;
}
const cutTestsOf = (t, p) => cutTests(p, t);

function sha256(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

/** The tarball's files as `Map<path, string>` (UTF-8 text; the KEEP list is all text). */
function extract(tarball, scratch) {
  rmSync(scratch, { recursive: true, force: true });
  mkdirSync(scratch, { recursive: true });
  const r = spawnSync("tar", ["-xzf", tarball, "-C", scratch], { encoding: "utf8" });
  if (r.status !== 0) throw new Error(`tar failed: ${r.stderr || r.error?.message}`);
  const [root] = readdirSync(scratch);
  const files = new Map();
  const walk = (dir) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      const full = join(dir, e.name);
      if (e.isDirectory()) walk(full);
      else files.set(full.slice(join(scratch, root).length + 1).split("\\").join("/"), readFileSync(full, "utf8"));
    }
  };
  walk(join(scratch, root));
  return files;
}

/** Downloads (once, into `archive/`) and verifies the pinned tarball; returns its path. */
export async function fetchTarball(repo, version = VERSION, sha = SHA256) {
  const dir = join(repo, "archive", "cros-codecs");
  const file = join(dir, `cros-codecs-${version}.crate`);
  if (!existsSync(file)) {
    mkdirSync(dir, { recursive: true });
    const res = await fetch(download(version), { headers: { "user-agent": "finisher-trim-script" } });
    if (!res.ok) throw new Error(`download ${version}: HTTP ${res.status}`);
    writeFileSync(file, Buffer.from(await res.arrayBuffer()));
  }
  if (sha && sha256(readFileSync(file)) !== sha) throw new Error(`${file}: SHA-256 differs from the pin ${sha}`);
  return file;
}

export { extract };

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const repo = join(dirname(fileURLToPath(import.meta.url)), "..");
  const args = process.argv.slice(2);
  const at = args.indexOf("--tarball");
  try {
    const tarball = at === -1 ? await fetchTarball(repo) : args[at + 1];
    if (at !== -1 && sha256(readFileSync(tarball)) !== SHA256) throw new Error(`${tarball}: SHA-256 differs from the pin ${SHA256}`);
    const copy = trim(extract(tarball, join(repo, "archive", "cros-codecs", `x-${VERSION}`)));
    const dest = join(repo, COPY_DIR);
    const manifest = new Map([...copy].map(([p, t]) => [p, blake3(Buffer.from(t))]));
    const patchesPath = join(dest, "PATCHES.md");
    const patched = existsSync(patchesPath) ? parsePatches(readFileSync(patchesPath, "utf8")) : [];
    if (args.includes("--verify")) {
      const committed = parseManifest(readFileSync(join(dest, "MANIFEST"), "utf8"));
      const diff = [...new Set([...manifest.keys(), ...committed.keys()])].filter((p) => manifest.get(p) !== committed.get(p));
      for (const p of diff) console.log(`${p}: ${committed.has(p) ? (manifest.has(p) ? "differs" : "not in the trim output") : "not in MANIFEST"}`);
      console.log(diff.length ? `MANIFEST differs from the trim script's output in ${diff.length} file(s)` : "MANIFEST is the trim script's output");
      process.exitCode = diff.length ? 1 : 0;
    } else {
      for (const e of existsSync(dest) ? readdirSync(dest) : []) if (!["UPSTREAM.md", "PATCHES.md"].includes(e)) rmSync(join(dest, e), { recursive: true, force: true });
      for (const [p, t] of copy) {
        mkdirSync(dirname(join(dest, p)), { recursive: true });
        writeFileSync(join(dest, p), t);
      }
      writeFileSync(join(dest, "MANIFEST"), formatManifest(manifest));
      console.log(`wrote ${copy.size} files to ${COPY_DIR}`);
      if (patched.length) console.log(`re-apply the hand patches of PATCHES.md (the trim overwrote them): ${patched.join(", ")}`);
    }
  } catch (e) {
    console.error(`trim-cros-codecs: ${e.message}`);
    process.exitCode = 1;
  }
}
