// Helpers of the "preview" e2e scenario (6F Task 23, `preview.mjs`): the frame-id rule the browser
// player and `fin look` share, the check that `dist/` stands alone (no `node_modules`, every
// import a relative URL that exists), the verdict on a page's requests, the browser skip rule and
// the journal's needles. Pure, so `preview-lib.test.mjs` runs without a browser.
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { readFrameId } from "./look-lib.mjs";

/**
 * The seven look times: the reel's golden times (`reel.mjs` `FRAME_TIMES`: 0, 0.5 s, 9.8 s inside
 * the dissolve, 12 s, 20 s, 29.9 s) as rationals, which `fin look --at` and the player's `seek` both
 * read; 4.9 s is 1.2 s here. The reel's black PNG covers the clip from 1 s on and is opaque at
 * 4.9 s, so no frame of the clip shows there; at 1.2 s its eased opacity is still about 0.1 and the
 * clip, and its code, show through.
 */
export const PREVIEW_TIMES = ["0", "1/2", "6/5", "49/5", "12", "20", "299/10"];

/**
 * The reel's three video clips on the timeline (seconds; `speed` a rational), as `preview.mjs`
 * inserts them: the shot at 30 fps, so source second `in + (t − at) · speed` is frame 30 times that.
 */
export const REEL_CLIPS = [
  { at: "0", dur: "10", in: "0", speed: "1" },
  { at: "10", dur: "6", in: "2", speed: "3/2" },
  { at: "16", dur: "14", in: "1", speed: "1" },
];

const rational = (text) => {
  const [n, d = "1"] = text.split("/");
  return [BigInt(n), BigInt(d)];
};
const plus = ([a, b], [c, d]) => [a * d + c * b, b * d];
const mul = ([a, b], [c, d]) => [a * c, b * d];

/**
 * The source frame the reel's clips put at timeline time `t` (a rational such as "6/5"): the
 * frame nearest `in + (t − at) · speed`, a tie going to the earlier one (spec §10.2). Worked out
 * from the clips alone, never asked of the code under test. A time past every clip throws.
 */
export function reelFrame(t) {
  const at = rational(t);
  const clip = REEL_CLIPS.find((c) => {
    const start = rational(c.at);
    const end = plus(start, rational(c.dur));
    return at[0] * start[1] >= start[0] * at[1] && at[0] * end[1] < end[0] * at[1];
  });
  if (clip === undefined) throw new Error(`no clip of the reel is at ${t}`);
  const sec = plus(rational(clip.in), mul(plus(at, [-rational(clip.at)[0], rational(clip.at)[1]]), rational(clip.speed)));
  // ceil(30 · sec − 1/2): the nearest integer, a tie rounding down.
  const [n, d] = [30n * sec[0] * 2n - sec[1], 2n * sec[1]];
  return Number(n >= 0n ? (n + d - 1n) / d : -(-n / d));
}

/**
 * Where the look's ids (at `times`) differ from the frames the reel's clips put there; a time with
 * no readable id (the dissolve) is not judged. Look and player agreeing only shows they share
 * a mapping, not that it is the right one.
 */
export function expectedIdProblems(times, lookIds) {
  const out = [];
  times.forEach((t, i) => {
    if (lookIds[i] === undefined) return;
    const want = reelFrame(t);
    if (lookIds[i] !== want) out.push(`at ${t}: the look shows frame ${lookIds[i]}, the reel's clips put frame ${want} there`);
  });
  return out;
}

/**
 * Where a 16:9 clip lands in a `width`×`height` picture when it is fitted to the width and
 * centred vertically (the reel is vertical, its clip contained): `place` maps a point of the
 * coded 960×540 grid `readFrameId` thinks in (the code's blocks scale with the clip's height) to
 * the picture's pixels, and `scale` is how many pixels one such point became. The look's stills
 * (844×1500, or any size `--size` names) and the player's canvas (360×640) are the same rule.
 */
export function placeContain(width, height) {
  const scale = width / 960;
  return { scale, place: (cx, cy) => [scale * cx, (height - 540 * scale) / 2 + scale * cy] };
}

/** Rec. 709 luma (0–255) of the pixels within `radius` of (`cx`, `cy`), averaged; `undefined` when the window leaves the picture. */
function lumaAround({ width, height, rgba }, cx, cy, radius) {
  let sum = 0;
  let n = 0;
  for (let dy = -radius; dy <= radius; dy++) {
    for (let dx = -radius; dx <= radius; dx++) {
      const [x, y] = [Math.floor(cx) + dx, Math.floor(cy) + dy];
      if (x < 0 || y < 0 || x >= width || y >= height) return undefined;
      const i = (y * width + x) * 4;
      sum += 0.2126 * rgba[i] + 0.7152 * rgba[i + 1] + 0.0722 * rgba[i + 2];
      n++;
    }
  }
  return sum / n;
}

/**
 * Whether the code's quiet zone is where it belongs: the code sits in a ring of mid-grey (Y 126)
 * one block wide (`fin_media::frame_id`), which a layer drawn over the corner does not reproduce.
 * An all-black corner reads as frame 0 with a valid CRC, so the zone is what tells a real frame 0
 * from something that covers the code.
 */
function quietZoneHolds(picture, place, scale) {
  const radius = Math.floor((16 * scale) / 4);
  const points = [];
  for (let k = 0; k < 10; k++) points.push([16 * (k + 0.5), 8], [16 * (k + 0.5), 88]); // the rows above and below the grid
  for (let k = 1; k < 5; k++) points.push([8, 16 * (k + 0.5)], [152, 16 * (k + 0.5)]); // the columns left and right of it
  return points.every(([u, v]) => {
    const luma = lumaAround(picture, ...place(u, v), radius);
    return luma !== undefined && Math.abs(luma - 126) <= 40;
  });
}

/** The frame id in the clip's top-left corner of `{width, height, rgba}`, or `undefined` (no code, a CRC that fails, or a corner something covers). */
export function readIdAt(picture) {
  const { place, scale } = placeContain(picture.width, picture.height);
  const id = readFrameId(picture, place, scale);
  return id !== undefined && quietZoneHolds(picture, place, scale) ? id : undefined;
}

/**
 * What differs between the ids `fin look` shows at `times` and the ids the player's canvas shows
 * there (both read from pixels by `readIdAt`): one message per time. An id that cannot be read
 * on either side is a problem too: a pass must mean the two agree on a frame, not that both
 * failed to read one.
 */
export function compareFrameIds(times, look, player) {
  if (look.length !== times.length || player.length !== times.length) return [`the look gave ${look.length} ids and the player ${player.length}, for ${times.length} times`];
  const out = [];
  times.forEach((t, i) => {
    const [l, p] = [look[i], player[i]];
    if (l === undefined) out.push(`at ${t}: the look's picture holds no readable frame id (the player shows frame ${p})`);
    else if (p === undefined) out.push(`at ${t}: the player's canvas holds no readable frame id (the look shows frame ${l})`);
    else if (l !== p) out.push(`at ${t}: the look shows frame ${l}, the player frame ${p}`);
  });
  return out;
}

/** A picture box-averaged to `width`×`height` (RGB; each output pixel the mean of the pixels it covers). */
function shrunk({ width, height, rgba }, w, h) {
  const out = new Float64Array(w * h * 3);
  for (let y = 0; y < h; y++) {
    const [y0, y1] = [Math.floor((y * height) / h), Math.max(Math.floor(((y + 1) * height) / h), Math.floor((y * height) / h) + 1)];
    for (let x = 0; x < w; x++) {
      const [x0, x1] = [Math.floor((x * width) / w), Math.max(Math.floor(((x + 1) * width) / w), Math.floor((x * width) / w) + 1)];
      const sum = [0, 0, 0];
      for (let yy = y0; yy < y1; yy++) for (let xx = x0; xx < x1; xx++) for (let c = 0; c < 3; c++) sum[c] += rgba[(yy * width + xx) * 4 + c];
      for (let c = 0; c < 3; c++) out[(y * w + x) * 3 + c] = sum[c] / ((y1 - y0) * (x1 - x0));
    }
  }
  return out;
}

/** The mean absolute difference (0–255, over RGB) of two pictures of any sizes, each shrunk to 72×128 first. */
export function pictureDistance(a, b) {
  const [x, y] = [shrunk(a, 72, 128), shrunk(b, 72, 128)];
  let sum = 0;
  for (let i = 0; i < x.length; i++) sum += Math.abs(x[i] - y[i]);
  return sum / x.length;
}

/**
 * For the times a layer covers the frame-id code (the reel's opaque PNG at 4.9 s, the dissolve at
 * 9.8 s), where no id can be read: one message per time at which the look's still and the player's
 * canvas differ by more than `tolerance` (see `pictureDistance`).
 */
export function comparePictures(times, looks, players, tolerance, provider) {
  const out = [];
  const whose = provider === undefined ? "" : ` (provider ${provider})`;
  times.forEach((t, i) => {
    const d = pictureDistance(looks[i], players[i]);
    if (d > tolerance) out.push(`at ${t}: the look's still and the player's canvas${whose} differ by ${d.toFixed(1)} (at most ${tolerance} allowed)`);
  });
  return out;
}

/**
 * The most a covered time's pictures may differ (`pictureDistance`) for the provider that drew the
 * player's canvas, measured at the dissolve (9.8 s) against `fin look`'s still:
 * - `serverFrames`: both sides are the server's own render. The same frame is 0.3, a frame off
 *   1.6 (see `preview.mjs`).
 * - `compositor` (6F Task 9; `FIN_PREVIEW_PROVIDER=compositor`, SwiftShader on Linux, planes
 *   ingest): the same frame 0.32, 1 frame off 1.72, 2 frames off 2.74. The bound is 1, the same
 *   as for server frames: it catches a frame off at the 50/50 blend with 3× to spare on the same
 *   frame and 1.7× on a frame off.
 * Any other provider fails here, naming itself.
 */
const PICTURE_TOLERANCE = { serverFrames: 1, compositor: 1 };

/**
 * What the compositor's report must show of its Lottie draws while client Lottie is on (6F Task 9):
 * the reel's Lottie layer taken past the size gate at least once (`lottieDraws.pastSizeGate`: drawn,
 * or answered with the look's own verdict for it), and no size refusal at a side already past the
 * gate (`sizeRefusedAfterPass`). The first draw's `TEMPLATE_UNCHECKED {sizeUnchecked}` is accepted by
 * design only because of these. The reel's template names a family the project does not pin on an
 * offline host, so the look and the client both answer `FONT_UNPINNED` (the layer not drawn) past the
 * gate: `drawn` is reported but not required. Nothing is asked of another provider, or of client
 * Lottie off.
 */
export function lottieDrawProblems(report) {
  if (report.provider !== "compositor" || report.lottie !== "client") return [];
  const d = report.lottieDraws;
  if (d === undefined) return ["the compositor's report has no lottieDraws"];
  const out = [];
  if (!(d.pastSizeGate > 0)) out.push("the reel's Lottie layer never got past the size gate in the compositor");
  if (d.sizeRefusedAfterPass !== 0) out.push(`${d.sizeRefusedAfterPass} size refusals after the Lottie layer was drawn at that side`);
  return out;
}
export function pictureTolerance(provider) {
  const t = PICTURE_TOLERANCE[provider];
  if (t === undefined) throw new Error(`no measured picture tolerance for provider ${provider}: measure the dissolve's distance from fin look for it (6F Task 9) and add it to PICTURE_TOLERANCE in scripts/e2e/preview-lib.mjs`);
  return t;
}

/**
 * The whole comparison of a scrub with the look's stills: ids where the look's code reads
 * (`compareFrameIds`), pictures where it does not (`comparePictures`), and at least `minIds` times
 * of the first kind, so that passing means frames agreed and not only that pictures looked alike.
 * `ids` and `pictures` are the player's canvas at each of `times`.
 */
export function compareScrub({ times, lookIds, lookPictures, ids, pictures, tolerance, minIds, provider }) {
  const readable = times.map((_, i) => i).filter((i) => lookIds[i] !== undefined);
  const covered = times.map((_, i) => i).filter((i) => lookIds[i] === undefined);
  const pick = (list, at) => at.map((i) => list[i]);
  const out = compareFrameIds(pick(times, readable), pick(lookIds, readable), pick(ids, readable));
  out.push(...comparePictures(pick(times, covered), pick(lookPictures, covered), pick(pictures, covered), tolerance, provider));
  if (readable.length < minIds) out.push(`only ${readable.length} of ${times.length} times have a readable frame id in the look's still; at least ${minIds} are needed for the ids to mean anything`);
  return out;
}

/**
 * Whether the scenario runs: `launch` starts and stops a Chromium. Without one the scenario is
 * skipped with a notice, unless `FIN_REQUIRE_BROWSER=1`, which fails.
 */
export async function browserDecision(env, launch) {
  try {
    await launch();
    return { run: true };
  } catch (e) {
    const why = String(e instanceof Error ? e.message : e).split("\n")[0].replace(/^browserType\.launch:\s*/, "");
    if (env.FIN_REQUIRE_BROWSER === "1") throw new Error(`FIN_REQUIRE_BROWSER=1 but no Chromium launches: ${why}`);
    return { run: false, notice: `SKIP preview: no Chromium (${why}; \`pnpm --filter @finisher/preview exec playwright install chromium-headless-shell\`, or set FIN_REQUIRE_BROWSER=1 to fail)` };
  }
}

/** `third_party/preview-tools.json`, the record of the preview tooling's pins (6F Task 2). */
export const readPin = (root) => JSON.parse(readFileSync(join(root, "third_party", "preview-tools.json"), "utf8"));

/** Why the Chromium that launched (`browser.version()`) is not the revision the pin file names; empty when it is. */
export function chromiumPinProblems(pin, version) {
  const want = pin.chromiumRevision?.browserVersion;
  if (typeof want !== "string") return ["third_party/preview-tools.json has no chromiumRevision.browserVersion"];
  if (version === want) return [];
  return [`Chromium ${version} launched, but third_party/preview-tools.json pins ${want} (revision ${pin.chromiumRevision.revision}): install it with \`pnpm --filter @finisher/preview exec playwright install chromium-headless-shell\``];
}

/**
 * Chromium's flags for the harness's page: WebGPU through SwiftShader on a box with no GPU (6F
 * Task 2's findings; `harness/fixtures.ts` `gpuArgs` is the same list), or, for the no-WebGPU run,
 * `--disable-unsafe-webgpu` and nothing that turns it on.
 */
export function browserArgs({ webgpu, platform = process.platform, env = process.env }) {
  const autoplay = "--autoplay-policy=no-user-gesture-required";
  if (!webgpu) return ["--disable-unsafe-webgpu", autoplay];
  const args = ["--enable-unsafe-webgpu", autoplay];
  // A WebGPU canvas there also needs Vulkan and ANGLE on SwiftShader (else `getCurrentTexture()`
  // throws), and Vulkan's compositing on SwiftShader (else the page never shows the canvas: a
  // screenshot or `drawImage` of it reads nothing). 6F Task 9; the harness's `gpuArgs` too.
  if (platform === "linux" || env.FIN_HARNESS_SWIFTSHADER === "1") args.push("--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--use-angle=swiftshader", "--use-vulkan=swiftshader");
  // macOS and Windows: the headless shell keeps its GPU off unless it is enabled (WebGPU falls
  // back to SwiftShader on macOS and has no adapter on Windows); with `--enable-gpu` the adapter is
  // the machine's own (Metal, 6F Task 24; D3D12, Task 25).
  else if (platform === "darwin") args.push("--enable-gpu");
  // Windows: the headless shell ships no dxcompiler.dll (Chrome and Electron do), so Dawn's D3D12
  // device fails to open (`DynamicLib.Open: dxcompiler.dll`) unless it compiles with the OS's FXC
  // (`D3DCompiler_47.dll`). Task 25.
  else if (platform === "win32") args.push("--enable-gpu", "--disable-dawn-features=use_dxc");
  return args;
}

// ---- dist/ stands alone (Decision 30) ----

/** Strips the comments of `text` (a string literal keeps its `//`). */
const withoutComments = (text) => text.replace(/("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\.|[^`\\])*`)|\/\*[\s\S]*?\*\/|\/\/[^\n]*/g, (m, str) => str ?? "");

/**
 * What a compiled module refers to: `{kind, spec}` for its imports (static and dynamic with a
 * literal), its `new URL("…", import.meta.url)`s and every other string that is a relative path to a
 * script, `.wasm` or `.json` (a module that names its glue in a constant, as `mount.ts` does).
 */
function refsOf(text) {
  const src = withoutComments(text);
  const out = new Map();
  const add = (kind, spec) => out.has(`${kind}:${spec}`) || out.set(`${kind}:${spec}`, { kind, spec });
  for (const m of src.matchAll(/\b(?:import|export)\b[^"'`;]*?\bfrom\s*["']([^"']+)["']/g)) add("import", m[1]);
  for (const m of src.matchAll(/\bimport\s*["']([^"']+)["']/g)) add("import", m[1]);
  for (const m of src.matchAll(/\bimport\(\s*["']([^"']+)["']\s*\)/g)) add("dynamic", m[1]);
  for (const m of src.matchAll(/new\s+URL\(\s*["']([^"']+)["']\s*,\s*import\.meta\.url/g)) add("url", m[1]);
  // Not an object key: wasm-bindgen's glue names the wasm module's import namespace that way (`"./x_bg.js": imports`).
  for (const m of src.matchAll(/["'](\.{1,2}\/[^"'\s]*\.(?:m?js|wasm|json))["'](?!\s*:)/g)) add("literal", m[1]);
  return [...out.values()];
}

const posix = (p) => p.split(sep).join("/");

/** Where the harness rows load the test-only parity build from, relative to the page. */
const PARITY_DIR = "parity-wasm";
/** The harness page modules' sources (`build-preview.mjs` `buildHarness` compiles them to dist/'s root). */
const HARNESS_SRC = fileURLToPath(new URL("../../packages/preview/harness/", import.meta.url));
/** Whether the dist file `rel` is a harness page module (its `.ts` is in `packages/preview/harness/`), not production code. */
const isHarnessModule = (rel) => /\.js$/.test(rel) && existsSync(join(HARNESS_SRC, rel.replace(/\.js$/, ".ts")));

/** Every `.js` and `.mjs` file under `dir`, as paths relative to it. */
function scripts(dir, base = dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const path = join(dir, e.name);
    if (e.isDirectory()) return scripts(path, base);
    return /\.m?js$/.test(e.name) ? [posix(relative(base, path))] : [];
  });
}

/**
 * Checks the references of the dist file `rel`: `{ problems, targets }`, the targets being the
 * files (relative to `dist`) it needs, `eager` when loading the file fetches them (a static import).
 */
function checkFile(dist, rel) {
  const problems = [];
  const targets = [];
  const text = readFileSync(join(dist, rel), "utf8");
  for (const m of withoutComments(text).matchAll(/["']([^"'\n]*node_modules[^"'\n]*)["']/g)) problems.push(`${rel}: string "${m[1]}" mentions node_modules`);
  for (const { kind, spec } of refsOf(text)) {
    if (/^[a-z][a-z0-9+.-]*:/i.test(spec) && kind !== "import" && kind !== "dynamic") continue; // data: and blob: URLs
    if (spec.startsWith("/")) {
      problems.push(`${rel}: absolute specifier "${spec}"`);
      continue;
    }
    const relative_ = spec.startsWith("./") || spec.startsWith("../") || (kind !== "import" && kind !== "dynamic");
    if (!relative_) {
      problems.push(`${rel}: bare specifier "${spec}"`);
      continue;
    }
    const target = resolve(dist, dirname(rel), spec);
    const inside = relative(dist, target);
    if (inside.startsWith("..") || resolve(inside) === inside) problems.push(`${rel}: "${spec}" leaves dist/`);
    // The harness rows' parity build (6F Task 21) is test-only and never in dist/ (`build-wasm.mjs`
    // refuses it there): the specs serve it beside the page by route. Only a harness page module may
    // name it; a production module that does is a missing file like any other.
    else if (posix(inside).startsWith(`${PARITY_DIR}/`) && isHarnessModule(rel)) continue;
    else if (!existsSync(target) || !statSync(target).isFile()) problems.push(`${rel}: "${spec}" does not exist in dist/`);
    else targets.push({ path: posix(inside), eager: kind === "import" });
  }
  return { problems, targets };
}

/**
 * The module graph of `entry` (a path in `dist`): `files`, everything it names (wasm and the glue
 * a worker imports when it starts included), `loaded`, what loading the module fetches by itself
 * (its static imports, transitively), and the `problems` found on the way.
 */
export function moduleGraph(dist, entry) {
  const problems = [];
  const walk = (follow) => {
    const seen = new Set();
    const todo = [entry];
    while (todo.length > 0) {
      const path = todo.pop();
      if (seen.has(path)) continue;
      seen.add(path);
      if (!/\.m?js$/.test(path)) continue;
      const found = checkFile(dist, path);
      if (follow === "all") problems.push(...found.problems);
      todo.push(...found.targets.filter((t) => follow === "all" || t.eager).map((t) => t.path));
    }
    return seen;
  };
  return { files: walk("all"), loaded: walk("eager"), problems };
}

/** Every problem of every script in `dist`: nothing it loads may need `node_modules` or a server root. */
export function distProblems(dist) {
  const all = scripts(dist).flatMap((rel) => checkFile(dist, rel).problems);
  return [...new Set(all)].sort();
}

/** The production modules `dist/` holds and the browser loads by URL: workers and worklet modules (the Lottie worker only once it exists). */
export function productionEntries(dist) {
  const has = (list) => list.filter((p) => existsSync(join(dist, p)));
  return { workers: has(["render-worker.js", "raster-worker.js", "lottie-worker.js"]), worklets: has(["audio/worklet.js", "worklet.js"]) };
}

/**
 * The verdict on the responses a page (and its workers) got from a server that serves `dist/`
 * alone at `origin`: every one is under `/harness/` (or a media URL) on that origin and succeeded,
 * and every file in `wanted` (relative to `/harness/`) was fetched with a 200.
 */
export function requestProblems(responses, origin, wanted) {
  const out = [];
  const got = new Set();
  for (const { url, status } of responses) {
    if (/^(data|blob):/.test(url)) continue;
    if (!url.startsWith(`${origin}/`)) {
      out.push(`${url} is another origin`);
      continue;
    }
    const path = url.slice(origin.length).replace(/^\/harness\/(?:[?#].*)?$/, "/harness/index.html");
    if (!path.startsWith("/harness/") && !path.startsWith("/media/")) {
      out.push(`${url} is not under /harness/ (nor a media URL)`);
      continue;
    }
    if (status < 200 || status >= 300) out.push(`${url} answered ${status}`);
    else if (path.startsWith("/harness/")) got.add(decodeURIComponent(path.slice("/harness/".length).split(/[?#]/, 1)[0]));
  }
  for (const w of wanted) if (!got.has(w)) out.push(`${w} was never fetched with a 200`);
  return out;
}

/**
 * What the run must leave out of the server's records: `paths`, the run's folders (the journal
 * holds none: its ids are keyed), and `tokens`, the tickets the page connected with and the
 * capability tokens of its media URLs (`/media/cap/<token>/<file>`), which no file of the server may
 * hold. Empty strings are left out.
 */
export function previewNeedles({ dirs, tickets, urls }) {
  return { paths: new Set(dirs.filter((s) => s !== "")), tokens: new Set([...tickets.filter((s) => s !== ""), ...capTokens(urls)]) };
}

/** The capability tokens (`/media/cap/<token>/<file>`) of `urls`. */
export function capTokens(urls) {
  const out = new Set();
  for (const url of urls) {
    const token = /\/media\/cap\/([^/?#]+)\//.exec(url)?.[1];
    if (token !== undefined) out.add(decodeURIComponent(token));
  }
  return out;
}
