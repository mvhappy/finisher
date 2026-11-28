import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  PREVIEW_TIMES,
  REEL_CLIPS,
  browserArgs,
  browserDecision,
  capTokens,
  chromiumPinProblems,
  compareFrameIds,
  compareScrub,
  comparePictures,
  pictureTolerance,
  pictureDistance,
  lottieDrawProblems,
  distProblems,
  expectedIdProblems,
  moduleGraph,
  placeContain,
  previewNeedles,
  productionEntries,
  readIdAt,
  readPin,
  reelFrame,
  requestProblems,
} from "./preview-lib.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

/** CRC-8 (polynomial 0x07, initial 0) of the id's three big-endian bytes, as `fin_media::frame_id`. */
function crc8(bytes) {
  let crc = 0;
  for (const byte of bytes) {
    crc ^= byte;
    for (let i = 0; i < 8; i++) crc = crc & 0x80 ? ((crc << 1) ^ 0x07) & 0xff : (crc << 1) & 0xff;
  }
  return crc;
}

/**
 * A `width`×`height` RGBA picture holding a 16:9 clip fitted to its width, centred vertically, with
 * the frame-id code of `id` in the clip's top-left corner (blocks of 16 · clipHeight / 540 coded pixels).
 */
function picture(width, height, id) {
  const bits = (BigInt(id) << 8n) | BigInt(crc8([(id >> 16) & 0xff, (id >> 8) & 0xff, id & 0xff]));
  const rgba = Buffer.alloc(width * height * 4, 0);
  for (let i = 0; i < width * height; i++) rgba[i * 4 + 3] = 255;
  const scale = width / 960; // output pixels per virtual (960×540) pixel
  const top = (height - 540 * scale) / 2;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const [u, v] = [x / scale, (y - top) / scale];
      if (v < 0 || v >= 540) continue;
      const [col, row] = [Math.floor(u / 16) - 1, Math.floor(v / 16) - 1];
      let grey = 128;
      if (col >= 0 && col < 8 && row >= 0 && row < 4) grey = (bits >> BigInt(31 - (row * 8 + col))) & 1n ? 235 : 16;
      rgba.fill(grey, (y * width + x) * 4, (y * width + x) * 4 + 3);
    }
  }
  return { width, height, rgba };
}

test("preview_lib_frame_ids_match_look: the code reads the same from the look's picture and the player's canvas", () => {
  for (const [w, h] of [[844, 1500], [1080, 1920], [360, 640]]) {
    for (const id of [0, 1, 22, 299, 12_345]) assert.equal(readIdAt(picture(w, h, id)), id, `id ${id} in ${w}×${h}`);
  }
  // The geometry is the look scenario's `placeFlat` for 1080×1920 (a clip fitted to the width).
  const { place, scale } = placeContain(1080, 1920);
  assert.equal(scale, 1080 / 960);
  assert.deepEqual(place(16, 16), [(1080 / 960) * 16, (1920 - 540 * (1080 / 960)) / 2 + (1080 / 960) * 16]);
});

test("preview_lib_frame_ids_match_look: a picture with no readable code reads as undefined", () => {
  const grey = { width: 360, height: 640, rgba: Buffer.alloc(360 * 640 * 4, 128) };
  assert.equal(readIdAt(grey), undefined);
});

test("preview_lib_frame_ids_match_look: a layer over the code (black, so all-zero bits with a valid CRC) is not frame 0", () => {
  const covered = picture(844, 1500, 22);
  // The whole code area and its quiet zone painted over with black, as an overlay would.
  const { place, scale } = placeContain(844, 1500);
  const [x0, y0] = place(0, 0);
  const [x1, y1] = place(160, 96);
  for (let y = Math.floor(y0); y < y1; y++) for (let x = Math.floor(x0); x < x1; x++) covered.rgba.fill(0, (y * 844 + x) * 4, (y * 844 + x) * 4 + 3);
  assert.equal(scale, 844 / 960);
  assert.equal(readIdAt(covered), undefined);
});

test("preview_lib_frame_ids_match_look: compareFrameIds names every time whose ids differ or cannot be read", () => {
  const times = PREVIEW_TIMES.slice(0, 3);
  assert.deepEqual(compareFrameIds(times, [0, 15, 147], [0, 15, 147]), []);
  assert.deepEqual(compareFrameIds(times, [0, 15, 147], [0, 16, 147]), [`at ${times[1]}: the look shows frame 15, the player frame 16`]);
  assert.deepEqual(compareFrameIds(times, [0, undefined, 147], [0, 15, 147]), [`at ${times[1]}: the look's picture holds no readable frame id (the player shows frame 15)`]);
  assert.deepEqual(compareFrameIds(times, [0, 15, 147], [0, 15, undefined]), [`at ${times[2]}: the player's canvas holds no readable frame id (the look shows frame 147)`]);
  assert.deepEqual(compareFrameIds(times, [0], [0, 15, 147]), ["the look gave 1 ids and the player 3, for 3 times"]);
});

/** A flat or banded `width`×`height` RGBA picture: `band(x, y)` gives its grey. */
function bands(width, height, band) {
  const rgba = Buffer.alloc(width * height * 4, 255);
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) rgba.fill(band(x / width, y / height), (y * width + x) * 4, (y * width + x) * 4 + 3);
  return { width, height, rgba };
}

test("preview_lib_frame_ids_match_look: where a layer covers the code the pictures are compared, at any size", () => {
  const stripes = (u) => (Math.floor(u * 8) % 2 === 0 ? 40 : 200);
  const look = bands(844, 1500, (u) => stripes(u));
  const canvas = bands(360, 640, (u) => stripes(u));
  assert.ok(pictureDistance(look, canvas) < 3, "the same picture at two sizes");
  assert.equal(pictureDistance(look, look), 0);
  const other = bands(360, 640, (u) => 255 - stripes(u));
  assert.ok(pictureDistance(look, other) > 100, "an inverted picture");
  const times = ["49/10", "49/5"];
  assert.deepEqual(comparePictures(times, [look, look], [canvas, canvas], 12), []);
  assert.deepEqual(comparePictures(times, [look, look], [canvas, other], 12), [`at 49/5: the look's still and the player's canvas differ by ${pictureDistance(look, other).toFixed(1)} (at most 12 allowed)`]);
});

test("preview_lib_frame_ids_match_look: a scrub is compared by id where the look's code reads and by picture where it does not", () => {
  const stripes = (u) => (Math.floor(u * 8) % 2 === 0 ? 40 : 200);
  const look = bands(844, 1500, stripes);
  const canvas = bands(360, 640, stripes);
  const wrong = bands(360, 640, (u) => 255 - stripes(u));
  const times = ["0", "49/10", "12"];
  const base = { times, lookIds: [0, undefined, 150], lookPictures: [look, look, look], ids: [0, undefined, 150], pictures: [canvas, canvas, canvas], tolerance: 12, minIds: 2 };
  assert.deepEqual(compareScrub(base), []);
  assert.deepEqual(compareScrub({ ...base, ids: [0, undefined, 151] }), ["at 12: the look shows frame 150, the player frame 151"]);
  assert.equal(compareScrub({ ...base, pictures: [canvas, wrong, canvas] }).length, 1);
  assert.deepEqual(compareScrub({ ...base, minIds: 3 }), ["only 2 of 3 times have a readable frame id in the look's still; at least 3 are needed for the ids to mean anything"]);
});

test("the seven look times: the reel's golden times, with 4.9 s moved to 1.2 s where the overlay is faint", () => {
  assert.equal(PREVIEW_TIMES.length, 7);
  assert.deepEqual(PREVIEW_TIMES, ["0", "1/2", "6/5", "49/5", "12", "20", "299/10"]);
});

test("preview_lib_frame_ids_match_look: the reel's clips put these source frames at the look times", () => {
  // c1 at 0 s from 0; c3 at 10 s from 2 s at speed 3/2; c5 at 16 s from 1 s: 30 fps.
  assert.deepEqual(REEL_CLIPS.map((c) => [c.at, c.dur, c.in, c.speed]), [["0", "10", "0", "1"], ["10", "6", "2", "3/2"], ["16", "14", "1", "1"]]);
  assert.deepEqual(PREVIEW_TIMES.map((t) => reelFrame(t)), [0, 15, 36, 294, 150, 150, 447]);
  // A tie goes to the earlier frame (spec §10.2): 1/60 s is half a frame.
  assert.equal(reelFrame("1/60"), 0);
  assert.equal(reelFrame("1/20"), 1);
});

test("preview_lib_frame_ids_match_look: the look's ids are held to the reel's expected frames, where they read", () => {
  const times = ["0", "6/5", "49/5"];
  assert.deepEqual(expectedIdProblems(times, [0, 36, undefined]), []);
  // The look and the player could agree on a frame both got wrong.
  assert.deepEqual(expectedIdProblems(times, [0, 37, undefined]), ["at 6/5: the look shows frame 37, the reel's clips put frame 36 there"]);
  assert.deepEqual(expectedIdProblems(times, [0, 36, 294]), []);
});

/** A fixture `dist/`: `files` is `{path: text}`. */
function dist(files) {
  const dir = mkdtempSync(join(tmpdir(), "fin-preview-lib-"));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(dir, path)), { recursive: true });
    writeFileSync(join(dir, path), text);
  }
  return dir;
}

const GOOD = {
  "render-worker.js": `import { Frames } from "./decode/frames.js";\nconst WASM_GLUE = "./wasm/fin_wasm.js";\nconst g = await import(new URL(WASM_GLUE, import.meta.url).href);\nawait g.default({ module_or_path: new URL("./wasm/fin_wasm_bg.wasm", import.meta.url) });\n`,
  "decode/frames.js": `export { x } from "../util.js";\n// "./not-a-reference.js" in a comment\n`,
  "util.js": `export const x = 1;\n`,
  // The glue's import object names the wasm module's import namespace as an object key: not a file.
  "wasm/fin_wasm.js": `export default async function init(o) { const imports = {\n    "./fin_wasm_bg.js": o,\n  };\n  return new URL('fin_wasm_bg.wasm', import.meta.url); }\n`,
  "wasm/fin_wasm_bg.wasm": "\0asm",
  "raster-worker.js": `import "./util.js";\n`,
  "audio/worklet.js": `export {};\n`,
  "wasm/fin_wasm_worklet.wasm": "\0asm",
};

test("dist_loads_without_node_modules: the module graph of a worker is its relative imports and its wasm", () => {
  const dir = dist(GOOD);
  try {
    const g = moduleGraph(dir, "render-worker.js");
    assert.deepEqual(g.problems, []);
    assert.deepEqual([...g.files].sort(), ["decode/frames.js", "render-worker.js", "util.js", "wasm/fin_wasm.js", "wasm/fin_wasm_bg.wasm"]);
    // What loading the module fetches by itself: its static imports, transitively; the glue and the wasm come when it initialises.
    assert.deepEqual([...g.loaded].sort(), ["decode/frames.js", "render-worker.js", "util.js"]);
    assert.deepEqual(distProblems(dir), []);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("dist_loads_without_node_modules: the harness rows' parity build is never in dist/ and is not a problem", () => {
  // The parity build (6F Task 21) is test-only: `build-wasm.mjs` refuses to put it under dist/, and
  // the specs serve it beside the page by route. The harness rows that name it are not missing files.
  const parityRefs = `const G = "./parity-wasm/fin_wasm_parity.js";\nconst w = new URL("parity-wasm/fin_wasm_parity_bg.wasm", import.meta.url);\n`;
  const dir = dist({ ...GOOD, "parity-rows.js": parityRefs });
  try {
    assert.deepEqual(distProblems(dir), []);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  // Only a harness page module (a `packages/preview/harness/*.ts` of the checkout) may: a
  // production module naming the parity build is still a missing file.
  const prod = dist({ ...GOOD, "render-worker.js": `${GOOD["render-worker.js"]}${parityRefs}` });
  try {
    assert.deepEqual(distProblems(prod), ['render-worker.js: "./parity-wasm/fin_wasm_parity.js" does not exist in dist/', 'render-worker.js: "parity-wasm/fin_wasm_parity_bg.wasm" does not exist in dist/']);
    assert.ok(moduleGraph(prod, "render-worker.js").problems.some((p) => p.includes("parity-wasm")));
  } finally {
    rmSync(prod, { recursive: true, force: true });
  }
});

test("dist_loads_without_node_modules: a bare specifier, an escape, a node_modules path or a missing file is a problem", () => {
  const dir = dist({
    ...GOOD,
    "bare.js": `import { Effect } from "effect";\nimport fs from "node:fs";\n`,
    "escape.js": `import "../outside.js";\n`,
    "absolute.js": `import "/harness/util.js";\n`,
    "missing.js": `import "./nothing.js";\nconst w = new URL("./gone.wasm", import.meta.url);\n`,
    "modules.js": `const x = "../node_modules/effect/index.js";\n`,
  });
  try {
    const found = distProblems(dir);
    for (const [file, needle] of [
      ["bare.js", /bare\.js: bare specifier "effect"/],
      ["bare.js", /bare\.js: bare specifier "node:fs"/],
      ["escape.js", /escape\.js: "\.\.\/outside\.js" leaves dist\//],
      ["absolute.js", /absolute\.js: absolute specifier "\/harness\/util\.js"/],
      ["missing.js", /missing\.js: "\.\/nothing\.js" does not exist in dist\//],
      ["missing.js", /missing\.js: "\.\/gone\.wasm" does not exist in dist\//],
      ["modules.js", /modules\.js: .*node_modules/],
    ]) assert.ok(found.some((p) => needle.test(p)), `${file}: ${needle} in ${JSON.stringify(found)}`);
    assert.equal(found.some((p) => p.startsWith("render-worker.js")), false, "a clean module is not named");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("dist_loads_without_node_modules: the Lottie worker is a production entry only when dist/ has it", () => {
  const dir = dist(GOOD);
  try {
    assert.deepEqual(productionEntries(dir), { workers: ["render-worker.js", "raster-worker.js"], worklets: ["audio/worklet.js"] });
    writeFileSync(join(dir, "lottie-worker.js"), "export {};\n");
    assert.deepEqual(productionEntries(dir).workers, ["render-worker.js", "raster-worker.js", "lottie-worker.js"]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("dist_loads_without_node_modules: the requests of a page served from dist/ alone", () => {
  const origin = "http://127.0.0.1:4000";
  const ok = (path, status = 200) => ({ url: `${origin}/harness/${path}`, status });
  const wanted = ["render-worker.js", "wasm/fin_wasm_bg.wasm"];
  // The page itself: `/harness/` is `index.html`.
  assert.deepEqual(requestProblems([{ url: `${origin}/harness/`, status: 200 }], origin, ["index.html"]), []);
  assert.deepEqual(requestProblems([ok("index.html"), ok("render-worker.js"), ok("wasm/fin_wasm_bg.wasm"), { url: `${origin}/media/abc/proxy.mp4`, status: 206 }], origin, wanted), []);
  assert.deepEqual(requestProblems([ok("render-worker.js"), ok("wasm/fin_wasm_bg.wasm", 404)], origin, wanted), [`${origin}/harness/wasm/fin_wasm_bg.wasm answered 404`, "wasm/fin_wasm_bg.wasm was never fetched with a 200"]);
  assert.deepEqual(requestProblems([ok("render-worker.js"), ok("wasm/fin_wasm_bg.wasm"), { url: `${origin}/node_modules/effect/index.js`, status: 200 }], origin, wanted), [`${origin}/node_modules/effect/index.js is not under /harness/ (nor a media URL)`]);
  assert.deepEqual(requestProblems([ok("render-worker.js"), { url: "https://cdn.example/x.js", status: 200 }], origin, ["render-worker.js"]), ["https://cdn.example/x.js is another origin"]);
});

test("the browser is required or skipped with a notice, by FIN_REQUIRE_BROWSER", async () => {
  const launches = [];
  const works = async () => launches.push("ok");
  const missing = async () => {
    throw new Error("browserType.launch: Executable doesn't exist at /x/chromium_headless_shell-1254/chrome-headless-shell");
  };
  assert.deepEqual(await browserDecision({}, works), { run: true });
  const skipped = await browserDecision({}, missing);
  assert.equal(skipped.run, false);
  assert.match(skipped.notice, /^SKIP preview: no Chromium \(Executable doesn't exist/);
  assert.match(skipped.notice, /FIN_REQUIRE_BROWSER=1 to fail/);
  await assert.rejects(browserDecision({ FIN_REQUIRE_BROWSER: "1" }, missing), /FIN_REQUIRE_BROWSER=1 but no Chromium launches: .*Executable doesn't exist/);
  assert.deepEqual(await browserDecision({ FIN_REQUIRE_BROWSER: "1" }, works), { run: true });
  assert.equal((await browserDecision({ FIN_REQUIRE_BROWSER: "0" }, missing)).run, false);
});

test("the browser's flags: SwiftShader WebGPU on Linux, none (and WebGPU refused) for the no-WebGPU run", () => {
  // A WebGPU canvas on SwiftShader also needs Vulkan, ANGLE and Vulkan's compositing on SwiftShader (6F Task 9).
  assert.deepEqual(browserArgs({ webgpu: true, platform: "linux", env: {} }), ["--enable-unsafe-webgpu", "--autoplay-policy=no-user-gesture-required", "--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--use-angle=swiftshader", "--use-vulkan=swiftshader"]);
  // macOS and Windows: the headless shell has no WebGPU adapter (Windows) or takes SwiftShader
  // (macOS) unless its GPU is enabled (6F Tasks 24–25: Metal, D3D12 with it).
  assert.deepEqual(browserArgs({ webgpu: true, platform: "darwin", env: {} }), ["--enable-unsafe-webgpu", "--autoplay-policy=no-user-gesture-required", "--enable-gpu"]);
  // Windows: the headless shell ships no dxcompiler.dll, so Dawn's D3D12 device compiles with the OS's FXC (6F Task 25).
  assert.deepEqual(browserArgs({ webgpu: true, platform: "win32", env: {} }), ["--enable-unsafe-webgpu", "--autoplay-policy=no-user-gesture-required", "--enable-gpu", "--disable-dawn-features=use_dxc"]);
  assert.ok(browserArgs({ webgpu: true, platform: "win32", env: { FIN_HARNESS_SWIFTSHADER: "1" } }).includes("--use-webgpu-adapter=swiftshader"));
  assert.ok(browserArgs({ webgpu: true, platform: "darwin", env: { FIN_HARNESS_SWIFTSHADER: "1" } }).includes("--use-webgpu-adapter=swiftshader"));
  assert.deepEqual(browserArgs({ webgpu: false, platform: "linux", env: {} }), ["--disable-unsafe-webgpu", "--autoplay-policy=no-user-gesture-required"]);
});

test("the Chromium pin: the browser the run launched is the revision third_party/preview-tools.json pins", () => {
  const pin = { chromiumRevision: { revision: "1254", browserVersion: "158.0.8127.18" } };
  assert.deepEqual(chromiumPinProblems(pin, "158.0.8127.18"), []);
  assert.deepEqual(chromiumPinProblems(pin, "159.0.1.2"), ["Chromium 159.0.1.2 launched, but third_party/preview-tools.json pins 158.0.8127.18 (revision 1254): install it with `pnpm --filter @finisher/preview exec playwright install chromium-headless-shell`"]);
  assert.deepEqual(chromiumPinProblems({}, "1.2"), ["third_party/preview-tools.json has no chromiumRevision.browserVersion"]);
  const real = readPin(ROOT);
  assert.match(real.chromiumRevision.browserVersion, /^\d+\.\d+\.\d+\.\d+$/);
  assert.match(real.chromiumRevision.revision, /^\d+$/);
});

test("the journal's needles: paths apart from tickets and the capability tokens of media URLs (/media/cap/<token>/<file>)", () => {
  const origin = "http://127.0.0.1:4000";
  const urls = [`${origin}/media/cap/AbCd1234/proxy.mp4`, `${origin}/harness/index.html`, `${origin}/media/cap/Zz99/frame.webp?x=1`, `${origin}/media/cap/AbCd1234/proxy.mp4`];
  const needles = previewNeedles({ dirs: ["/tmp/fin-e2e-1", "/home/me", ""], tickets: ["t-1", "t-2"], urls });
  assert.deepEqual({ paths: [...needles.paths].sort(), tokens: [...needles.tokens].sort() }, { paths: ["/home/me", "/tmp/fin-e2e-1"], tokens: ["AbCd1234", "Zz99", "t-1", "t-2"] });
  // The capability tokens alone: a grep with none of them has nothing to find.
  assert.deepEqual([...capTokens(urls)].sort(), ["AbCd1234", "Zz99"]);
  assert.deepEqual([...capTokens([`${origin}/harness/index.html`])], []);
});

test("dist_loads_without_node_modules: the built dist/ holds none (checked when it is built)", { skip: !existsSync(join(ROOT, "packages/preview/dist/harness.js")) && "packages/preview/dist is not built" }, () => {
  const built = join(ROOT, "packages/preview/dist");
  assert.deepEqual(distProblems(built), []);
});

test("picture_tolerance_is_per_provider", () => {
  // Measured for the server's own frames only (both sides are the server's render).
  assert.equal(pictureTolerance("serverFrames"), 1);
  // Measured for the browser compositor by 6F Task 9 (the same frame 0.32, a frame off 1.72).
  assert.equal(pictureTolerance("compositor"), 1);
  assert.throws(() => pictureTolerance("other"), /provider other/);
});

test("picture_mismatch_names_the_provider", () => {
  const look = bands(844, 1500, () => 40);
  const other = bands(360, 640, () => 200);
  const d = pictureDistance(look, other).toFixed(1);
  assert.deepEqual(comparePictures(["49/5"], [look], [other], 1, "serverFrames"), [`at 49/5: the look's still and the player's canvas (provider serverFrames) differ by ${d} (at most 1 allowed)`]);
});

test("lottie_draw_evidence_for_the_compositor", () => {
  // The compositor with client Lottie on must have taken the reel's Lottie layer past the size gate
  // (drawn, or answered with the look's own verdict for it), and no size refusal may follow.
  assert.deepEqual(lottieDrawProblems({ provider: "compositor", lottie: "client", lottieDraws: { drawn: 12, pastSizeGate: 12, sizeRefusedAfterPass: 0 } }), []);
  assert.deepEqual(lottieDrawProblems({ provider: "compositor", lottie: "client", lottieDraws: { drawn: 0, pastSizeGate: 40, sizeRefusedAfterPass: 0 } }), []);
  assert.match(lottieDrawProblems({ provider: "compositor", lottie: "client", lottieDraws: { drawn: 0, pastSizeGate: 0, sizeRefusedAfterPass: 0 } }).join(), /never got past the size gate/);
  assert.match(lottieDrawProblems({ provider: "compositor", lottie: "client", lottieDraws: { drawn: 3, pastSizeGate: 3, sizeRefusedAfterPass: 2 } }).join(), /2 size refusals after/);
  assert.match(lottieDrawProblems({ provider: "compositor", lottie: "client" }).join(), /no lottieDraws/);
  // Nothing is asked of server frames, or of the compositor with client Lottie off.
  assert.deepEqual(lottieDrawProblems({ provider: "serverFrames", lottie: "server" }), []);
  assert.deepEqual(lottieDrawProblems({ provider: "compositor", lottie: "server" }), []);
});
