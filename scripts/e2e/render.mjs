// The "render" scenario (6E Task 18, spec §9): `fin render` end to end through finisherd's real
// `media.render` worker. A 640×360 30 fps project of generated AV1 clips (a CFR clip with three
// flash frames, and a portrait-coded VFR clip tagged 90° that fills the frame), a 1 kHz beep WAV
// aligned to the flashes, a dissolve, a `multiply` overlay and a retimed `frameBlend: blend`
// clip of a grey-ramp clip (each frame a known flat luma) is checked (`--check`), then exported with `av1-web`: the report against
// `render-golden/` (`plans.json` exactly, `report.json` within tolerances: SVT-AV1 is not
// bit-exact run to run, Decision 14), and the file decoded by `fin-workers`' `reference_render
// --export` over a copy of the job's `in/`: T5 on every frame, the frame ids against the
// nearest-frame rule re-derived here, each blended frame's luma against the pair and weight the
// blend rule (6D Decision 26, written out in `render-lib.mjs`) gives, and the A/V offset of each
// flash/beep pair (≤ 1 ms). Then
// the H.264 template: on an OS that exports it (macOS: VideoToolbox and AudioToolbox; Windows:
// Microsoft's H.264 MFT and Media Foundation's AAC; 6E Tasks 20–21) a `social-9x16-1080p`
// export whose report names those encoders and the level, T5 on every decoded frame of it and
// its `job.done` encoder; elsewhere refused (`EXPORT_TEMPLATE_UNSUPPORTED`). Then
// the reel export (`render-reel.mjs`, 6E Task 19: decodable clips, a caption, the Lottie graphic
// and music; frame ids exact, −14 LUFS ± 0.1 LU; it needs the warmed font cache, `FIN_FONT_CACHE`).
// Then the refusals: `--out` into
// `.finisher/`, a trusted project `PreRender` hook that blocks (`HOOK_BLOCKED`); a long render
// cancelled with `fin job cancel` (no file at the destination); a proxied clip's original moved
// away (`ORIGINALS_MISSING` from `--check` and from `fin render`, exit 3, while `fin look` still
// draws it from the proxy with an `originalOffline` notice, skipping nothing and matching the
// look of the original) and restored with a new mtime (unchanged: the fingerprint has no mtime),
// then with a byte more (`ASSET_CHANGED`); and the journal's `job.done` (`media.encoder` names `svt-av1`) with the leak
// grep over `events/`. `E2E_RENDER_BLESS=1` rewrites the goldens (refused under CI). Needs a GPU
// adapter (`FIN_GPU`); without one the scenario is skipped, unless `FIN_REQUIRE_GPU=1`.
import { spawnSync } from "node:child_process";
import { appendFileSync, copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT, assertEqual, fin, finRaw, live, log, removeTmp, scenarioTmp, startServer, stopServer, waitFor } from "./lib.mjs";
import { trustProject } from "./hooks-lib.mjs";
import { copyJobAside, finAsync, machineClass, nearestFrame, readPng, vfrPts } from "./look-lib.mjs";
import { AV_MAX_S, avOffsets, beepOnsets, beepWav, blendPair, blendedLuma, checkRenderGolden, flashFrames, h264ExportEncoders, namesPluginAndAv1Web, platformTemplateMode, psnrRgb, qualityOutcome, qualityWaitMs, readF32, runsH264Export, t5Failures, t5Worst } from "./render-lib.mjs";
import { withAgentsOff } from "./cli-guard.mjs";
import { tagOf, tagged, untag } from "./ids.mjs";
import { digest, planGolden } from "./reel-lib.mjs";
import { realCache, seedFonts } from "./reel-real.mjs";
import { reelExport } from "./render-reel.mjs";
import { FIXTURE_BUILDS } from "./scenarios.mjs";

const HOOK = join(ROOT, "scripts", "e2e", "fixtures", "hooks", "hook.mjs");
/** The CFR clip's flash frames: timeline frames too (it starts the timeline from its frame 0), clear of the dissolve. */
const FLASHES = [6, 30, 51];
/** The timeline: 640×360 at 30 fps, 4 s. */
const RATE = [30, 1];
const FRAMES = 120;

/** Frame `k`'s time at `rate` fps, as `fin` takes it: a rational in lowest terms. */
export function frameTime(k, rate) {
  const gcd = (a, b) => (b === 0 ? a : gcd(b, a % b));
  const g = gcd(k, rate);
  return k % rate === 0 ? String(k / rate) : `${k / g}/${rate / g}`;
}
/** Frames whose picture mixes two sources: the dissolve around the cut at frame 60, then the blended clip from 3 s. */
const DISSOLVE = [54, 66];
const BLENDED = 90;
/**
 * The blended clip: `c.mp4` (`make_fixture --grey 20,12`: frame i flat at luma 20 + 12i) from
 * its frame 6 at 2/5 speed for the last 30 frames. A blended frame's mean luma is then the pair's
 * mix, quantised to whole codes by the pipeline (two roundings: RGB8, then Y): within 1 code. A
 * pair shifted by a frame moves it 12 codes, a flipped weight (w for 1 − w) 2.4 or 7.2, the
 * nearest frame for the pair 2.4 or 4.8.
 */
const GREY = [20, 12];
const BLEND_CLIP = { fps: 30, rate: 30, speed: [2, 5], inFrame: 6, durFrames: FRAMES - BLENDED };
/** How far a blended frame's decoded mean luma may sit from the mix (codes). */
const BLEND_TOL = 1;

const need = (ok, what) => {
  if (!ok) throw new Error(what);
};

/** Runs a `cargo` command in the repository (the examples the e2e built); throws with its output on failure. */
function cargo(args) {
  const r = spawnSync("cargo", args, { cwd: ROOT, encoding: "utf8", maxBuffer: 256 << 20 });
  if (r.status !== 0) throw new Error(`cargo ${args.join(" ")} failed (exit ${r.status}): ${r.stderr}`);
  return r.stdout;
}

const makeFixture = (out, ...opts) => cargo(["run", "-q", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", out, ...opts]);

/** `a.mp4` (640×360 CFR, 90 frames, flashes), `b.mp4` (360×640 VFR tagged 90°, 60 frames), `c.mp4` (640×360 grey ramp, 40 frames: enough for the 1 s insert at speed 1 before the retime) and `beeps.wav` (4 s). */
function makeFixtures(dir) {
  makeFixture(join(dir, "a.mp4"), "--size", "640x360", "--rate", "30", "--frames", "90", "--seed", "1", "--flash", FLASHES.join(","));
  makeFixture(join(dir, "b.mp4"), "--size", "360x640", "--rate", "30", "--frames", "60", "--vfr", "--rotate", "90", "--seed", "2");
  makeFixture(join(dir, "c.mp4"), "--size", "640x360", "--rate", "30", "--frames", "40", "--grey", GREY.join(","));
  // Each beep starts on its flash frame's first sample: frame n at n/30 s is sample 1600 n.
  writeFileSync(join(dir, "beeps.wav"), beepWav(4, FLASHES.map((n) => n * 1600)));
}

/** A `fin` refusal: exit `status` with `code`; answers the error. */
function refused(r, status, code, what) {
  const e = r.json?.error;
  need(r.status === status && e?.code === code, `${what}: expected ${code} (exit ${status}), got exit ${r.status}: ${r.text} ${r.stderr}`);
  return e;
}

/** The assets a refusal lists: `details.assets[].asset`, or its `details.refusals`' ones. */
const assetsOf = (e) => [...(e.details?.assets ?? []), ...(e.details?.refusals ?? []).flatMap((x) => x.details?.assets ?? [])].map((a) => a.asset);

/** The CPU oracle over a job directory and the file it exported. */
function oracle(jobDir, file, audioOut) {
  const out = cargo(["run", "-q", "--release", "-p", "fin-workers", "--example", "reference_render", "--", jobDir, "--export", file, "--audio-out", audioOut]);
  return JSON.parse(out.trim().split("\n").pop()).export;
}

/** `reference_render --regions`: the mean Y, U and V of each `<n>:<x>,<y>,<w>,<h>` of the export at `file`. */
function regions(file, specs) {
  const out = cargo(["run", "-q", "--release", "-p", "fin-workers", "--example", "reference_render", "--", "--regions", file, ...specs]);
  return JSON.parse(out.trim().split("\n").pop()).regions;
}

/**
 * Runs `fin <args> --json` while copying its job directory aside to `aside` (the oracle's input),
 * up to three times (`--overwrite` from the second); answers the report.
 */
async function renderAside(sd, project, jobs, aside, args) {
  for (let attempt = 1; attempt <= 3; attempt++) {
    rmSync(aside, { recursive: true, force: true });
    let done = false;
    const pending = finAsync(sd, project, [...args, "--json", ...(attempt > 1 ? ["--overwrite"] : [])]).finally(() => (done = true));
    const jobDir = await copyJobAside(jobs, aside, () => done);
    const r = await pending;
    need(r.status === 0, `fin ${args.join(" ")} exited ${r.status}: ${r.text} ${r.stderr}`);
    if (jobDir) return r.json;
    log(`attempt ${attempt}: the render ended before its job directory could be copied; again`);
  }
  throw new Error("could not copy the render's job directory aside in 3 attempts");
}

/** Where step 5's H.264 export goes (in the project). */
const H264_OUT = "social-h264.mp4";

/**
 * The H.264 export on an OS that has it: `social-9x16-1080p` (1080×1920, the 640×360 timeline
 * letterboxed) through this OS's H.264 and AAC export encoders, High 4.0 (Table A-1 for
 * 1080×1920 at 30 fps and 12 Mb/s), no fallback; T5 on every frame the oracle decodes (with the
 * platform's decoders: no software decoder of ours reads H.264). Answers the report.
 */
async function h264Export(sd, project, jobs, tmp) {
  const aside = join(tmp, "aside-h264");
  const report = await renderAside(sd, project, jobs, aside, ["render", "--template", "social-9x16-1080p", "--out", H264_OUT]);
  const file = join(project, report.file.path);
  need(!report.file.external && existsSync(file) && statSync(file).size === report.bytes, `the H.264 export at ${file}: ${JSON.stringify(report.file)}`);
  const want = h264ExportEncoders(process.platform);
  need(want, `no H.264 export encoders are known for ${process.platform}`);
  const v = report.video;
  assertEqual([v.codec, v.encoderName, v.class, v.level, report.audio.codec, report.audio.encoderName], ["h264", want.video, "os", 40, "aac", want.audio], "the H.264 report");
  assertEqual([report.frames, report.verify.frames, report.dimensions, report.fellBack], [FRAMES, FRAMES, { width: 1080, height: 1920 }, []], "the H.264 export");
  const o = oracle(aside, file, join(tmp, "left-h264.f32"));
  assertEqual([o.frames.length, o.rangeFrames, o.size], [FRAMES, FRAMES, [1080, 1920]], "decoded H.264 frames");
  const bad = t5Failures(o.frames);
  need(bad.length === 0, `H.264 T5 fails on ${bad.length} frames: ${JSON.stringify(bad.slice(0, 5))}`);
  const worst = t5Worst(o.frames);
  log(`H.264 through ${v.encoderName} (hw ${v.hw}) + ${report.audio.encoderName}: ${report.bytes} bytes, T5 worst PSNR ${worst.psnr[0].toFixed(2)} dB (frame ${worst.psnr[1]}), SSIM ${worst.ssim[0].toFixed(4)} (frame ${worst.ssim[1]})`);
  return report;
}

/**
 * macOS (OD4, 6E Task 31): VideoToolbox's hardware H.264 encoder exports only once it passed
 * this machine's quality check, so step 5 asks for the check (`fin media caps --requalify`) and
 * waits until its result is recorded: the step then tests a qualified export, not a race with
 * the check `finisherd` starts on its own. A software VideoToolbox session (`hw: false`, a VM)
 * needs no check. A failed check fails the step, and so does a check job that ends without a
 * verdict (a worker crash, an open, encode, hang or decode error) at once, with the job's error
 * (#286): the job `--requalify` names, a new one or the one already running. The step's own
 * wait ends before the scenario's deadline (counted from `started`), so its message prints.
 */
async function requalified(sd, tmp, started) {
  const vt = (caps) => (caps.encoders ?? []).find((e) => e.backend === "videotoolbox" && e.codec === "h264");
  const asked = fin(sd, tmp, ["media", "caps", "--requalify"]);
  const row = vt(asked);
  if (row === undefined || !(row.hw || row.class === "gpu")) {
    log(`no hardware VideoToolbox H.264 encoder to check (${row === undefined ? "none" : "a software session"})`);
    return;
  }
  const job = asked.requalifying;
  let last = row;
  const outcome = () => {
    last = vt(fin(sd, tmp, ["media", "caps"])) ?? last;
    return qualityOutcome(last, job === undefined ? undefined : fin(sd, tmp, ["job", "show", job]));
  };
  // Out of time: the last answer's VideoToolbox row says why (no result yet, or none kept).
  const done = await waitFor("VideoToolbox's export quality check", outcome, qualityWaitMs(process.env, Date.now() - started), () => `; the last answer's VideoToolbox row: ${JSON.stringify(last)}`, 2_000);
  need(done.error === undefined, done.error);
  const q = done.quality;
  need(q.pass, `VideoToolbox failed this machine's export quality check: ${JSON.stringify(q)}`);
  log(`VideoToolbox qualified: worst PSNR ${q.psnr.toFixed(2)} dB, SSIM ${q.ssim.toFixed(4)}`);
}

/** The frame id the nearest-frame rule picks at timeline frame `n`, or `undefined` where none is readable (flash, dissolve, blend). */
function expectedId(n) {
  if (FLASHES.includes(n) || (n >= DISSOLVE[0] && n <= DISSOLVE[1]) || n >= BLENDED) return undefined;
  // c1: the CFR clip from 0, its frame n. c2: the VFR clip at 2 s from 1 s (tick 30) into the file.
  if (n < 60) return { field: "id", want: nearestFrame(Array.from({ length: 90 }, (_, i) => i), n) };
  return { field: "idTurned", want: nearestFrame(vfrPts(60), 30 + (n - 60)) };
}

const timed = async (n, text, work) => {
  const t = Date.now();
  log(`step ${n}: ${text}`);
  const value = await work();
  log(`step ${n}: ${((Date.now() - t) / 1000).toFixed(1)}s`);
  return value;
};

// The "render" scenario (scripts/e2e/render*.mjs) exports a project of generated AV1 clips (flash
// frames, a VFR clip tagged 90°), a beep WAV, a dissolve, a multiply overlay and a blended retimed
// clip with `fin render` through the real media worker (6E Task 18): the report against
// `render-golden/` (`E2E_RENDER_BLESS=1` rewrites it, refused under CI), T5, frame ids and the A/V
// offset by `reference_render --export`, the H.264 template on this OS, `--out` into `.finisher/`,
// a blocking `PreRender` hook, a cancelled long render, `ORIGINALS_MISSING` while `fin look` draws
// from the proxy, `ASSET_CHANGED`, and the journal's `job.done` and leak grep. Needs a GPU adapter.
// Builds the fixture writer and the CPU reference (run with `cargo run`, which finds them built).
export const SCENARIO = { order: 200, builds: FIXTURE_BUILDS };

export async function run() {
  const started = Date.now();
  const tmp = scenarioTmp("finisher-e2e-rend-");
  live.tmp = tmp;
  const sd = join(tmp, "server");
  const project = join(tmp, "film");
  const jobs = join(sd, "jobs");
  let server;
  try {
    mkdirSync(sd, { recursive: true });
    writeFileSync(join(sd, "settings.json"), JSON.stringify(withAgentsOff({ fonts: { autoFetch: false } })));
    // The reel export's caption face (step 4b, 6E Task 19) comes from the warmed font cache.
    const fonts = realCache();
    if (fonts) log(`seeded ${seedFonts(fonts, join(sd, "fonts"))} font cache files from ${fonts}`);
    server = await startServer(sd);
    const caps = fin(sd, tmp, ["media", "caps"]);
    if (!caps.gpu) {
      if (process.env.FIN_REQUIRE_GPU === "1") throw new Error("FIN_REQUIRE_GPU=1 but the media worker opened no GPU adapter");
      log("SKIP render: no GPU adapter (set FIN_GPU, or FIN_REQUIRE_GPU=1 to fail)");
      return;
    }
    const f = (args) => fin(sd, project, args);
    const fr = (args) => finRaw(sd, project, args);

    // Ids carry the device tag (spec 4 §4.9.1), learnt from the first asset in step 1.
    let id;
    const created = await timed(1, "project: two generated AV1 clips, a beep WAV, a dissolve, a multiply overlay, a blended retimed clip", () => {
      const created = fin(sd, tmp, ["project", "create", project, "--name", "Film"]);
      makeFixtures(project);
      f(["timeline", "set", "tl1", "resolution", "640x360"]);
      const assets = ["a.mp4", "b.mp4", "beeps.wav", "c.mp4"].map((n) => f(["asset", "add", n]));
      assertEqual(assets.map((a) => a.resolved.kind), ["media", "media", "media", "media"], "asset kinds");
      id = tagged(tagOf(assets[0].bindings));
      assertEqual(assets.map((a) => a.bindings.$asset), ["a1", "a2", "a3", "a4"].map(id), "asset ids");
      f(["clip", "insert", "--track", "t1", "--asset", id("a1"), "--at", "0", "--dur", "2s"]);
      f(["clip", "insert", "--track", "t1", "--asset", id("a2"), "--at", "2s", "--in", "1s", "--dur", "1s"]);
      assertEqual(f(["transition", "set", "--between", id("c1"), id("c2"), "--kind", "dissolve", "--dur", "0.2s"]).bindings.$transition, id("tr1"), "the dissolve");
      // 1 s of the grey ramp from its frame 6 (0.2 s) at 2/5 speed, each output frame a blend of the two source frames around it.
      assertEqual(f(["clip", "insert", "--track", "t1", "--asset", id("a4"), "--at", "3s", "--in", "0.2s", "--dur", "1s"]).bindings.$clip, id("c3"), "the blended clip");
      f(["param", "set", id("c3"), "speed", "2/5"]);
      f(["param", "set", id("c3"), "frameBlend", "blend"]);
      const v2 = f(["track", "add", "--kind", "video"]).bindings.$track;
      const over = f(["clip", "insert", "--track", v2, "--asset", id("a2"), "--at", "0.5s", "--in", "0", "--dur", "1.5s"]).bindings.$clip;
      f(["param", "set", over, "blend", "multiply"]);
      // Small and centred: clear of the frame-id corners and of most of a flash.
      f(["param", "set", over, "transform.scale", "0.3,0.3"]);
      const a1 = f(["track", "add", "--kind", "audio"]).bindings.$track;
      f(["clip", "insert", "--track", a1, "--asset", id("a3"), "--at", "0", "--dur", "4s"]);
      assertEqual(f(["status"]).timelines.map((tl) => tl.end), ["4"], "timeline length");
      return created;
    });

    await timed(2, "fin render --check with every original present: clean", () => {
      const r = fr(["render", "--check", "--template", "av1-web"]);
      need(r.status === 0, `--check refused: ${r.text} ${r.stderr}`);
      const refusals = r.json?.preflight?.refusals ?? r.json?.refusals ?? [];
      assertEqual(refusals, [], "preflight refusals");
    });

    const { report, aside } = await timed(3, "fin render --template av1-web --json: the report against render-golden/", async () => {
      const asideDir = join(tmp, "aside");
      return { report: await renderAside(sd, project, jobs, asideDir, ["render", "--template", "av1-web"]), aside: asideDir };
    });
    const file = join(project, report.file.path);
    need(!report.file.external && existsSync(file) && statSync(file).size === report.bytes, `the export at ${file}: ${JSON.stringify(report.file)}`);
    assertEqual([report.frames, report.verify.frames, report.templateRef.name, report.video.encoderName, report.audio.encoderName], [FRAMES, FRAMES, "@finisher/formats:av1-web", "svt-av1", "libopus"], "the report");
    need(report.avOffsetSamples <= 0.5, `avOffsetSamples ${report.avOffsetSamples}`);
    log(`report: ${report.bytes} bytes, verify PSNR ${report.verify.first.psnr?.toFixed(2) ?? "∞"}/${report.verify.last.psnr?.toFixed(2) ?? "∞"} dB, loudness Δ ${report.verify.loudnessLu?.toFixed(4)} LU, mix ${report.digests.mixDigest.slice(0, 12)}…, render ${report.digests.render.slice(0, 12)}…`);
    // The report's plan hashes (its samples, `digests.planDigest`, stored `plan`, #771) cover
    // device-tagged ids, random per run (spec 4 §4.9.1): the goldens pin the plans `fin eval frame`
    // gives with tags as `<tag>` instead, the samples grouped as the report's hashes,
    // `digests.planDigest` over every exported frame.
    assertEqual(report.range, { from: "0", to: "4" }, "the export's range");
    const evalPlan = (at) => fin(sd, project, ["eval", "frame", "--at", at]).plan;
    const pinned = {
      ...report,
      planSamples: planGolden(evalPlan, report.planSamples.map((s) => s.at), report.planSamples.map((s) => s.blake3)),
      digests: { ...report.digests, planDigest: digest(Array.from({ length: FRAMES }, (_, k) => untag(evalPlan(frameTime(k, 30))))) },
    };
    checkRenderGolden(pinned, machineClass(), { note: log });

    await timed(4, "the file decoded against the CPU reference: T5 per frame, frame ids, A/V offset", () => {
      const audioOut = join(tmp, "left.f32");
      const o = oracle(aside, file, audioOut);
      assertEqual([o.frames.length, o.rangeFrames, o.size], [FRAMES, FRAMES, [640, 360]], "decoded frames");
      assertEqual(o.skipped, [], "layers the reference skipped");
      const bad = t5Failures(o.frames);
      need(bad.length === 0, `T5 fails on ${bad.length} frames: ${JSON.stringify(bad.slice(0, 5))}`);
      const worst = t5Worst(o.frames);
      log(`T5 worst: PSNR ${worst.psnr[0].toFixed(2)} dB (frame ${worst.psnr[1]}), SSIM ${worst.ssim[0].toFixed(4)} (frame ${worst.ssim[1]})`);
      let checked = 0;
      for (const fr of o.frames) {
        const e = expectedId(fr.n);
        if (!e) continue;
        assertEqual(fr[e.field], e.want, `frame id at frame ${fr.n} (${e.field})`);
        checked++;
      }
      log(`frame ids: ${checked} frames equal the nearest-frame rule`);
      // The blended clip, judged without the code under test: the pair and weight of the rule, the ramp's known lumas.
      let worstBlend = [0, -1];
      let mixed = 0;
      for (const fr of o.frames.filter((x) => x.n >= BLENDED)) {
        const pair = blendPair(fr.n - BLENDED, BLEND_CLIP);
        const want = blendedLuma(pair, ...GREY);
        const d = Math.abs(fr.meanY - want);
        need(d <= BLEND_TOL, `blended frame ${fr.n}: mean luma ${fr.meanY.toFixed(3)}, the mix of source frames ${pair.a} and ${pair.b} at ${pair.w.toFixed(3)} is ${want.toFixed(3)} (± ${BLEND_TOL})`);
        if (d > worstBlend[0]) worstBlend = [d, fr.n];
        if (pair.w > 0) mixed++;
      }
      need(mixed >= 20, `only ${mixed} blended frames mix two sources`);
      log(`blended frames: ${FRAMES - BLENDED} lumas equal the rule's mix (${mixed} mix two frames), worst Δ ${worstBlend[0].toFixed(3)} at frame ${worstBlend[1]}`);
      log(`blended Δ: ${o.frames.filter((x) => x.n >= BLENDED).map((x) => { const p = blendPair(x.n - BLENDED, BLEND_CLIP); return `${p.w.toFixed(1)}:${(x.meanY - blendedLuma(p, ...GREY)).toFixed(2)}`; }).join(" ")}`);
      // Before the blended clip: its ramp frames are judged above, and the brightest pass 200.
      const flashes = flashFrames(o.frames.filter((x) => x.n < BLENDED).map((x) => x.meanY));
      assertEqual(flashes, FLASHES, "flash frames");
      const left = readF32(audioOut);
      assertEqual(left.length, report.verify.samples, "decoded samples");
      const pairs = avOffsets(flashes, beepOnsets(left, 2400), RATE);
      for (const p of pairs) need(Math.abs(p.offset) <= AV_MAX_S, `A/V offset at frame ${p.frame}: ${(p.offset * 1e3).toFixed(4)} ms (≤ 1 ms)`);
      log(`A/V offsets: ${pairs.map((p) => `${(p.offset * 1e3).toFixed(4)} ms`).join(", ")}`);
    });

    if (fonts) {
      await timed("4b", "the reel export (6E Task 19): clips with frame ids, a caption, the Lottie graphic and music exported; ids exact, −14 LUFS ± 0.1 LU", () =>
        reelExport({ sd, tmp, jobs, fin, finRaw, renderAside, oracle, regions, makeFixture, waitFor, need }),
      );
    } else log("step 4b: the reel export skipped (no warmed font cache: FIN_FONT_CACHE; FIN_REQUIRE_FONTS=1 fails instead)");

    const h264 = await timed(5, "fin render --template social-9x16-1080p: the H.264 export on macOS, supported on Windows (#234), else refused", async () => {
      const mode = platformTemplateMode(process.platform);
      if (process.platform === "darwin") await requalified(sd, tmp, started);
      const r = fr(["render", "--template", "social-9x16-1080p", "--check"]);
      if (mode === "export" || (mode === "either" && r.status === 0)) {
        need(r.status === 0, `FIN_REQUIRE_PLATFORM_CODECS=1: the H.264 export (Batch G) is refused here: ${r.text}`);
        if (runsH264Export(process.platform)) return h264Export(sd, project, jobs, tmp);
        // Windows: the real export has never run there; it waits for the first Windows run (#234).
        log("the H.264 template is supported here");
        return undefined;
      }
      const e = refused(r, 5, "EXPORT_TEMPLATE_UNSUPPORTED", "the H.264 template");
      need(namesPluginAndAv1Web(e), `the refusal names neither the codec plugin nor av1-web: ${JSON.stringify(e)}`);
      // The real submission is refused the same way, and nothing is submitted.
      refused(fr(["render", "--template", "social-9x16-1080p"]), 5, "EXPORT_TEMPLATE_UNSUPPORTED", "the H.264 render");
      return undefined;
    });

    await timed(6, "--out into .finisher/ is refused", () => {
      const e = refused(fr(["render", "--template", "av1-web", "--out", ".finisher/x.mp4"]), 3, "EXPORT_DESTINATION", "--out .finisher/x.mp4");
      need(["protected", "name"].includes(e.details?.reason), `EXPORT_DESTINATION reason: ${JSON.stringify(e.details)}`);
      need(!existsSync(join(project, ".finisher", "x.mp4")), "a file landed in .finisher/");
    });

    await timed(7, "a long render cancelled with fin job cancel: no file at the destination", () => longCancelled(sd, project, f, fr, id("a1")));

    await timed(8, "a trusted project PreRender hook that blocks: HOOK_BLOCKED, no job", async () => {
      copyFileSync(HOOK, join(project, "hook.mjs"));
      const hooksFile = join(project, "finisher.hooks.json");
      writeFileSync(hooksFile, `${JSON.stringify({ hooks: [{ id: "no-export", event: "PreRender", run: ["node", "hook.mjs", "--reply", "block:exports are frozen"], file: "hook.mjs" }] }, null, 2)}\n`);
      const { trusted } = await trustProject(server, created.project.projectId);
      need(typeof trusted.hooksHash === "string" && trusted.hooksHash !== "none", `trust answered ${JSON.stringify(trusted)}`);
      const before = f(["job", "ls", "--kind", "media.render"]).jobs.length;
      const e = refused(fr(["render", "--template", "av1-web", "--out", "blocked.mp4"]), 7, "HOOK_BLOCKED", "the blocked render");
      assertEqual([e.details?.hook, e.details?.event], ["no-export", "PreRender"], "the blocking hook");
      assertEqual(f(["job", "ls", "--kind", "media.render"]).jobs.length, before, "no job submitted");
      need(!existsSync(join(project, "blocked.mp4")), "the blocked render left a file");
      rmSync(hooksFile);
    });

    await timed(9, "a proxied clip's original moved away: ORIGINALS_MISSING (exit 3) while fin look draws from the proxy", () => {
      const a2 = id("a2");
      const made = f(["media", "proxy", a2, "--tier", "1080"]);
      assertEqual(made.state, "ready", "the proxy of a2");
      // At 2.5 s only c2 (the VFR clip, a2) is in the frame: the look of the original first.
      const online = f(["look", "--at", "2.5s", "--originals", "--out", join(tmp, "look-online")]);
      assertEqual([online.stills[0].source, online.skipped], ["original", []], "the look of the original");
      renameSync(join(project, "b.mp4"), join(tmp, "b-away.mp4"));
      // A new `--out`: the first export's default destination exists, and its refusal would come
      // first (`--overwrite` is refused on Windows at the preflight, #1057).
      for (const args of [["render", "--check", "--template", "av1-web", "--out", "offline.mp4"], ["render", "--template", "av1-web", "--out", "offline.mp4"]]) {
        const e = refused(fr(args), 3, "ORIGINALS_MISSING", `fin ${args.join(" ")}`);
        need(assetsOf(e).includes(a2), `ORIGINALS_MISSING does not list a2: ${JSON.stringify(e)}`);
      }
      const look = f(["look", "--at", "2.5s", "--out", join(tmp, "look-offline")]);
      const notices = look.stills[0].notices ?? [];
      need(notices.some((n) => n.asset === a2 && n.reason === "originalOffline"), `fin look did not draw a2 from its proxy: ${JSON.stringify(look.stills[0])}`);
      // The notice is said before the proxy is decoded: the layer must also be drawn, and be the clip.
      assertEqual([look.stills[0].source, look.skipped], ["proxy", []], "the offline look: from the proxy, nothing skipped");
      const psnr = psnrRgb(readPng(look.stills[0].path), readPng(online.stills[0].path));
      need(psnr >= 30, `the offline look is not the clip: ${psnr.toFixed(2)} dB against the original's look (≥ 30)`);
      log(`the offline look against the original's: ${psnr.toFixed(2)} dB`);
      // A default look is fitted to 2000 px and about 1.3 MP (#362): this 640x360 timeline is in
      // both, so either source draws it at its own size.
      const sizes = [online, look].map((l) => readPng(l.stills[0].path)).map((p) => [p.width, p.height]);
      assertEqual(sizes, [[640, 360], [640, 360]], "the default look's size from the original and from the proxy");
    });

    await timed(10, "the original restored with a new mtime: unchanged; with other bytes: ASSET_CHANGED", () => {
      renameSync(join(tmp, "b-away.mp4"), join(project, "b.mp4"));
      const later = new Date(Date.now() + 60_000);
      utimesSync(join(project, "b.mp4"), later, later);
      // The fingerprint (`fp2`) is the size and sampled bytes, not the mtime (arch D40; media
      // spec §9.1): a file touched alone is the same original.
      const touched = fr(["render", "--check", "--template", "av1-web", "--out", "restored.mp4"]);
      need(touched.status === 0, `the touched original was refused: ${touched.text} ${touched.stderr}`);
      assertEqual(touched.json?.preflight?.refusals ?? [], [], "the touched original's preflight refusals");
      // One more byte is another size, so another fingerprint.
      appendFileSync(join(project, "b.mp4"), Buffer.from([0]));
      const e = refused(fr(["render", "--check", "--template", "av1-web", "--out", "restored.mp4"]), 3, "ASSET_CHANGED", "the changed original");
      need(e.details?.asset === id("a2") || assetsOf(e).includes(id("a2")), `ASSET_CHANGED does not name a2: ${JSON.stringify(e)}`);
    });

    await timed(11, "the journal: job.done of each render names its encoder; no path anywhere in events/", () => journal(sd, tmp, project, report, h264));

    log(`PASS render in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    try {
      if (server) await stopServer(server);
    } finally {
      removeTmp(tmp);
    }
  }
}

/**
 * A 1280×720 timeline of twenty copies of the CFR clip (60 s, 1800 frames), rendered and
 * cancelled once the worker reports 30 video frames. A render that ends before the cancel lands
 * (a fast machine) is tried again, to a new file, up to three times; one never cancelled fails.
 */
async function longCancelled(sd, project, f, fr, asset) {
  const tl = f(["timeline", "add", "--name", "Long", "--resolution", "1280x720"]).bindings.$timeline;
  const lf = (args) => f(["--timeline", tl, ...args]);
  // A new timeline has no tracks; a track id names its timeline.
  const track = lf(["track", "add", "--kind", "video"]).bindings.$track;
  for (let k = 0; k < 20; k++) lf(["clip", "insert", "--track", track, "--asset", asset, "--at", k === 0 ? "0" : "end", "--dur", "3s"]);
  const exportsDir = join(project, "exports");
  for (let attempt = 1; attempt <= 3; attempt++) {
    const out = `exports/long-${attempt}.mp4`;
    const sub = fr(["--timeline", tl, "render", "--template", "av1-web", "--out", out, "--no-wait"]);
    need(sub.status === 0, `the long render was not submitted: ${sub.text} ${sub.stderr}`);
    const job = sub.json?.job;
    need(typeof job === "string", `no job id: ${sub.text}`);
    const show = () => f(["job", "show", job]);
    const v = await waitFor("the long render's first video frames, or its end", () => {
      const x = show();
      return ["succeeded", "failed", "cancelled"].includes(x.state) || (x.state === "running" && x.progress?.phase === "video" && x.progress.done >= 30) ? x : undefined;
    }, 120_000, () => "", 100);
    need(v.state !== "failed" && v.state !== "cancelled", `the long render ended ${v.state} by itself: ${JSON.stringify(v.error ?? v)}`);
    let cancelled = v;
    if (v.state === "running") {
      const c = fr(["job", "cancel", job]);
      if (c.status === 0) cancelled = c.json;
      else {
        // A run that ended first, or passed its last cancellable phase, is `JOB_ENDED` (exit 4,
        // #571 item 23): it ends by itself.
        need(c.json?.error?.code === "JOB_ENDED", `fin job cancel ${job}: ${c.text} ${c.stderr}`);
        cancelled = await waitFor("the uncancelled render's end", () => {
          const x = show();
          return ["succeeded", "failed", "cancelled"].includes(x.state) ? x : undefined;
        }, 120_000, () => "", 100);
      }
    }
    if (cancelled.state === "succeeded") {
      log(`attempt ${attempt}: the long render finished before the cancel; again`);
      rmSync(join(project, out), { force: true });
      continue;
    }
    log(`attempt ${attempt}: cancelled at ${JSON.stringify(v.progress)}`);
    assertEqual(cancelled.state, "cancelled", "the cancelled job");
    need(cancelled.progress === undefined || cancelled.progress.done < cancelled.progress.total, `the long render finished before the cancel: ${JSON.stringify(cancelled.progress)}`);
    need(!existsSync(join(project, out)), "a file reached the destination of the cancelled render");
    const left = existsSync(exportsDir) ? readdirSync(exportsDir) : [];
    assertEqual(left, [], "files left in exports/");
    return;
  }
  throw new Error("the long render finished before the cancel in 3 attempts: nothing was cancelled");
}

/** Every file under `dir`, as `[path, bytes]`. */
function filesUnder(dir) {
  const out = [];
  for (const e of existsSync(dir) ? readdirSync(dir, { withFileTypes: true }) : []) {
    const p = join(dir, e.name);
    if (e.isDirectory()) out.push(...filesUnder(p));
    else out.push([p, readFileSync(p)]);
  }
  return out;
}

/**
 * `job.done` of the export names its video encoder (and of the H.264 export, when step 5 made
 * one, the OS encoder with its hardware flag); no path, folder or file name of the run is in
 * `events/`.
 */
async function journal(sd, tmp, project, report, h264) {
  const entries = () => {
    const r = finRaw(sd, tmp, ["diagnostics", "export", "--kind", "job.done"]);
    return r.text.split("\n").filter(Boolean).map((l) => JSON.parse(l)).filter((e) => e.payload?.kind === "media.render");
  };
  const done = await waitFor("the renders' job.done entries", () => {
    const e = entries();
    const want = h264 ? 2 : 1;
    return e.filter((x) => x.payload.outcome === "succeeded").length >= want && e.some((x) => x.payload.outcome === "cancelled") ? e : undefined;
  }, 60_000, () => `: ${JSON.stringify(entries().map((e) => e.payload.outcome))}`, 100);
  // `media.codec` is what the render decoded (the AV1 clips, for both exports); the encoder's
  // own codec tells the exports apart.
  const succeeded = (codec) => done.find((e) => e.payload.outcome === "succeeded" && e.payload.media?.encoder?.codec === codec)?.payload.media;
  const ok = succeeded("av1");
  assertEqual(ok?.encoder, { codec: "av1", backend: "svt-av1", hw: false }, "job.done.media.encoder");
  assertEqual([ok.codec, ok.frames, ok.cacheHit], ["av1", FRAMES, false], "job.done.media");
  if (h264) {
    const v = succeeded("h264");
    assertEqual(v?.encoder, { codec: "h264", backend: h264.video.encoderName, hw: h264.video.hw }, "the H.264 job.done.media.encoder");
  }
  const name = report.file.path.split("/").pop();
  const secrets = [tmp, project, "a.mp4", "b.mp4", "c.mp4", "beeps.wav", "b-away", "long-", "look-online", "look-offline", name, report.file.path, H264_OUT];
  const files = filesUnder(join(sd, "events")).filter(([p]) => !p.endsWith(`${join("/", "key")}`));
  need(files.length > 0, "no events/ files");
  for (const [p, bytes] of files) {
    for (const s of secrets) need(!bytes.includes(Buffer.from(s)), `${JSON.stringify(s)} in ${p}`);
  }
  log(`leak grep: ${files.length} events/ files, ${secrets.length} names, none found`);
}
