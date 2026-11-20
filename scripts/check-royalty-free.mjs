// Royalty-free gate (6B-2 plan Global Constraints, OD1/OD10): Finisher adds no H.264 or HEVC
// code. Shipped Rust (never tests) must not
// - name `cros_codecs::codec::h264` / `h265` / `hevc`, in a plain path or inside a brace use
//   tree (the trimmed copy has no such module: this is the Finisher-code layer of the three-layer rule; `check-cros-codecs-trim.mjs` is the source
//   layer, `check-release-binaries.mjs` the binary layer);
// - name an H.264 or HEVC D3D11 decoder profile, DXVA mode GUID, picture-parameter,
//   picture-entry, quantisation-matrix or slice structure, or (idle until issue #18) a VA-API H.264/HEVC profile or buffer type.
// Exempt by path: tests, test support and fuzz targets; and Media Foundation's capability query
// `crates/fin-codecs/src/mf/dxva.rs` (6B-1; it asks the OS's own decoder what the GPU supports,
// it is no Finisher decode path), for the two D3D11 profile GUID families only. Exempt by
// position: `//` comments and a braced inline `#[cfg(test)] mod name { … }` (never `mod name;`).
// Each breach is ROYALTY_FREE naming file:line and the name.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg, walk } from "./walk.mjs";

/**
 * Exempt by path, with what each file may still name (the `id` of a {@link NAMES} rule). Media
 * Foundation's capability query (6B-1 `mf/dxva.rs`) asks the OS which H.264/HEVC decoder
 * profiles the GPU supports, so it names those two D3D11 profile GUIDs and nothing else of this
 * gate's list: every other banned name in that file still fails.
 */
export const EXEMPT = { "crates/fin-codecs/src/mf/dxva.rs": ["d3d11-profile"] };
const BANNED_CODECS = ["h264", "h265", "hevc"];
const NAMES = [
  { id: "d3d11-profile", re: /\bD3D11_DECODER_PROFILE_(?:H264|HEVC)_\w*/ },
  { id: "dxva-mode", re: /\bDXVA2?_Mode(?:H264|HEVC)\w*/ },
  { id: "dxva-pic-params", re: /\bDXVA_PicParams_(?:H264|HEVC)\w*/ },
  { id: "dxva-pic-entry", re: /\bDXVA_PicEntry_(?:H264|HEVC)\w*/ },
  { id: "dxva-qmatrix", re: /\bDXVA_Qmatrix_\w*/ },
  { id: "dxva-slice", re: /\bDXVA_Slice_(?:H264|HEVC)\w*/ },
  // The VA-API rules of revision 2, kept for #18.
  { id: "va-profile", re: /\bVAProfile(?:H264|HEVC)\w*/ },
  { id: "va-buffer", re: /\bVA\w*Buffer(?:H264|HEVC)\w*/ },
];

/** Whether `path` is a test, test support or a fuzz target (never shipped code). */
function isTest(path) {
  const parts = path.split("/");
  const file = parts.at(-1);
  return parts.some((p) => ["tests", "testing", "benches", "fuzz", "examples"].includes(p)) || /(_tests?\.rs|^tests\.rs)$/.test(file);
}

/**
 * One pass over Rust source: `code` is the text with `//` comments blanked, `bare` the same with
 * string and char literal contents and block comments blanked too (newlines and length kept in
 * both). A `//` inside a string is no comment; the other lexical forms are not interpreted.
 */
function lex(text) {
  const code = text.split("");
  const bare = text.split("");
  const blank = (arr, from, to) => {
    for (let k = from; k < to; k++) if (arr[k] !== "\n") arr[k] = " ";
  };
  const n = text.length;
  let i = 0;
  while (i < n) {
    const c = text[i];
    if (c === "/" && text[i + 1] === "/") {
      let j = text.indexOf("\n", i);
      if (j === -1) j = n;
      blank(code, i, j);
      blank(bare, i, j);
      i = j;
    } else if (c === "/" && text[i + 1] === "*") {
      let depth = 1;
      let j = i + 2;
      while (j < n && depth > 0) {
        if (text[j] === "/" && text[j + 1] === "*") (depth++, (j += 2));
        else if (text[j] === "*" && text[j + 1] === "/") (depth--, (j += 2));
        else j++;
      }
      blank(bare, i, j);
      i = j;
    } else if (c === '"' || ((c === "r" || (c === "b" && text[i + 1] === "r")) && !/\w/.test(text[i - 1] ?? "") && /^b?r#*"/.test(text.slice(i, i + 40)))) {
      let j = i;
      let hashes = -1;
      if (c !== '"') {
        j = text.indexOf("r", i) + 1;
        hashes = 0;
        while (text[j] === "#") (hashes++, j++);
      }
      j++; // the opening quote
      if (hashes < 0) {
        while (j < n && text[j] !== '"') j += text[j] === "\\" ? 2 : 1;
        j++;
      } else {
        const close = '"' + "#".repeat(hashes);
        const e = text.indexOf(close, j);
        j = e === -1 ? n : e + close.length;
      }
      j = Math.min(j, n);
      blank(bare, i + 1, j - 1);
      i = j;
    } else if (c === "'" && text[i + 1] === "\\") {
      const e = text.indexOf("'", i + 3);
      const j = e === -1 ? i + 1 : e + 1;
      blank(bare, i + 1, j - 1);
      i = j;
    } else if (c === "'" && text[i + 2] === "'" && text[i + 1] !== "'") {
      blank(bare, i + 1, i + 2);
      i += 3;
    } else i++;
  }
  return { code: code.join(""), bare: bare.join("") };
}

/** The shipped part of a source text: `//` comments and braced `#[cfg(test)] mod name { … }` blocks blanked (lines kept); `mod name;` is no test block. */
function shipped(text) {
  const { code, bare } = lex(text);
  const out = code.split("");
  const re = /#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{/g;
  for (let m; (m = re.exec(bare)); ) {
    let depth = 1;
    let j = re.lastIndex;
    while (j < bare.length && depth > 0) {
      if (bare[j] === "{") depth++;
      else if (bare[j] === "}") depth--;
      j++;
    }
    for (let k = m.index; k < j; k++) if (out[k] !== "\n") out[k] = " ";
    re.lastIndex = j;
  }
  return out.join("");
}

/**
 * The paths a `cros_codecs::…` use tree or expression names, one per leaf (`[segment, …]`),
 * parsed from `from` on: `a::{b::c, d::{e, f}}` is `a::b::c`, `a::d::e`, `a::d::f`.
 */
function useTree(code, from) {
  let i = from;
  const ws = () => {
    while (/\s/.test(code[i] ?? "")) i++;
  };
  const ident = () => {
    ws();
    const m = /^[A-Za-z_]\w*|^\*/.exec(code.slice(i, i + 80));
    if (m) i += m[0].length;
    return m?.[0];
  };
  const tree = (prefix) => {
    const seg = ident();
    if (!seg) return [prefix];
    const here = [...prefix, seg];
    ws();
    if (code.startsWith("::", i)) {
      i += 2;
      ws();
      if (code[i] === "{") {
        i++;
        const leaves = [];
        for (;;) {
          ws();
          if (code[i] === "}") (i++, null);
          else if (i >= code.length) break;
          else {
            leaves.push(...tree(here));
            ws();
            if (code[i] === ",") {
              i++;
              continue;
            }
            if (code[i] === "}") i++;
          }
          break;
        }
        return leaves;
      }
      return tree(here);
    }
    return [here];
  };
  return tree([]);
}

/** `[{name, index}]`: each banned `cros_codecs::codec::<h264|h265|hevc>` path in `bare`/`code`. */
function croscodecsPaths(code, bare) {
  const out = [];
  for (const m of bare.matchAll(/\bcros_codecs\s*::/g)) {
    const leaves = useTree(code, m.index);
    for (const p of leaves) if (p[0] === "cros_codecs" && p[1] === "codec" && BANNED_CODECS.includes(p[2])) out.push({ name: p.slice(0, 3).join("::"), index: m.index });
  }
  return out;
}

/** `files`: `[{path, text}]` (paths with "/"). */
export function check(files) {
  const out = [];
  const lineOf = (code, index) => code.slice(0, index).split("\n").length;
  for (const { path, text } of files) {
    if (!path.endsWith(".rs") || path.startsWith("third_party/") || isTest(path)) continue;
    const code = shipped(text);
    const allowed = EXEMPT[path] ?? [];
    const hits = croscodecsPaths(code, lex(code).bare).map((h) => ({ ...h, id: "cros-codecs" }));
    for (const { id, re } of NAMES)
      if (!allowed.includes(id)) for (const m of code.matchAll(new RegExp(re.source, "g"))) hits.push({ name: m[0], index: m.index, id });
    for (const h of hits.sort((a, b) => a.index - b.index))
      out.push(`ROYALTY_FREE: ${path}:${lineOf(code, h.index)} names ${h.name} (6B-2 OD1: Finisher has no H.264 or HEVC code)`);
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const files = [...walk(root)].filter((p) => p.endsWith(".rs")).map((path) => ({ path, text: readFileSync(join(root, path), "utf8") }));
  report(check(files));
}
