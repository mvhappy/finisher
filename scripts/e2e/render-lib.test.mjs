import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { avOffsets, beepOnsets, qualityOutcome, qualityWaitMs, beepWav, blendedLuma, blendPair, blessing, h264ExportEncoders, greyLuma, psnrRgb, checkRenderGolden, compareReport, flashFrames, namesPluginAndAv1Web, platformTemplateMode, readF32, reportView, runsH264Export, t5Failures, t5Worst } from "./render-lib.mjs";

/** A canned export report, as `fin render --json` prints it. */
const report = (over = {}) => ({
  file: { external: false, path: "workspace/shared/exports/x.mp4" },
  bytes: 1_000_000,
  blake3: "ab".repeat(32),
  duration: "4",
  frames: 120,
  rate: "30",
  dimensions: { width: 640, height: 360 },
  range: { from: "0", to: "4" },
  templateRef: { name: "av1-web", templateVersion: 1 },
  purpose: "export",
  video: { codec: "av1", codecProfile: "main", encoderName: "svt-av1", class: "software", hw: false, bitrate: 2_000_000 },
  audio: {
    codec: "opus",
    encoderName: "libopus",
    sampleRate: 48_000,
    channels: 2,
    bitrate: 160_000,
    priming: 312,
    loudness: { loudnessTarget: { integrated: -14, truePeak: -1 }, measuredBefore: { integrated: -20.5, loudnessRange: 0, truePeak: -12, samplePeak: -12 }, measuredAfter: { integrated: -14, loudnessRange: 0, truePeak: -5.5, samplePeak: -5.5 }, gainDb: 6.5, limited: false, ceiling: -1 },
  },
  avOffsetSamples: 0,
  fellBack: [],
  verify: { frames: 120, samples: 192_000, first: { psnr: 45.2, ssim: 0.991 }, last: { psnr: 44.1, ssim: 0.99 }, loudnessLu: 0.01 },
  digests: { planDigest: "11".repeat(32), render: "22".repeat(32), mixDigest: "33".repeat(32) },
  warnings: [{ code: "LOUDNESS_TARGET_UNREACHABLE" }],
  renderVersion: 3,
  audioVersion: 2,
  planSamples: [{ at: "0", blake3: "44".repeat(32) }],
  rev: 12,
  branch: "main",
  ...over,
});

test("the report view leaves out the file, its hash and the encoded digests", () => {
  const v = reportView(report());
  assert.equal(v.file, undefined);
  assert.equal(v.blake3, undefined);
  assert.deepEqual(v.digests, { plan: "11".repeat(32) });
  assert.deepEqual(v.warnings, ["LOUDNESS_TARGET_UNREACHABLE"]);
  // An infinite PSNR (absent) and one past the cap read the same; below it, as it is.
  const exact = reportView(report({ verify: { ...report().verify, first: { ssim: 1 }, last: { psnr: 75.5, ssim: 1 } } }));
  assert.deepEqual([exact.verify.first.psnr, exact.verify.last.psnr, v.verify.first.psnr], [60, 60, 45.2]);
  assert.deepEqual(compareReport(v, reportView(report({ blake3: "cd".repeat(32), file: { external: true, name: "y.mp4" } }))), []);
});

test("the report comparison: exact fields, and numbers within their tolerance", () => {
  const golden = reportView(report());
  // What the encoder decides moves within its bound.
  const moved = reportView(report({ bytes: 1_200_000, verify: { frames: 120, samples: 192_000, first: { psnr: 43.0, ssim: 0.98 }, last: { psnr: 46, ssim: 0.995 }, loudnessLu: -0.05 } }));
  assert.deepEqual(compareReport(moved, golden), []);
  // Past it, each difference is named with its path and bound.
  const far = reportView(report({ bytes: 1_300_000, verify: { frames: 120, samples: 192_000, first: { psnr: 41.0, ssim: 0.991 }, last: { psnr: 44.1, ssim: 0.99 }, loudnessLu: 0.2 } }));
  assert.deepEqual(compareReport(far, golden), ["bytes: got 1300000, expected 1000000 ± 250000", "verify.first.psnr: got 41, expected 45.2 ± 3", "verify.loudnessLu: got 0.2, expected 0.01 ± 0.1"]);
  // Everything else is exact: a frame more, another encoder, another plan digest, a warning.
  const other = reportView(report({ frames: 121, video: { ...report().video, encoderName: "x" }, digests: { planDigest: "55".repeat(32), render: "", mixDigest: "" }, warnings: [] }));
  assert.deepEqual(compareReport(other, golden), [
    "frames: got 121, expected 120",
    'video.encoder: got "x", expected "svt-av1"',
    `digests.plan: got "${"55".repeat(32)}", expected "${"11".repeat(32)}"`,
    "warnings.0: missing",
  ]);
  // The mix's loudness is exact up to formatting.
  const louder = reportView(report());
  louder.audio.loudness.gainDb += 0.01;
  assert.deepEqual(compareReport(louder, golden), [`audio.loudness.gainDb: got ${6.5 + 0.01}, expected 6.5 ± 0.001`]);
  // A field the golden lacks, or one the report lost.
  assert.deepEqual(compareReport({ ...golden, extra: 1 }, golden), ["extra: not in the golden"]);
  const { rate, ...lost } = golden;
  assert.equal(rate, "30");
  assert.deepEqual(compareReport(lost, golden), ["rate: missing"]);
});

test("the goldens: blessing writes them, a later run compares, the mix is per machine class", () => {
  const dir = mkdtempSync(join(tmpdir(), "render-lib-"));
  try {
    const notes = [];
    const note = (m) => notes.push(m);
    checkRenderGolden(report(), "linux-x86_64", { dir, bless: true, note });
    assert.deepEqual(JSON.parse(readFileSync(join(dir, "plans.json"), "utf8")), report().planSamples);
    assert.equal(JSON.parse(readFileSync(join(dir, "report.json"), "utf8")).mix["linux-x86_64"], "33".repeat(32));
    checkRenderGolden(report({ bytes: 1_100_000 }), "linux-x86_64", { dir, bless: false, note });
    checkRenderGolden(report({ digests: { planDigest: "11".repeat(32), render: "", mixDigest: "99".repeat(32) } }), "macos-aarch64", { dir, bless: false, note });
    assert.match(notes.at(-1), /none recorded for macos-aarch64/);
    assert.throws(() => checkRenderGolden(report({ digests: { planDigest: "11".repeat(32), render: "", mixDigest: "99".repeat(32) } }), "linux-x86_64", { dir, bless: false, note }), /mixDigest/);
    assert.throws(() => checkRenderGolden(report({ planSamples: [] }), "linux-x86_64", { dir, bless: false, note }), /plans\.json/);
    assert.throws(() => checkRenderGolden(report({ frames: 119 }), "linux-x86_64", { dir, bless: false, note }), /frames: got 119/);
    assert.throws(() => checkRenderGolden(report(), "x", { dir: join(dir, "none"), bless: false, note }), /E2E_RENDER_BLESS=1/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("blessing is refused under CI", () => {
  assert.equal(blessing({}), false);
  assert.equal(blessing({ E2E_RENDER_BLESS: "1" }), true);
  assert.throws(() => blessing({ E2E_RENDER_BLESS: "1", CI: "true" }), /refused under CI/);
});

test("T5's floors and the worst frame", () => {
  const frames = [{ n: 0, psnr: 45, ssim: 0.99 }, { n: 1, psnr: null, ssim: 1 }, { n: 2, psnr: 37.9, ssim: 0.98 }, { n: 3, psnr: 40, ssim: 0.969 }];
  assert.deepEqual(t5Failures(frames).map((f) => f.n), [2, 3]);
  assert.deepEqual(t5Worst(frames), { psnr: [37.9, 2], ssim: [0.969, 3] });
});

test("the offset detector: flashes, beeps and their pairs", () => {
  // A flash under a small overlay still reads bright; a run counts once; pattern frames are mid-grey.
  assert.deepEqual(flashFrames([125, 128, 221, 230, 124, 126, 219, 120]), [2, 6]);
  // The beeps of a WAV this lib writes: onsets at full amplitude, found at their first sample.
  const dir = mkdtempSync(join(tmpdir(), "render-lib-"));
  try {
    const wav = beepWav(2, [9_600, 48_000, 81_600]);
    assert.equal(wav.length, 44 + 2 * 48_000 * 2 * 4);
    const left = new Float32Array(wav.buffer.slice(wav.byteOffset + 44, wav.byteOffset + wav.length)).filter((_, i) => i % 2 === 0);
    assert.equal(left[9_600], 0.25);
    assert.equal(left[9_599], 0);
    writeFileSync(join(dir, "left.f32"), Buffer.from(left.buffer));
    const read = readF32(join(dir, "left.f32"));
    assert.equal(read.length, 2 * 48_000);
    const onsets = beepOnsets(read, 2_400);
    assert.deepEqual(onsets, [9_600, 48_000, 81_600]);
    // Frames 6, 30 and 51 at 30 fps start at those samples: offsets 0.
    assert.deepEqual(avOffsets([6, 30, 51], onsets, [30, 1]).map((p) => p.offset), [0, 0, 0]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  // A beep 48 samples late is 1 ms; at 29.97 fps frame 13 starts at 13 × 1001/30000 s.
  assert.ok(Math.abs(avOffsets([6], [9_648], [30, 1])[0].offset - 0.001) < 1e-12);
  assert.ok(Math.abs(avOffsets([13], [20_821], [30_000, 1001])[0].offset - (20_821 / 48_000 - 13_013 / 30_000)) < 1e-12);
  // A smeared onset still reads as one; silence has none; a missing beep is an error.
  assert.deepEqual(beepOnsets(Float32Array.from([0, 0.1, 0.3, -0.4, 0.4, 0, 0, 0, 0.4]), 2), [2, 8]);
  assert.deepEqual(beepOnsets(new Float32Array(16), 4), []);
  assert.throws(() => avOffsets([6, 30], [9_600], [30, 1]), /2 flashes but 1 beeps/);
});

test("the platform template rule", () => {
  assert.equal(platformTemplateMode("linux", { FIN_REQUIRE_PLATFORM_CODECS: "1" }), "refuse");
  assert.equal(platformTemplateMode("darwin", {}), "either");
  assert.equal(platformTemplateMode("win32", { FIN_REQUIRE_PLATFORM_CODECS: "1" }), "export");
  const refusal = { code: "EXPORT_TEMPLATE_UNSUPPORTED", message: "social-9x16-1080p needs H.264", fix: "install the codec plugin, or export with `av1-web`", details: { offer: "av1-web" } };
  assert.equal(namesPluginAndAv1Web(refusal), true);
  assert.equal(namesPluginAndAv1Web({ ...refusal, fix: "export with `av1-web`" }), false);
  assert.equal(namesPluginAndAv1Web({ ...refusal, code: "CODEC_UNAVAILABLE" }), false);
});

test("the H.264 export encoders per OS: VideoToolbox and AudioToolbox, Microsoft's MFT and Media Foundation, none on Linux", () => {
  assert.deepEqual(h264ExportEncoders("darwin"), { video: "videotoolbox", audio: "audiotoolbox" });
  assert.deepEqual(h264ExportEncoders("win32"), { video: "mf-ms", audio: "mediafoundation" });
  assert.equal(h264ExportEncoders("linux"), undefined);
});

test("the real H.264 export runs on macOS only: Windows logs supported until its first run (#234)", () => {
  assert.equal(runsH264Export("darwin"), true);
  assert.equal(runsH264Export("win32"), false);
  assert.equal(runsH264Export("linux"), false);
});

test("the blend rule: pairs and weights from the clip's speed and source start", () => {
  // 30 fps source from its frame 6 at 2/5 speed on a 30 fps timeline, 30 output frames (12 source frames).
  const clip = { fps: 30, rate: 30, speed: [2, 5], inFrame: 6, durFrames: 30 };
  const pairs = Array.from({ length: 30 }, (_, k) => blendPair(k, clip));
  assert.deepEqual(pairs.slice(0, 6), [
    { a: 6, b: 6, w: 0 },
    { a: 6, b: 7, w: 0.4 },
    { a: 6, b: 7, w: 0.8 },
    { a: 7, b: 8, w: 0.2 },
    { a: 7, b: 8, w: 0.6 },
    { a: 8, b: 8, w: 0 },
  ]);
  // The range ends at source frame 18: a pair reaching it draws its first frame alone.
  assert.deepEqual(pairs.slice(26), [{ a: 16, b: 17, w: 0.4 }, { a: 16, b: 17, w: 0.8 }, { a: 17, b: 17, w: 0 }, { a: 17, b: 17, w: 0 }]);
  // 1/2 speed at 25 fps into 30: x = 3 + k·25/60.
  assert.deepEqual(blendPair(5, { fps: 25, rate: 30, speed: [1, 2], inFrame: 3, durFrames: 60 }), { a: 5, b: 6, w: 1 / 12 });
});

test("a blended grey frame's luma tells a shifted pair or another weight apart", () => {
  const [base, step] = [30, 8];
  assert.equal(greyLuma(6, base, step), 78);
  assert.equal(greyLuma(40, base, step), 235);
  assert.equal(blendedLuma({ a: 6, b: 7, w: 0.4 }, base, step), 0.6 * 78 + 0.4 * 86);
  const clip = { fps: 30, rate: 30, speed: [2, 5], inFrame: 6, durFrames: 30 };
  const want = (k) => blendedLuma(blendPair(k, clip), base, step);
  // The checks hold within 1 luma code; each mutation of the rule moves some frame by more.
  const shifted = (k) => blendedLuma(blendPair(k, { ...clip, inFrame: 7 }), base, step);
  const flipped = (k) => {
    const p = blendPair(k, clip);
    return blendedLuma({ ...p, w: p.w === 0 ? 0 : 1 - p.w }, base, step);
  };
  const nearest = (k) => {
    const p = blendPair(k, clip);
    return greyLuma(p.w > 0.5 ? p.b : p.a, base, step);
  };
  for (const mutant of [shifted, flipped, nearest]) {
    const worst = Math.max(...Array.from({ length: 30 }, (_, k) => Math.abs(mutant(k) - want(k))));
    assert.ok(worst > 1.5, `${mutant.name}: ${worst}`);
  }
});

test("PSNR over RGB", () => {
  const pic = (f) => ({ width: 2, height: 1, rgba: Buffer.from([f(0), f(1), f(2), 255, f(3), f(4), f(5), 255]) });
  const a = pic((i) => 40 * i);
  assert.equal(psnrRgb(a, a), Infinity);
  assert.ok(Math.abs(psnrRgb(a, pic((i) => 40 * i + 1)) - 10 * Math.log10(255 * 255)) < 1e-9);
  assert.ok(psnrRgb(a, pic(() => 0)) < 10);
  assert.throws(() => psnrRgb(a, { width: 1, height: 1, rgba: Buffer.alloc(4) }), /2x1 against 1x1/);
});

test("qualityOutcome: a verdict on the row ends the wait; a check job that ended without one fails at once (#286)", () => {
  const vt = { backend: "videotoolbox", codec: "h264", hw: true };
  const q = { pass: true, psnr: 41, ssim: 0.99, at: "t" };
  assert.deepEqual(qualityOutcome({ ...vt, exportQuality: q }, undefined), { quality: q });
  // Still running, or not yet known: keep waiting.
  assert.equal(qualityOutcome(vt, undefined), undefined);
  assert.equal(qualityOutcome(vt, { state: "running" }), undefined);
  // Ended with a verdict the server has not recorded yet: keep waiting.
  const judged = { state: "succeeded", result: { checks: [{ ...vt, pass: false, failure: "psnr" }] } };
  assert.equal(qualityOutcome(vt, judged), undefined);
  // Ended with nothing judged (an open, encode, hang or decode error): its error at once.
  const nothing = { state: "succeeded", result: { checks: [{ ...vt, pass: false, failure: "encode", code: "ENCODER_HUNG" }] } };
  assert.match(qualityOutcome(vt, nothing).error, /judged nothing.*"failure":"encode".*"code":"ENCODER_HUNG"/);
  const none = { state: "succeeded", result: { checks: [] } };
  assert.match(qualityOutcome(vt, none).error, /judged nothing/);
  for (const state of ["failed", "cancelled", "interrupted"]) {
    const ended = qualityOutcome(vt, { state, error: { code: "WORKER_CRASHED", message: "signal 11" } });
    assert.match(ended.error, new RegExp(`ended ${state}.*WORKER_CRASHED`));
  }
});

test("qualityWaitMs: the step's own wait ends 30 s before the scenario's deadline, counted from its start (#286)", () => {
  assert.equal(qualityWaitMs({}, 0), 150_000);
  assert.equal(qualityWaitMs({}, 40_000), 110_000);
  assert.equal(qualityWaitMs({ E2E_DEADLINE_MS: "600000" }, 100_000), 470_000);
  // Past the reserve already: one poll, never a wait past the deadline.
  assert.equal(qualityWaitMs({}, 170_000), 0);
});
