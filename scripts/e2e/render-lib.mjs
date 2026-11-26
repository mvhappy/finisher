// Helpers of the "render" e2e scenario (6E Task 18): the goldens (`render-golden/`: the plan
// samples exactly (render.mjs pins their plans with device tags as `<tag>`), the export report's deterministic fields with tolerances for what an encoder
// that is not bit-exact run to run decides, Decision 14), T5's floors, the flash/beep sync
// detectors and the platform-template rule.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";

export const GOLDEN_DIR = fileURLToPath(new URL("./render-golden", import.meta.url));

/** T5's floors (spec §13.2): every frame of an export against the CPU reference. */
export const T5 = { psnr: 38, ssim: 0.97 };
/** The A/V start offset a flash/beep pair may show (spec §13.2, A1). */
export const AV_MAX_S = 0.001;

/** Whether goldens are rewritten: `E2E_RENDER_BLESS=1`, refused under `CI` like the others. */
export function blessing(env = process.env) {
  if (env.E2E_RENDER_BLESS !== "1") return false;
  if (env.CI) throw new Error("E2E_RENDER_BLESS is refused under CI: bless locally and commit the goldens");
  return true;
}

/**
 * The fields of an export report a golden pins: everything the plans, the template and the
 * range decide. Left out: the file's place and bytes' hash (`file`, `blake3`), the encoded frames'
 * digest (`digests.render`: equal run to run on one adapter only) and the mix's (`digests.mix`:
 * pinned per machine class beside the view, as Task 17 pins it). The view keeps the report's
 * stored names, as the golden does: pre-#571 `size` and `template` (the answer's `dimensions` and
 * `templateRef`), pre-#771 `version`, `profile`, `encoder`, `rate`, `before`, `after`, `target`,
 * `range` and `digests.plan` (the answer's `templateVersion`, `codecProfile`, `encoderName`,
 * `sampleRate`, `measuredBefore`, `measuredAfter`, `loudnessTarget`, `loudnessRange` and
 * `digests.planDigest`).
 */
export function reportView(r) {
  const loud = (m) => ({ integrated: m.integrated ?? null, range: m.loudnessRange, truePeak: m.truePeak ?? null, samplePeak: m.samplePeak ?? null });
  // PSNR past 60 dB (or infinite, absent: a flat frame decoded exactly) is 60: past that the
  // number says nothing more, and one run's infinity is another's 75 dB.
  const quality = (q) => ({ psnr: Math.min(q.psnr ?? Infinity, PSNR_CAP), ssim: q.ssim });
  const l = r.audio.loudness;
  return {
    bytes: r.bytes,
    duration: r.duration,
    frames: r.frames,
    rate: r.rate,
    size: r.dimensions,
    range: r.range,
    template: { name: r.templateRef.name, version: r.templateRef.templateVersion },
    purpose: r.purpose,
    video: { codec: r.video.codec, profile: r.video.codecProfile, encoder: r.video.encoderName, class: r.video.class, hw: r.video.hw, bitrate: r.video.bitrate },
    audio: {
      codec: r.audio.codec,
      encoder: r.audio.encoderName,
      rate: r.audio.sampleRate,
      channels: r.audio.channels,
      bitrate: r.audio.bitrate,
      priming: r.audio.priming,
      loudness: { target: l.loudnessTarget ?? null, before: loud(l.measuredBefore), after: loud(l.measuredAfter), gainDb: l.gainDb, limited: l.limited, ceiling: l.ceiling ?? null },
    },
    avOffsetSamples: r.avOffsetSamples,
    fellBack: r.fellBack,
    verify: { frames: r.verify.frames, samples: r.verify.samples, first: quality(r.verify.first), last: quality(r.verify.last), loudnessLu: r.verify.loudnessLu ?? null },
    digests: { plan: r.digests.planDigest },
    warnings: r.warnings.map((w) => w.code).sort(),
    renderVersion: r.renderVersion,
    audioVersion: r.audioVersion,
    branch: r.branch,
  };
}

/** The PSNR a report view records at most (dB). */
export const PSNR_CAP = 60;

/**
 * How far a number of the view may move between runs, by path (`*` matches one key): what the
 * encoders decide (the file's size, the decoded frames' quality, the decoded audio's loudness).
 * The mix before the encoder is exact (A0), so its measurements move only by float formatting.
 * Every other leaf compares exactly.
 */
export const TOLERANCES = {
  bytes: { rel: 0.25 },
  "verify.*.psnr": { abs: 3 },
  "verify.*.ssim": { abs: 0.02 },
  "verify.loudnessLu": { abs: 0.1 },
  "audio.loudness.before.*": { abs: 0.001 },
  "audio.loudness.after.*": { abs: 0.001 },
  "audio.loudness.gainDb": { abs: 0.001 },
};

const toleranceFor = (path) => Object.entries(TOLERANCES).find(([pattern]) => {
  const want = pattern.split(".");
  const got = path.split(".");
  return want.length === got.length && want.every((w, i) => w === "*" || w === got[i]);
})?.[1];

/** Every difference between a report view and its golden: `["<path>: got x, expected y"]`. */
export function compareReport(actual, golden, path = "") {
  const out = [];
  const here = (k) => (path ? `${path}.${k}` : String(k));
  if (typeof golden === "number" && typeof actual === "number") {
    const tol = toleranceFor(path);
    const bound = tol ? (tol.rel ? Math.abs(golden) * tol.rel : tol.abs) : 0;
    if (Math.abs(actual - golden) > bound) out.push(`${path}: got ${actual}, expected ${golden}${tol ? ` ± ${bound}` : ""}`);
    return out;
  }
  if (golden && actual && typeof golden === "object" && typeof actual === "object" && Array.isArray(golden) === Array.isArray(actual)) {
    for (const k of new Set([...Object.keys(golden), ...Object.keys(actual)])) {
      if (!(k in actual)) out.push(`${here(k)}: missing`);
      else if (!(k in golden)) out.push(`${here(k)}: not in the golden`);
      else out.push(...compareReport(actual[k], golden[k], here(k)));
    }
    return out;
  }
  if (!isDeepStrictEqual(actual, golden)) out.push(`${path || "$"}: got ${JSON.stringify(actual)}, expected ${JSON.stringify(golden)}`);
  return out;
}

/**
 * Checks (or, blessing, writes) `plans.json` (the plan samples, exactly) and `report.json` (the
 * view within `TOLERANCES`, and the mix digest of this machine class when one is recorded).
 */
export function checkRenderGolden(report, machine, { dir = GOLDEN_DIR, bless = blessing(), note = () => {} } = {}) {
  const plansPath = join(dir, "plans.json");
  const reportPath = join(dir, "report.json");
  const view = reportView(report);
  if (bless) {
    const old = existsSync(reportPath) ? JSON.parse(readFileSync(reportPath, "utf8")) : {};
    mkdirSync(dir, { recursive: true });
    writeFileSync(plansPath, `${JSON.stringify(report.planSamples, null, 2)}\n`);
    const doc = { note: GOLDEN_NOTE, report: view, mix: { ...(old.mix ?? {}), [machine]: report.digests.mixDigest } };
    writeFileSync(reportPath, `${JSON.stringify(doc, null, 2)}\n`);
    note(`blessed plans.json and report.json (${machine})`);
    return;
  }
  for (const p of [plansPath, reportPath]) if (!existsSync(p)) throw new Error(`no golden ${p} (run with E2E_RENDER_BLESS=1 to write it)`);
  const plans = JSON.parse(readFileSync(plansPath, "utf8"));
  if (!isDeepStrictEqual(report.planSamples, plans)) {
    writeFileSync(`${plansPath}.actual`, `${JSON.stringify(report.planSamples, null, 2)}\n`);
    throw new Error("the report's plan samples differ from plans.json (actual in plans.json.actual)");
  }
  const golden = JSON.parse(readFileSync(reportPath, "utf8"));
  const diffs = compareReport(view, golden.report);
  if (diffs.length > 0) {
    writeFileSync(`${reportPath}.actual`, `${JSON.stringify(view, null, 2)}\n`);
    throw new Error(`the export report differs from report.json: ${diffs.join("; ")} (actual in report.json.actual)`);
  }
  const mix = golden.mix?.[machine];
  if (mix === undefined) note(`mixDigest: none recorded for ${machine} (Task 22 records the other OSes): not compared`);
  else if (mix !== report.digests.mixDigest) throw new Error(`mixDigest ${report.digests.mixDigest} is not ${machine}'s ${mix}`);
  else note(`mixDigest equals ${machine}'s`);
}

const GOLDEN_NOTE =
  "The e2e render scenario's export report (6E Task 18): `report` is reportView() of the report, compared within render-lib.mjs TOLERANCES (the encoders are not bit-exact run to run, Decision 14); `mix` is digests.mix per machine class (the mix before the audio encoder is A0-exact for these WAV sources). E2E_RENDER_BLESS=1 rewrites it (refused under CI).";

/** The frames whose T5 fails: `[{n, psnr, ssim}]` below `floors`. */
export function t5Failures(frames, floors = T5) {
  return frames.filter((f) => (f.psnr !== null && f.psnr < floors.psnr) || f.ssim < floors.ssim);
}

/** The worst PSNR and SSIM of a frame list: `{psnr: [dB, n], ssim: [v, n]}` (`null` PSNR is infinite). */
export function t5Worst(frames) {
  let psnr = [Infinity, -1];
  let ssim = [Infinity, -1];
  for (const f of frames) {
    if (f.psnr !== null && f.psnr < psnr[0]) psnr = [f.psnr, f.n];
    if (f.ssim < ssim[0]) ssim = [f.ssim, f.n];
  }
  return { psnr, ssim };
}

/**
 * The flash frames among per-frame mean lumas: the first frame of each run above `threshold`.
 * A flash is a whole frame of white (Y 235) under at most a small overlay; a pattern frame
 * averages about mid-grey, so the threshold sits well above it.
 */
export function flashFrames(means, threshold = 200) {
  const out = [];
  for (let i = 0; i < means.length; i++) if (means[i] > threshold && !(i > 0 && means[i - 1] > threshold)) out.push(i);
  return out;
}

/**
 * The first sample of each beep in `x` (one channel): a sample at or above half of `x`'s peak
 * magnitude with none in the `gap` samples before it (`fin_media::testing::sync::beep_onsets`).
 */
export function beepOnsets(x, gap) {
  let peak = 0;
  for (const v of x) peak = Math.max(peak, Math.abs(v));
  if (peak === 0) return [];
  const threshold = peak / 2;
  const onsets = [];
  let last;
  for (let i = 0; i < x.length; i++) {
    if (Math.abs(x[i]) < threshold) continue;
    if (last === undefined || i - last > gap) onsets.push(i);
    last = i;
  }
  return onsets;
}

/**
 * Pairs flashes with beeps in order and answers each pair's A/V offset (the beep's onset minus
 * the flash frame's start, seconds) at `rate` (`[num, den]` fps) and `sampleRate`. Throws unless
 * there are as many beeps as flashes.
 */
export function avOffsets(flashes, onsets, rate, sampleRate = 48_000) {
  if (flashes.length !== onsets.length) throw new Error(`${flashes.length} flashes but ${onsets.length} beeps (${JSON.stringify(flashes)} / ${JSON.stringify(onsets)})`);
  const [num, den] = rate;
  return flashes.map((frame, k) => ({ frame, onset: onsets[k], offset: onsets[k] / sampleRate - (frame * den) / num }));
}

/** Little-endian `f32` samples (the oracle's `--audio-out`). */
export function readF32(path) {
  const b = readFileSync(path);
  return new Float32Array(b.buffer.slice(b.byteOffset, b.byteOffset + b.length - (b.length % 4)));
}

/**
 * A 48 kHz stereo 32-bit float WAV of `seconds` of silence with a 1 kHz cosine beep of `len`
 * samples at amplitude `amp` starting at each of `at` (sample indices). The beep's first sample
 * is its full amplitude (`fin_media::testing::sync::beep`); 1 kHz is 48 samples a period, so the
 * cosine is a table of 48 values.
 */
export function beepWav(seconds, at, { len = 4800, amp = 0.25, rate = 48_000 } = {}) {
  const frames = seconds * rate;
  const pcm = new Float32Array(frames * 2);
  const period = rate / 1000;
  const table = Array.from({ length: period }, (_, i) => amp * Math.cos((2 * Math.PI * i) / period));
  for (const start of at) {
    for (let i = 0; i < len && start + i < frames; i++) {
      pcm[(start + i) * 2] += table[i % period];
      pcm[(start + i) * 2 + 1] += table[i % period];
    }
  }
  const data = Buffer.from(pcm.buffer);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0, "latin1");
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVEfmt ", 8, "latin1");
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(3, 20); // IEEE float
  h.writeUInt16LE(2, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * 8, 28);
  h.writeUInt16LE(8, 32);
  h.writeUInt16LE(32, 34);
  h.write("data", 36, "latin1");
  h.writeUInt32LE(data.length, 40);
  return Buffer.concat([h, data]);
}

/**
 * What `fin render --template social-9x16-1080p` must do here: `refuse` (Linux, which has no
 * built-in H.264 export, owner decision 9), `export` (macOS and Windows with
 * `FIN_REQUIRE_PLATFORM_CODECS=1`: Batch G's rows, which fail until Tasks 20–21 land) or
 * `either` (macOS and Windows otherwise: refused until Batch G, exported after).
 */
export function platformTemplateMode(platform, env = process.env) {
  if (platform === "linux") return "refuse";
  return env.FIN_REQUIRE_PLATFORM_CODECS === "1" ? "export" : "either";
}

/** The video and audio encoders an H.264 export takes on `platform` (6E Tasks 20–21), or `undefined` where it has none built in. */
export function h264ExportEncoders(platform) {
  return { darwin: { video: "videotoolbox", audio: "audiotoolbox" }, win32: { video: "mf-ms", audio: "mediafoundation" } }[platform];
}

/**
 * Whether step 5 runs the real H.264 export where the template is supported: macOS only. Windows
 * keeps logging "supported" until its first run (Windows validation backlog, issue #234) has
 * verified the Media Foundation export end to end; Linux has no built-in H.264 export.
 */
export function runsH264Export(platform) {
  return platform === "darwin";
}

/** Whether an `EXPORT_TEMPLATE_UNSUPPORTED` refusal names the codec plugin and `av1-web` (its fix and its offer). */
export function namesPluginAndAv1Web(error) {
  const text = `${error?.message ?? ""} ${error?.fix ?? ""} ${JSON.stringify(error?.details ?? {})}`;
  return error?.code === "EXPORT_TEMPLATE_UNSUPPORTED" && /plugin/i.test(text) && text.includes("av1-web");
}

/**
 * The two source frames a `frameBlend: blend` clip mixes at its output frame `k`, and `b`'s
 * weight, by the rule of 6D Decision 26 written out here (never `frame_pair_at`): over a CFR
 * source of `fps` frames a second, a clip starting at source frame `inFrame` at speed `p/q` on
 * a timeline of `rate` frames a second shows source time `x = inFrame + k·p·fps/(rate·q)`
 * frames; `a = ⌊x⌋`, `b = a + 1`, `w = x − a`. On a frame exactly (`w = 0`) it is `a` alone;
 * so is a pair whose `b` is at or past the clip's source range's end (`inFrame` plus the
 * clip's `durFrames` output frames of source), so nothing past the range ghosts into it.
 */
export function blendPair(k, { fps, rate, speed: [p, q], inFrame, durFrames }) {
  const den = rate * q;
  const num = inFrame * den + k * p * fps;
  const a = Math.floor(num / den);
  const rest = num - a * den;
  const outNum = inFrame * den + durFrames * p * fps;
  if (rest === 0 || (a + 1) * den >= outNum) return { a, b: a, w: 0 };
  return { a, b: a + 1, w: rest / den };
}

/** The luma of frame `i` of a `make_fixture --grey BASE,STEP` clip. */
export const greyLuma = (i, base, step) => Math.min(235, Math.max(16, base + step * i));

/** The mean luma a blended frame of a grey clip shows: `(1 − w)·Y(a) + w·Y(b)` (a mix of greys stays grey, and Y is affine in R′G′B′). */
export const blendedLuma = ({ a, b, w }, base, step) => (1 - w) * greyLuma(a, base, step) + w * greyLuma(b, base, step);

/** PSNR (dB) over the RGB of two RGBA8 pictures of one size (`readPng`'s); `Infinity` when equal. */
export function psnrRgb(x, y) {
  if (x.width !== y.width || x.height !== y.height) throw new Error(`${x.width}x${x.height} against ${y.width}x${y.height}`);
  let sum = 0;
  let n = 0;
  for (let i = 0; i < x.rgba.length; i += 4) {
    for (let c = 0; c < 3; c++) {
      const d = x.rgba[i + c] - y.rgba[i + c];
      sum += d * d;
      n++;
    }
  }
  return sum === 0 ? Infinity : 10 * Math.log10((255 * 255 * n) / sum);
}

/** Job states after which a job does nothing more (`@finisher/contracts` `TERMINAL_JOB_STATES`). */
const ENDED = ["succeeded", "failed", "cancelled", "interrupted"];

/**
 * Step 5's wait on a hardware encoder's export quality check (6E Task 31, #286): `{quality}` once
 * the caps answer's `row` carries its `exportQuality`; `{error}` once the check's `job` (`fin job
 * show`) ended without a verdict for the row (a failed, cancelled or interrupted job, or one whose
 * check judged nothing: an open, encode, hang or decode error, `isVerdict` in finisherd); else
 * `undefined` (still running, or a verdict the server has yet to record).
 */
export function qualityOutcome(row, job) {
  if (row?.exportQuality !== undefined) return { quality: row.exportQuality };
  if (job === undefined || !ENDED.includes(job.state)) return undefined;
  const name = `${row.backend}'s ${row.codec} export quality check`;
  if (job.state !== "succeeded") return { error: `${name} ended ${job.state}: ${JSON.stringify(job.error ?? null)}` };
  const check = (job.result?.checks ?? []).find((c) => c.backend === row.backend && c.codec === row.codec);
  if (check !== undefined && (check.pass || (check.failure !== "encode" && check.failure !== "decode"))) return undefined;
  return { error: `${name} judged nothing: ${JSON.stringify(check ?? null)}` };
}

/**
 * Step 5's own wait, `elapsedMs` into its scenario: up to 30 s before the scenario's deadline
 * (`E2E_DEADLINE_MS`, 180 s by default; `scripts/e2e.mjs`), so the step's message prints before
 * the watchdog kills the run; 0 (one poll) once that is past.
 */
export function qualityWaitMs(env = process.env, elapsedMs = 0) {
  const deadline = Number(env.E2E_DEADLINE_MS ?? 180_000);
  return Math.max(0, deadline - 30_000 - elapsedMs);
}
