import { test } from "node:test";
import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { check, checkTarget, treeTarget, treeWasm } from "./check-crate-deps.mjs";
import { metadata } from "./cargo-graph.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

/** A fake `cargo metadata` graph: `deps` maps a member to [name, kind?, declaration?]; `features` maps a member to its `[features]` table. */
function graph(members, deps, others = [], features = {}) {
  const id = (n) => `path+file:///w/${n}#${n}@0.0.0`;
  const names = [...new Set([...members, ...others, ...Object.values(deps).flat().map((d) => d[0])])];
  return {
    workspace_members: members.map(id),
    packages: names.map((name) => ({
      id: id(name),
      name,
      version: "0.0.0",
      features: features[name] ?? {},
      dependencies: (deps[name] ?? []).map(([d, kind, decl]) => ({ name: d, kind: kind ?? null, uses_default_features: true, features: [], ...decl })),
    })),
    resolve: {
      nodes: names.map((name) => ({ id: id(name), deps: (deps[name] ?? []).map(([d, kind]) => ({ name: d, pkg: id(d), dep_kinds: [{ kind: kind ?? null }] })) })),
    },
  };
}

const MEMBERS = ["fin", "fin-node", "fin-media", "fin-container", "fin-codecs", "fin-compositor", "fin-shm", "fin-workers", "fin-fonts"];

test("fin depending on fin-codecs is one failure", () => {
  const out = check(graph(MEMBERS, { fin: [["fin-codecs"]] }));
  assert.deepEqual(out, ["CRATE_DEPENDENCY: fin reaches fin-codecs (fin links no media crate)"]);
});

test("the allowed graph passes, and dev-dependencies are free", () => {
  const out = check(
    graph(MEMBERS, {
      "fin-node": [["fin-media"], ["fin-container"], ["fin-shm"]],
      "fin-container": [["fin-media"]],
      "fin-codecs": [["fin-container"]],
      "fin-compositor": [["fin-media"], ["fin-codecs", "dev"]],
      "fin-workers": [["fin-codecs"], ["fin-compositor"], ["fin-fonts", null, { uses_default_features: false }]],
      fin: [["fin-codecs", "dev"]],
    }),
  );
  assert.deepEqual(out, []);
});

test("fin-node reaching wgpu through another crate, a stranger linking the compositor and workers fetching fonts fail", () => {
  const out = check(
    graph([...MEMBERS, "fin-probe"], {
      "fin-node": [["fin-probe"]],
      "fin-probe": [["fin-compositor"]],
      "fin-compositor": [["wgpu"]],
      "fin-workers": [["fin-fonts", null, { uses_default_features: false, features: ["fetch"] }]],
    }),
  );
  assert.equal(out.length, 4, out.join("\n"));
  assert.match(out.join("\n"), /fin-node reaches fin-compositor/);
  assert.match(out.join("\n"), /fin-node reaches wgpu/);
  assert.match(out.join("\n"), /fin-probe reaches fin-compositor \(only fin-workers and fin-wasm may link it\)/);
  assert.match(out.join("\n"), /fin-workers takes fin-fonts with its fetcher/);
});

test("fin-dataset-inputs may reach fin-core only (sp7 §16.2: never control.db)", () => {
  const members = [...MEMBERS, "fin-dataset-inputs", "fin-core", "fin-journal", "fin-store"];
  assert.deepEqual(check(graph(members, { "fin-dataset-inputs": [["fin-core"], ["fin-journal", "dev"], ["serde_json"]] })), []);
  assert.deepEqual(check(graph(members, { "fin-dataset-inputs": [["fin-core"], ["fin-journal"]], "fin-journal": [["fin-store"]] })), [
    "CRATE_DEPENDENCY: fin-dataset-inputs reaches fin-journal (the dataset builder reads the journal's files only, never control.db)",
    "CRATE_DEPENDENCY: fin-dataset-inputs reaches fin-store (the dataset builder reads the journal's files only, never control.db)",
  ]);
});

test("the gate script reads a fake metadata document", () => {
  const root = fixtureRoot({});
  const meta = join(root, "meta.json");
  writeFileSync(meta, JSON.stringify(graph(MEMBERS, { fin: [["fin-media"]] })));
  const r = runGate("./check-crate-deps.mjs", ["--root", root, "--metadata", meta]);
  assert.equal(r.code, 1);
  assert.match(r.out, /fin reaches fin-media/);
});

test("fin-codecs' platform codec crates are target-gated (6B-1 Task 1)", () => {
  const mac = { target: 'cfg(target_os = "macos")' };
  const win = { target: "cfg(windows)" };
  const gated = {
    "fin-codecs": [
      ["objc2-video-toolbox", null, mac],
      ["objc2-core-media", null, mac],
      ["objc2-core-video", null, mac],
      ["windows", null, win],
    ],
    "fin-workers": [["fin-codecs"], ["fin-fonts", null, { uses_default_features: false }]],
  };
  assert.deepEqual(check(graph(MEMBERS, gated)), []);
  const bare = { ...gated, "fin-codecs": [["objc2-video-toolbox"], ...gated["fin-codecs"].slice(1)] };
  assert.deepEqual(check(graph(MEMBERS, bare)), [
    'CRATE_DEPENDENCY: fin-codecs takes objc2-video-toolbox for every target (only under cfg(target_os = "macos"))',
  ]);
  const wrong = { ...gated, "fin-codecs": [...gated["fin-codecs"].slice(0, 3), ["windows", null, mac]] };
  assert.deepEqual(check(graph(MEMBERS, wrong)), [
    'CRATE_DEPENDENCY: fin-codecs takes windows under cfg(target_os = "macos") (only under cfg(windows))',
  ]);
});

test("fin-plugin-sdk depending on fin-node is one failure (sp8b Task 1)", () => {
  const members = [...MEMBERS, "fin-core", "fin-jobs", "fin-plugin-api", "fin-plugin-sdk", "fin-plugin-test"];
  const allowed = { "fin-plugin-sdk": [["fin-core"], ["fin-jobs"], ["fin-plugin-api"], ["fin-shm"]], "fin-jobs": [["fin-core"]], "fin-shm": [["fin-core"]] };
  assert.deepEqual(check(graph(members, allowed)), []);
  assert.deepEqual(check(graph(members, { ...allowed, "fin-plugin-sdk": [...allowed["fin-plugin-sdk"], ["fin-node"]] })), [
    "CRATE_DEPENDENCY: fin-plugin-sdk reaches fin-node (a plugin built on the SDK carries nothing of the server or the media engine)",
  ]);
});

test("fin and fin-node link neither the plugin SDK nor the harness; the SDK links no wgpu", () => {
  const members = [...MEMBERS, "fin-core", "fin-plugin-sdk", "fin-plugin-test"];
  const out = check(graph(members, { fin: [["fin-plugin-test"]], "fin-node": [["fin-plugin-sdk"]], "fin-plugin-sdk": [["wgpu"]] }));
  assert.deepEqual(out.sort(), [
    "CRATE_DEPENDENCY: fin reaches fin-plugin-test (fin links neither the plugin SDK nor its harness)",
    "CRATE_DEPENDENCY: fin-node reaches fin-plugin-sdk (fin-node links neither the plugin SDK nor its harness)",
    "CRATE_DEPENDENCY: fin-node reaches wgpu (fin-node never links codecs, the compositor or wgpu)",
    "CRATE_DEPENDENCY: fin-plugin-sdk reaches wgpu (a plugin built on the SDK carries no GPU stack)",
  ]);
});

test("fin_node_linking_fin_audio_fails: only fin-workers and fin-wasm link fin-audio (6C Task 1)", () => {
  const members = [...MEMBERS, "fin-audio"];
  assert.deepEqual(check(graph(members, { "fin-workers": [["fin-audio"]], "fin-audio": [["fin-media"]] })), []);
  assert.deepEqual(check(graph(members, { "fin-node": [["fin-audio"]] })), [
    "CRATE_DEPENDENCY: fin-node reaches fin-audio (only fin-workers and fin-wasm may link it)",
  ]);
});

test("fin_codecs_linking_fin_audio_fails: decoded audio crosses fin-codecs at its native rate", () => {
  const members = [...MEMBERS, "fin-audio"];
  const out = check(graph(members, { "fin-codecs": [["fin-audio"]], "fin-workers": [["fin-codecs"]] }));
  assert.deepEqual(out, ["CRATE_DEPENDENCY: fin-codecs reaches fin-audio (only fin-workers and fin-wasm may link it)"]);
});

test("fin-audio links no Finisher crate but fin-core and fin-media", () => {
  const members = [...MEMBERS, "fin-audio", "fin-core"];
  assert.deepEqual(check(graph(members, { "fin-audio": [["fin-core"], ["fin-media"], ["libm"]] })), []);
  assert.deepEqual(check(graph(members, { "fin-audio": [["fin-container"]] })), [
    "CRATE_DEPENDENCY: fin-audio reaches fin-container (the audio crate is pure: it links fin-core and fin-media only)",
  ]);
});

test("the audio sys crates are linked by fin-codecs and fin-workers only", () => {
  const members = [...MEMBERS, "fin-opus-sys", "fin-aacenc-sys"];
  assert.deepEqual(check(graph(members, { "fin-codecs": [["fin-opus-sys"], ["fin-aacenc-sys", null, { target: 'cfg(target_os = "linux")' }]], "fin-workers": [["fin-codecs"]] })), []);
  assert.deepEqual(check(graph(members, { "fin-media": [["fin-opus-sys"]], "fin-container": [["fin-aacenc-sys", null, { target: 'cfg(target_os = "linux")' }]] })), [
    "CRATE_DEPENDENCY: fin-media reaches fin-opus-sys (only fin-codecs and fin-workers may link it)",
    "CRATE_DEPENDENCY: fin-container reaches fin-aacenc-sys (only fin-codecs and fin-workers may link it)",
  ]);
});

test("the AudioToolbox bindings and vo-aacenc are target-gated (6C Task 1)", () => {
  const mac = { target: 'cfg(target_os = "macos")' };
  const linux = { target: 'cfg(target_os = "linux")' };
  const gated = { "fin-codecs": [["objc2-audio-toolbox", null, mac], ["objc2-core-audio-types", null, mac], ["fin-aacenc-sys", null, linux]], "fin-workers": [["fin-codecs"]] };
  assert.deepEqual(check(graph([...MEMBERS, "fin-aacenc-sys"], gated)), []);
  const bare = { ...gated, "fin-codecs": [["objc2-audio-toolbox"], ["fin-aacenc-sys", null, mac]] };
  assert.deepEqual(check(graph([...MEMBERS, "fin-aacenc-sys"], bare)), [
    'CRATE_DEPENDENCY: fin-codecs takes objc2-audio-toolbox for every target (only under cfg(target_os = "macos"))',
    'CRATE_DEPENDENCY: fin-codecs takes fin-aacenc-sys under cfg(target_os = "macos") (only under cfg(target_os = "linux"))',
  ]);
});

test("rustfft_in_graph_fails: no FFT crate in the shipped graph (spec §8.1: SIMD)", () => {
  const out = check(graph(MEMBERS, { "fin-codecs": [["symphonia-core"]], "symphonia-core": [["rustfft"]] }));
  assert.deepEqual(out, ["CRATE_DEPENDENCY: fin-codecs reaches rustfft (no FFT crate in the shipped graph: symphonia's opt-simd features are off)"]);
  assert.deepEqual(check(graph(MEMBERS, { "fin-codecs": [["rustfft", "dev"]] })), []);
});

test("aac_feature_ungated_fails: symphonia's aac feature only under cfg(target_os = \"linux\") (Decision 9)", () => {
  const linux = { target: 'cfg(target_os = "linux")', features: ["aac", "mp3"] };
  assert.deepEqual(check(graph(MEMBERS, { "fin-codecs": [["symphonia", null, linux]], "fin-workers": [["fin-codecs"]] })), []);
  const bare = { features: ["mp3", "aac"] };
  assert.deepEqual(check(graph(MEMBERS, { "fin-codecs": [["symphonia", null, bare]], "fin-workers": [["fin-codecs"]] })), [
    'CRATE_DEPENDENCY: fin-codecs takes symphonia\'s aac feature for every target (only under cfg(target_os = "linux"))',
  ]);
  const mac = { target: 'cfg(target_os = "macos")', features: ["aac"] };
  assert.deepEqual(check(graph([...MEMBERS, "fin-probe"], { "fin-probe": [["symphonia", null, mac]] })), [
    'CRATE_DEPENDENCY: fin-probe takes symphonia\'s aac feature under cfg(target_os = "macos") (only under cfg(target_os = "linux"))',
  ]);
});

test("the aac feature cannot hide behind an umbrella feature or a direct codec dependency", () => {
  const out = (decl, name = "symphonia") => check(graph(MEMBERS, { "fin-codecs": [[name, null, decl]] }));
  assert.equal(out({ features: ["all-codecs"] }).length, 1);
  assert.equal(out({ features: ["all"] }).length, 1);
  assert.equal(out({}, "symphonia-codec-aac").length, 1);
  assert.deepEqual(out({ target: 'cfg(target_os = "linux")' }, "symphonia-codec-aac"), []);
});

test("forwarded features: the resolved graph of a non-Linux target holds no Linux-only AAC code", () => {
  // `fin-workers` forwards `symphonia/aac` through its own feature: only the resolve node shows it.
  const doc = graph(MEMBERS, { "fin-workers": [["symphonia"]], symphonia: [["symphonia-codec-aac"]] });
  assert.deepEqual(check(doc), []);
  assert.deepEqual(checkTarget(doc, "aarch64-apple-darwin"), [
    "CRATE_DEPENDENCY: fin-workers reaches symphonia-codec-aac on aarch64-apple-darwin (Finisher's own AAC code is Linux-only)",
  ]);
  const sys = graph([...MEMBERS, "fin-aacenc-sys"], { "fin-codecs": [["fin-aacenc-sys"]] });
  assert.deepEqual(checkTarget(sys, "x86_64-pc-windows-msvc"), [
    "CRATE_DEPENDENCY: fin-codecs reaches fin-aacenc-sys on x86_64-pc-windows-msvc (Finisher's own AAC code is Linux-only)",
  ]);
  assert.deepEqual(checkTarget(graph(MEMBERS, { "fin-workers": [["fin-codecs"]] }), "aarch64-apple-darwin"), []);
});

test("the audio platform crates are target-gated in every member, not only fin-codecs", () => {
  const members = [...MEMBERS, "fin-aacenc-sys"];
  assert.deepEqual(check(graph(members, { "fin-workers": [["fin-aacenc-sys"]], "fin-codecs": [["fin-aacenc-sys", null, { target: 'cfg(target_os = "linux")' }]] })), [
    'CRATE_DEPENDENCY: fin-workers takes fin-aacenc-sys for every target (only under cfg(target_os = "linux"))',
  ]);
  assert.deepEqual(check(graph(MEMBERS, { "fin-media": [["objc2-audio-toolbox"]] })), [
    'CRATE_DEPENDENCY: fin-media takes objc2-audio-toolbox for every target (only under cfg(target_os = "macos"))',
  ]);
});

test("libvpx_only_on_linux: fin-vpx-sys is linked only by fin-codecs, only under the Linux cfg, and in no other target's graph (6B-2 Task 9)", () => {
  const linux = { target: 'cfg(target_os = "linux")' };
  const members = [...MEMBERS, "fin-vpx-sys"];
  assert.deepEqual(check(graph(members, { "fin-codecs": [["fin-vpx-sys", null, linux]], "fin-workers": [["fin-codecs"]] })), []);
  assert.deepEqual(check(graph(members, { "fin-codecs": [["fin-vpx-sys"]], "fin-workers": [["fin-codecs"]] })), [
    'CRATE_DEPENDENCY: fin-codecs takes fin-vpx-sys for every target (only under cfg(target_os = "linux"))',
  ]);
  assert.deepEqual(check(graph(members, { "fin-media": [["fin-vpx-sys", null, linux]] })), [
    "CRATE_DEPENDENCY: fin-media reaches fin-vpx-sys (only fin-codecs and fin-workers may link it)",
  ]);
  assert.deepEqual(checkTarget(graph(members, { "fin-codecs": [["fin-vpx-sys"]] }), "x86_64-pc-windows-msvc"), [
    "CRATE_DEPENDENCY: fin-codecs reaches fin-vpx-sys on x86_64-pc-windows-msvc (libvpx is built for Linux only)",
  ]);
});

test("aac_only_on_linux: the real workspace's macOS and Windows builds hold no AAC code of ours, nor libvpx (6C Task 14, 6B-2 Task 9)", () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  for (const t of ["aarch64-apple-darwin", "x86_64-pc-windows-msvc"]) assert.deepEqual(treeTarget(root, t), [], t);
  // Not vacuous: the Linux build has both, through fin-codecs and fin-workers.
  const linux = treeTarget(root, "x86_64-unknown-linux-gnu");
  for (const bad of ["symphonia-codec-aac", "fin-aacenc-sys", "fin-vpx-sys"])
    for (const who of ["fin-codecs", "fin-workers"]) assert.ok(linux.some((l) => l.startsWith(`CRATE_DEPENDENCY: ${who} reaches ${bad} `)), `${who} ${bad}: ${linux}`);
  // cargo metadata unifies features across targets, so the metadata check would see a false
  // breach for the Linux-gated feature: why the real run uses cargo tree.
  assert.ok(checkTarget(metadata(root, "aarch64-apple-darwin"), "aarch64-apple-darwin").length > 0);
});

test("treeTarget reads cargo tree's dependents, the package itself not counted", () => {
  const run = (_, args) => ({ status: 0, stdout: args.includes("fin-aacenc-sys") ? "fin-aacenc-sys v0.0.0 (/w)\n" : args.includes("fin-vpx-sys") ? "fin-vpx-sys v0.0.0 (/w)\n" : "symphonia-codec-aac v0.6.1\nsymphonia v0.6.1\nfin-codecs v0.0.0 (/w)\nfin-codecs v0.0.0 (/w) (*)\n" });
  assert.deepEqual(treeTarget("/w", "aarch64-apple-darwin", run), [
    "CRATE_DEPENDENCY: symphonia reaches symphonia-codec-aac on aarch64-apple-darwin (Finisher's own AAC code is Linux-only)",
    "CRATE_DEPENDENCY: fin-codecs reaches symphonia-codec-aac on aarch64-apple-darwin (Finisher's own AAC code is Linux-only)",
  ]);
  assert.throws(() => treeTarget("/w", "x", () => ({ status: 101, stderr: "boom" })), /boom/);
});

test("fin_node_may_not_link_fin_captions: only fin-workers and fin-wasm link it (6D Task 1)", () => {
  const members = [...MEMBERS, "fin-captions", "fin-core", "fin-text", "fin-wasm"];
  assert.deepEqual(check(graph(members, { "fin-workers": [["fin-captions"]], "fin-wasm": [["fin-captions"]], "fin-captions": [["fin-core"], ["fin-text"], ["libm"]] })), []);
  const out = check(graph(members, { "fin-node": [["fin-captions"]], "fin-captions": [["fin-core"]] }));
  assert.deepEqual(out, [
    "CRATE_DEPENDENCY: fin-node reaches fin-captions (fin-node never links codecs, the compositor or wgpu)",
  ]);
});

test("fin-captions links no Finisher crate but fin-core and fin-text", () => {
  const members = [...MEMBERS, "fin-captions", "fin-core", "fin-text"];
  assert.deepEqual(check(graph(members, { "fin-captions": [["fin-media"]] })), [
    "CRATE_DEPENDENCY: fin-captions reaches fin-media (the caption raster is pure: it links fin-core and fin-text only)",
  ]);
});

test("fin-graphics is linked by fin-workers and fin-wasm only; fin-thorvg-sys only by fin-graphics", () => {
  const members = [...MEMBERS, "fin-graphics", "fin-thorvg-sys", "fin-wasm"];
  assert.deepEqual(check(graph(members, { "fin-workers": [["fin-graphics"]], "fin-wasm": [["fin-graphics", null, { uses_default_features: false }]], "fin-graphics": [["fin-thorvg-sys"]] })), []);
  assert.deepEqual(check(graph(members, { "fin-compositor": [["fin-graphics"]] })), [
    "CRATE_DEPENDENCY: fin-compositor reaches fin-graphics (only fin-workers and fin-wasm may link it)",
  ]);
  assert.deepEqual(check(graph(members, { "fin-compositor": [["fin-thorvg-sys"]] })), [
    "CRATE_DEPENDENCY: fin-compositor reaches fin-thorvg-sys (only fin-graphics and fin-workers and fin-wasm may link it)",
  ]);
});

test("fin_node_parses_no_svg: neither fin-node nor fin-probe links an XML, CSS or SVG crate; the pre-pass and usvg run only in media.svgCheck's worker (6D Task 14)", () => {
  const members = [...MEMBERS, "fin-probe"];
  const svg = ["usvg", "resvg", "tiny-skia", "roxmltree", "simplecss"];
  assert.deepEqual(check(graph(members, { "fin-node": [["fin-probe"]], "fin-probe": [["zip"]] })), []);
  const whyProbe = "fin-probe only sniffs an SVG: the pre-pass and usvg run in media.svgCheck's worker";
  const whyNode = "fin-node parses no SVG: the pre-pass and usvg run in media.svgCheck's worker";
  assert.deepEqual(
    check(graph(members, { "fin-node": [["fin-probe"]], "fin-probe": svg.map((c) => [c]) })),
    [...svg.map((c) => `CRATE_DEPENDENCY: fin-node reaches ${c} (${whyNode})`), ...svg.map((c) => `CRATE_DEPENDENCY: fin-probe reaches ${c} (${whyProbe})`)],
  );
  // Directly too, not only through fin-probe.
  assert.deepEqual(check(graph(members, { "fin-node": [["simplecss"]] })), [`CRATE_DEPENDENCY: fin-node reaches simplecss (${whyNode})`]);
});

const WASM_MEMBERS = [...MEMBERS, "fin-wasm", "fin-core", "fin-text", "fin-graphics", "fin-audio", "fin-captions", "fin-thorvg-sys", "fin-store"];
const WASM_OK = ["fin-core", "fin-text", "fin-media", "fin-container", "fin-compositor", "fin-audio", "fin-captions", "fin-graphics"];
const whyWasm = "fin-wasm runs in the browser: it links fin-core, fin-text, fin-media, fin-container, fin-compositor, fin-audio, fin-captions and fin-graphics (image, svg, lottie-plan) only (6F)";
/** fin-wasm's fin-graphics dependency as the crate declares it: no default features, image and svg. */
const GRAPHICS = ["fin-graphics", null, { uses_default_features: false, features: ["image", "svg"] }];
const wasmDeps = (graphics = GRAPHICS) => ({ "fin-wasm": WASM_OK.map((c) => (c === "fin-graphics" ? graphics : [c])) });
const lottieOwn = "CRATE_DEPENDENCY: fin-wasm enables fin-graphics' lottie feature";

test("fin-wasm may link the browser-safe crates and graphics' image and svg features", () => {
  assert.deepEqual(check(graph(WASM_MEMBERS, wasmDeps())), []);
  assert.deepEqual(check(graph(WASM_MEMBERS, wasmDeps(["fin-graphics", null, { uses_default_features: false, features: ["svg"] }]))), []);
  const main = ["dep:fin-compositor", "dep:fin-graphics", "dep:wasm-bindgen"];
  assert.deepEqual(check(graph(WASM_MEMBERS, wasmDeps(), [], { "fin-wasm": { default: ["main"], main, worklet: [], parity: ["main", "fin-compositor/reference"] } })), []);
});

test("fin_wasm_may_not_link_codecs: neither directly nor through another crate (6F Task 1)", () => {
  // The ONLY rule names it first; the pair is reported once.
  assert.deepEqual(check(graph(WASM_MEMBERS, { "fin-wasm": [["fin-codecs"]] })), ["CRATE_DEPENDENCY: fin-wasm reaches fin-codecs (only fin-workers may link it)"]);
  const out = check(graph(WASM_MEMBERS, { "fin-wasm": [["fin-container"]], "fin-container": [["fin-codecs"]] }));
  assert.ok(out.some((l) => l.startsWith("CRATE_DEPENDENCY: fin-wasm reaches fin-codecs")), out.join("\n"));
});

test("fin_wasm_may_not_link_lottie: not fin-thorvg-sys, not fin-graphics' lottie feature (6F Task 1)", () => {
  const out = check(graph(WASM_MEMBERS, { "fin-wasm": [["fin-thorvg-sys"]] }));
  assert.ok(out.includes(`CRATE_DEPENDENCY: fin-wasm reaches fin-thorvg-sys (${whyWasm})`), out.join("\n"));
  assert.deepEqual(check(graph(WASM_MEMBERS, { "fin-wasm": [["fin-graphics", null, { uses_default_features: false, features: ["image", "lottie"] }]] })), [
    "CRATE_DEPENDENCY: fin-wasm takes fin-graphics with its lottie feature (thorvg is C++ and native only: the browser's Lottie is dotlottie-web)",
  ]);
});

test("fin_wasm_may_take_lottie_plan: Lottie's pure part, never thorvg (6F Task 17)", () => {
  assert.deepEqual(check(graph(WASM_MEMBERS, { "fin-wasm": [["fin-graphics", null, { uses_default_features: false, features: ["image", "svg", "lottie-plan"] }]] })), []);
  const both = check(graph(WASM_MEMBERS, { "fin-wasm": [["fin-graphics", null, { uses_default_features: false, features: ["lottie-plan", "lottie"] }]] }));
  assert.deepEqual(both, ["CRATE_DEPENDENCY: fin-wasm takes fin-graphics with its lottie feature (thorvg is C++ and native only: the browser's Lottie is dotlottie-web)"]);
  // Resolved: `lottie-plan` is no `lottie`, but thorvg reached through it would still be a breach.
  const plan = (_, args) => (args.includes("fin-thorvg-sys") ? { status: 0, stdout: "" } : { status: 0, stdout: 'fin-graphics v0.0.0\nfin-graphics feature "lottie-plan"\n' });
  assert.deepEqual(treeWasm("/w", plan, ["wasm32-unknown-unknown"]), []);
  const leaked = (_, args) =>
    args.includes("fin-thorvg-sys") ? { status: 0, stdout: "fin-thorvg-sys v0.0.0\nfin-graphics v0.0.0 (/w)\nfin-wasm v0.0.0 (/w)\n" } : { status: 0, stdout: 'fin-graphics feature "lottie-plan"\n' };
  assert.equal(treeWasm("/w", leaked, ["wasm32-unknown-unknown"]).length > 0, true);
});

test("fin_wasm_may_not_enable_lottie_through_its_own_feature_table: `fin-graphics/lottie` and `fin-graphics?/lottie` (review of Task 1)", () => {
  for (const spec of ["fin-graphics/lottie", "fin-graphics?/lottie"]) {
    const features = { "fin-wasm": { main: ["dep:fin-graphics", spec], parity: ["main", spec] } };
    const out = check(graph(WASM_MEMBERS, wasmDeps(), [], features));
    assert.ok(out.includes(`${lottieOwn} through its feature table (${spec} in main)`), `${spec}: ${out.join("\n")}`);
    assert.ok(out.includes(`${lottieOwn} through its feature table (${spec} in parity)`), `${spec}: ${out.join("\n")}`);
  }
  // Features that merely mention fin-graphics are fine.
  assert.deepEqual(check(graph(WASM_MEMBERS, wasmDeps(), [], { "fin-wasm": { main: ["dep:fin-graphics", "fin-graphics/svg", "fin-graphics?/image"] } })), []);
});

test("fin_wasm_may_not_take_fin_graphics_with_default_features (review of Task 1)", () => {
  const out = check(graph(WASM_MEMBERS, wasmDeps(["fin-graphics", null, { features: ["image", "svg"] }])));
  assert.deepEqual(out, ["CRATE_DEPENDENCY: fin-wasm takes fin-graphics with its default features (use default-features = false: the features are listed, never inherited)"]);
});

test("fin_wasm_may_not_link_store_or_shm: nor fin-node nor fin-fonts' fetcher (6F Task 1)", () => {
  const members = [...WASM_MEMBERS, "fin-fonts"];
  // Only the fin-wasm rule forbids these: the message is the rule's own, not another rule's.
  for (const c of ["fin-store", "fin-shm", "fin-node", "fin-fonts"]) {
    const out = check(graph(members, { "fin-wasm": [[c]] }));
    assert.ok(out.includes(`CRATE_DEPENDENCY: fin-wasm reaches ${c} (${whyWasm})`), `${c}: ${out.join("\n")}`);
  }
});

test("fin-wasm's dev-dependencies are free", () => {
  assert.deepEqual(check(graph(WASM_MEMBERS, { "fin-wasm": [["fin-core"], ["fin-codecs", "dev"]] })), []);
});

test("treeWasm: fin-wasm's own feature resolution, per target, shows no fin-graphics lottie and no thorvg", () => {
  const ran = [];
  const clean = (_, args) => {
    ran.push(args);
    if (args.includes("fin-thorvg-sys")) return { status: 101, stdout: "", stderr: "error: package ID specification `fin-thorvg-sys` did not match any packages" };
    return { status: 0, stdout: 'fin-graphics v0.0.0 (/w)\nfin-graphics feature "default"\nfin-graphics feature "image"\nfin-wasm v0.0.0 (/w)\n' };
  };
  assert.deepEqual(treeWasm("/w", clean), []);
  // Two targets (the browser's and the host), two queries each, fin-wasm alone with its own all-features.
  assert.equal(ran.length, 4);
  assert.deepEqual(ran.map((a) => a.includes("--target") ? a[a.indexOf("--target") + 1] : "host"), ["wasm32-unknown-unknown", "wasm32-unknown-unknown", "host", "host"]);
  for (const a of ran) {
    assert.ok(a.includes("-p") && a[a.indexOf("-p") + 1] === "fin-wasm" && a.includes("--all-features") && !a.includes("--workspace"), a.join(" "));
  }
  const lottie = (_, args) =>
    args.includes("fin-thorvg-sys") ? { status: 0, stdout: "fin-thorvg-sys v0.0.0\nfin-graphics v0.0.0 (/w)\nfin-wasm v0.0.0 (/w)\n" } : { status: 0, stdout: 'fin-graphics v0.0.0\nfin-graphics feature "lottie"\n' };
  const out = treeWasm("/w", lottie, ["wasm32-unknown-unknown"]);
  assert.deepEqual(out, [
    `${lottieOwn} on wasm32-unknown-unknown (a fin-graphics feature "lottie" in fin-wasm's own feature resolution)`,
    "CRATE_DEPENDENCY: fin-graphics reaches fin-thorvg-sys on wasm32-unknown-unknown (fin-wasm's own feature resolution links no thorvg)",
    "CRATE_DEPENDENCY: fin-wasm reaches fin-thorvg-sys on wasm32-unknown-unknown (fin-wasm's own feature resolution links no thorvg)",
  ]);
  assert.throws(() => treeWasm("/w", () => ({ status: 101, stderr: "boom" })), /boom/);
});

test("the real fin-wasm resolves no fin-graphics lottie and no thorvg for the browser or the host (6F Decision 21)", () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  assert.deepEqual(treeWasm(root), []);
});

test("fin-speech links fin-core only of the workspace (libm and serde are external)", () => {
  const members = [...MEMBERS, "fin-speech", "fin-core"];
  assert.deepEqual(check(graph(members, { "fin-speech": [["fin-core"], ["libm"], ["serde"]] })), []);
  assert.deepEqual(check(graph(members, { "fin-speech": [["fin-media"]] })), [
    "CRATE_DEPENDENCY: fin-speech reaches fin-media (the speech crate is pure: it links fin-core, libm and serde only)",
  ]);
});

test("fin-speech declares no external crate but libm and serde (no FFT crate, Decision 6)", () => {
  const members = [...MEMBERS, "fin-speech", "fin-core"];
  assert.deepEqual(check(graph(members, { "fin-speech": [["fin-core"], ["libm"], ["serde"], ["blake3", "dev"], ["serde_json", "dev"]] })), []);
  assert.deepEqual(check(graph(members, { "fin-speech": [["fin-core"], ["realfft"]] })), [
    "CRATE_DEPENDENCY: fin-speech takes realfft (the speech crate is pure: it links fin-core, libm and serde only)",
  ]);
});

test("ort_only_in_analyze_and_sdk_onnx: only fin-analyze and the SDK's optional `onnx` take ort, never with downloaded binaries (8C Task 1)", () => {
  const members = [...MEMBERS, "fin-core", "fin-plugin-sdk", "fin-analyze", "fin-speech"];
  const ortDecl = { optional: true, uses_default_features: false, features: ["std", "load-dynamic", "api-31"] };
  const sdkFeatures = { onnx: ["dep:ort"] };
  const doc = (deps, { features = sdkFeatures, nodeFeatures } = {}) => {
    const g = graph(members, deps);
    const sdk = g.packages.find((p) => p.name === "fin-plugin-sdk");
    sdk.features = features;
    if (nodeFeatures) g.resolve.nodes.find((n) => n.id.includes("#ort-sys@")).features = nodeFeatures;
    for (const n of g.resolve.nodes) if (n.id.includes("#fin-plugin-sdk@")) n.features = ["onnx"];
    return g;
  };
  const allowed = {
    "fin-analyze": [["fin-plugin-sdk"], ["fin-speech"], ["ort", null, { uses_default_features: false, features: ["load-dynamic"] }]],
    "fin-plugin-sdk": [["fin-core"], ["ort", null, ortDecl]],
    ort: [["ort-sys"]],
  };
  assert.deepEqual(check(doc(allowed)), []);
  // fin-speech is pure: it may not link ort, nor may fin-node or fin.
  for (const who of ["fin-speech", "fin-node", "fin"]) {
    const out = check(doc({ ...allowed, [who]: [["ort"]] }));
    assert.ok(out.some((v) => v.startsWith(`CRATE_DEPENDENCY: ${who} reaches ort (only fin-analyze and fin-plugin-sdk may link it)`)), out.join("\n"));
  }
  // The SDK takes ort only as an optional dependency behind `onnx`.
  assert.match(check(doc({ ...allowed, "fin-plugin-sdk": [["fin-core"], ["ort", null, { ...ortDecl, optional: false }]] })).join("\n"), /fin-plugin-sdk takes ort .*optional/);
  assert.match(check(doc(allowed, { features: { onnx: [], default: ["dep:ort"] } })).join("\n"), /fin-plugin-sdk takes ort .*onnx/);
  // Default features or a binary-downloading feature are refused wherever ort is declared.
  assert.match(check(doc({ ...allowed, "fin-analyze": [["fin-plugin-sdk"], ["ort", null, { uses_default_features: true, features: [] }]] })).join("\n"), /fin-analyze takes ort with its default features/);
  for (const f of ["download-binaries", "copy-dylibs", "fetch-models", "pkg-config", "tls-native"]) {
    const out = check(doc({ ...allowed, "fin-plugin-sdk": [["fin-core"], ["ort", null, { ...ortDecl, features: ["load-dynamic", f] }]] }));
    assert.match(out.join("\n"), new RegExp(`fin-plugin-sdk takes ort with ${f}`), f);
  }
  // And the resolved graph never enables them on ort-sys, whoever turned them on.
  assert.match(check(doc(allowed, { nodeFeatures: ["disable-linking", "download-binaries"] })).join("\n"), /ort-sys is built with download-binaries/);
});

test("ort_fetch_models_through_a_feature_fails: forbidden ort features count on the resolved ort node and in feature tables (review 8C Task 1)", () => {
  const members = [...MEMBERS, "fin-core", "fin-plugin-sdk", "fin-analyze"];
  const ortDecl = { optional: true, uses_default_features: false, features: ["load-dynamic"] };
  const doc = (onnx, ortFeatures) => {
    const g = graph(members, { "fin-analyze": [["fin-plugin-sdk"]], "fin-plugin-sdk": [["fin-core"], ["ort", null, ortDecl]], ort: [["ort-sys"]] });
    g.packages.find((p) => p.name === "fin-plugin-sdk").features = { onnx };
    for (const n of g.resolve.nodes) {
      if (n.id.includes("#fin-plugin-sdk@")) n.features = ["onnx"];
      if (n.id.includes("#ort@")) n.features = ortFeatures;
    }
    return g;
  };
  assert.deepEqual(check(doc(["dep:ort"], ["load-dynamic", "std"])), []);
  const out = check(doc(["dep:ort", "ort/fetch-models"], ["load-dynamic", "fetch-models"])).join("\n");
  assert.match(out, /fin-plugin-sdk's feature onnx enables ort\/fetch-models/);
  assert.match(out, /ort is built with fetch-models/);
  assert.match(check(doc(["dep:ort", "ort?/download-binaries"], ["load-dynamic"])).join("\n"), /enables ort\?\/download-binaries/);
});

test("cros_codecs_features_refused: the trimmed copy has no features, so no member takes one or default features (6B-2 Task 1, OD10)", () => {
  const members = [...MEMBERS];
  const ok = { uses_default_features: false, features: [] };
  assert.deepEqual(check(graph(members, { "fin-codecs": [["cros-codecs", null, ok]] })), []);
  assert.deepEqual(check(graph(members, { "fin-codecs": [["cros-codecs", null, { ...ok, features: ["vaapi"] }]] })), [
    "CRATE_DEPENDENCY: fin-codecs takes cros-codecs with its vaapi feature (the trimmed copy has no features: the VA-API and stateless backends are deleted)",
  ]);
  assert.deepEqual(check(graph(members, { "fin-codecs": [["cros-codecs", null, { uses_default_features: true }]] })), [
    "CRATE_DEPENDENCY: fin-codecs takes cros-codecs with its default features (set default-features = false; the trimmed copy has no features)",
  ]);
  // A resolved feature (some member's own feature forwarded one) is caught on the node too.
  const doc = graph(members, { "fin-codecs": [["cros-codecs", null, ok]] });
  doc.resolve.nodes.find((n) => n.id.endsWith("#cros-codecs@0.0.0")).features = ["backend"];
  assert.deepEqual(check(doc), ["CRATE_DEPENDENCY: cros-codecs is built with backend (the trimmed copy has no features: some member enables it)"]);
});

test("cros_libva_refused: libva is never linked (6B-2 Global Constraints; VA-API is issue #18)", () => {
  const out = check(graph(MEMBERS, { "fin-codecs": [["cros-libva"]] }));
  assert.deepEqual(out, ["CRATE_DEPENDENCY: fin-codecs reaches cros-libva (libva, gbm and drm are never linked: Linux hardware decode is issue #18)"]);
  // Through another crate, and from every member.
  const via = check(graph([...MEMBERS, "fin-core"], { "fin-workers": [["fin-codecs"]], "fin-codecs": [["cros-libva"]] }));
  assert.ok(via.includes("CRATE_DEPENDENCY: fin-workers reaches cros-libva (libva, gbm and drm are never linked: Linux hardware decode is issue #18)"), via.join("\n"));
});

test("gbm_refused: gbm, gbm-sys and drm are never linked", () => {
  for (const c of ["gbm", "gbm-sys", "drm"]) {
    assert.deepEqual(check(graph(MEMBERS, { "fin-compositor": [[c]] })), [
      `CRATE_DEPENDENCY: fin-compositor reaches ${c} (libva, gbm and drm are never linked: Linux hardware decode is issue #18)`,
    ]);
  }
});

test("fin_eval_links_only_fin_core: the eval harness's dev crate reaches no other member (sp7h Task 1)", () => {
  const members = [...MEMBERS, "fin-core", "fin-eval"];
  assert.deepEqual(check(graph(members, { "fin-eval": [["fin-core"], ["serde_json"]] })), []);
  assert.deepEqual(check(graph(members, { "fin-eval": [["fin-core"], ["fin-node"]] })), [
    "CRATE_DEPENDENCY: fin-eval reaches fin-node (the eval crate is a dev crate: it links fin-core only)",
  ]);
  // Dev-dependencies are free, like everywhere.
  assert.deepEqual(check(graph(members, { "fin-eval": [["fin-core"], ["fin-node", "dev"]] })), []);
});

test("nothing_shipped_depends_on_fin_eval: no member links the dev crate, directly or through another", () => {
  const members = [...MEMBERS, "fin-core", "fin-eval", "fin-probe"];
  const base = { "fin-eval": [["fin-core"]] };
  assert.deepEqual(check(graph(members, base)), []);
  assert.deepEqual(check(graph(members, { ...base, fin: [["fin-eval"]] })), [
    "CRATE_DEPENDENCY: fin reaches fin-eval (only members of the eval harness may link it)",
  ]);
  assert.deepEqual(check(graph(members, { ...base, "fin-node": [["fin-probe"]], "fin-probe": [["fin-eval"]] })), [
    "CRATE_DEPENDENCY: fin-node reaches fin-eval (only members of the eval harness may link it)",
    "CRATE_DEPENDENCY: fin-probe reaches fin-eval (only members of the eval harness may link it)",
  ]);
  assert.deepEqual(check(graph(members, { ...base, "fin-node": [["fin-eval", "dev"]] })), []);
});

test("sdk_onnx_counts_only_where_enabled: a plugin on the SDK reaches ort through it only when it turns `onnx` on (8C Task 11)", () => {
  const members = [...MEMBERS, "fin-core", "fin-plugin-sdk", "fin-analyze", "example-rust-tools"];
  const ortDecl = { optional: true, uses_default_features: false, features: ["load-dynamic"] };
  const base = {
    "fin-plugin-sdk": [["fin-core"], ["ort", null, ortDecl]],
    "fin-analyze": [["fin-plugin-sdk", null, { features: ["onnx"] }]],
    ort: [["ort-sys"]],
  };
  const sdk = { "fin-plugin-sdk": { onnx: ["dep:ort"] } };
  // As `--all-features` resolves it: the SDK's node has `onnx` on.
  const g = (deps, features) => {
    const doc = graph(members, deps, [], features);
    for (const n of doc.resolve.nodes) if (n.id.includes("#fin-plugin-sdk@")) n.features = ["onnx"];
    return doc;
  };
  // `cargo metadata --all-features` leaves the SDK -> ort edge on for every dependent.
  assert.deepEqual(check(g({ ...base, "example-rust-tools": [["fin-plugin-sdk"]] }, sdk)), []);
  for (const decl of [{ features: ["onnx"] }]) {
    const out = check(g({ ...base, "example-rust-tools": [["fin-plugin-sdk", null, decl]] }, sdk));
    assert.deepEqual(out, [
      "CRATE_DEPENDENCY: example-rust-tools reaches ort (only fin-analyze and fin-plugin-sdk may link it)",
      "CRATE_DEPENDENCY: example-rust-tools reaches ort-sys (only fin-analyze and fin-plugin-sdk may link it)",
    ]);
  }
  // Through another crate that enables it (the analyzer's library), it breaches.
  const via = check(g({ ...base, "example-rust-tools": [["fin-analyze"]] }, sdk));
  assert.ok(via.includes("CRATE_DEPENDENCY: example-rust-tools reaches ort (only fin-analyze and fin-plugin-sdk may link it)"), via.join("\n"));
  // Through a feature of its own, or by taking ort directly, it breaches too.
  const own = { ...sdk, "example-rust-tools": { ml: ["fin-plugin-sdk/onnx"] } };
  assert.equal(check(g({ ...base, "example-rust-tools": [["fin-plugin-sdk"]] }, own)).length, 2);
  const direct = check(g({ ...base, "example-rust-tools": [["fin-plugin-sdk"], ["ort", null, { uses_default_features: false, features: ["load-dynamic"] }]] }, sdk));
  assert.ok(direct.includes("CRATE_DEPENDENCY: example-rust-tools reaches ort (only fin-analyze and fin-plugin-sdk may link it)"), direct.join("\n"));
});
