// The "render" scenario's reel export (6E Task 19; the reel decision of 2026-11-27, option B): a
// reel-like project built from decodable fixtures, exported with `fin render`. `reel.mjs` builds
// its reel from fin-probe's stub MP4 (no decoder reads it), so its export would refuse before a
// frame: this one is the reel's export check, on its own project in the same server.
//
// The project (640×360, 30 fps, 6 s): V1 two generated AV1 clips (`make_fixture`, frame-id
// patterns) told apart by their ids: `r1.mp4` (ids from 0) over 0–3 s from its start and
// `r2.mp4` (an edit list that starts its media at frame 150, so its ids run from 150) over 3–6 s
// from 1 s; V2 the layers scenario's dotLottie template (`slide.lottie`, its fill slot green),
// small in the lower right, over 2–5 s; C1 a caption block in preset `bold` (its face from the
// warmed font cache) over 0–2 s; A1 a 1 kHz tone at −20 dBFS over the whole reel (the music).
// Checked: the preflight's `refusals` are empty (the template's checks ran), the export answers
// with no warning, every frame's id (read from the top-left code the overlays stay clear of) is
// its clip's frame (CFR at the timeline's rate: exact; the clips swapped give other ids), the
// template's box and the caption band differ in the decoded file from the same place in a frame of
// the bare twin's export (the same clips and music, no template or caption) at the same frame
// (`reference_render --regions`; a region neither has differs by encoding noise only), and the loudness after normalisation is −14 LUFS ± 0.1 LU, the decoded file's
// too (`verify.loudnessLu`). `E2E_REEL_VARIANT=swapped|noGraphic|noCaption` builds the reel
// wrong in that way, to see the check fail.
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { assertEqual, log } from "./lib.mjs";
import { beepWav } from "./render-lib.mjs";
import { writeStills } from "./layers-lib.mjs";
import { tagOf, tagged } from "./ids.mjs";

const REEL_FRAMES = 180;
const WORDS = [
  { text: "Every", start: "0", end: "0.8" },
  { text: "layer", start: "0.8", end: "1.6" },
  { text: "exported", start: "1.6", end: "2" },
];

/** The clip frame id the reel shows at timeline frame `n`: `r1`'s frame `n`, then `r2`'s from 1 s (its ids from 150). */
export const reelId = (n) => (n < 90 ? n : 150 + 30 + (n - 90));

/** The template's box (lower right) and the caption's middle (the preset centres it), in the 640×360 frame: `[x, y, w, h]`. */
export const GRAPHIC_BOX = [460, 272, 120, 36];
export const CAPTION_BAND = [200, 160, 240, 60];

/**
 * Each region at a frame of the reel against the same frame of its bare twin (the same clips and
 * music, no template or caption), and a control where neither has the layer: `[name, rect, frame]`.
 */
export const REGION_PAIRS = [
  ["graphic", GRAPHIC_BOX, 75],
  ["caption", CAPTION_BAND, 30],
  ["control", GRAPHIC_BOX, 15],
  // The caption band after the caption ends (2 s): neither export draws there.
  ["control", CAPTION_BAND, 75],
];

/** The largest |Δ| of the mean Y, U and V of two regions (`reference_render --regions` rows). */
export const regionDelta = (a, b) => Math.max(Math.abs(a.y - b.y), Math.abs(a.u - b.u), Math.abs(a.v - b.v));
/** A drawn layer moves its region's mean by at least this (codes); the control (encoding noise) by at most `CONTROL_MAX`. */
export const DRAWN_MIN = 8;
export const CONTROL_MAX = 3;

/** Builds the reel (module docs) in `project`; `layers: false` leaves out the template and the caption (the bare twin). */
async function buildReel(ctx, project, { variant = "", layers = true } = {}) {
  const { sd, tmp, fin, makeFixture, waitFor } = ctx;
  fin(sd, tmp, ["project", "create", project, "--name", layers ? "Reel export" : "Reel bare"]);
  const f = (args) => fin(sd, project, args);
  makeFixture(join(project, "r1.mp4"), "--size", "640x360", "--rate", "30", "--frames", "120", "--seed", "3");
  // 180 presented frames from media frame 150: its ids run 150…329.
  makeFixture(join(project, "r2.mp4"), "--size", "640x360", "--rate", "30", "--frames", "330", "--seed", "4", "--edits", "180:150");
  const stills = writeStills(project);
  // Music: a continuous 1 kHz tone at −20 dBFS, 6 s.
  writeFileSync(join(project, "music.wav"), beepWav(6, [0], { len: 6 * 48_000, amp: 0.1 }));
  f(["timeline", "set", "tl1", "resolution", "640x360"]);
  const added = ["r1.mp4", "r2.mp4", stills.lottie, "music.wav"].map((p) => f(["asset", "add", p]));
  assertEqual(added.map((a) => a.resolved.kind), ["media", "media", "lottieTemplate", "media"], "reel asset kinds");
  const id = tagged(tagOf(added[0].bindings));
  const [first, second] = variant === "swapped" ? [id("a2"), id("a1")] : [id("a1"), id("a2")];
  f(["clip", "insert", "--no-audio", "--track", "t1", "--asset", first, "--at", "0", "--dur", "3s"]);
  f(["clip", "insert", "--no-audio", "--track", "t1", "--asset", second, "--at", "3s", "--in", "1s", "--dur", "3s"]);
  if (layers && variant !== "noGraphic") {
    const v2 = f(["track", "add", "--kind", "video"]).bindings.$track;
    const graphic = f(["graphic", "insert", "--track", v2, "--template", id("a3"), "--at", "2s", "--dur", "3s", "--slot", "fill=#00ff66"]).bindings.$graphic;
    // Small in the lower right: clear of the frame-id code (top left) and the centred caption.
    f(["param", "set", graphic, "transform.scale", "0.25,0.25"]);
    f(["param", "set", graphic, "transform.position", "200,110"]);
  }
  const music = f(["track", "add", "--kind", "audio"]).bindings.$track;
  f(["clip", "insert", "--track", music, "--asset", id("a4"), "--at", "0", "--dur", "6s"]);
  if (layers && variant !== "noCaption") {
    const captions = f(["track", "add", "--kind", "caption"]).bindings.$track;
    writeFileSync(join(project, "words.json"), JSON.stringify(WORDS));
    const imported = f(["caption", "import", "--track", captions, "--words", "words.json", "--style", "preset:bold"]);
    const keys = imported.resolved.fonts.planned.map((p) => p.key);
    const cached = (st) => keys.every((k) => st.files.find((x) => x.keys.includes(k))?.cache.kind === "cached");
    await waitFor("the reel caption's face cached", () => cached(f(["fonts", "status"])) || undefined, 15_000, () => "", 200);
  }
  assertEqual(f(["status"]).timelines.map((tl) => tl.end), ["6"], "reel length");
}

/**
 * The reel export (module docs). `ctx`: the scenario's `{sd, tmp, jobs, fin, finRaw, renderAside,
 * oracle, regions, makeFixture, waitFor, need}`.
 */
export async function reelExport(ctx) {
  const { sd, tmp, jobs, fin, renderAside, oracle, regions, need } = ctx;
  const variant = process.env.E2E_REEL_VARIANT ?? "";
  const project = join(tmp, "reel");
  await buildReel(ctx, project, { variant });

  const check = ctx.finRaw(sd, project, ["render", "--check", "--template", "av1-web"]);
  need(check.status === 0, `the reel's --check refused: ${check.text} ${check.stderr}`);
  need(Array.isArray(check.json?.preflight?.refusals), `fin render --check answered no preflight.refusals: ${check.text}`);
  assertEqual(check.json.preflight.refusals, [], "the reel's preflight refusals");

  const aside = join(tmp, "aside-reel");
  const report = await renderAside(sd, project, jobs, aside, ["render", "--template", "av1-web"]);
  assertEqual([report.frames, report.verify.frames], [REEL_FRAMES, REEL_FRAMES], "the reel's frames");
  assertEqual(report.warnings.map((w) => w.code), [], "the reel's warnings");
  const after = report.audio.loudness.measuredAfter.integrated;
  need(Math.abs(after - -14) <= 0.1, `the reel's loudness after normalisation: ${after} LUFS (−14 ± 0.1 LU)`);
  need(Math.abs(report.verify.loudnessLu) <= 0.1, `the decoded reel's loudness is ${report.verify.loudnessLu} LU off the report's`);
  // The oracle's own provider draws clips only: its T5 is not this export's check, its ids are.
  const o = oracle(aside, join(project, report.file.path), join(tmp, "reel-left.f32"));
  assertEqual(o.frames.length, REEL_FRAMES, "decoded reel frames");
  const wrong = o.frames.filter((fr) => fr.id !== reelId(fr.n)).map((fr) => [fr.n, fr.id, reelId(fr.n)]);
  need(wrong.length === 0, `reel frame ids off on ${wrong.length} frames ([frame, id, want]): ${JSON.stringify(wrong.slice(0, 8))}`);
  // The caption and the template, coarsely: each moves its region's mean against the bare twin's export.
  const bare = join(tmp, "reel-bare");
  await buildReel(ctx, bare, { layers: false });
  const twin = fin(sd, bare, ["render", "--template", "av1-web", "--json"]);
  const specs = REGION_PAIRS.map(([, rect, n]) => `${n}:${rect.join(",")}`);
  const [got, base] = [join(project, report.file.path), join(bare, twin.file.path)].map((file) => regions(file, specs));
  const deltas = REGION_PAIRS.map(([name], i) => [name, regionDelta(got[i], base[i])]);
  log(`reel regions against the bare twin (max |Δ| of mean Y/U/V): ${deltas.map(([n, d]) => `${n} ${d.toFixed(2)}`).join(", ")}`);
  for (const [name, d] of deltas) {
    if (name === "control") need(d <= CONTROL_MAX, `the control regions differ by ${d.toFixed(2)} codes (≤ ${CONTROL_MAX})`);
    else need(d >= DRAWN_MIN, `the ${name} is not drawn in the export: its region moves ${d.toFixed(2)} codes (≥ ${DRAWN_MIN})`);
  }
  log(`reel export: ${REEL_FRAMES} frame ids exact, loudness ${after.toFixed(3)} LUFS (decoded Δ ${report.verify.loudnessLu.toFixed(4)} LU), the caption and the template drawn`);
}
