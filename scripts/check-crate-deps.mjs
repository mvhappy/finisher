// Crate dependency rules (sub-project 6 spec §18, plan 6A Global Constraints), over
// `cargo metadata` (normal and build edges; dev-dependencies are free):
// - `fin` links no media crate;
// - `fin-node` never links `fin-codecs`, `fin-compositor`, `fin-graphics` or `wgpu` (it links
//   `fin-media`, `fin-container` and, for the job-output move, `fin-shm`);
// - only `fin-workers` links `fin-codecs` (and `fin-svt-sys` and `fin-dav1d-sys`, through
//   it), and only `fin-workers` and `fin-wasm` link `fin-compositor`;
// - `fin-audio` is linked only by `fin-workers` and `fin-wasm` (never `fin-codecs`) and links only
//   `fin-core` and `fin-media`; the opus and vo-aacenc sys crates only by `fin-codecs`/`fin-workers`;
//   AudioToolbox bindings only on macOS, `fin-aacenc-sys` and symphonia's `aac` feature only on
//   Linux; no `rustfft` anywhere (6C Task 1).
// - `fin-vpx-sys` (libvpx's VP9 decoder) only by `fin-codecs`/`fin-workers` and only on Linux
//   (6B-2 OD11: no libvpx on Windows or macOS; built for Linux x86_64 and aarch64, #376).
// - `fin-workers` takes `fin-fonts` with `default-features = false` and without `fetch`
//   (workers never fetch).
// - `fin-codecs`' platform codec crates are target-gated (6B-1 plan Global Constraints): the
//   objc2 VideoToolbox, CoreMedia and CoreVideo bindings only under `cfg(target_os = "macos")`,
//   `windows` (Media Foundation, D3D11) only under `cfg(windows)`.
// - `fin-dataset-inputs` (the dataset builder's inputs; sp7 §12.1, §16.2) links no Finisher
//   crate but `fin-core`: its readers reach the journal's files only, never `control.db` or
//   any crate that opens it (`fin-node`, `fin-registry`, `fin-store`, …).
// - `fin-graphics` and `fin-captions` are linked only by `fin-workers` and `fin-wasm`, `fin-thorvg-sys`
//   only by `fin-graphics`; `fin-captions` links only `fin-core` and `fin-text`; `fin-node` links
//   neither crate, and neither `fin-node` nor `fin-probe` links `usvg`, `resvg`, `tiny-skia`,
//   `roxmltree` or `simplecss` (6D Tasks 1, 14: fin-node parses no SVG).
// - `fin-speech` (sp8c Task 5) links only `fin-core` of the workspace, besides `libm` and `serde`.
// - the plugin SDK (`fin-plugin-sdk`, sp8b Task 1) links only `fin-core`, `fin-jobs`,
//   `fin-plugin-api` (with its `fin-schema-subset`) and `fin-shm` of the workspace, and never
//   wgpu: a plugin built on it carries nothing of the server (`fin-node`, `fin-registry`) or the
//   media engine (`fin-codecs`);
// - `fin-schema-subset` (audit PLUG-8) links no workspace member: fin-core can call it at replay.
// - `fin` and `fin-node` link neither the SDK nor the harness (`fin-plugin-test`).
// - `fin-wasm` (the browser's engine, 6F Task 1) links `fin-core`, `fin-text`, `fin-media`,
//   `fin-container`, `fin-compositor`, `fin-audio`, `fin-captions` and `fin-graphics` (features
//   `image`, `svg` and Lottie's pure `lottie-plan` only, 6F Task 17) and nothing else of the workspace: never `fin-codecs`, `fin-shm`,
//   `fin-store`, `fin-node`, `fin-fonts` (its fetcher), `fin-thorvg-sys` or `fin-graphics/lottie`.
//   fin-wasm's own feature resolution (`cargo tree -p fin-wasm --all-features`, per target, no
//   workspace unification) shows neither fin-graphics' `lottie` feature nor fin-thorvg-sys, and
//   its declarations take fin-graphics without default features and name no `fin-graphics/lottie`.
// - ONNX bindings (`ort`, `ort-sys`; 8C Task 1, plan Global Constraints) are linked only by
//   `fin-analyze` and by `fin-plugin-sdk`, which takes `ort` as an optional dependency behind
//   its `onnx` feature; every declaration turns default features off and enables none that
//   downloads or copies ONNX Runtime binaries, fetches models or links a system copy (the host
//   provides the one pinned library, Decision 12), and no resolved `ort-sys` is built with one.
// - `fin-eval` (the eval harness's scorers, sp7h Task 1) is a dev crate: it links only `fin-core` of
//   the workspace, and no other member links it (dev-dependencies stay free).
// Each breach is CRATE_DEPENDENCY naming the path's two ends.
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { Graph, denyTargets, documents, metadata } from "./cargo-graph.mjs";
import { report, rootArg } from "./walk.mjs";

export const MEDIA = ["fin-media", "fin-container", "fin-codecs", "fin-compositor", "fin-shm", "fin-graphics", "fin-audio", "fin-captions"];
export const PLUGIN_TOOLING = ["fin-plugin-sdk", "fin-plugin-test"];
/** What parses or draws SVG (6D Decision 13): only workers link it. */
export const SVG_PARSERS = ["usvg", "resvg", "tiny-skia", "roxmltree", "simplecss"];
export const RULES = [
  { from: "fin", forbid: MEDIA, why: "fin links no media crate" },
  { from: "fin-node", forbid: ["fin-codecs", "fin-compositor", "fin-graphics", "fin-captions", "wgpu"], why: "fin-node never links codecs, the compositor or wgpu" },
  { from: "fin", forbid: PLUGIN_TOOLING, why: "fin links neither the plugin SDK nor its harness" },
  { from: "fin-node", forbid: PLUGIN_TOOLING, why: "fin-node links neither the plugin SDK nor its harness" },
  { from: "fin-plugin-sdk", forbid: ["wgpu"], why: "a plugin built on the SDK carries no GPU stack" },
  // 6D Decision 13 (owner decision 2026-11-15, Task 14 review of 34c18953 B1): fin-node parses no
  // SVG at all. The probe only sniffs a leading `<`; the pre-pass (roxmltree, simplecss, the
  // reference graph) and usvg's conversion run only in `media.svgCheck`'s single-use worker (and
  // in looks), so neither fin-node nor fin-probe links an XML, CSS or SVG crate.
  { from: "fin-node", forbid: SVG_PARSERS, why: "fin-node parses no SVG: the pre-pass and usvg run in media.svgCheck's worker" },
  { from: "fin-probe", forbid: SVG_PARSERS, why: "fin-probe only sniffs an SVG: the pre-pass and usvg run in media.svgCheck's worker" },
];
/** Why `fin-wasm` is confined; the crates it may reach (6F Global Constraints). */
export const WASM_WHY = "fin-wasm runs in the browser: it links fin-core, fin-text, fin-media, fin-container, fin-compositor, fin-audio, fin-captions and fin-graphics (image, svg, lottie-plan) only (6F)";
export const WASM_MAY = ["fin-core", "fin-text", "fin-media", "fin-container", "fin-compositor", "fin-audio", "fin-captions", "fin-graphics"];
/** Members whose closure may hold no other workspace member than the listed ones. */
export const CONFINED = [
  { crate: "fin-dataset-inputs", may: ["fin-core"], why: "the dataset builder reads the journal's files only, never control.db" },
  { crate: "fin-audio", may: ["fin-core", "fin-media"], why: "the audio crate is pure: it links fin-core and fin-media only" },
  // 8C Task 5 (libm and serde are external crates, not workspace members, so the rule names only fin-core).
  { crate: "fin-speech", may: ["fin-core"], why: "the speech crate is pure: it links fin-core, libm and serde only" },
  { crate: "fin-captions", may: ["fin-core", "fin-text"], why: "the caption raster is pure: it links fin-core and fin-text only" },
  { crate: "fin-plugin-sdk", may: ["fin-core", "fin-jobs", "fin-plugin-api", "fin-schema-subset", "fin-shm"], why: "a plugin built on the SDK carries nothing of the server or the media engine" },
  // 7H Task 1: the eval harness's scorers read a `fin_core::Project` and nothing else.
  { crate: "fin-eval", may: ["fin-core"], why: "the eval crate is a dev crate: it links fin-core only" },
  // Audit PLUG-8: fin-core checks pinned slot schemas at replay, so the checker links no member.
  { crate: "fin-schema-subset", may: [], why: "the schema subset checker is a leaf: fin-core and fin-plugin-api both call it" },
  // fin-thorvg-sys is tolerated in this closure only because `cargo metadata --all-features`
  // unifies features across the workspace (the workers' `lottie` shows on fin-graphics' node, so
  // fin-wasm's edge to fin-graphics reaches it). That is blind to what fin-wasm itself enables:
  // its declarations (below) and its own feature resolution ({@link treeWasm}) are the checks.
  { crate: "fin-wasm", may: [...WASM_MAY, "fin-thorvg-sys"], why: WASM_WHY },
];
/** External (non-workspace) crates a member may declare as normal or build dependencies;
 * dev-dependencies are free. CONFINED sees only workspace members, so this guards the rest. */
export const EXTERNAL = [
  // 8C Decision 6: no FFT or SIMD crate under the A0 stages (their rounding varies by target).
  { crate: "fin-speech", may: ["libm", "serde"], why: "the speech crate is pure: it links fin-core, libm and serde only" },
];
/** Crates only the listed members may link. */
export const ONLY = [
  { crate: "fin-codecs", by: ["fin-workers"] },
  { crate: "fin-svt-sys", by: ["fin-codecs", "fin-workers"] },
  { crate: "fin-dav1d-sys", by: ["fin-codecs", "fin-workers"] },
  { crate: "fin-compositor", by: ["fin-workers", "fin-wasm"] },
  // Transitive: `fin-codecs` hands out decoded audio at its native rate and layout, and the
  // worker converts it (6C Global Constraints).
  { crate: "fin-audio", by: ["fin-workers", "fin-wasm"] },
  // 6D: the layer rasters (images, SVG, Lottie, captions) are made by the worker (and fin-wasm
  // for `image` and `svg`, and Lottie's pure `lottie-plan`, 6F Task 17); thorvg only through fin-graphics.
  { crate: "fin-graphics", by: ["fin-workers", "fin-wasm"] },
  { crate: "fin-captions", by: ["fin-workers", "fin-wasm"] },
  // Transitive, like fin-svt-sys: fin-workers and fin-wasm reach it through fin-graphics.
  { crate: "fin-thorvg-sys", by: ["fin-graphics", "fin-workers", "fin-wasm"] },
  { crate: "fin-opus-sys", by: ["fin-codecs", "fin-workers"] },
  { crate: "fin-aacenc-sys", by: ["fin-codecs", "fin-workers"] },
  // 6B-2 Task 9: libvpx's VP9 decoder, through fin-codecs only.
  { crate: "fin-vpx-sys", by: ["fin-codecs", "fin-workers"] },
  // 8C: ONNX Runtime bindings only in the analyzer binary and the SDK's `onnx` feature.
  { crate: "ort", by: ["fin-analyze", "fin-plugin-sdk"] },
  { crate: "ort-sys", by: ["fin-analyze", "fin-plugin-sdk"] },
  // 7H Task 1: a dev crate; nothing shipped depends on it (it has no other member to link it).
  { crate: "fin-eval", by: [], why: "only members of the eval harness may link it" },
];

/** `ort` features that download, copy or link ONNX Runtime binaries, or fetch models (8C
 * Decision 12: the host provides one pinned library, loaded by path). */
export const ORT_BINARY_FEATURES = ["download-binaries", "copy-dylibs", "fetch-models", "pkg-config", "tls-native", "tls-native-vendored", "tls-rustls", "tls-rustls-no-provider", "alternative-backend"];

/** Direct dependencies a member may declare only under the given `cfg` target. */
export const TARGETED = [
  { crate: "fin-codecs", deps: ["objc2", "objc2-core-foundation", "objc2-core-media", "objc2-core-video", "objc2-video-toolbox"], cfg: 'cfg(target_os = "macos")' },
  { crate: "fin-codecs", deps: ["windows"], cfg: "cfg(windows)" },
  // Every member, not only fin-codecs: the audio platform crates are gated wherever they are taken.
  { crate: "*", deps: ["objc2-audio-toolbox", "objc2-core-audio-types"], cfg: 'cfg(target_os = "macos")' },
  { crate: "*", deps: ["fin-aacenc-sys"], cfg: 'cfg(target_os = "linux")' },
  { crate: "*", deps: ["fin-vpx-sys"], cfg: 'cfg(target_os = "linux")' },
];
const AAC_LINUX_ONLY = "Finisher's own AAC code is Linux-only";
/** Packages in no non-Linux closure, with why: Finisher's own AAC code (patents, spec §16.4),
 * and libvpx (6B-2 OD11: Windows decodes VP9 through D3D11VA or Media Foundation, macOS through
 * VideoToolbox). */
const LINUX_ONLY = {
  "symphonia-codec-aac": AAC_LINUX_ONLY,
  "fin-aacenc-sys": AAC_LINUX_ONLY,
  "fin-vpx-sys": "libvpx is built for Linux only",
};
const LINUX_ONLY_PACKAGES = Object.keys(LINUX_ONLY);
/** symphonia features that include `aac` (the umbrella ones too). */
const AAC_FEATURES = ["aac", "all", "all-codecs"];
/** The one Linux-gated feature of symphonia (6C Decision 9: Finisher's own AAC code is Linux-only). */
const AAC_CFG = 'cfg(target_os = "linux")';
/** Packages no shipped member may reach: `rustfft` is symphonia's `opt-simd-*` path (spec §8.1). */
const BANNED = [
  { name: "rustfft", why: "no FFT crate in the shipped graph: symphonia's opt-simd features are off" },
  // 6B-2 Global Constraints: libva is never linked (Linux hardware decode is issue #18).
  ...["cros-libva", "gbm", "gbm-sys", "drm"].map((name) => ({ name, why: "libva, gbm and drm are never linked: Linux hardware decode is issue #18" })),
];

const LOTTIE_OWN = "CRATE_DEPENDENCY: fin-wasm enables fin-graphics' lottie feature";

/** What the SDK's `onnx` feature links (8C Task 11). `cargo metadata --all-features` turns the
 * feature on for every dependent of `fin-plugin-sdk`, so a member reaches these through the SDK
 * only when it enables `onnx` itself (a plugin built on the SDK without it links no ONNX
 * Runtime binding); a member that takes them any other way still breaches. */
export const SDK_ONNX = ["ort", "ort-sys"];

/** Whether package `p` turns `fin-plugin-sdk`'s `onnx` feature on: its declaration's features,
 * or a feature of its own naming `fin-plugin-sdk/onnx`. */
export function enablesSdkOnnx(p) {
  const decls = (p?.dependencies ?? []).filter((d) => d.name === "fin-plugin-sdk" && d.kind !== "dev");
  if (decls.some((d) => (d.features ?? []).includes("onnx"))) return true;
  const names = decls.map((d) => d.rename ?? d.name);
  return Object.values(p?.features ?? {}).flat().some((v) => names.some((n) => v === `${n}/onnx` || v === `${n}?/onnx`));
}

/** What `id` reaches for an [`SDK_ONNX`] rule: everything, when any package it reaches past the
 * SDK (itself included) turns the SDK's `onnx` on; else what it reaches with the SDK's edges to
 * [`SDK_ONNX`] cut. So a member reaching `ort` through any crate that enables `onnx` (the
 * analyzer's library, say) is judged on the full closure. */
function reachSdkOnnx(g, id) {
  const past = reachPastSdk(g, id);
  const reached = [...g.closure([id])].filter((x) => x === id || past.has(g.name(x)));
  if (!reached.some((x) => enablesSdkOnnx(g.packages.get(x)))) return past;
  return new Set([...g.closure([id])].filter((x) => x !== id).map((x) => g.name(x)));
}

/** The packages `id` reaches (itself left out) when the SDK's edges to [`SDK_ONNX`] are not followed. */
function reachPastSdk(g, id) {
  const seen = new Set();
  const stack = [id];
  while (stack.length) {
    const at = stack.pop();
    if (seen.has(at)) continue;
    seen.add(at);
    const sdk = g.name(at) === "fin-plugin-sdk";
    for (const e of g.edges.get(at) ?? []) {
      if (!e.kinds.some((k) => k === null || k === "build")) continue;
      if (sdk && SDK_ONNX.includes(g.name(e.pkg))) continue;
      stack.push(e.pkg);
    }
  }
  seen.delete(id);
  return new Set([...seen].map((x) => g.name(x)));
}

export function check(doc) {
  const g = new Graph(doc);
  const out = [];
  const seen = new Set();
  const breach = (from, to, why) => {
    if (seen.has(`${from}>${to}`)) return;
    seen.add(`${from}>${to}`);
    out.push(`CRATE_DEPENDENCY: ${from} reaches ${to} (${why})`);
  };
  const reach = (name) => {
    const id = g.member(name);
    return id ? new Set([...g.closure([id])].filter((x) => x !== id).map((x) => g.name(x))) : new Set();
  };
  for (const r of RULES) {
    const got = reach(r.from);
    for (const f of r.forbid) if (got.has(f)) breach(r.from, f, r.why);
  }
  for (const o of ONLY) {
    for (const id of g.members) {
      const name = g.name(id);
      if (name === o.crate || o.by.includes(name)) continue;
      const got = SDK_ONNX.includes(o.crate) ? reachSdkOnnx(g, id) : reach(name);
      if (got.has(o.crate)) breach(name, o.crate, o.why ?? `only ${o.by.join(" and ")} may link it`);
    }
  }
  for (const c of CONFINED) {
    if (!g.member(c.crate)) continue;
    for (const id of g.members) {
      const name = g.name(id);
      if (name !== c.crate && !c.may.includes(name) && reach(c.crate).has(name)) breach(c.crate, name, c.why);
    }
  }
  for (const e of EXTERNAL) {
    const id = g.member(e.crate);
    for (const d of (id && g.packages.get(id)?.dependencies) ?? []) {
      if (d.kind === "dev" || e.may.includes(d.name) || [...g.members].some((m) => g.name(m) === d.name)) continue;
      out.push(`CRATE_DEPENDENCY: ${e.crate} takes ${d.name} (${e.why})`);
    }
  }
  for (const t of TARGETED) {
    const owners = t.crate === "*" ? [...g.members] : [g.member(t.crate)];
    for (const owner of owners)
    for (const d of g.packages.get(owner)?.dependencies ?? []) {
      if (!t.deps.includes(d.name) || d.kind === "dev" || d.target === t.cfg) continue;
      out.push(`CRATE_DEPENDENCY: ${g.name(owner)} takes ${d.name} ${d.target ? `under ${d.target}` : "for every target"} (only under ${t.cfg})`);
    }
  }
  for (const [id, p] of g.packages) {
    if (!g.members.has(id)) continue;
    for (const d of p.dependencies ?? []) {
      const aac = d.name === "symphonia-codec-aac" || (d.name === "symphonia" && (d.features ?? []).some((f) => AAC_FEATURES.includes(f)));
      if (!aac || d.kind === "dev" || d.target === AAC_CFG) continue;
      out.push(`CRATE_DEPENDENCY: ${p.name} takes ${d.name === "symphonia" ? "symphonia's aac feature" : d.name} ${d.target ? `under ${d.target}` : "for every target"} (only under ${AAC_CFG})`);
    }
  }
  for (const b of BANNED)
    for (const id of g.members) if (reach(g.name(id)).has(b.name)) breach(g.name(id), b.name, b.why);
  // fin-graphics' `lottie` feature is thorvg (C++, native only): never in fin-wasm, which uses
  // dotlottie-web in the browser (6F Decision 21). Its declarations: the dependency's features
  // and default features, and any `fin-graphics/lottie` its own `[features]` forwards. What the
  // build resolves to is {@link treeWasm}'s.
  const wasm = g.packages.get(g.member("fin-wasm"));
  for (const d of wasm?.dependencies ?? []) {
    if (d.name === "fin-thorvg-sys" && d.kind !== "dev") breach("fin-wasm", d.name, WASM_WHY);
    if (d.name !== "fin-graphics" || d.kind === "dev") continue;
    if ((d.features ?? []).includes("lottie"))
      out.push("CRATE_DEPENDENCY: fin-wasm takes fin-graphics with its lottie feature (thorvg is C++ and native only: the browser's Lottie is dotlottie-web)");
    else if (d.uses_default_features !== false)
      out.push("CRATE_DEPENDENCY: fin-wasm takes fin-graphics with its default features (use default-features = false: the features are listed, never inherited)");
  }
  for (const [feature, values] of Object.entries(wasm?.features ?? {}))
    for (const v of values)
      if (/^fin-graphics\??\/lottie$/.test(v))
        out.push(`${LOTTIE_OWN} through its feature table (${v} in ${feature})`);
  out.push(...ortRules(g));
  out.push(...crosCodecsRules(g));
  const workers = g.packages.get(g.member("fin-workers"));
  for (const d of workers?.dependencies ?? []) {
    if (d.name !== "fin-fonts" || d.kind === "dev") continue;
    if (d.uses_default_features !== false || (d.features ?? []).includes("fetch"))
      out.push("CRATE_DEPENDENCY: fin-workers takes fin-fonts with its fetcher (use default-features = false; workers never fetch)");
  }
  return out;
}

/** The trimmed `cros-codecs` copy has no features (6B-2 OD10): every declaration turns default
 * features off and enables none, and no resolved `cros-codecs` carries one. */
function crosCodecsRules(g) {
  const out = [];
  const why = "the trimmed copy has no features";
  for (const id of g.members) {
    const p = g.packages.get(id);
    for (const d of p?.dependencies ?? []) {
      if (d.name !== "cros-codecs" || d.kind === "dev") continue;
      if (d.uses_default_features !== false) out.push(`CRATE_DEPENDENCY: ${p.name} takes cros-codecs with its default features (set default-features = false; ${why})`);
      for (const f of d.features ?? []) out.push(`CRATE_DEPENDENCY: ${p.name} takes cros-codecs with its ${f} feature (${why}: the VA-API and stateless backends are deleted)`);
    }
  }
  for (const node of g.nodes ?? [])
    if (g.name(node.id) === "cros-codecs")
      for (const f of node.features ?? []) out.push(`CRATE_DEPENDENCY: cros-codecs is built with ${f} (${why}: some member enables it)`);
  return out;
}

/** The `ort` declarations and feature tables of every member, and the resolved `ort` and
 * `ort-sys` features. */
function ortRules(g) {
  const out = [];
  for (const id of g.members) {
    const p = g.packages.get(id);
    for (const d of p?.dependencies ?? []) {
      if (d.name !== "ort" || d.kind === "dev") continue;
      if (d.uses_default_features !== false) out.push(`CRATE_DEPENDENCY: ${p.name} takes ort with its default features (set default-features = false: they download ONNX Runtime binaries)`);
      for (const f of d.features ?? []) if (ORT_BINARY_FEATURES.includes(f)) out.push(`CRATE_DEPENDENCY: ${p.name} takes ort with ${f} (the host provides the pinned ONNX Runtime; load-dynamic only)`);
      if (p.name !== "fin-plugin-sdk") continue;
      if (!d.optional) out.push("CRATE_DEPENDENCY: fin-plugin-sdk takes ort as a required dependency (it must be optional, behind the onnx feature)");
      const onnx = p.features?.onnx ?? [];
      if (!onnx.includes("dep:ort") && !onnx.includes("ort")) out.push("CRATE_DEPENDENCY: fin-plugin-sdk takes ort without its onnx feature enabling it (onnx = [\"dep:ort\", …])");
    }
  }
  // A member's own feature can switch ort features on (`onnx = ["dep:ort", "ort/fetch-models"]`).
  for (const id of g.members) {
    const p = g.packages.get(id);
    for (const [feature, list] of Object.entries(p?.features ?? {}))
      for (const v of list) {
        const m = v.match(/^ort\??\/(.+)$/);
        if (m && ORT_BINARY_FEATURES.includes(m[1])) out.push(`CRATE_DEPENDENCY: ${p.name}'s feature ${feature} enables ${v} (the host provides the pinned ONNX Runtime; load-dynamic only)`);
      }
  }
  // Whoever turned them on: the resolved ort and ort-sys never carry one (`fetch-models` exists
  // only on ort).
  for (const node of g.nodes ?? []) {
    const name = g.name(node.id);
    if (name !== "ort" && name !== "ort-sys") continue;
    for (const f of node.features ?? []) if (ORT_BINARY_FEATURES.includes(f)) out.push(`CRATE_DEPENDENCY: ${name} is built with ${f} (some member enables it; the host provides the pinned ONNX Runtime)`);
  }
  return [...new Set(out)];
}

/** A `cargo metadata --filter-platform <triple>` document of a non-Linux target: the resolved
 * graph (features forwarded through any member included) holds no Linux-only AAC code. For a
 * `--metadata` document only: `cargo metadata` unifies features across every target (a
 * `[target.'cfg(target_os = "linux")'.dependencies]` feature shows on the macOS node too), so
 * the real workspace is checked with {@link treeTarget}. */
export function checkTarget(doc, triple) {
  const g = new Graph(doc);
  const out = [];
  for (const id of g.members) {
    const got = new Set([...g.closure([id])].filter((x) => x !== id).map((x) => g.name(x)));
    for (const bad of LINUX_ONLY_PACKAGES)
      if (got.has(bad)) out.push(`CRATE_DEPENDENCY: ${g.name(id)} reaches ${bad} on ${triple} (${LINUX_ONLY[bad]})`);
  }
  return out;
}

/** Lines of `cargo tree` naming the packages that depend on `pkg` for `triple`, the package itself
 * not counted. `cargo tree` resolves features per target (resolver 3), as a build does. */
export function dependents(treeOutput, pkg) {
  const names = treeOutput
    .split("\n")
    .map((l) => l.trim().split(" ")[0])
    .filter((n) => n && n !== pkg);
  return [...new Set(names)];
}

/** The real workspace for a non-Linux target, as cargo builds it (`cargo tree --target`,
 * features resolved for that target, normal and build edges): no member reaches Linux-only AAC
 * code or libvpx. */
export function treeTarget(root, triple, run = spawnSync) {
  const out = [];
  for (const bad of LINUX_ONLY_PACKAGES) {
    const args = ["tree", "-q", "--manifest-path", join(root, "Cargo.toml"), "--workspace", "--all-features", "--target", triple, "-e", "normal,build", "--prefix", "none", "--format", "{p}", "-i", bad];
    const r = run("cargo", args, { encoding: "utf8", maxBuffer: 1 << 26 });
    if (r.error || r.status !== 0) throw new Error(`cargo tree --target ${triple} -i ${bad} failed: ${r.stderr ?? r.error?.message}`);
    for (const who of dependents(r.stdout, bad)) out.push(`CRATE_DEPENDENCY: ${who} reaches ${bad} on ${triple} (${LINUX_ONLY[bad]})`);
  }
  return out;
}

/** fin-wasm's own feature resolution, as cargo builds it (`cargo tree -p fin-wasm --all-features`,
 * without the workspace's unification: the workers' `lottie` does not count), for the browser's
 * target and the host: fin-graphics shows no `lottie` feature and fin-thorvg-sys is not in the
 * tree. `cargo metadata` unifies features across the workspace, so it cannot say this. */
export function treeWasm(root, run = spawnSync, targets = [WASM_TARGET, null]) {
  const out = [];
  const tree = (target, edges, pkg, what) => {
    const args = ["tree", "-q", "--manifest-path", join(root, "Cargo.toml"), "-p", "fin-wasm", "--all-features", ...(target ? ["--target", target] : []), "-e", edges, "--prefix", "none", "--format", "{p}", "-i", pkg];
    const r = run("cargo", args, { encoding: "utf8", maxBuffer: 1 << 26 });
    // A package the workspace does not hold (fin-thorvg-sys before 6D) is not in the tree.
    if (r.status !== 0 && /did not match any packages/.test(r.stderr ?? "")) return "";
    if (r.error || r.status !== 0) throw new Error(`cargo tree -p fin-wasm ${what}${target ? ` --target ${target}` : ""} failed: ${r.stderr ?? r.error?.message}`);
    return r.stdout;
  };
  for (const target of targets) {
    const on = target ?? "the host";
    const features = tree(target, "features,normal,build", "fin-graphics", "-i fin-graphics");
    if (/^fin-graphics feature "lottie"/m.test(features.replace(/^\s+/gm, "")))
      out.push(`${LOTTIE_OWN} on ${on} (a fin-graphics feature "lottie" in fin-wasm's own feature resolution)`);
    for (const who of dependents(tree(target, "normal,build", "fin-thorvg-sys", "-i fin-thorvg-sys"), "fin-thorvg-sys"))
      out.push(`CRATE_DEPENDENCY: ${who} reaches fin-thorvg-sys on ${on} (fin-wasm's own feature resolution links no thorvg)`);
  }
  return out;
}
const WASM_TARGET = "wasm32-unknown-unknown";

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  try {
    const found = documents(process.argv, () => [metadata(root)]).flatMap(check);
    if (!process.argv.includes("--metadata")) {
      for (const t of denyTargets(root).filter((x) => !x.includes("linux"))) found.push(...treeTarget(root, t));
      found.push(...treeWasm(root));
    }
    report(found);
  } catch (e) {
    report([`CRATE_DEPENDENCY: ${e.message}`]);
  }
}
