// Encoder call-site gate (sub-project 6B-1 plan Decision 2, Global Constraints "Encoder
// policy"): one function, `fin_media::backend::encoder_allowed`, decides which encoder a purpose
// may use, and `fin_codecs::registry::open_encoder` is the only way to open one. So:
// - each backend's encoder primitives appear only in that backend's files (`PRIMITIVES`):
//   VideoToolbox's compression session, by any identifier that names it (`VTCompressionSession`
//   and every `VTCompressionSession*` function: renamed by `as`, behind `<…>::`, split over
//   lines, it is still named once), only in `apple/sys/compress.rs` (6B-1 Task 5: `unsafe`
//   stays in `apple/sys/`), and that file's safe wrapper (`VtCompressor`) only there, in its
//   re-export `apple/sys.rs` and in its one caller `apple/encode.rs`, whose session type
//   (`VtEncoder`) stays in that file. The `VTCompressionSession*` names are matched in string
//   literals too (`#[link_name = "…"]`, `dlsym(…, c"…")`), and in the C and Objective-C sources
//   under `crates/` (`csrc/`, `shim/`), where nothing may name them; Microsoft's H.264 encoder MFT, the video
//   encoder MFT category and the encoder `CODECAPI_AVEnc*` properties in `mf/encode.rs` and
//   `mf/codecapi.rs`; SVT-AV1's bindings (`fin_svt_sys`) in `av1/svt_ffi.rs`, and its safe
//   wrapper (`svt_ffi`) in `av1/svt.rs` (the `fin-svt-sys` crate itself is not scanned), and
//   its opener (`open_av1_encoder`) in `av1/svt.rs` and the registry backend `av1/backends.rs`;
//   its testing-only fixture opener (`open_av1_fixture_encoder`, 6B-2 Task 7: the 10-bit and
//   film-grain knobs, behind the policy's `TestFixture`) only in testing code: defined and
//   re-exported in `av1/svt.rs` and `av1/mod.rs` behind `#[cfg(feature = "testing")]` (each
//   naming sits in an item with that attribute), called from `fixture.rs` (a `testing` module)
//   and from test code (`tests/`, `testing/`, `#[cfg(test)]` modules);
// - audio (6C plan Decision 10): `fin_media::backend_audio::audio_encoder_allowed` decides and
//   `fin_codecs::audio::registry::open_audio_encoder` opens; an audio encoder backend's `open`
//   takes an `AudioOpenToken`, which is made (`AudioOpenToken(())`) only in `audio/registry.rs`,
//   so that file is the only audio encoder opener; AudioToolbox's encoder type (Task 15) stays in
//   its backend file (and the test-only HE-AAC fixture helper). Task 16 adds Media Foundation's;
// - video likewise (6B-1 Task 5 review): the `OpenToken` an `EncoderBackend::open` takes is made
//   (`OpenToken(())`) only in `hung.rs` (the session's thread; its field is private there), and
//   an `EncoderSession` starts (`EncoderSession::start`, which takes the policy-filtered
//   `registry::Allowed` only `registry.rs` makes) only in `registry.rs`'s `open_encoder`;
// - every file that calls `open_encoder(` or `open_audio_encoder(` names an `EncodePurpose::`
//   variant (its config's `purpose`, or the purpose argument); neither is renamed (`as`) or taken
//   as a value, so every call is seen; and `EncoderConfig` has no `Default`, so its `purpose`
//   field (required, no default) is always written out at the literal: the compiler holds the
//   per-call rule, this gate the per-file one;
// - the distributed purposes (6E plan Task 1): a non-test source file (under a crate's or app's
//   `src/`, outside `#[cfg(test)]` modules and the files they load, and outside `fin-codecs`'
//   `testing/` fakes) that calls an opener and names `EncodePurpose::Export`, `QaRender` or
//   `Matte` is one of `DISTRIBUTED_CALLERS`; and a `render_*.rs` file never names
//   `EncodePurpose::Proxy` (the proxy pipeline, `encode_pipeline.rs`, keeps naming it);
// - the quality check (6E Task 30): a non-test source file that calls an opener and names
//   `EncodePurpose::Qualify` is one of `QUALIFY_CALLERS`.
// Rust sources under `crates/` and `apps/`, comments and (but for `VTCompressionSession*`) string
// literals ignored. Each finding
// is `ENCODER_CALL_SITE <path>:<line>: <what>`.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { code } from "./check-worker-spawn.mjs";
import { report, rootArg, walk } from "./walk.mjs";

const CODECS = "crates/fin-codecs/src/";
export const PRIMITIVES = [
  // The identifier itself, not a call shape: objc2's `VTCompressionSession::create`, the C
  // `VTCompressionSessionCreate`, an alias (`use … VTCompressionSession as S`) or a qualified
  // path (`<VTCompressionSession>::create`) all name it.
  // `raw`: string literals count (a symbol named by `link_name` or looked up by `dlsym`);
  // `native`: also checked in C and Objective-C sources.
  { name: "VTCompressionSession", re: /\bVTCompressionSession\w*/, files: [`${CODECS}apple/sys/compress.rs`], raw: true, native: true },
  { name: "the compression session wrapper (use open_encoder)", re: /\bVtCompressor\b/, files: [`${CODECS}apple/sys/compress.rs`, `${CODECS}apple/sys.rs`, `${CODECS}apple/encode.rs`] },
  { name: "VideoToolbox's encoder session (use open_encoder)", re: /\bVtEncoder\b/, files: [`${CODECS}apple/encode.rs`] },
  { name: "the video encoder token (use open_encoder)", re: /\bOpenToken\s*\(\s*\(\s*\)\s*\)/, files: [`${CODECS}hung.rs`] },
  { name: "an encoder session past the policy (use open_encoder)", re: /\bEncoderSession\s*>?\s*::\s*start\b/, files: [`${CODECS}registry.rs`] },
  { name: "Microsoft's H.264 encoder MFT", re: /\bCLSID_MSH264EncoderMFT\b/, files: [`${CODECS}mf/encode.rs`] },
  { name: "the video encoder MFT category", re: /\bMFT_CATEGORY_VIDEO_ENCODER\b/, files: [`${CODECS}mf/encode.rs`] },
  { name: "an encoder CODECAPI property", re: /\bCODECAPI_AVEnc\w*/, files: [`${CODECS}mf/encode.rs`, `${CODECS}mf/codecapi.rs`] },
  { name: "SVT-AV1's bindings", re: /\bfin_svt_sys\b/, files: [`${CODECS}av1/svt_ffi.rs`] },
  { name: "SVT-AV1's encoder wrapper", re: /\bsvt_ffi\b/, files: [`${CODECS}av1/svt.rs`, `${CODECS}av1/mod.rs`] },
  { name: "SVT-AV1's opener (use open_encoder)", re: /\bopen_av1_encoder\b/, files: [`${CODECS}av1/svt.rs`, `${CODECS}av1/backends.rs`] },
  // `tests`: test code may name it too; `gated`: in these of its `files` each naming sits in an
  // item behind `#[cfg(feature = "testing")]`.
  { name: "SVT-AV1's fixture opener (testing only)", re: /\bopen_av1_fixture_encoder\b/, files: [`${CODECS}av1/svt.rs`, `${CODECS}av1/mod.rs`, `${CODECS}fixture.rs`], tests: true, gated: [`${CODECS}av1/svt.rs`, `${CODECS}av1/mod.rs`] },
  // Microsoft's AAC encoder MFT (6C Task 16): its CLSID (not in the SDK bindings, written as a
  // GUID literal) only in the Media Foundation AAC module.
  { name: "Microsoft's AAC encoder MFT", re: /\b0x93af0c51_2275_45d2_a35b_f2ba21caed00\b|\bCLSID_AACMFTEncoder\b/i, files: [`${CODECS}audio/os/mf.rs`] },
  { name: "the audio encoder token (use open_audio_encoder)", re: /\bAudioOpenToken\s*\(\s*\(\s*\)\s*\)/, files: [`${CODECS}audio/registry.rs`] },
  // 6C Task 15: AudioToolbox's AAC encoder is opened only by its registry backend (`toolbox.rs`)
  // and, for HE-AAC decode fixtures that never reach `open_audio_encoder`, by `audio/testing/`.
  { name: "AudioToolbox's AAC encoder (use open_audio_encoder)", re: /\bToolboxAacEncoder\b/, files: [`${CODECS}audio/os/toolbox.rs`, `${CODECS}audio/testing/mod.rs`] },
];
/** The policy-filtered openers: video (6B-1) and audio (6C). */
export const OPENERS = ["open_encoder", "open_audio_encoder"];
/** The only non-test files that open an encoder for a distributed purpose. */
export const DISTRIBUTED_CALLERS = [
  "crates/fin-workers/src/media/render_encode.rs",
  "crates/fin-workers/src/media/render_audio.rs",
  // 6D Task 17's `media.matteEncode` (`EncodePurpose::Matte`): `matte_encode.rs` builds the config
  // and opens through the shared pipeline, whose `encode_with_audio` refuses every purpose but
  // `Proxy` and `Matte` (re-read at 6D's merge, as planned).
  "crates/fin-workers/src/media/encode_pipeline.rs",
];
const DISTRIBUTED = /\bEncodePurpose\s*::\s*(Export|QaRender|Matte)\b/;
/** The only non-test file that opens an encoder for the quality check (6E Task 30). */
export const QUALIFY_CALLERS = ["crates/fin-workers/src/media/encoder_quality.rs"];
const QUALIFY = /\bEncodePurpose\s*::\s*Qualify\b/;
const RENDER_FILE = /(^|\/)render_[^/]*\.rs$/;
const PROXY = /\bEncodePurpose\s*::\s*Proxy\b/;
// Ways to name a purpose without writing `EncodePurpose::<Variant>`: importing the variants
// (`use …::EncodePurpose::*` / `::{Export}`), renaming the type (`as`, `type X = EncodePurpose`) or
// `Self::` inside `impl EncodePurpose`. Refused in a file that opens an encoder, so the two purpose
// rules below always see the literal variant. A purpose passed in a variable or deserialised is
// out of a text gate's reach: `encoder_allowed` is the run-time backstop.
const INDIRECT = /\bEncodePurpose\s*::\s*(?:\*|\{)|\bEncodePurpose\s+as\b|\btype\s+\w+\s*=\s*(?:[\w:]+::)?EncodePurpose\b|\bimpl\s+EncodePurpose\b/;
const CFG_TEST_MOD = /#\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*((?:#\[[^\]]*\]\s*)*)(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+(\w+)\s*([;{])/g;
const PURPOSE = /\bEncodePurpose\s*::\s*\w+/;
const DEFAULT = /#\[derive\([^)]*\bDefault\b[^)]*\)\]\s*(?:#\[[^\]]*\]\s*)*pub\s+struct\s+EncoderConfig\b|\bimpl\s+Default\s+for\s+EncoderConfig\b/;

// A `#[cfg(...)]` that turns the item on with `testing` (not under `not(...)`).
const TESTING_CFG = /#\[\s*cfg\s*\(([^\]]*)\)\s*\]/g;

/** Whether the item holding offset `at` of `raw` (comments blanked, strings kept) carries a
 * `testing` cfg: one between the end of the previous item or statement (`;` or `}`) and `at`. */
export function testingGated(raw, at) {
  const start = Math.max(raw.lastIndexOf(";", at), raw.lastIndexOf("}", at)) + 1;
  for (const m of raw.slice(start, at).matchAll(TESTING_CFG)) {
    if (/\bfeature\s*=\s*"testing"/.test(m[1]) && !/\bnot\s*\(/.test(m[1])) return true;
  }
  return false;
}

/** C and Objective-C sources (only the `native` primitives are checked in them). */
const NATIVE = /\.(?:c|h|m|mm|cc|cpp)$/;

/** Whether `path` (repo-relative, "/") is scanned. */
export function scanned(path) {
  if (!/^(crates|apps)\//.test(path) || path.includes("/target/") || path.includes("/node_modules/")) return false;
  if (NATIVE.test(path)) return true;
  return path.endsWith(".rs") && !path.startsWith("crates/fin-svt-sys/");
}

/** Whether `path` is test-only by where it lives: not under a `src/` (a crate's `tests/`,
 * `benches/`, `examples/`), or `fin-codecs`' `testing/` fakes. A `tests/` directory inside `src/`
 * is ordinary code unless a `#[cfg(test)] mod` loads it (`testModules`). */
function testPath(path) {
  return !/^(crates|apps)\/(.+\/)?src\//.test(path) || path.startsWith(`${CODECS}testing/`);
}

/** `body` (comments and strings blanked) with its inline `#[cfg(test)]` modules blanked too, and
 * the files its out-of-line `#[cfg(test)] mod x;` declarations load (`#[path]` read from `text`). */
export function testModules(path, text, body = code(text)) {
  let kept = body;
  const files = [];
  const dir = path.slice(0, path.lastIndexOf("/") + 1);
  // A module file other than `mod.rs`/`lib.rs`/`main.rs` owns the directory named after it.
  const base = path.slice(dir.length).replace(/\.rs$/, "");
  const owned = ["mod", "lib", "main"].includes(base) ? dir : `${dir}${base}/`;
  for (const m of body.matchAll(CFG_TEST_MOD)) {
    if (m[3] === ";") {
      const attrs = text.slice(m.index, m.index + m[0].length);
      const at = /#\[\s*path\s*=\s*"([^"]+)"\s*\]/.exec(attrs);
      if (at) files.push(`${dir}${at[1]}`);
      else files.push(`${owned}${m[2]}.rs`, `${owned}${m[2]}/mod.rs`);
      continue;
    }
    let depth = 0;
    let j = m.index + m[0].length - 1;
    for (; j < body.length; j++) {
      if (body[j] === "{") depth++;
      else if (body[j] === "}" && --depth === 0) break;
    }
    kept = kept.slice(0, m.index) + kept.slice(m.index, j + 1).replace(/[^\n]/g, " ") + kept.slice(j + 1);
  }
  return { body: kept, files };
}

/** The findings in one file's text; `testOnly` when a `#[cfg(test)]` module elsewhere loads it. */
export function findings(path, text, testOnly = false) {
  const out = [];
  const body = code(text);
  // Comments blanked, literals kept: what the `raw` primitives are matched over.
  const raw = code(text, { keepStrings: true });
  const lineOf = (i) => body.slice(0, i).split("\n").length;
  const native = NATIVE.test(path);
  const isTest = testOnly || testPath(path);
  for (const p of PRIMITIVES) {
    if (native && !p.native) continue;
    if (p.tests && isTest) continue;
    const gated = p.gated?.includes(path);
    if (p.files.includes(path) && !gated) continue;
    // Test code may name a `tests` primitive: its inline `#[cfg(test)]` modules are blanked.
    const text = p.tests ? testModules(path, raw, p.raw ? raw : body).body : p.raw ? raw : body;
    const seen = new Set();
    // Over the whole text, so a name split over lines (`EncoderSession\n::start`) is seen.
    for (const m of text.matchAll(new RegExp(p.re.source, "g"))) {
      const line = lineOf(m.index);
      if (gated && testingGated(raw, m.index)) continue;
      const what = gated ? `not behind #[cfg(feature = "testing")]` : `outside ${p.files.join(", ")}`;
      if (!seen.has(line)) out.push(`ENCODER_CALL_SITE ${path}:${line}: ${p.name} ${what}`);
      seen.add(line);
    }
  }
  if (native) return out;
  const noUse = body.replace(/\buse\b[^;]*;/g, (u) => u.replace(/[^\n]/g, " "));
  for (const name of OPENERS) {
    const call = body.search(new RegExp(`(?<!fn\\s+)\\b${name}\\s*\\(`));
    if (call !== -1 && !PURPOSE.test(body)) out.push(`ENCODER_CALL_SITE ${path}:${lineOf(call)}: ${name} without an EncodePurpose (name the config's purpose in this file)`);
    for (const [re, what, text] of [
      [new RegExp(`\\b${name}\\s+as\\b`), `${name} renamed (call it by its name)`, body],
      // Neither called nor defined (over the text without `use` items): taken as a value.
      [new RegExp(`(?<!fn\\s+)\\b${name}\\b(?!\\s*\\()`), `${name} taken as a value (call it directly)`, noUse],
    ]) {
      const at = text.search(re);
      if (at !== -1) out.push(`ENCODER_CALL_SITE ${path}:${lineOf(at)}: ${what}`);
    }
  }
  const at = body.search(new RegExp(DEFAULT.source));
  if (at !== -1) out.push(`ENCODER_CALL_SITE ${path}:${lineOf(at)}: EncoderConfig with a Default (its purpose must be written out)`);
  if (isTest) return out;
  const live = testModules(path, text, body).body;
  if (OPENERS.some((name) => new RegExp(`(?<!fn\\s+)\\b${name}\\s*\\(`).test(live))) {
    const ind = live.search(INDIRECT);
    if (ind !== -1) out.push(`ENCODER_CALL_SITE ${path}:${lineOf(ind)}: EncodePurpose imported, renamed or aliased in a file that opens an encoder (write EncodePurpose::<Variant>)`);
  }
  if (RENDER_FILE.test(path)) {
    const p = live.search(PROXY);
    if (p !== -1) out.push(`ENCODER_CALL_SITE ${path}:${lineOf(p)}: EncodePurpose::Proxy in a render file (export opens for Export or QaRender)`);
  }
  const purpose = DISTRIBUTED.exec(live);
  if (purpose && !DISTRIBUTED_CALLERS.includes(path)) {
    for (const name of OPENERS) {
      const call = live.search(new RegExp(`(?<!fn\\s+)\\b${name}\\s*\\(`));
      if (call !== -1) out.push(`ENCODER_CALL_SITE ${path}:${lineOf(call)}: ${name} for EncodePurpose::${purpose[1]} outside ${DISTRIBUTED_CALLERS.join(", ")}`);
    }
  }
  if (QUALIFY.test(live) && !QUALIFY_CALLERS.includes(path)) {
    for (const name of OPENERS) {
      const call = live.search(new RegExp(`(?<!fn\\s+)\\b${name}\\s*\\(`));
      if (call !== -1) out.push(`ENCODER_CALL_SITE ${path}:${lineOf(call)}: ${name} for EncodePurpose::Qualify outside ${QUALIFY_CALLERS.join(", ")}`);
    }
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const violations = [];
  const paths = [...walk(root)].filter(scanned);
  const texts = new Map(paths.map((p) => [p, readFileSync(join(root, p), "utf8")]));
  // Files loaded by an out-of-line `#[cfg(test)] mod x;` are test-only.
  const testOnly = new Set(paths.flatMap((p) => testModules(p, texts.get(p)).files));
  for (const path of paths) violations.push(...findings(path, texts.get(path), testOnly.has(path)));
  report(violations);
}
