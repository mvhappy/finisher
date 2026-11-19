// The trimmed `cros-codecs` copy (6B-2 plan Task 2, OD1/OD10): Finisher's vendored copy of
// cros-codecs 0.0.6 holds the VP9 and AV1 parsers only. This is the source layer of the
// royalty-free rule (`check-royalty-free.mjs` is Finisher's code, `check-release-binaries.mjs`
// the shipped binaries). No network: the committed tree is compared with `MANIFEST`, the
// per-file BLAKE3 hashes `scripts/trim-cros-codecs.mjs` wrote from the pinned tarball. Fails when
// - a path or a `mod`/`#[path]` line names `h264`, `h265`, `hevc` or `vp8` (even in a listed file);
// - MANIFEST lists a path the trim script's allow-list (`ALLOWED`) does not permit;
// - a file differs from the manifest, is not in it or is gone from the tree without an entry in
//   `PATCHES.md`'s "## Patches" list (every later Finisher change to the copy is listed there,
//   with its reason); a listed path that is in neither the tree nor the manifest is stale.
// `MANIFEST`, `UPSTREAM.md` and `PATCHES.md` are Finisher's own files beside the copy.
// Offline, MANIFEST vouches for itself (edit a file and rewrite its hash and this passes): the CI
// step `node scripts/trim-cros-codecs.mjs --verify` compares MANIFEST with the pinned tarball's
// trim (SHA-256 checked), which closes that; this gate's allow-list only stops invented paths.
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { blake3 } from "./blake3.mjs";
import { report, rootArg } from "./walk.mjs";

export const COPY_DIR = "third_party/cros-codecs";
const OWN = ["MANIFEST", "UPSTREAM.md", "PATCHES.md"];
// A path segment (or a part of one, after `.`, `_` or `-`) that starts with a refused name:
// `h264.rs`, `h264parser.rs` and `vp8dec/` all fail; `vp90.rs` does not.
const REFUSED = /(?:^|[/._-])(?:h264|h265|hevc|vp8)/i;
/**
 * The paths `scripts/trim-cros-codecs.mjs` can write: its KEEP list plus the two files it writes
 * fresh (a test keeps this equal to the script's). A MANIFEST entry outside it was not produced
 * by the trim, whatever hash it carries.
 */
export const ALLOWED = [
  "Cargo.toml",
  "LICENSE",
  "rustfmt.toml",
  "src/lib.rs",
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
const REFUSED_LINE = /^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(?:h264|h265|hevc|vp8)\b|^\s*#\[path\s*=\s*"[^"]*(?:h264|h265|hevc|vp8)/i;

/** `Map<path, blake3>` of a tree (`Map<path, Buffer>`), the Finisher-owned files left out. */
export function manifestOf(tree) {
  return new Map([...tree].filter(([p]) => !OWN.includes(p)).map(([p, b]) => [p, blake3(b)]));
}

export function formatManifest(m) {
  return [...m].sort(([a], [b]) => (a < b ? -1 : 1)).map(([p, h]) => `${h}  ${p}\n`).join("");
}

export function parseManifest(text) {
  const m = new Map();
  for (const l of text.split("\n")) {
    const x = l.match(/^([0-9a-f]{64})  (.+)$/);
    if (x) m.set(x[2], x[1]);
  }
  return m;
}

/** The paths of `PATCHES.md`'s "## Patches" list: items starting with a backticked path. */
export function parsePatches(md) {
  const out = [];
  let inList = false;
  for (const l of md.split("\n")) {
    if (/^##\s/.test(l)) inList = /^##\s+Patches\s*$/.test(l);
    else if (inList) {
      const m = l.match(/^\s*[-*]\s+`([^`]+)`/);
      if (m) out.push(m[1]);
    }
  }
  return out;
}

/** `tree`: `Map<path, Buffer>` of the copy (paths relative to it, "/"); `manifest`: `Map<path, hash>`. */
export function check({ tree, manifest, patchesMd }) {
  const out = [];
  const listed = new Set(parsePatches(patchesMd));
  for (const [p, bytes] of tree) {
    if (REFUSED.test(p)) out.push(`CROS_TRIM: ${p} is named for a refused codec (h264, h265, hevc, vp8: OD1, the copy holds the VP9 and AV1 parsers only)`);
    if (p.endsWith(".rs"))
      bytes.toString("utf8").split("\n").forEach((l, i) => {
        if (REFUSED_LINE.test(l)) out.push(`CROS_TRIM: ${p}:${i + 1} names a refused codec (${l.trim()})`);
      });
    if (OWN.includes(p) || listed.has(p)) continue;
    if (!manifest.has(p)) out.push(`CROS_TRIM: ${p} is not in MANIFEST and has no entry in PATCHES.md`);
    else if (manifest.get(p) !== blake3(bytes)) out.push(`CROS_TRIM: ${p} differs from the trim script's output and has no entry in PATCHES.md`);
  }
  for (const p of manifest.keys()) if (!ALLOWED.includes(p)) out.push(`CROS_TRIM: MANIFEST lists ${p}, which no path of the trim script's allow-list permits (the CI --verify step compares MANIFEST with the pinned tarball)`);
  for (const p of manifest.keys()) if (!tree.has(p) && !listed.has(p)) out.push(`CROS_TRIM: ${p} is in MANIFEST but missing from the tree (and has no entry in PATCHES.md)`);
  for (const p of listed) if (!tree.has(p) && !manifest.has(p)) out.push(`CROS_TRIM: PATCHES.md lists ${p}, which is neither in the tree nor in MANIFEST`);
  return out;
}

function readTree(dir, base = dir, tree = new Map()) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, e.name);
    if (e.isDirectory()) readTree(full, base, tree);
    else tree.set(full.slice(base.length + 1).split("\\").join("/"), readFileSync(full));
  }
  return tree;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const dir = join(root, COPY_DIR);
  const file = (n) => join(dir, n);
  const missing = ["MANIFEST", "PATCHES.md"].filter((n) => !existsSync(file(n)));
  report(
    missing.length
      ? missing.map((n) => `CROS_TRIM: ${COPY_DIR}/${n} is missing (scripts/trim-cros-codecs.mjs writes the copy and its MANIFEST)`)
      : check({ tree: readTree(dir), manifest: parseManifest(readFileSync(file("MANIFEST"), "utf8")), patchesMd: readFileSync(file("PATCHES.md"), "utf8") }),
  );
}
