// The "preview" scenario (6F Task 23, spec 6 §12): the browser player end to end against a real
// finisherd, in headless Chromium. `finisherd --preview-harness <dist>` serves a copy of the
// package's `dist/` alone (nothing of the checkout, no `node_modules`), and the reel, built by
// `fin` as in `reel.mjs` (a generated AV1 shot with a stereo tone, a PNG, a dotLottie graphic, a
// WAV bed, captions, a dissolve), is opened in it. Checked:
//   1. `dist_loads_without_node_modules`: every script of `dist/` imports by relative URL and what it
//      names exists (`distProblems`); the render worker, the raster worker, the audio worklet
//      module and, once Batch E has built it, the Lottie worker load in the page, and every file of
//      their module graphs was fetched from `/harness/` with a 200 (`requestProblems`);
//   2. the reel's proxies: the library's `proxy540` stage makes the `540` one, `fin media proxy`
//      answers it from the cache and makes the `1080`;
//   3. the harness plays 10 s of the reel (frame ids never go back), scrubs to the seven `look`
//      times, and the frame id read from the canvas equals the one read from `fin look`'s still at
//      each (`compareScrub`: the rule the in-browser compositor keeps too), and the look's ids
//      equal the source frames the reel's clips put there (`reelFrame`); at the dissolve's 9.8 s,
//      where no code reads, the pictures are compared;
//   4. a no-WebGPU browser (`--disable-unsafe-webgpu`, no adapter) mounts the fallback: scrubs
//      through `media.previewFrames` (the same ids) and plays the `540` proxy in a `<video>`;
//   5. the journal (its files and its export) holds none of the run's paths, the tickets the page
//      connected with or the capability tokens of its media URLs; finisherd's stderr holds no token.
// Skipped with a notice when no Chromium launches (`pnpm --filter @finisher/preview exec
// playwright install chromium-headless-shell`), unless `FIN_REQUIRE_BROWSER=1`; skipped without a
// GPU adapter (the look and the server frames need one), unless `FIN_REQUIRE_GPU=1`. It builds the
// preview package itself once it knows it runs (`--skip-build` leaves `dist/` as it is), so a run
// that skips costs no wasm build; the wasm-bindgen CLI is found as `scripts/build-wasm.mjs` says.
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { ROOT, assertEqual, build, consoleLibraryAdd, fin, finRaw, live, log, removeTmp, scenarioTmp, socketCall, startServer, stopServer, storedEntries, waitFor } from "./lib.mjs";
import { writeFixtureOf } from "./fixture.mjs";
import { filesUnder, leaks } from "./diagnostics-lib.mjs";
import { readPng } from "./look-lib.mjs";
import { WORDS } from "./reel.mjs";
import { PREVIEW_TIMES, REEL_CLIPS, browserArgs, browserDecision, chromiumPinProblems, capTokens, compareScrub, distProblems, lottieDrawProblems, pictureDistance, pictureTolerance, expectedIdProblems, moduleGraph, previewNeedles, productionEntries, readIdAt, readPin, requestProblems } from "./preview-lib.mjs";
import { withAgentsOff } from "./cli-guard.mjs";
import { tagOf, tagged } from "./ids.mjs";
import { FIXTURE_BUILDS } from "./scenarios.mjs";

const step = (n, text) => log(`step ${n}: ${text}`);

// A cold wasm build, the shot's encode, 10 s of playback and the fallback's `<video>`: several deadlines of the shared kind.
export const SCENARIO = { order: 240, builds: FIXTURE_BUILDS, deadlineFactor: 8 };

/** Playwright, from the preview package (test tooling; nothing else of the repository depends on it). */
const playwright = () => createRequire(join(ROOT, "packages", "preview", "package.json"))("@playwright/test");

const CANVAS = { width: 360, height: 640 };
/** `FIN_PREVIEW_PROVIDER`: the provider the engine run asks for (`PlayerOptions.providers`), else the player's default. */
const PROVIDER = process.env.FIN_PREVIEW_PROVIDER;
if (PROVIDER !== undefined && !["compositor", "serverFrames"].includes(PROVIDER)) throw new Error(`FIN_PREVIEW_PROVIDER is compositor or serverFrames, not ${PROVIDER}`);
/**
 * What the compositor provider reports beyond the look's own skips by design, as `[code, reason]`,
 * matched by code and reason, only for that provider, and logged:
 * - client Lottie off (`lottie/client.json`): a Lottie layer is `LAYER_UNAVAILABLE {reason:
 *   lottieUnmeasured}` (the look draws it; server frames do too);
 * - client Lottie on: the first draw at a raster size class the template's pass does not cover yet
 *   is `TEMPLATE_UNCHECKED {reason: sizeUnchecked, retryable: true}` (Task 17's #238 gate). The
 *   client's class (a 360 px canvas) is not the look's, so its sized check starts on that refusal
 *   and the layer is drawn once it has passed.
 */
const lottieClient = JSON.parse(readFileSync(join(ROOT, "packages", "preview", "src", "lottie", "client.json"), "utf8")).enabled === true;
const BY_DESIGN = { compositor: lottieClient ? [["TEMPLATE_UNCHECKED", "sizeUnchecked"]] : [["LAYER_UNAVAILABLE", "lottieUnmeasured"]], serverFrames: [] };
/** The dissolve's time and the times 1 and 2 frames after it (30 fps): its distance from the look's still is logged at each. */
const DISSOLVE = ["49/5", "59/6", "148/15"];
/**
 * Where no id reads (the dissolve's 9.8 s) the look's still and the canvas may differ by at most
 * `pictureTolerance(provider)` (mean absolute difference, 0–255, `pictureDistance`): 1 for the
 * server-frames provider, the only one measured. Measured there: the same frame, a WebP at
 * 360 px against a PNG at 844 px, 0.3; a player 1 frame off 1.6, 2 off 2.6, 3 off 3.5, 5 off
 * 5.2, 9 off 15.7. So it catches a frame or more off at a 50/50 blend, with about 3× to
 * spare on one side and 1.6× on the other. The compositor has no measured bound yet (6F Task 9).
 */
/** The clip's code reads at every look time but the dissolve's (9.8 s): 0, 0.5, 1.2, 12, 20 and 29.9 s. */
const MIN_IDS = 6;
const END_FRAME = 30 * 30 - 1;
/** Frame 299 is the last of the first 10 s of the reel (30 fps). */
const TEN_SECONDS = 10 * 30 - 1;

/** Waits until the async `predicate` answers something (`waitFor` takes a synchronous one). */
async function until(what, predicate, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const value = await predicate();
    if (value) return value;
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 250));
  }
}

/** Polls a `fin` read until `predicate` answers. */
const poll = (what, predicate, timeoutMs, onTimeout) => waitFor(what, predicate, timeoutMs, onTimeout, 500);

/** `make_fixture` (built by `scripts/e2e.mjs`): the shot, 15 s of a generated AV1 pattern clip with a stereo tone, 320×180. */
async function writeShot(path) {
  const { spawnSync } = await import("node:child_process");
  const r = spawnSync("cargo", ["run", "-q", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", path, "--frames", "450", "--size", "320x180", "--rate", "30", "--audio"], { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20 });
  if (r.status !== 0) throw new Error(`make_fixture ${path} failed (exit ${r.status}): ${r.stderr}`);
}

/** The music bed: 16-bit mono 48 kHz, a 330 Hz tone (the reel's `wav:30` fixture holds no samples). */
function writeMusic(path, seconds) {
  const rate = 48_000;
  const data = Buffer.alloc(seconds * rate * 2);
  for (let i = 0; i < seconds * rate; i++) data.writeInt16LE(Math.round(0.3 * Math.sin((2 * Math.PI * 330 * i) / rate) * 32767), i * 2);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVEfmt ", 8);
  for (const [at, v, bytes] of [[16, 16, 4], [20, 1, 2], [22, 1, 2], [24, rate, 4], [28, rate * 2, 4], [32, 2, 2], [34, 16, 2]]) (bytes === 4 ? h.writeUInt32LE(v, at) : h.writeUInt16LE(v, at));
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  writeFileSync(path, Buffer.concat([h, data]));
}

/** The reel of `reel.mjs` steps 1–4 and 6, over the library's shot: `{ projectId, timeline, a1 }`. */
async function buildReel(server, tmp, footage, project) {
  const sd = server.serverData;
  fin(sd, tmp, ["project", "create", project, "--name", "Reel"]);
  const f = (args) => fin(sd, project, args);
  const tracks = ["audio", "caption", "video"].map((kind) => f(["track", "add", "--kind", kind]).bindings.$track);
  const id = tagged(tagOf(tracks[0]));
  await writeFixtureOf("png", join(project, "logo.png"));
  await writeFixtureOf("dotlottie", join(project, "title.lottie"));
  writeMusic(join(project, "music.wav"), 30);
  for (const p of [join(footage, "shot.mp4"), "logo.png", "title.lottie", "music.wav"]) f(["asset", "add", p]);
  for (const c of REEL_CLIPS) f(["clip", "insert", "--track", "t1", "--asset", id("a1"), "--at", `${c.at}s`, "--in", `${c.in}s`, "--dur", `${c.dur}s`]);
  // The second clip's video and its linked audio (REEL_CLIPS[1].speed).
  for (const clip of ["c3", "c4"]) f(["param", "set", id(clip), "speed", REEL_CLIPS[1].speed]);
  f(["image", "insert", "--track", id("t5"), "--at", "1s", "--asset", id("a2"), "--dur", "5s"]);
  f(["graphic", "insert", "--track", id("t5"), "--at", "8s", "--template", id("a3"), "--slot", "title=Reel"]);
  f(["clip", "insert", "--track", id("t3"), "--at", "0", "--asset", id("a4"), "--dur", "30s"]);
  f(["param", "set", id("c7"), "audio.gain", "-6dB"]);
  writeFileSync(join(project, "words.json"), JSON.stringify(WORDS));
  f(["caption", "import", "--track", id("t4"), "--words", "words.json", "--style", "preset:bold"]);
  f(["keyframe", "set", id("img1"), "opacity", "--at", "0", "0", "--interp", "easeOut"]);
  f(["keyframe", "set", id("img1"), "opacity", "--at", "4s", "1"]);
  f(["transition", "set", "--between", id("c1"), id("c3"), "--kind", "dissolve", "--dur", "1s"]);
  const status = f(["status"]);
  const projectId = status.projectId ?? status.project?.id;
  if (typeof projectId !== "string") throw new Error("fin status names no project id");
  const snap = await socketCall(server, "snapshot.get", { projectId, branch: "main" });
  return { projectId, timeline: snap.project.timelines[0].id, a1: id("a1"), a4: id("a4"), overlay: id("img1") };
}

/**
 * `fin library show` of one file until its `proxy540` stage is done; a timeout names the
 * dispatcher's state too (`jobs.workers`: pools, warm workers, processes, stuck; #189).
 */
async function proxy540Done(sd, cwd, lib, rel, server) {
  let last;
  try {
    await stageWait();
  } catch (e) {
    const workers = server === undefined ? null : await socketCall(server, "jobs.workers", {}).catch((x) => String(x));
    throw new Error(`${e.message}; jobs.workers: ${JSON.stringify(workers).slice(0, 4000)}`);
  }
  async function stageWait() {
  await poll(
    `the proxy540 stage of ${rel}`,
    () => {
      const r = finRaw(sd, cwd, ["library", "show", lib, rel]);
      last = r.json;
      return r.status === 0 && (r.json.stages ?? []).some((s) => s.stage === "proxy540" && s.state === "done");
    },
    120_000,
    () => `: ${JSON.stringify((last?.stages ?? []).find((s) => s.stage === "proxy540") ?? null)}`,
  );
  }
}

/** One browser: its context records every response (the page's, its workers' and its worklets'). */
async function openPage(browser, origin, server, responses, tickets) {
  const context = await browser.newContext({ viewport: { width: 800, height: 800 }, deviceScaleFactor: 2 });
  context.on("response", (r) => responses.push({ url: r.url(), status: r.status() }));
  const page = await context.newPage();
  await page.exposeFunction("__finTicket", async () => {
    const { ticket } = await socketCall(server, "auth.ticket", {});
    tickets.push(ticket);
    return ticket;
  });
  await page.goto(`${origin}/harness/`);
  return page;
}

/** The player's canvas as pixels (at the device scale 2 the half-size canvas shows 1:1). */
async function canvasPicture(page, file) {
  const box = await page.locator("#player").boundingBox();
  if (box === null) throw new Error("the player's canvas is not laid out");
  writeFileSync(file, await page.screenshot({ clip: box, animations: "disabled" }));
  const picture = readPng(file);
  assertEqual([picture.width, picture.height], [CANVAS.width, CANVAS.height], "the canvas's screenshot size");
  return picture;
}

/** What the page's `window.__harness.player` does, by name. */
const player = (page, name, ...args) => page.evaluate(([n, a]) => window.__harness.player[n](...a), [name, args]);

const codes = (notices) => [...new Set(notices.map((n) => n.code))].sort();

/** Scrubs to every time of `PREVIEW_TIMES`; the canvas's frame id and picture after each. */
async function scrub(page, dir, what) {
  const pictures = [];
  for (const [i, t] of PREVIEW_TIMES.entries()) {
    await player(page, "seek", t);
    const shown = (await player(page, "seen")).frames.at(-1)?.time;
    assertEqual(shown, t, `${what}: the time the player shows after a seek to ${t}`);
    pictures.push(await canvasPicture(page, join(dir, `${what}-${i}.png`)));
  }
  const ids = pictures.map(readIdAt);
  log(`${what}: frame ids at ${PREVIEW_TIMES.join(", ")}: ${ids.map((id) => id ?? "covered").join(", ")}`);
  return { ids, pictures };
}

/** What the look and the player must agree on at the seven times: ids where the code reads, pictures where an overlay or the dissolve covers it. */
const against = (look, scrubbed, provider) => compareScrub({ times: PREVIEW_TIMES, lookIds: look.ids, lookPictures: look.pictures, ...scrubbed, tolerance: pictureTolerance(provider), minIds: MIN_IDS, provider });

export async function run() {
  const started = Date.now();
  const launch = async () => {
    const { chromium } = playwright();
    await (await chromium.launch({ headless: true, args: browserArgs({ webgpu: true }) })).close();
  };
  const decision = await browserDecision(process.env, launch);
  if (!decision.run) {
    log(decision.notice);
    return;
  }
  const { chromium } = playwright();
  const tmp = scenarioTmp("finisher-e2e-prev-");
  live.tmp = tmp;
  const sd = join(tmp, "server");
  const footage = join(tmp, "footage");
  const project = join(tmp, "reel");
  const site = join(tmp, "dist");
  const shots = join(tmp, "shots");
  let server;
  const browsers = [];
  const responses = [];
  const tickets = [];
  try {
    for (const d of [sd, footage, shots]) mkdirSync(d, { recursive: true });
    writeFileSync(join(sd, "settings.json"), JSON.stringify(withAgentsOff({ fonts: { autoFetch: false } })));

    step(0, "the server (finisherd --preview-harness over a folder it serves on request), the GPU check, then the preview package's build copied into that folder");
    // The folder exists before the server starts (it checks it then) and is filled after the GPU
    // check, so a host with Chromium and no adapter skips without a wasm build.
    mkdirSync(site, { recursive: true });
    server = await startServer(sd, {}, { args: ["--preview-harness", site] });
    const caps = fin(sd, tmp, ["media", "caps"]);
    if (!caps.gpu) {
      if (process.env.FIN_REQUIRE_GPU === "1") throw new Error("FIN_REQUIRE_GPU=1 but the media worker opened no GPU adapter");
      log("SKIP preview: no GPU adapter (set FIN_GPU, or FIN_REQUIRE_GPU=1 to fail)");
      return;
    }
    if (!process.argv.includes("--skip-build")) build("pnpm", ["--filter", "@finisher/preview", "build"]);
    const built = join(ROOT, "packages", "preview", "dist");
    if (!existsSync(join(built, "harness.js"))) throw new Error(`${built}/harness.js is missing: run \`pnpm --filter @finisher/preview build\``);
    cpSync(built, site, { recursive: true });
    const origin = `http://127.0.0.1:${server.info.wsPort}`;
    const ws = `${origin.replace(/^http/, "ws")}/rpc`;
    const gpu = await chromium.launch({ headless: true, args: browserArgs({ webgpu: true }) });
    browsers.push(gpu);
    assertEqual(chromiumPinProblems(readPin(ROOT), gpu.version()), [], "the Chromium revision");

    step(1, "dist_loads_without_node_modules: the scripts import by relative URL, and the workers and the worklet load from a server that serves dist/ alone");
    assertEqual(distProblems(site), [], "dist/ must stand alone");
    const entries = productionEntries(site);
    log(`production modules: ${[...entries.workers, ...entries.worklets].join(", ")}${entries.workers.includes("lottie-worker.js") ? "" : " (no Lottie worker in dist/ yet)"}`);
    const wanted = new Set(["index.html", "harness.js"]);
    for (const entry of [...entries.workers, ...entries.worklets]) {
      const graph = moduleGraph(site, entry);
      assertEqual(graph.problems, [], `the module graph of ${entry}`);
      for (const file of graph.loaded) wanted.add(file);
    }
    const loader = await openPage(gpu, origin, server, responses, tickets);
    const loaded = await loader.evaluate(async ({ workers, worklets }) => {
      const base = new URL("./", location.href);
      const out = [];
      for (const module of workers) {
        out.push(
          await new Promise((resolve) => {
            const worker = new Worker(new URL(module, base), { type: "module" });
            const done = (r) => {
              clearTimeout(timer);
              worker.terminate();
              resolve({ module, ...r });
            };
            const timer = setTimeout(() => done({ ok: true }), 1_500);
            worker.addEventListener("error", (e) => done({ ok: false, error: e.message || "the module graph did not load" }));
          }),
        );
      }
      for (const module of worklets) {
        const ctx = new AudioContext();
        try {
          await ctx.audioWorklet.addModule(new URL(module, base));
          out.push({ module, ok: true });
        } catch (e) {
          out.push({ module, ok: false, error: String(e) });
        } finally {
          await ctx.close();
        }
      }
      return out;
    }, entries);
    assertEqual(loaded.filter((l) => !l.ok), [], "modules that failed to load");
    await loader.context().close();
    assertEqual(requestProblems(responses, origin, wanted), [], "the page's requests, step 1");

    step(2, "the shot, its library's proxy540 stage, the project over it, and the 1080 proxy");
    await writeShot(join(footage, "shot.mp4"));
    const added = await consoleLibraryAdd(server, footage, { name: "Footage" });
    if (added.jobView) fin(sd, tmp, ["wait", added.jobView.id, "--timeout", "120"]);
    await proxy540Done(sd, tmp, "Footage", "shot.mp4", server);
    const reel = await buildReel(server, tmp, footage, project);
    const f = (args) => fin(sd, project, args);
    const p540 = f(["media", "proxy", reel.a1, "--tier", "540"]);
    assertEqual([p540.state, p540.cached], ["ready", true], "the stage's 540 proxy is a cache hit");
    const p1080 = f(["media", "proxy", reel.a1, "--tier", "1080"]);
    assertEqual([p1080.tier, p1080.state], ["1080", "ready"], "the 1080 proxy");
    await socketCall(server, "media.pcm", { projectId: reel.projectId, asset: reel.a4 });

    step(3, `fin look --at ${PREVIEW_TIMES.join(",")}: the frame ids the player must show`);
    const look = f(["look", "--at", PREVIEW_TIMES.join(",")]);
    assertEqual(look.stills.map((s) => s.source), PREVIEW_TIMES.map(() => "proxy"), "the look reads the proxies");
    look.stills.forEach((still, i) => copyFileSync(still.path, join(shots, `look-${i}.png`)));
    const lookPictures = look.stills.map((s) => readPng(s.path));
    const lookShown = { ids: lookPictures.map(readIdAt), pictures: lookPictures };
    // The look is held to the frames the reel's clips put at these times (a frame both it and the player got wrong would pass the comparison below).
    assertEqual(expectedIdProblems(PREVIEW_TIMES, lookShown.ids), [], "the look's frame ids against the reel's clips");
    // The overlay is faint at 1.2 s: the clip, and its code, show through it.
    const overlay = f(["eval", "frame", "--at", "6/5"]).plan.layers.find((l) => l.item === reel.overlay);
    if (!(overlay?.opacity < 0.15)) throw new Error(`the PNG overlay is not faint at 1.2 s: opacity ${overlay?.opacity}`);
    const expected = codes(look.skipped ?? []);
    log(`look frame ids: ${lookShown.ids.map((id) => id ?? "covered").join(", ")}; skipped codes: ${expected.join(", ") || "none"}`);

    step(4, "the engine in headless Chromium with WebGPU: plays 10 s, scrubs to the look times");
    const page = await openPage(gpu, origin, server, responses, tickets);
    const mounted = await page.evaluate((o) => window.__harness.player.mount(o), { ws, projectId: reel.projectId, timeline: reel.timeline, ...CANVAS, fallback: false, ...(PROVIDER === undefined ? {} : { providers: [PROVIDER] }) });
    if (PROVIDER !== undefined) assertEqual(mounted.provider, PROVIDER, "the provider FIN_PREVIEW_PROVIDER asks for");
    assertEqual(mounted.mode, "engine", "the player's mode with WebGPU");
    if (!["compositor", "serverFrames"].includes(mounted.provider)) throw new Error(`unexpected provider ${mounted.provider}`);
    log(`mounted: provider ${mounted.provider}, audio ${mounted.audioPath}, adapter ${JSON.stringify(mounted.adapter)}`);
    await player(page, "seek", "0");
    await player(page, "play");
    const deadline = Date.now() + 60_000;
    let seen;
    for (;;) {
      seen = await player(page, "seen");
      if ((seen.frames.at(-1)?.frame ?? 0) >= TEN_SECONDS || Date.now() > deadline) break;
      await new Promise((r) => setTimeout(r, 250));
    }
    const paused = await player(page, "pause");
    assertEqual(paused.state, "paused", "the player after pause");
    const ids = seen.frames.map((x) => x.frame);
    if ((ids.at(-1) ?? 0) < TEN_SECONDS) throw new Error(`the reel did not reach 10 s within 60 s: last frame ${ids.at(-1)} of ${END_FRAME}`);
    if (!ids.every((n, i) => i === 0 || n >= ids[i - 1])) throw new Error(`frame ids went back: ${JSON.stringify(ids)}`);
    if (ids.length < 5) throw new Error(`only ${ids.length} frames in 10 s of reel`);
    const allowed = BY_DESIGN[mounted.provider] ?? [];
    const byDesign = (n) => allowed.some(([code, reason]) => n.code === code && n.details?.reason === reason && (code !== "TEMPLATE_UNCHECKED" || n.details?.retryable === true));
    if (seen.notices.some(byDesign)) log(`by design for provider ${mounted.provider} (not compared): ${allowed.map((x) => x.join(" ")).join("; ")}`);
    const beyond = codes(seen.notices.filter((n) => !byDesign(n))).filter((c) => !expected.includes(c));
    for (const n of seen.notices.filter((x) => beyond.includes(x.code))) log(`beyond the look: ${n.code} ${JSON.stringify(n.details ?? {})}`);
    log(`engine notices: ${[...new Set(seen.notices.map((n) => [n.code, n.details?.reason, n.details?.kind].filter(Boolean).join(" ")))].join("; ") || "none"}`);
    const scrubbed = await scrub(page, shots, "engine");
    // The dissolve's distance from the look's still, the same frame and 1-2 frames off (each provider's bound is measured so).
    const still = lookShown.pictures[PREVIEW_TIMES.indexOf(DISSOLVE[0])];
    const distances = [];
    for (const [k, t] of DISSOLVE.entries()) {
      await player(page, "seek", t);
      distances.push(pictureDistance(still, await canvasPicture(page, join(shots, `dissolve-${k}.png`))).toFixed(2));
    }
    log(`dissolve distance from fin look (provider ${mounted.provider}): same frame ${distances[0]}, 1 frame off ${distances[1]}, 2 frames off ${distances[2]}`);
    assertEqual(beyond, [], "playback notices beyond the look's own skips");
    // The by-design size refusal is accepted only with evidence that the Lottie layer was drawn after it.
    const drawnReport = await player(page, "seen");
    log(`lottie draws (provider ${mounted.provider}): ${JSON.stringify(drawnReport.report.lottieDraws ?? null)}`);
    assertEqual(lottieDrawProblems(drawnReport.report), [], "the compositor's Lottie draws");
    assertEqual(against(lookShown, scrubbed, mounted.provider), [], "the player (WebGPU) against fin look");
    await player(page, "close");

    step(5, "no WebGPU (--disable-unsafe-webgpu): the fallback scrubs through media.previewFrames and plays <video>");
    const plain = await chromium.launch({ headless: true, args: browserArgs({ webgpu: false }) });
    browsers.push(plain);
    const fb = await openPage(plain, origin, server, responses, tickets);
    assertEqual(await fb.evaluate(async () => (await navigator.gpu?.requestAdapter?.()) ?? null), null, "an adapter in the no-WebGPU browser");
    const fallback = await fb.evaluate((o) => window.__harness.player.mount(o), { ws, projectId: reel.projectId, timeline: reel.timeline, ...CANVAS, fallback: true });
    assertEqual([fallback.mode, fallback.provider, fallback.audioPath], ["fallback", "serverFrames", "videoElement"], "the fallback's report");
    assertEqual(against(lookShown, await scrub(fb, shots, "fallback"), fallback.provider), [], "the fallback's server frames against fin look");
    await player(fb, "seek", "2");
    await player(fb, "play");
    await until("the <video> playing the proxy", async () => {
      const v = await player(fb, "video");
      return v !== null && !v.paused && v.currentTime > 2.5 ? v : undefined;
    }, 30_000);
    const playing = await player(fb, "video");
    assertEqual([playing.display, playing.canvasDisplay], ["", "none"], "the <video> shown, the canvas hidden");
    if (!/^\/media\//.test(new URL(playing.src).pathname)) throw new Error(`the <video> plays ${playing.src}, not a /media/ capability URL`);
    await fb.waitForTimeout(1_000);
    await player(fb, "pause");
    const after = await player(fb, "video");
    assertEqual([after.paused, after.display, after.canvasDisplay], [true, "none", ""], "the <video> after pause");
    const fell = await player(fb, "seen");
    await player(fb, "close");
    const played = fell.frames.filter((x) => x.provider === "videoElement").map((x) => x.frame);
    if (played.length <= 10 || !played.every((n, i) => i === 0 || n >= played[i - 1])) throw new Error(`the <video>'s frames: ${JSON.stringify(played)}`);

    step(6, "every response came from /harness/ or a media URL, with a 200; the journal holds no path, ticket or token");
    // Both players ran the worker and the wasm by relative URL, and the page's audio the worklet's.
    const ran = ["wasm/fin_wasm.js", "wasm/fin_wasm_bg.wasm", ...(mounted.audioPath === "worklet" ? ["wasm/fin_wasm_worklet.wasm"] : [])];
    assertEqual(requestProblems(responses, origin, new Set([...wanted, ...ran])), [], "the requests of the whole run");
    const entriesStored = await storedEntries(server);
    const needles = previewNeedles({ dirs: [tmp, process.env.HOME ?? ""], tickets, urls: responses.map((r) => r.url) });
    // The journal (its files and its export) holds no path and no token; the server's own log holds the paths it was started with, never a token.
    const journal = [...filesUnder(join(sd, "events")), ["journal export", Buffer.from(JSON.stringify(entriesStored))]];
    assertEqual(leaks(journal, [...needles.paths, ...needles.tokens]), [], "paths, tickets or capability tokens in the journal");
    assertEqual(leaks([["finisherd stderr", Buffer.from(server.stderr())]], [...needles.tokens]).filter((l) => l.needle !== "blake3:"), [], "tickets or capability tokens in finisherd's stderr");
    // A grep with nothing to find passes for nothing: the page connected with tickets and fetched media through capability URLs.
    assertEqual([tickets.length > 0, capTokens(responses.map((r) => r.url)).size > 0], [true, true], "the leak grep has tickets and capability tokens to look for");
    log(`leak grep: ${needles.paths.size} paths and ${needles.tokens.size} tokens (${tickets.length} tickets), ${entriesStored.length} journal entries, no hit`);

    log(`PASS preview in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    // `E2E_PREVIEW_PNG=<dir>` keeps the look's stills and the canvases' screenshots (look-<i>.png, engine-<i>.png, fallback-<i>.png).
    if (process.env.E2E_PREVIEW_PNG) cpSync(shots, process.env.E2E_PREVIEW_PNG, { recursive: true });
    for (const b of browsers) await b.close().catch(() => undefined);
    try {
      if (server) await stopServer(server);
    } finally {
      removeTmp(tmp);
    }
  }
}
