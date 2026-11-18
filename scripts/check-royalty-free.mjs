// Royalty-free gate (6B-2 plan Global Constraints, OD1/OD10): Finisher adds no H.264 or HEVC
// code. Shipped Rust (never tests) must not
// - name `cros_codecs::codec::h264` / `h265` (the trimmed copy has no such module: this is the
//   Finisher-code layer of the three-layer rule; `check-cros-codecs-trim.mjs` is the source
//   layer, `check-release-binaries.mjs` the binary layer);
// - name an H.264 or HEVC D3D11 decoder profile, DXVA picture-parameter, quantisation-matrix or
//   slice structure, or (idle until issue #18) a VA-API H.264/HEVC profile or buffer type.
// Exempt by path: Media Foundation's capability query `crates/fin-codecs/src/mf/dxva.rs` (6B-1;
// it asks the OS's own decoder what the GPU supports, it is no Finisher decode path), tests,
// test support and fuzz targets, `//` comments, and an inline `#[cfg(test)] mod`.
// Each breach is ROYALTY_FREE naming file:line and the name.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg, walk } from "./walk.mjs";

/** Media Foundation's capability query (6B-1 `mf/dxva.rs`): names H.264/HEVC GUIDs to ask the OS. */
export const EXEMPT = ["crates/fin-codecs/src/mf/dxva.rs"];
const NAMES = [
  /cros_codecs\s*::\s*codec\s*::\s*(?:\{[^}]*\b)?(?:h264|h265|hevc)\b/,
  /\bD3D11_DECODER_PROFILE_(?:H264|HEVC)_\w*/,
  /\bDXVA_PicParams_(?:H264|HEVC)\w*/,
  /\bDXVA_Qmatrix_\w*/,
  /\bDXVA_Slice_(?:H264|HEVC)\w*/,
  // The VA-API rules of revision 2, kept for #18.
  /\bVAProfile(?:H264|HEVC)\w*/,
  /\bVA\w*Buffer(?:H264|HEVC)\b/,
];

/** Whether `path` is a test, test support or a fuzz target (never shipped code). */
function isTest(path) {
  const parts = path.split("/");
  const file = parts.at(-1);
  return parts.some((p) => ["tests", "testing", "benches", "fuzz", "examples"].includes(p)) || /(_tests?\.rs|^tests\.rs)$/.test(file);
}

/** The shipped part of a source text: no inline test module, `//` comments blanked (lines kept). */
function shipped(text) {
  const cut = text.search(/^\s*#\[cfg\(test\)\]\s*\n\s*(?:pub(?:\([^)]*\))?\s+)?mod\b/m);
  const code = cut === -1 ? text : text.slice(0, cut);
  return code.replace(/\/\/[^\n]*/g, "");
}

/** `files`: `[{path, text}]` (paths with "/"). */
export function check(files) {
  const out = [];
  for (const { path, text } of files) {
    if (!path.endsWith(".rs") || path.startsWith("third_party/") || isTest(path) || EXEMPT.includes(path)) continue;
    const code = shipped(text);
    for (const re of NAMES) {
      const g = new RegExp(re.source, "g");
      for (const m of code.matchAll(g)) {
        const line = code.slice(0, m.index).split("\n").length;
        out.push(`ROYALTY_FREE: ${path}:${line} names ${m[0].replace(/\s+/g, " ")} (6B-2 OD1: Finisher has no H.264 or HEVC code)`);
      }
    }
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const files = [...walk(root)].filter((p) => p.endsWith(".rs")).map((path) => ({ path, text: readFileSync(join(root, path), "utf8") }));
  report(check(files));
}
