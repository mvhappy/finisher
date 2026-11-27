// Helpers of the "preview" e2e scenario (6F Task 23, `preview.mjs`): the frame-id rule the browser
// player and `fin look` share, the check that `dist/` stands alone (no `node_modules`, every
// import a relative URL that exists), the verdict on a page's requests, the browser skip rule and
// the journal's needles. Pure, so `preview-lib.test.mjs` runs without a browser.
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { readFrameId } from "./look-lib.mjs";

/**
 * The reel's golden frame times (`reel.mjs` `FRAME_TIMES`: 0, 0.5 s, 4.9 s, 9.8 s inside the
 * dissolve, 12 s, 20 s, 29.9 s) as rationals, which `fin look --at` and the player's `seek` both
 * read.
 */
export const PREVIEW_TIMES = ["0", "1/2", "49/10", "49/5", "12", "20", "299/10"];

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

/** The frame id in the clip's top-left corner of `{width, height, rgba}`, or `undefined` (no code, or a CRC that fails). */
export function readIdAt(picture) {
  const { place, scale } = placeContain(picture.width, picture.height);
  return readFrameId(picture, place, scale);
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
  if (platform === "linux" || env.FIN_HARNESS_SWIFTSHADER === "1") args.push("--use-webgpu-adapter=swiftshader");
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
 * What the journal and the server's files must not hold after the page's run: the run's folders,
 * the tickets the page connected with and the capability tokens in its media URLs
 * (`/media/<token>/…`). Empty strings are left out.
 */
export function previewNeedles({ dirs, tickets, urls }) {
  const out = new Set([...dirs, ...tickets].filter((s) => s !== ""));
  for (const url of urls) {
    const token = /\/media\/([^/?#]+)\//.exec(url)?.[1];
    if (token !== undefined) out.add(decodeURIComponent(token));
  }
  return out;
}
