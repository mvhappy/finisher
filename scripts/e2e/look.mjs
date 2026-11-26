// The "look" scenario (6A-2 Task 15, spec §3.3): `fin look` end to end. Two AV1 clips made by
// `fin-codecs`' `make_fixture` (a 540p30 CFR clip and a 540p VFR clip tagged for a 90° rotation)
// go on a timeline with a dissolve, a rotated multiply overlay with keyframed opacity and a
// caption; `fin look` renders it at seven times through finisherd's real `media` worker. Checked:
// the plan hashes against `look-golden/plans.json`; the frame id read back from each PNG where a
// clip lies unobstructed against the nearest-frame rule re-derived here (a midpoint of the VFR
// clip picks the earlier frame); every PNG against the CPU reference over a copy of the same job
// directory (tolerance T1; its hashes against `look-golden/t0.json` when this machine's fixtures
// have an entry); the same directory replayed by `fin-workers media --replay`; `skipped` naming
// the caption, unmeasured on this font-less server (`CAPTIONS_UNMEASURED fontMissing`); a look
// whose worker is killed mid-job, which the job engine retries; and (6B-1 Task 16) the same
// frames read through the `1080` proxies, which name their source and pick the same original
// frames. Every look above is `--originals`: a first-use proxy may land at any time. Then (6D
// Task 20) the same captions on a second server whose font cache is seeded from the warmed
// `FIN_FONT_CACHE` are drawn: nothing skipped, text on the frame. `E2E_LOOK_BLESS=1` rewrites
// the goldens (refused under CI). Needs a GPU adapter (`FIN_GPU`); without one the scenario is
// skipped, unless `FIN_REQUIRE_GPU=1`.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { ROOT, WIN, assertEqual, fin, live, log, removeTmp, scenarioTmp, startServer, stopServer, storedEntries, waitFor } from "./lib.mjs";
import { checkGolden, planGolden } from "./reel-lib.mjs";
import { realCache, seedFonts } from "./reel-real.mjs";
import { GOLDEN_DIR, blessing, copyJobAside, filesDigest, finAsync, machineClass, mediaWorkers, nearestFrame, placeFlat, placeRotated, pngsBelow, readFrameId, readPng, TIMELINE_SIZE, vfrPts } from "./look-lib.mjs";
import { withAgentsOff } from "./cli-guard.mjs";
import { tagOf, tagged, untag } from "./ids.mjs";
import { FIXTURE_BUILDS } from "./scenarios.mjs";

const step = (n, text) => log(`step ${n}: ${text}`);

/**
 * The looked-at times: the plan's five, then two exact midpoints of the VFR clip. It starts at
 * 2 s on V1 from 1 s (30 ticks of 1/30 s) into the file, so timeline 13/6 s is source tick 35
 * (between the frames at ticks 34 and 36) and 73/30 s is tick 43 (between 42 and 44).
 */
export const AT = ["0", "0.5s", "1s", "1.5s", "2s", "13/6", "73/30"];
const VFR_MIDPOINTS = [35, 43];

const WORDS = [
  { text: "Morning", start: "0", end: "0.6" },
  { text: "light", start: "0.6", end: "1.2" },
  { text: "on", start: "1.2", end: "1.8" },
  { text: "the", start: "1.8", end: "2.4" },
  { text: "water", start: "2.4", end: "3.2" },
  { text: "again", start: "3.2", end: "3.9" },
];

/** Runs a `cargo` command in the repository; throws with its output on failure. */
function cargo(args, { quiet = true } = {}) {
  const r = spawnSync("cargo", args, { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20 });
  if (r.status !== 0) throw new Error(`cargo ${args.join(" ")} failed (exit ${r.status}): ${r.stderr}`);
  if (!quiet) log(r.stdout.trim());
  return r.stdout;
}

/** The fixture clips: `a.mp4` (540p30 CFR, 90 frames) and `b.mp4` (540p VFR, rotated 90°, 60 frames). */
function makeFixtures(dir) {
  const make = (name, ...opts) => cargo(["run", "-q", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", join(dir, name), "--size", "960x540", "--rate", "30", ...opts]);
  make("a.mp4", "--frames", "90", "--seed", "1");
  make("b.mp4", "--frames", "60", "--vfr", "--rotate", "90", "--seed", "2");
  return [join(dir, "a.mp4"), join(dir, "b.mp4")];
}

/** The CPU reference over a job directory, compared with `pngs` (in `at` order). */
function referenceRender(jobDir, pngs) {
  const out = cargo(["run", "-q", "--release", "-p", "fin-workers", "--example", "reference_render", "--", jobDir, ...pngs.flatMap((p) => ["--png", p])]);
  return JSON.parse(out.trim().split("\n").pop()).frames;
}

/** `fin-workers media --replay <dir> --originals-anywhere`: the answer's `result`. */
function replay(binary, dir) {
  const r = spawnSync(binary, ["media", "--replay", dir, "--originals-anywhere"], { encoding: "utf8", env: process.env, timeout: 120_000 });
  const answer = JSON.parse(r.stdout.trim().split("\n").pop() ?? "{}");
  if (r.status !== 0 || !answer.result) throw new Error(`fin-workers media --replay failed (exit ${r.status}): ${r.stdout} ${r.stderr}`);
  return answer.result;
}

const same = (a, b) => readFileSync(a).equals(readFileSync(b));

// The "look" scenario (scripts/e2e/look*.mjs) renders a project of two generated AV1 clips (CFR,
// and VFR rotated 90°) with `fin look` through the real media worker: plan hashes against
// `scripts/e2e/look-golden/`, frame ids read back from the PNGs against the nearest-frame rule,
// every PNG against the CPU reference over a copy of the job directory (tolerance T1, T0 hashes
// per fixture set), `fin-workers media --replay`, `skipped`, and a worker killed mid-job and
// retried (`E2E_LOOK_BLESS=1` rewrites the goldens, refused under CI). It needs a GPU adapter
// (`FIN_GPU=software` on lavapipe) and is skipped without one unless `FIN_REQUIRE_GPU=1`.
// Builds the fixture writer and the CPU reference (run with `cargo run`, which finds them built).
export const SCENARIO = { order: 90, builds: FIXTURE_BUILDS };

export async function run() {
  const started = Date.now();
  const tmp = scenarioTmp("finisher-e2e-look-");
  live.tmp = tmp;
  const sd = join(tmp, "server");
  const project = join(tmp, "look");
  const jobs = join(sd, "jobs");
  let server;
  try {
    step(1, "fixtures: a 540p30 CFR clip and a 540p VFR clip rotated 90°");
    const clips = makeFixtures(tmp);
    const fixtures = filesDigest(clips);
    log(`fixtures sha256 ${fixtures.slice(0, 16)}… (${machineClass()})`);

    mkdirSync(sd, { recursive: true });
    // No font fetching: the caption stays unmeasured (and its plan free of the text engine's
    // version), so the worker skips it; step 13 draws it on a server with fonts.
    writeFileSync(join(sd, "settings.json"), JSON.stringify(withAgentsOff({ fonts: { autoFetch: false } })));
    server = await startServer(sd);
    const f = (args) => fin(sd, project, args);
    const caps = fin(sd, tmp, ["media", "caps"]);
    if (!caps.gpu) {
      if (process.env.FIN_REQUIRE_GPU === "1") throw new Error("FIN_REQUIRE_GPU=1 but the media worker opened no GPU adapter");
      log("SKIP look: no GPU adapter (set FIN_GPU, or FIN_REQUIRE_GPU=1 to fail)");
      return;
    }
    log(`adapter ${caps.gpu.backend} ${caps.gpu.deviceType}${caps.gpu.software ? " (software)" : ""}`);

    step(2, "project; V1: the CFR clip then the VFR clip with a 0.2 s dissolve; V2: the VFR clip as an overlay; a caption");
    fin(sd, tmp, ["project", "create", project, "--name", "Look"]);
    // Ids carry the device tag (spec 4 §4.9.1): learn it from the first track, then name the rest.
    const v2 = f(["track", "add", "--kind", "video"]).bindings.$track;
    const id = tagged(tagOf(v2));
    assertEqual(v2, id("t3"), "V2");
    assertEqual(f(["track", "add", "--kind", "caption"]).bindings.$track, id("t4"), "C1");
    assertEqual(clips.map((c) => f(["asset", "add", c]).resolved.kind), ["media", "media"], "asset kinds");
    const [a, b] = [f(["clip", "insert", "--track", "t1", "--asset", id("a1"), "--at", "0", "--dur", "2s"]), f(["clip", "insert", "--track", "t1", "--asset", id("a2"), "--at", "end", "--in", "1s", "--dur", "2s"])];
    assertEqual([a.bindings.$clip, b.bindings.$clip], [id("c1"), id("c2")], "V1 clips");
    const dissolve = f(["transition", "set", "--between", id("c1"), id("c2"), "--kind", "dissolve", "--dur", "0.2s"]);
    assertEqual(dissolve.bindings.$transition, id("tr1"), "the dissolve");
    const over = f(["clip", "insert", "--track", id("t3"), "--asset", id("a2"), "--at", "0.25s", "--in", "0", "--dur", "1.5s"]).bindings.$clip;
    // Item-relative keyframes: opacity 0 → 1 over the overlay, a 0° → 30° turn, a multiply blend.
    f(["keyframe", "set", over, "opacity", "--at", "0", "0"]);
    f(["keyframe", "set", over, "opacity", "--at", "1.5s", "1"]);
    f(["keyframe", "set", over, "transform.rotation", "--at", "0", "0"]);
    f(["keyframe", "set", over, "transform.rotation", "--at", "1.5s", "30"]);
    f(["param", "set", over, "blend", "multiply"]);
    // Small enough to stay off the frame-id corners of the clips under it.
    f(["param", "set", over, "transform.scale", "0.4,0.4"]);
    writeFileSync(join(project, "words.json"), JSON.stringify(WORDS));
    f(["caption", "import", "--track", id("t4"), "--words", "words.json", "--style", "preset:bold"]);
    assertEqual(f(["status"]).timelines.map((tl) => tl.end), ["4"], "timeline length");

    step(3, `fin look --at ${AT.join(",")}`);
    const asideDir = join(tmp, "aside");
    let result;
    let jobDir;
    for (let attempt = 1; attempt <= 3 && !jobDir; attempt++) {
      // The job directory is removed once the job ends: copy its `in/` aside while it runs.
      rmSync(asideDir, { recursive: true, force: true });
      let done = false;
      const pending = finAsync(sd, project, ["look", "--size", TIMELINE_SIZE, "--at", AT.join(","), "--originals"]).finally(() => (done = true));
      jobDir = await copyJobAside(jobs, asideDir, () => done);
      const r = await pending;
      if (r.status !== 0) throw new Error(`fin look exited ${r.status}: ${r.text} ${r.stderr}`);
      result = r.json;
      if (!jobDir) log(`attempt ${attempt}: the look ended before its job directory could be copied; again`);
    }
    if (!jobDir) throw new Error("could not copy the look's job directory aside in 3 attempts");
    assertEqual(result.stills.length, AT.length, "frames");
    assertEqual(result.stills.map((fr) => [fr.width, fr.height]), AT.map(() => [1080, 1920]), "frame sizes");
    const pngs = result.stills.map((fr) => fr.path);

    step(4, "skipped: the caption, unmeasured without its font (CAPTIONS_UNMEASURED fontMissing)");
    if (result.skipped.length === 0) throw new Error("no layer was skipped: the unmeasured caption should be");
    for (const s of result.skipped) {
      const want = { at: s.at, code: "CAPTIONS_UNMEASURED", details: { items: [s.item], keys: ["Inter|700|normal"], reason: "fontMissing" }, item: s.item, kind: "caption" };
      if (!isDeepStrictEqual(s, want) || ![id("cap1"), id("cap2")].includes(s.item)) throw new Error(`unexpected skipped entry ${JSON.stringify(s)}`);
    }
    assertEqual(result.skipped.find((s) => s.at === "0")?.item, id("cap1"), "the caption skipped at 0");

    step(5, "the plans equal plans.json (fin eval frame, tags as <tag>), grouped as the look's plan hashes");
    const evalPlan = (at) => f(["eval", "frame", "--at", at]).plan;
    checkGolden("plans.json", planGolden(evalPlan, AT, result.stills.map((fr) => fr.planDigest)), { dir: GOLDEN_DIR, bless: blessing(), plans: AT.map(evalPlan) });

    step(6, "frame ids read from the PNGs equal the nearest-frame rule");
    const cfr = Array.from({ length: 90 }, (_, i) => i);
    const vfr = vfrPts(60);
    const ids = [
      // The CFR clip, alone in the frame's top-left corner (the overlay and the dissolve are elsewhere or later).
      ...[0, 1, 2, 3].map((i) => ({ i, place: placeFlat, scale: 1.125, want: nearestFrame(cfr, [0, 15, 30, 45][i]) })),
      // The VFR clip on V1 from 2 s: exact midpoints between two of its frames.
      ...VFR_MIDPOINTS.map((tick, k) => ({ i: 5 + k, place: placeRotated, scale: 2, want: nearestFrame(vfr, tick) })),
    ];
    assertEqual(VFR_MIDPOINTS.map((tick) => vfr.filter((p) => p < tick).length - 1), [22, 27], "the frame before each midpoint");
    assertEqual(ids.slice(4).map((x) => x.want), [22, 27], "midpoints pick the earlier frame");
    for (const { i, place, scale, want } of ids) {
      assertEqual(readFrameId(readPng(pngs[i]), place, scale), want, `frame id at ${AT[i]}`);
    }

    step(7, "T1 against the CPU reference over the same job directory; T0 hashes");
    const ref = referenceRender(asideDir, pngs);
    for (const [i, r] of ref.entries()) {
      if (!r.t1.pass) throw new Error(`T1 at ${AT[i]}: ${JSON.stringify(r.t1)}`);
    }
    log(`T1 worst: PSNR ${Math.min(...ref.map((r) => r.t1.psnr ?? Infinity)).toFixed(1)} dB, max |Δ| ${Math.max(...ref.map((r) => r.t1.maxAbs))}`);
    t0(ref, AT, fixtures);

    step(8, "the same directory replayed by fin-workers media --replay writes the same PNGs");
    mkdirSync(join(asideDir, "out"), { recursive: true });
    const replayed = replay(join(ROOT, "packages", "fin-node", WIN ? "fin-workers.exe" : "fin-workers"), asideDir);
    assertEqual(replayed.frames.map((fr) => fr.plan), result.stills.map((fr) => fr.planDigest), "replayed plan hashes");
    for (const [i, fr] of replayed.frames.entries()) {
      if (!same(join(asideDir, "out", fr.file), pngs[i])) throw new Error(`the replayed ${fr.file} differs from the server's ${pngs[i]}`);
    }

    step(9, "a look whose worker is killed mid-job is retried and succeeds, leaving no strays");
    await killedLook(sd, project, tmp, jobs, server.info.pid);

    step(10, "diagnostics: job.done carries the media object; media.capabilities and render.stats name no adapter");
    await diagnostics(server, caps);

    step(11, "fin look reads the 1080 proxies through the originals' tables: same frame ids at the CFR times and the VFR midpoints, named for their source");
    await proxyLook(f, result, cfr0(), [id("a1"), id("a2")]);

    step(12, "an edit-listed clip (a gap, a cut, a repeated frame) looks the same through its proxy as through the original");
    proxyLookEdits(sd, tmp);

    step(13, "with the font cache seeded from FIN_FONT_CACHE, the captions are drawn: nothing skipped, text on the frame");
    await captionsDrawn(tmp);

    log(`PASS look in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    try {
      if (server) await stopServer(server);
    } finally {
      removeTmp(tmp);
    }
  }
}

/**
 * A second server, offline on the built-in catalog, its font cache seeded from the warmed
 * `FIN_FONT_CACHE` (as the reel's real-font pass), and a project of the same two caption blocks
 * alone on a black frame. `fin look` at a time in each block skips nothing (6D Task 20: the
 * worker shapes and draws the caption), each frame holds text, and the two blocks' text differs.
 * The CPU reference draws no captions, so T1 is not compared here (the worker's
 * `look_draws_captions` test does). Without the cache it is skipped, unless `FIN_REQUIRE_FONTS=1`.
 */
const DRAWN_AT = ["0.3s", "3.5s"];

async function captionsDrawn(tmp) {
  const cache = realCache();
  if (!cache) return;
  const sd = join(tmp, "server-fonts");
  const project = join(tmp, "captions");
  log(`seeded ${seedFonts(cache, join(sd, "fonts"))} font cache files from ${cache}`);
  const server = await startServer(sd, { FIN_FONTS_OFFLINE: "1" });
  try {
    const f = (args) => fin(sd, project, args);
    fin(sd, tmp, ["project", "create", project, "--name", "Captions"]);
    // This server mints with its own device tag: take the track id from its output.
    const track = f(["track", "add", "--kind", "caption"]).bindings.$track;
    assertEqual(untag(track), "t3_<tag>", "C1");
    writeFileSync(join(project, "words.json"), JSON.stringify(WORDS));
    const imported = f(["caption", "import", "--track", track, "--words", "words.json", "--style", "preset:bold"]);
    assertEqual(imported.resolved.fonts.planned.map((p) => p.key), ["Inter|700|normal"], "the pinned face");
    const inter = (st) => st.files.find((x) => x.keys.includes("Inter|700|normal"))?.cache.kind;
    await waitFor("Inter Bold cached", () => inter(f(["fonts", "status"])) === "cached" || undefined, 15_000, () => `: ${inter(f(["fonts", "status"]))}`, 200);
    const look = f(["look", "--size", TIMELINE_SIZE, "--at", DRAWN_AT.join(",")]);
    assertEqual(look.skipped, [], "skipped with the font cached");
    assertEqual(look.stills.map((fr) => [fr.width, fr.height]), DRAWN_AT.map(() => [1080, 1920]), "frame sizes");
    const pictures = look.stills.map((fr) => readPng(fr.path));
    for (const [i, pic] of pictures.entries()) {
      const { ink, box } = inkOf(pic);
      log(`caption at ${DRAWN_AT[i]}: ${ink} text pixels in ${JSON.stringify(box)}`);
      // A block of bold words at 1080 px wide: thousands of pixels, well inside the frame.
      if (ink < 2000 || box.x0 <= 0 || box.y0 <= 0 || box.x1 >= pic.width - 1 || box.y1 >= pic.height - 1) {
        throw new Error(`the caption at ${DRAWN_AT[i]} is not drawn: ${ink} text pixels in ${JSON.stringify(box)}`);
      }
    }
    if (pictures[0].rgba.equals(pictures[1].rgba)) throw new Error("the two caption blocks drew the same picture");
  } finally {
    await stopServer(server);
  }
}

/** Pixels far from black (the empty frame) and their bounding box `{x0, y0, x1, y1}`. */
function inkOf({ width, height, rgba }) {
  let ink = 0;
  const box = { x0: width, y0: height, x1: -1, y1: -1 };
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = (y * width + x) * 4;
      if (rgba[i] + rgba[i + 1] + rgba[i + 2] < 96) continue;
      ink++;
      box.x0 = Math.min(box.x0, x);
      box.y0 = Math.min(box.y0, y);
      box.x1 = Math.max(box.x1, x);
      box.y1 = Math.max(box.y1, y);
    }
  }
  return { ink, box };
}

const cfr0 = () => Array.from({ length: 90 }, (_, i) => i);

/**
 * `fin look` without `--originals` after both assets have their `1080` proxy: every frame says
 * `proxy`, its file is named for it (beside, never over, the original's), and the frame ids are the
 * ones the originals gave: the CFR clip's at the first four times, and the VFR clip's at its two
 * exact midpoints (the proxy is CFR: its own table would pick other frames there, plan Decision 7).
 */
async function proxyLook(f, originals, cfr, assets) {
  for (const asset of assets) {
    const made = f(["media", "proxy", asset, "--tier", "1080"]);
    assertEqual([made.tier, made.state], ["1080", "ready"], `the 1080 proxy of ${asset}`);
  }
  const look = f(["look", "--size", TIMELINE_SIZE, "--at", AT.join(",")]);
  assertEqual(look.stills.map((fr) => fr.source), AT.map(() => "proxy"), "frames read from the proxies");
  assertEqual(look.stills.map((fr) => fr.planDigest), originals.stills.map((fr) => fr.planDigest), "the same plans");
  const vfr = vfrPts(60);
  const ids = [
    ...[0, 1, 2, 3].map((i) => ({ i, place: placeFlat, scale: 1.125, want: nearestFrame(cfr, [0, 15, 30, 45][i]) })),
    ...VFR_MIDPOINTS.map((tick, k) => ({ i: 5 + k, place: placeRotated, scale: 2, want: nearestFrame(vfr, tick) })),
  ];
  for (const [i, fr] of look.stills.entries()) {
    if (!fr.path.endsWith("-proxy.png")) throw new Error(`a proxy frame is not named for its source: ${fr.path}`);
    if (fr.path === originals.stills[i].path) throw new Error("a proxy frame replaced the original's file");
  }
  for (const { i, place, scale, want } of ids) {
    assertEqual(readFrameId(readPng(look.stills[i].path), place, scale), want, `frame id at ${AT[i]} through the proxy`);
  }
  // `--originals` still reads the originals, and its files are as they were.
  const again = f(["look", "--size", TIMELINE_SIZE, "--at", AT.join(","), "--originals"]);
  assertEqual(again.stills.map((fr) => fr.source), AT.map(() => "original"), "--originals");
  assertEqual(again.stills.map((fr) => fr.path), originals.stills.map((fr) => fr.path), "the originals' files");
}

/**
 * The edit-listed clip `c.mp4`, 960×540 at 30 fps: 5 frames of nothing, media frames 5–14, then
 * 0–9 again. In a project of its own (the first project's plans and T0 hashes stay as they are),
 * looked at either side of the cut (presented frame 10, tick 15, and its midpoint) and at the two
 * presentations of media frame 7 (ticks 7 and 22), through the proxy and through the original.
 * The proxy holds one frame per presented frame from tick 0: its own table is 5 ticks early.
 */
const EDITS_AT = ["29/60", "1/2", "31/60", "7/30", "11/15"];
const EDITS_IDS = [14, 0, 0, 7, 7];

function proxyLookEdits(sd, tmp) {
  const clip = join(tmp, "c.mp4");
  cargo(["run", "-q", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", clip, "--size", "960x540", "--rate", "30", "--frames", "20", "--seed", "3", "--edits", "5:-,10:5,10:0"]);
  const dir = join(tmp, "edits");
  fin(sd, tmp, ["project", "create", dir, "--name", "Edits"]);
  const f = (args) => fin(sd, dir, args);
  const added = f(["asset", "add", clip]);
  assertEqual(added.resolved.kind, "media", "the edit-listed asset");
  const asset = added.bindings.$asset;
  assertEqual(untag(asset), "a1_<tag>", "the edit-listed asset's id");
  f(["clip", "insert", "--track", "t1", "--asset", asset, "--at", "0", "--dur", "5/6"]);
  const made = f(["media", "proxy", asset, "--tier", "1080"]);
  assertEqual([made.tier, made.state], ["1080", "ready"], "the 1080 proxy of the edit-listed clip");
  const ids = (look) => look.stills.map((fr) => readFrameId(readPng(fr.path), placeFlat, 1.125));
  const original = f(["look", "--size", TIMELINE_SIZE, "--at", EDITS_AT.join(","), "--originals"]);
  assertEqual(ids(original), EDITS_IDS, "the original's frame ids across the cut and the repeat");
  const proxied = f(["look", "--size", TIMELINE_SIZE, "--at", EDITS_AT.join(",")]);
  assertEqual(proxied.stills.map((fr) => fr.source), EDITS_AT.map(() => "proxy"), "frames read from the proxy");
  assertEqual(proxied.stills.map((fr) => fr.planDigest), original.stills.map((fr) => fr.planDigest), "the same plans");
  assertEqual(ids(proxied), EDITS_IDS, "the proxy's frame ids across the cut and the repeat");
}

/**
 * The decoder this machine's report lists first for 8-bit AV1 (6B-1 Task 8: the worker opens the
 * same backends, so VideoToolbox on an Apple M3 or later, else dav1d): `{name, hw}`.
 */
function av1Decoder(caps) {
  const row = (Array.isArray(caps?.codecs) ? caps.codecs : []).find((r) => r?.codec === "av1" && r?.bitDepth === 8);
  const first = (row?.backends ?? []).find((b) => b?.direction === "decode");
  if (typeof first?.name !== "string") throw new Error(`fin media caps lists no AV1 decoder: ${JSON.stringify(row)}`);
  return { name: first.name, hw: first.hw === true };
}

/** The journal's `job.done` of the two `media.look` jobs (the 7-frame look; the killed 64-frame one, run twice), and the media kinds. */
async function diagnostics(server, caps) {
  const lookDone = async () => {
    const done = (await storedEntries(server, { kinds: ["job.done"] })).filter((e) => e.payload.kind === "media.look");
    return done.length >= 2 ? done : undefined;
  };
  let done;
  for (let i = 0; i < 100 && !done; i++) {
    done = await lookDone();
    if (!done) await new Promise((r) => setTimeout(r, 50));
  }
  if (!done) throw new Error("the journal holds fewer than two media.look job.done entries");
  const [first, killed] = done.slice(-2);
  assertEqual([first.kv, first.payload.outcome, first.payload.attempts], [2, "succeeded", 1], "the first look's job.done");
  const m = first.payload.media;
  const decoder = av1Decoder(caps);
  assertEqual([m.codec, m.backend, m.hw, m.frames, m.cacheHit, m.copyPath, typeof m.resolution], ["av1", decoder.name, decoder.hw, AT.length, false, "copy", "string"], "job.done.media");
  if (!Number.isInteger(m.rtFactorMilli) || m.rtFactorMilli <= 0) throw new Error(`job.done.media.rtFactorMilli: ${m.rtFactorMilli}`);
  assertEqual([killed.payload.outcome, killed.payload.attempts, killed.payload.media?.frames], ["succeeded", 2, 64], "the killed look's job.done: two attempts");
  const kinds = await storedEntries(server, { kinds: ["media.capabilities", "render.stats"] });
  for (const kind of ["media.capabilities", "render.stats"]) {
    if (!kinds.some((e) => e.kind === kind)) throw new Error(`no ${kind} entry in the journal`);
  }
  const text = JSON.stringify(kinds);
  if (/llvmpipe|vulkan device|\/dev\/|\.mp4/i.test(text)) throw new Error(`a media diagnostics entry names an adapter or a path: ${text.slice(0, 400)}`);
}

/** Checks `frames` (the reference's hashes) against the T0 entry for these fixtures, or records one when blessing. */
function t0(ref, at, fixtures) {
  const path = join(GOLDEN_DIR, "t0.json");
  const doc = existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : { note: T0_NOTE, entries: [] };
  const frames = ref.map((r, i) => ({ at: at[i], blake3: r.blake3 }));
  const entry = doc.entries.find((e) => e.fixtures === fixtures);
  if (blessing()) {
    const fresh = { class: machineClass(), fixtures, frames };
    doc.note = T0_NOTE;
    doc.entries = [...doc.entries.filter((e) => e.fixtures !== fixtures), fresh];
    mkdirSync(GOLDEN_DIR, { recursive: true });
    writeFileSync(path, `${JSON.stringify(doc, null, 2)}\n`);
    log(`blessed t0.json (${fresh.class})`);
  } else if (!entry) {
    if (process.env.E2E_LOOK_REQUIRE_T0 === "1") throw new Error(`no T0 entry for these fixtures (${machineClass()}, sha256 ${fixtures}); bless one with E2E_LOOK_BLESS=1`);
    log(`T0: no entry for these fixtures (${machineClass()}, sha256 ${fixtures.slice(0, 16)}…): not compared`);
  } else {
    assertEqual(frames, entry.frames, `T0 hashes (entry recorded on ${entry.class})`);
    log(`T0: ${frames.length} hashes equal the entry recorded on ${entry.class}`);
  }
}

const T0_NOTE =
  "T0 hashes (BLAKE3 of the CPU reference's RGBA8) of the e2e look scenario, per fixture set. An entry is keyed by the SHA-256 of the two clips make_fixture wrote: SVT-AV1's bytes may differ between machine classes (see fin-codecs/tests/golden/encode.json), and the reference is only comparable over identical decoded pixels. dav1d is bit-exact, so entries with the same fixtures digest must agree on every OS. A machine whose digest has no entry compares nothing (E2E_LOOK_REQUIRE_T0=1 fails instead); E2E_LOOK_BLESS=1 records one.";

/** 64 frames at a quarter of the pixels, the worker (below `root`, the scenario's finisherd) killed after the first PNG: the job engine retries it on a fresh worker. */
async function killedLook(sd, project, tmp, jobs, root) {
  const out = join(tmp, "killed-look");
  const at = Array.from({ length: 64 }, (_, i) => `f${i}`);
  // The warm worker the earlier steps left is the one that takes the job: listed before it starts,
  // since listing processes takes about a second on Windows (a CIM query), and a fast GPU renders
  // all 64 frames in that time.
  const warm = mediaWorkers(root);
  const pending = finAsync(sd, project, ["look", "--at", at.join(","), "--size", "540x960", "--out", out, "--originals"]);
  await waitFor("the first PNG of the job", () => pngsBelow(jobs).length > 0, 60_000, () => `: ${pngsBelow(jobs).length} found`, 5);
  // Under the worker profile (Linux, #424) a look reading outside the project's sources runs
  // cold, in a process started after the listing above, so off Windows the workers are listed
  // again now (a warm one still alive is in that listing too; an exited one's pid is not reused).
  // Windows keeps the early listing: a second CIM query could outlast the job.
  const workers = WIN && warm.length > 0 ? warm : mediaWorkers(root);
  if (workers.length === 0) throw new Error("no fin-workers media process to kill");
  // A listed worker may exit before the kill (#382: an idle warm worker, or one the engine
  // replaced): ESRCH is "already gone". The job's `attempts: 2` in the journal (checked
  // below) proves its own worker died.
  const gone = [];
  const killed = workers.filter((pid) => {
    try {
      process.kill(pid, "SIGKILL");
      return true;
    } catch (e) {
      if (e?.code !== "ESRCH") throw e;
      gone.push(pid);
      return false;
    }
  });
  if (killed.length === 0) throw new Error(`every listed media worker (${workers.join(", ")}) had exited before the kill`);
  log(`killed media worker(s) ${killed.join(", ")}${gone.length > 0 ? `; already gone: ${gone.join(", ")}` : ""}`);
  const r = await pending;
  if (r.status !== 0) throw new Error(`the killed look did not succeed (exit ${r.status}): ${r.text} ${r.stderr}`);
  assertEqual(r.json.stills.length, 64, "frames after the retry");
  assertEqual([r.json.stats.deviceReused, r.json.stats.workerJobs], [false, 1], "a fresh worker rendered the retry");
  const files = readdirSync(out).sort();
  assertEqual(files, r.json.stills.map((fr) => fr.path.split(/[\\/]/).pop()).sort(), "files in the look directory");
  if (files.some((n) => !/^[A-Za-z0-9_-]+-\d+_\d+-\d+x\d+-[0-9a-f]{8}\.png$/.test(n))) throw new Error(`stray files in the look directory: ${files.join(", ")}`);
}
