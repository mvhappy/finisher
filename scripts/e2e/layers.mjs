// The "layers" scenario (6D Task 25, spec §13.1): every layer kind 6D draws, end to end through
// `fin` and finisherd's real `media` worker. Generated in code (`layers-lib.mjs`) or by
// `fin-codecs`' `make_fixture`, never downloaded: two AV1 clips and an AV1 matte, a PNG with
// alpha, an SVG, a `.cube` LUT and a dotLottie template with a colour slot. One project holds:
// V1, the first clip graded by `colorAdjust` and the LUT, cut to a second part of it under a
// 0.4 s dissolve; V2, the PNG with `fit cover` and a `blur`; V3, a nested timeline holding the
// SVG and the Lottie graphic; V4, the second clip masked by the matte (`fin mask set`, with
// choke and feather); V5, an adjustment layer with `colorAdjust` (no `fin` command inserts one,
// so it is committed as one `item.insert` by `tx.commit`); and a caption track whose style pops
// the active word. `fin look` at five times (a word's pop at its peak, 75 ms into the 150 ms
// bump; the dissolve's midpoint; the adjustment layer's span and after it) draws everything:
// `skipped: []` (the SVG and the template drawn because `fin asset add` committed them through
// their checks). Checked: the plans at each time hold every kind (`fin eval frame`); the plan
// hashes equal `layers-golden/plans.json`; the job directory replayed by `fin-workers media
// --replay --reference` (the test-hooks worker: the CPU reference over the worker's own
// pictures) gives frames each PNG is within T1 of, and their T0 hashes equal
// `layers-golden/t0.json`'s entry for these fixtures on this machine class. `E2E_LAYERS_BLESS=1`
// rewrites the goldens (refused under CI); `E2E_LAYERS_PNG=<dir>` keeps the PNGs, and
// `E2E_LAYERS_PERF=<n>` times warm looks (6D Task 26). Then (6E Task 19) `fin render --template
// av1-web` exports the project: nothing refused or skipped, and every eighth frame and the last
// held at T5 against the CPU reference's frames of a look at those times (`reference_render
// --t5-pngs`). Needs a GPU adapter (`FIN_GPU`) and the warmed font
// cache (`FIN_FONT_CACHE`, as the look scenario's drawn captions); without either it is skipped,
// unless `FIN_REQUIRE_GPU=1` or `FIN_REQUIRE_FONTS=1`.
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT, WIN, assertEqual, connectWs, fin, live, log, removeTmp, scenarioTmp, startServer, stopServer, waitFor } from "./lib.mjs";
import { checkGolden, planGolden } from "./reel-lib.mjs";
import { realCache, seedFonts } from "./reel-real.mjs";
import { TIMELINE_SIZE, copyJobAside, filesDigest, finAsync, machineClass } from "./look-lib.mjs";
import { GOLDEN_DIR, blessing, checkT0, writeStills } from "./layers-lib.mjs";
import { withAgentsOff } from "./cli-guard.mjs";
import { tagOf, tagged } from "./ids.mjs";
import { FIXTURE_BUILDS } from "./scenarios.mjs";

const step = (n, text) => log(`step ${n}: ${text}`);

/** The caption's words, over every looked-at time; "layer" starts at 0.4 s, so its pop peaks at 0.475 s. */
const WORDS = [
  { text: "Every", start: "0", end: "0.4" },
  { text: "layer", start: "0.4", end: "0.9" },
  { text: "drawn", start: "0.9", end: "1.5" },
  { text: "at", start: "1.5", end: "2.4" },
  { text: "last", start: "2.4", end: "3.9" },
];

/** The looked-at times: the second word's pop peak, the adjustment span, the dissolve's midpoint (the cut at 2 s), and after the adjustment. */
export const AT = ["19/40", "1.25s", "2s", "2.6s", "3.5s"];
const SIZE = [540, 960];

/** The kinds each time's plan holds (top-level layers; the nested group's children apart). */
const KINDS = [
  ["clip", "image", "nested", "clip", "caption"],
  ["clip", "image", "nested", "clip", "adjustment", "caption"],
  ["clip", "clip", "image", "nested", "clip", "adjustment", "caption"],
  ["clip", "image", "nested", "clip", "adjustment", "caption"],
  ["clip", "image", "nested", "clip", "caption"],
];

/** Runs a `cargo` command in the repository; throws with its output on failure. */
function cargo(args) {
  const r = spawnSync("cargo", args, { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20 });
  if (r.status !== 0) throw new Error(`cargo ${args.join(" ")} failed (exit ${r.status}): ${r.stderr}`);
  return r.stdout;
}

/** The clips and the matte: 960×540 at 30 fps, 4 s each, frame-id patterns of their own seeds. */
function makeClips(dir) {
  const make = (name, seed) => {
    cargo(["run", "-q", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", join(dir, name), "--size", "960x540", "--rate", "30", "--frames", "120", "--seed", String(seed)]);
    return join(dir, name);
  };
  return { a: make("a.mp4", 1), b: make("b.mp4", 2), matte: make("matte.mp4", 4) };
}

/** `fin-workers media --replay <dir> --originals-anywhere --reference` (the test-hooks build): the answer's `result`. */
function replayReference(dir) {
  const binary = join(ROOT, "packages", "fin-node", "test", "native", WIN ? "fin-workers.exe" : "fin-workers");
  // No GPU is opened: `FIN_GPU` is left as it is, and the reference never reads it.
  const r = spawnSync(binary, ["media", "--replay", dir, "--originals-anywhere", "--reference"], { encoding: "utf8", env: process.env, timeout: 170_000, maxBuffer: 16 << 20 });
  const answer = JSON.parse(r.stdout.trim().split("\n").pop() || "{}");
  if (r.status !== 0 || !answer.result) throw new Error(`fin-workers media --replay --reference failed (exit ${r.status}): ${r.stdout} ${r.stderr}`);
  return answer.result;
}

/** `reference_render --pairs`: each reference PNG's T0 hash and the look's PNG's T1 against it. */
function comparePairs(pairs) {
  const out = cargo(["run", "-q", "--release", "-p", "fin-workers", "--example", "reference_render", "--", "--pairs", ...pairs.flat()]);
  return JSON.parse(out.trim().split("\n").pop()).frames;
}

/** Nearest-rank `q` quantile of sorted `xs`. */
const rank = (xs, q) => xs[Math.min(xs.length, Math.max(1, Math.ceil(q * xs.length))) - 1];
const stats = (xs) => {
  const s = [...xs].sort((a, b) => a - b);
  return `median ${rank(s, 0.5).toFixed(0)} ms, p95 ${rank(s, 0.95).toFixed(0)} ms, max ${s[s.length - 1].toFixed(0)} ms (n ${s.length})`;
};

/**
 * Warm `fin look` timings (6D Task 26, opt-in): after a warm-up look, `runs` one-frame looks
 * cycling through the looked-at times, then `runs` looks of all five; each timed end to end by
 * `fin`'s wall clock (the CLI, the RPC, the job and the worker's frame and PNG). Per frame: the
 * one-frame looks' times, and each five-frame look's time over five. At the timeline's own size
 * (1080 × 1920, named: a default look is fitted, #362), `--originals`, as the scenario's look.
 */
async function lookPerf(sd, project, runs) {
  const look = async (at) => {
    const started = Date.now();
    const r = await finAsync(sd, project, ["look", "--size", TIMELINE_SIZE, "--at", at.join(","), "--originals"]);
    if (r.status !== 0) throw new Error(`fin look exited ${r.status}: ${r.text} ${r.stderr}`);
    if (r.json.skipped.length > 0) throw new Error(`skipped in a timed look: ${JSON.stringify(r.json.skipped)}`);
    return Date.now() - started;
  };
  await look(AT);
  const single = [];
  for (let i = 0; i < runs; i++) single.push(await look([AT[i % AT.length]]));
  const perFrame = [];
  for (let i = 0; i < runs; i++) perFrame.push((await look(AT)) / AT.length);
  log(`perf fin look, one frame a look: ${stats(single)}`);
  log(`perf fin look, five frames a look, per frame: ${stats(perFrame)}`);
}

/** The look's job directory's inputs, copied aside for the reference. */
const LOOK_INPUTS = ["snapshot.json", "manifest.json", "params.json", "inputs.json", "inputs.local.json", "svg-checks.json", "template-checks.json"];

/**
 * `fin look --at <at> --size <size> --originals` (`SIZE` unless given) while its job directory is copied aside to
 * `asideDir` (the reference's input), up to three times; answers the look's JSON.
 */
async function lookAside(sd, project, jobs, asideDir, at, size = SIZE.join("x")) {
  for (let attempt = 1; attempt <= 3; attempt++) {
    rmSync(asideDir, { recursive: true, force: true });
    let done = false;
    const pending = finAsync(sd, project, ["look", "--at", at.join(","), "--size", size, "--originals"]).finally(() => (done = true));
    // The template list follows the job: the host writes each size class the look checked mid-job
    // into it, and the replay must draw with that list (6E Task 19).
    const jobDir = await copyJobAside(jobs, asideDir, () => done, LOOK_INPUTS, { follow: ["template-checks.json"] });
    const r = await pending;
    if (r.status !== 0) throw new Error(`fin look exited ${r.status}: ${r.text} ${r.stderr}`);
    if (jobDir) return r.json;
    log(`attempt ${attempt}: the look ended before its job directory could be copied; again`);
  }
  throw new Error("could not copy the look's job directory aside in 3 attempts");
}

/** `reference_render --t5-pngs`: each listed frame of the export against its reference PNG. */
function t5Pngs(file, pairs) {
  const out = cargo(["run", "-q", "--release", "-p", "fin-workers", "--example", "reference_render", "--", "--t5-pngs", file, ...pairs.flat().map(String)]);
  return JSON.parse(out.trim().split("\n").pop());
}

/** The export's frames held at T5 against the reference (6E Task 19): every eighth and the last. */
const exportFrames = (n) => [...Array.from({ length: Math.ceil(n / 8) }, (_, i) => i * 8), n - 1].filter((v, i, a) => a.indexOf(v) === i);

/** Frame `k`'s time at `rate` fps as a canonical rational (`fin`'s grammar: lowest terms). */
function frameAt(k, rate) {
  const gcd = (a, b) => (b === 0 ? a : gcd(b, a % b));
  const g = gcd(k, rate) || 1;
  return rate / g === 1 ? String(k / g) : `${k / g}/${rate / g}`;
}

/** T5's floors (spec §13.2). */
const T5 = { psnr: 38, ssim: 0.97 };

/** Top-level layer kinds of a plan. */
const kindsOf = (plan) => plan.layers.map((l) => l.kind);

// The "layers" scenario (scripts/e2e/layers*.mjs) draws every layer kind 6D renders (6D Task 25):
// generated AV1 clips and an AV1 matte, a PNG, an SVG, a `.cube` LUT and a dotLottie template; a
// graded clip under a dissolve, a blurred `fit cover` image, a nested timeline of the SVG and the
// Lottie graphic, a masked clip, an adjustment layer and popping captions. `fin look` at five times
// skips nothing; plan hashes against `layers-golden/plans.json`; every PNG within T1 of the CPU
// reference that `fin-workers media --replay --reference` (the test-hooks worker) draws over the
// same job directory, whose T0 hashes equal `layers-golden/t0.json`'s entry for the fixtures on
// this machine class (`E2E_LAYERS_BLESS=1` rewrites them, refused under CI). Needs a GPU adapter
// and the warmed font cache (`FIN_FONT_CACHE`), as "look"'s drawn captions. Then (6E Task 19) the project is
// exported with `av1-web` and every eighth frame and the last are held at T5 against the CPU reference.
// Builds the fixture writer and the CPU reference (run with `cargo run`, which finds them built).
export const SCENARIO = { order: 210, builds: FIXTURE_BUILDS };

export async function run() {
  const started = Date.now();
  const cache = realCache();
  if (!cache) return;
  const tmp = scenarioTmp("finisher-e2e-layers-");
  live.tmp = tmp;
  const sd = join(tmp, "server");
  const project = join(tmp, "layers");
  const jobs = join(sd, "jobs");
  let server;
  let ws;
  try {
    step(1, "fixtures: two AV1 clips and an AV1 matte (make_fixture); a PNG, an SVG, a LUT and a dotLottie template written here");
    const clips = makeClips(tmp);
    const stills = writeStills(tmp);
    const fixtures = filesDigest([clips.a, clips.b, clips.matte, stills.png, stills.svg, stills.cube, stills.lottie]);
    log(`fixtures sha256 ${fixtures.slice(0, 16)}… (${machineClass()})`);

    mkdirSync(sd, { recursive: true });
    writeFileSync(join(sd, "settings.json"), JSON.stringify(withAgentsOff({})));
    log(`seeded ${seedFonts(cache, join(sd, "fonts"))} font cache files from ${cache}`);
    server = await startServer(sd, { FIN_FONTS_OFFLINE: "1" });
    const f = (args) => fin(sd, project, args);
    const caps = fin(sd, tmp, ["media", "caps"]);
    if (!caps.gpu) {
      if (process.env.FIN_REQUIRE_GPU === "1") throw new Error("FIN_REQUIRE_GPU=1 but the media worker opened no GPU adapter");
      log("SKIP layers: no GPU adapter (set FIN_GPU, or FIN_REQUIRE_GPU=1 to fail)");
      return;
    }
    log(`adapter ${caps.gpu.backend} ${caps.gpu.deviceType}${caps.gpu.software ? " (software)" : ""}`);

    step(2, "project; assets: the clips, the matte (--matte), the PNG, the SVG, the LUT and the template");
    const created = fin(sd, tmp, ["project", "create", project, "--name", "Layers"]);
    const assets = [clips.a, clips.b, stills.png, stills.svg, stills.cube, stills.lottie].map((p) => f(["asset", "add", p]));
    assertEqual(assets.map((a) => a.resolved.kind), ["media", "media", "image", "svg", "lut", "lottieTemplate"], "asset kinds");
    // Ids carry the device tag (spec 4 §4.9.1): learn it from the first asset, then name the rest.
    const id = tagged(tagOf(assets[0].bindings));
    assertEqual(assets.map((a) => a.bindings.$asset), ["a1", "a2", "a3", "a4", "a5", "a6"].map(id), "asset ids");
    assertEqual(f(["asset", "add", "--matte", clips.matte]).resolved.kind, "matte", "the matte asset");

    step(3, "V1: the graded clip cut under a 0.4 s dissolve");
    assertEqual(f(["clip", "insert", "--no-audio", "--track", "t1", "--asset", id("a1"), "--at", "0", "--dur", "2s"]).bindings.$clip, id("c1"), "c1");
    assertEqual(f(["clip", "insert", "--no-audio", "--track", "t1", "--asset", id("a1"), "--at", "end", "--in", "2s", "--dur", "2s"]).bindings.$clip, id("c2"), "c2");
    f(["transition", "set", "--between", id("c1"), id("c2"), "--kind", "dissolve", "--dur", "0.4s"]);
    f(["effect", "add", id("c1"), "colorAdjust", "--set", "exposure=0.4", "--set", "saturation=1.4"]);
    f(["effect", "add", id("c1"), "lut", "--set", `asset=${id("a5")}`, "--set", "intensity=0.8"]);

    step(4, "V2: the PNG, fit cover, blurred, small in the top half");
    const v2 = f(["track", "add", "--kind", "video"]).bindings.$track;
    const image = f(["image", "insert", "--track", v2, "--asset", id("a3"), "--at", "0", "--dur", "4s"]).bindings.$image;
    f(["param", "set", image, "fit", "cover"]);
    f(["param", "set", image, "transform.scale", "0.4,0.25"]);
    f(["param", "set", image, "transform.position", "-250,-600"]);
    f(["effect", "add", image, "blur", "--set", "radius=6"]);

    step(5, "V3: a nested timeline holding the SVG and the Lottie graphic (its fill slot set)");
    const titles = f(["timeline", "add", "--name", "Titles", "--resolution", "1080x1920"]).bindings.$timeline;
    const tv1 = f(["--timeline", titles, "track", "add", "--kind", "video"]).bindings.$track;
    const tv2 = f(["--timeline", titles, "track", "add", "--kind", "video"]).bindings.$track;
    const svg = f(["image", "insert", "--track", tv1, "--asset", id("a4"), "--at", "0", "--dur", "4s"]).bindings.$image;
    f(["param", "set", svg, "transform.scale", "0.5,0.5"]);
    f(["param", "set", svg, "transform.position", "0,-200"]);
    const graphic = f(["graphic", "insert", "--track", tv2, "--template", id("a6"), "--at", "0", "--slot", "fill=#00ff66"]).bindings.$graphic;
    f(["param", "set", graphic, "transform.scale", "0.8,0.8"]);
    f(["param", "set", graphic, "transform.position", "0,150"]);
    const v3 = f(["track", "add", "--kind", "video"]).bindings.$track;
    const nested = f(["item", "insert", "--track", v3, "--at", "0", "--nested", titles]).bindings.$nested;
    f(["param", "set", nested, "transform.scale", "0.8,0.8"]);

    step(6, "V4: the second clip, small, masked by the matte (choke and feather)");
    const v4 = f(["track", "add", "--kind", "video"]).bindings.$track;
    const masked = f(["clip", "insert", "--no-audio", "--track", v4, "--asset", id("a2"), "--at", "0", "--dur", "4s"]).bindings.$clip;
    f(["param", "set", masked, "transform.scale", "0.5,0.5"]);
    f(["param", "set", masked, "transform.position", "0,550"]);
    const matte = f(["asset", "ls"]).assets?.find((a) => a.kind === "matte")?.id ?? id("a7");
    f(["mask", "set", masked, "--matte", matte, "--choke", "4", "--feather", "12"]);

    step(7, "V5: an adjustment layer over 1–3 s with colorAdjust, committed as one item.insert (no fin command inserts one)");
    const added = f(["track", "add", "--kind", "video"]);
    const v5 = added.bindings.$track;
    ws = await connectWs(server);
    const projectId = created.project.projectId;
    const { rev, generation } = await ws.call("snapshot.get", { projectId, branch: "main" });
    // The schema version `fin` writes: that of its last commit.
    const { schemaVersion } = (await ws.call("tx.get", { projectId, txId: added.txId })).record.tx;
    const op = { op: "item.insert", id: "$adj", track: v5, at: "1", duration: "2", mode: "overwrite", kind: "adjustment" };
    const tx = { txId: `layers-adjustment-${Date.now()}`, author: "e2e", branch: "main", baseRev: rev, schemaVersion, ops: [op] };
    const committed = await ws.call("tx.commit", { projectId, tx, generation });
    const adjustment = committed.bindings?.$adj ?? f(["status"]).timelines?.[0]?.tracks?.find((t) => t.id === v5)?.items?.[0];
    if (typeof adjustment !== "string") throw new Error(`the adjustment layer's id is unknown: ${JSON.stringify(committed)}`);
    // The layer is another author's commit (`e2e`): `fin` reads the branch before editing it, or
    // its edit is refused CHANGED_SINCE_SEEN (seen revisions, D41, #303).
    f(["view"]);
    f(["effect", "add", adjustment, "colorAdjust", "--set", "contrast=0.25", "--set", "temperature=-0.3"]);

    step(8, "C1: the captions in a style that pops the active word, their face cached");
    const c1 = f(["track", "add", "--kind", "caption"]).bindings.$track;
    const style = f(["style", "add", "--name", "Pop", "--from", "preset:bold", "--set", "animation=pop"]).bindings.$style;
    writeFileSync(join(project, "words.json"), JSON.stringify(WORDS));
    const imported = f(["caption", "import", "--track", c1, "--words", "words.json", "--style", style]);
    const keys = imported.resolved.fonts.planned.map((p) => p.key);
    const cached = (st) => keys.every((k) => st.files.find((x) => x.keys.includes(k))?.cache.kind === "cached");
    await waitFor("the caption faces cached", () => cached(f(["fonts", "status"])) || undefined, 15_000, () => `: ${JSON.stringify(f(["fonts", "status"]).files.map((x) => [x.keys, x.cache.kind]))}`, 200);

    step(9, `fin eval frame at ${AT.join(", ")}: every kind is in the plans, the nested group holds the SVG and the graphic, the word pops`);
    const plans = AT.map((at) => f(["eval", "frame", "--at", at]).plan);
    assertEqual(plans.map(kindsOf), KINDS, "layer kinds per time");
    for (const plan of plans) {
      const group = plan.layers.find((l) => l.kind === "nested");
      assertEqual(group.children.map((l) => l.kind), ["image", "graphic"], "the nested group's children");
      const clip = plan.layers.find((l) => l.item === id("c1") || l.item === id("c2"));
      if (clip.item === id("c1")) assertEqual(clip.effects.map((e) => e.kind), ["colorAdjust", "lut"], "c1's effects");
      assertEqual(plan.layers.find((l) => l.item === masked).mask?.matte, matte, "the masked clip's matte");
    }
    const pop = plans[0].layers.find((l) => l.kind === "caption").caption.words.find((w) => w.text === "layer");
    if (!(pop.scale > 1.149)) throw new Error(`the popping word's scale at its peak: ${JSON.stringify(pop)}`);

    step(10, `fin look --at ${AT.join(",")} --size ${SIZE.join("x")} --originals: nothing skipped`);
    const asideDir = join(tmp, "aside");
    const lookStarted = Date.now();
    const result = await lookAside(sd, project, jobs, asideDir, AT);
    log(`fin look: ${AT.length} frames in ${((Date.now() - lookStarted) / 1000).toFixed(1)}s`);
    assertEqual(result.skipped, [], "skipped");
    assertEqual(result.stills.map((fr) => [fr.width, fr.height]), AT.map(() => SIZE), "frame sizes");

    step(11, "the plans equal plans.json (fin eval frame, tags as <tag>), grouped as the look's plan hashes");
    if (!blessing() && !existsSync(join(GOLDEN_DIR, "plans.json"))) throw new Error("no golden layers-golden/plans.json (run with E2E_LAYERS_BLESS=1 to write it)");
    checkGolden("plans.json", planGolden((at) => plans[AT.indexOf(at)], AT, result.stills.map((fr) => fr.planDigest)), { dir: GOLDEN_DIR, bless: blessing(), plans });

    step(12, "the CPU reference over the same job directory (fin-workers media --replay --reference): T1 for every frame, T0 hashes");
    mkdirSync(join(asideDir, "out"), { recursive: true });
    const referenceStarted = Date.now();
    const reference = replayReference(asideDir);
    log(`the reference: ${AT.length} frames in ${((Date.now() - referenceStarted) / 1000).toFixed(1)}s`);
    assertEqual(reference.skipped, [], "the reference's skipped");
    assertEqual(reference.frames.map((fr) => fr.plan), result.stills.map((fr) => fr.planDigest), "the reference's plan hashes");
    const compared = comparePairs(reference.frames.map((fr, i) => [join(asideDir, "out", fr.file), result.stills[i].path]));
    for (const [i, c] of compared.entries()) {
      if (!c.t1.pass) throw new Error(`T1 at ${AT[i]}: ${JSON.stringify(c.t1)}`);
    }
    log(`T1 worst: PSNR ${Math.min(...compared.map((c) => c.t1.psnr ?? Infinity)).toFixed(1)} dB, max |Δ| ${Math.max(...compared.map((c) => c.t1.maxAbs))}`);
    // `E2E_LAYERS_PNG=<dir>` keeps the frames and the reference's for a look by eye.
    if (process.env.E2E_LAYERS_PNG) {
      mkdirSync(process.env.E2E_LAYERS_PNG, { recursive: true });
      for (const [i, fr] of result.stills.entries()) {
        copyFileSync(fr.path, join(process.env.E2E_LAYERS_PNG, `look-${i}.png`));
        copyFileSync(join(asideDir, "out", reference.frames[i].file), join(process.env.E2E_LAYERS_PNG, `reference-${i}.png`));
      }
    }
    const t0 = compared.map((c, i) => ({ at: AT[i], blake3: c.blake3 }));
    if (new Set(t0.map((x) => x.blake3)).size !== AT.length) throw new Error(`two looked-at times drew the same frame: ${JSON.stringify(t0)}`);
    checkT0(t0, fixtures);

    step(13, "fin render --template av1-web: the layers project exported, nothing refused or skipped; its frames within T5 of the CPU reference (every eighth and the last)");
    const renderStarted = Date.now();
    const exported = f(["render", "--template", "av1-web", "--json"]);
    log(`fin render: ${exported.frames} frames in ${((Date.now() - renderStarted) / 1000).toFixed(1)}s`);
    // The project sounds nothing: the loudness target is the only warning it may carry.
    assertEqual(exported.warnings.map((w) => w.code).filter((c) => c !== "LOUDNESS_TARGET_UNREACHABLE"), [], "the export's warnings");
    const n = exported.frames;
    const picked = exportFrames(n);
    const times = picked.map((k) => frameAt(k, 30));
    const asideExport = join(tmp, "aside-export");
    // At the timeline's own size, the export's picture (`av1-web` exports at the timeline's size).
    const refLook = await lookAside(sd, project, jobs, asideExport, times, TIMELINE_SIZE);
    assertEqual(refLook.skipped, [], "the export frames' look skipped");
    mkdirSync(join(asideExport, "out"), { recursive: true });
    const refs = replayReference(asideExport);
    assertEqual(refs.skipped, [], "the export frames' reference skipped");
    const t5 = t5Pngs(join(project, exported.file.path), picked.map((k, i) => [k, join(asideExport, "out", refs.frames[i].file)]));
    assertEqual(t5.decoded, n, "frames decoded");
    for (const fr of t5.frames) {
      const psnr = fr.psnr ?? Infinity;
      if (!(psnr >= T5.psnr && fr.ssim >= T5.ssim)) throw new Error(`T5 of the export's frame ${fr.n}: PSNR ${psnr} dB, SSIM ${fr.ssim}`);
    }
    log(`T5 of the export: ${t5.frames.length} frames, worst PSNR ${Math.min(...t5.frames.map((x) => x.psnr ?? Infinity)).toFixed(2)} dB, worst SSIM ${Math.min(...t5.frames.map((x) => x.ssim)).toFixed(4)}`);

    const perfRuns = Number(process.env.E2E_LAYERS_PERF ?? 0);
    if (perfRuns > 0) {
      step(14, `E2E_LAYERS_PERF=${perfRuns}: warm fin look at the timeline's full size`);
      await lookPerf(sd, project, perfRuns);
    }

    log(`PASS layers in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    try {
      ws?.close();
      if (server) await stopServer(server);
    } finally {
      removeTmp(tmp);
    }
  }
}
