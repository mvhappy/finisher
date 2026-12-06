// The "reel" scenario (plan 4C Task 27, spec §5.9): a 30 s vertical reel built by `fin` only.
// finisherd runs on a test font catalog served from a loopback server (test-hooks build) and
// starts with background fetching off; captions are unmeasured until it is switched on, then
// the pinned fonts arrive by themselves and eval lays the captions out, while the project's
// records stay byte-identical. View, frame and audio plans are checked against goldens
// (`reel-golden/`, `E2E_REEL_BLESS=1` rewrites them). An optional pass measures real catalog
// fonts from a warmed cache (`FIN_FONT_CACHE`; `FIN_REQUIRE_FONTS=1` makes it required).
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { assertEqual, fin, finRaw, live, log, removeTmp, scenarioTmp, startServer, stopServer, waitFor } from "./lib.mjs";
import { TEST_NATIVE_DIR, testFont, writeFixture, writeFixtureOf } from "./fixture.mjs";
import { catalogJson, startFontServer } from "./fontserver.mjs";
import { failure } from "./history-lib.mjs";
import { audioSummary, checkGolden, cubicBezier, digest, engineProblem, frameGolden, hashTree, withoutEngine } from "./reel-lib.mjs";
import { realFonts } from "./reel-real.mjs";
import { withAgentsOff } from "./cli-guard.mjs";
import { tagOf, tagged, untag } from "./ids.mjs";

const step = (n, text) => log(`step ${n}: ${text}`);

/** Polls a `fin` read every 200 ms (each poll is a process) until `predicate` answers. */
const poll = (what, predicate, timeoutMs, onTimeout) => waitFor(what, predicate, timeoutMs, onTimeout, 200);

/** The frame times the goldens sample: the plan's six, and 9.8 s inside the dissolve and the graphic. */
export const FRAME_TIMES = ["0", "0.5s", "4.9s", "9.8s", "12s", "20s", "29.9s"];

/** The caption words: Latin in the style's face, Hebrew through the catalog's fallback. */
export const WORDS = [
  { text: "Morning", start: "0", end: "0.6" },
  { text: "light", start: "0.6", end: "1.2" },
  { text: "on", start: "1.2", end: "1.5" },
  { text: "the", start: "1.5", end: "1.8" },
  { text: "water", start: "1.8", end: "2.6" },
  { text: "שלום", start: "2.8", end: "3.6" },
  { text: "עולם", start: "3.6", end: "4.4" },
  { text: "see", start: "4.6", end: "5.0" },
  { text: "you", start: "5.0", end: "5.4" },
  { text: "soon", start: "5.4", end: "6.2" },
];

/** The test catalog: the bold preset's face (`Inter` 700) and a Hebrew fallback, from generated fonts. */
async function testCatalog(fonts) {
  const inter = await testFont("latinBold");
  const hebrew = await testFont("rtl");
  const files = [
    { id: "inter", family: "Inter", weight: 700, scripts: ["Latn"], bytes: inter, url: fonts.serve("inter-bold.ttf", inter) },
    { id: "hebrew", family: "Test Hebrew", weight: 400, scripts: ["Hebr"], bytes: hebrew, url: fonts.serve("hebrew.ttf", hebrew) },
  ];
  return catalogJson("2026.11.1", files, ["hebrew"]);
}

/** The frame plans at `FRAME_TIMES`: `[{t, sha256, captions, layers}]` (`frameGolden`), plus the plans themselves. */
function frames(f) {
  const plans = FRAME_TIMES.map((t) => ({ t, plan: f(["eval", "frame", "--at", t]).plan }));
  return { plans, golden: plans.map(({ t, plan }) => frameGolden(t, plan)) };
}

/** Throws when a plan of `plans` names its text engine wrongly (present only when it measured a caption). */
function assertEngines(plans, what) {
  const problems = plans.map(({ t, plan }) => engineProblem(plan, `${what} at ${t}`)).filter(Boolean);
  if (problems.length > 0) throw new Error(problems.join("; "));
}

/** The opacity of layer `item` in the frame plan at `at`. */
function opacityAt(f, item, at) {
  const layer = f(["eval", "frame", "--at", at]).plan.layers.find((l) => l.item === item);
  if (!layer) throw new Error(`no layer ${item} at ${at}`);
  return layer.opacity;
}

const captionsOf = (plans) => plans.flatMap(({ plan }) => plan.layers.filter((l) => l.caption).map((l) => l.caption));

/** The project's records as exported to its folder: `{segment path: sha256}`. */
const records = (project) => hashTree(project, (rel) => rel.startsWith(".finisher/segments/"));

/** Polls `fin project status` until every record is exported to the folder; returns the head. */
async function exported(f) {
  const st = await poll(
    "the export to catch up",
    () => {
      const main = f(["project", "status"]).projectStatus.branches.find((b) => b.branch === "main");
      return main.exportedThrough === main.head ? main : undefined;
    },
    10_000,
  );
  return st.head;
}

// The "reel" scenario (scripts/e2e/reel*.mjs) builds a 30 s reel by `fin` only (linked audio,
// speed, overlays, a graphic, music, captions, keyframes, transitions) on a test font catalog
// served from loopback: captions are unmeasured while fetching is off, then the fonts fetch by
// themselves and eval lays them out with the records unchanged; view, frame and audio plans
// equal `scripts/e2e/reel-golden/` (`E2E_REEL_BLESS=1` rewrites them, refused under CI). Its
// real-font pass needs `FIN_FONT_CACHE` (skipped without it, unless `FIN_REQUIRE_FONTS=1`).
export const SCENARIO = { order: 40 };

export async function run() {
  const started = Date.now();
  const tmp = scenarioTmp("finisher-e2e-reel-");
  live.tmp = tmp;
  const sd = join(tmp, "server");
  const project = join(tmp, "reel");
  let server;
  const fonts = await startFontServer();
  try {
    const catalog = join(tmp, "catalog.json");
    writeFileSync(catalog, await testCatalog(fonts));
    // Background fetching off through the settings file (finisherd re-reads it while running),
    // so the same server goes online in step 5.
    mkdirSync(sd, { recursive: true });
    const settings = join(sd, "settings.json");
    writeFileSync(settings, JSON.stringify(withAgentsOff({ fonts: { autoFetch: false } })));
    server = await startServer(sd, { FIN_NODE_BINARY_DIR: TEST_NATIVE_DIR, FIN_FONT_CATALOG: catalog, FIN_FONTS_TEST_BACKOFF_MS: "0", FIN_FONTS_TEST_NO_PROXY: "1" });
    const f = (args) => fin(sd, project, args);
    const raw = (args) => finRaw(sd, project, args);

    step(1, "project; tracks A2 (music), C1 (captions), V2 (overlays)");
    fin(sd, tmp, ["project", "create", project, "--name", "Reel"]);
    // Ids carry the device tag (spec 4 §4.9.1): learn it from the first track, then name the rest.
    const tracks = ["audio", "caption", "video"].map((kind) => f(["track", "add", "--kind", kind]).bindings.$track);
    const id = tagged(tagOf(tracks[0]));
    assertEqual(tracks, ["t3", "t4", "t5"].map(id), "track ids");

    step(2, "assets: an A/V MP4, a PNG, a dotLottie with a text slot, a WAV");
    await writeFixture(join(project, "shot.mp4"), 15);
    await writeFixtureOf("png", join(project, "logo.png"));
    await writeFixtureOf("dotlottie", join(project, "title.lottie"));
    await writeFixtureOf("wav:30", join(project, "music.wav"));
    assertEqual(
      ["shot.mp4", "logo.png", "title.lottie", "music.wav"].map((p) => f(["asset", "add", p]).resolved.kind),
      ["media", "image", "lottieTemplate", "media"],
      "asset kinds",
    );

    step(3, "V1: three clips, linked audio on A1, one at 3/2; V2: image, graphic; A2: music");
    const inserts = [
      ["--at", "0", "--dur", "10s"],
      ["--at", "end", "--in", "2s", "--dur", "6s"],
      ["--at", "end", "--in", "1s", "--dur", "14s"],
    ].map((a) => f(["clip", "insert", "--track", "t1", "--asset", id("a1"), ...a]));
    assertEqual(
      inserts.map((o) => [o.bindings.$clip, o.bindings.$audio, o.resolved.audio.track]),
      [[id("c1"), id("c2"), "t2"], [id("c3"), id("c4"), "t2"], [id("c5"), id("c6"), "t2"]],
      "linked audio on A1 by default",
    );
    // c3 and its audio c4 at 3/2: source 2 s..11 s over 6 s.
    f(["param", "set", id("c3"), "speed", "3/2"]);
    f(["param", "set", id("c4"), "speed", "3/2"]);
    assertEqual(f(["image", "insert", "--track", id("t5"), "--at", "1s", "--asset", id("a2"), "--dur", "5s"]).bindings, { $image: id("img1") }, "image");
    assertEqual(f(["graphic", "insert", "--track", id("t5"), "--at", "8s", "--template", id("a3"), "--slot", "title=Reel"]).bindings, { $graphic: id("g1") }, "graphic");
    assertEqual(f(["clip", "insert", "--track", id("t3"), "--at", "0", "--asset", id("a4"), "--dur", "30s"]).bindings, { $clip: id("c7") }, "music");
    f(["param", "set", id("c7"), "audio.gain", "-6dB"]);
    f(["param", "set", id("c7"), "audio.fadeIn", "2s"]);

    step(4, "captions offline: the face and a Hebrew fallback pinned, both missing, unmeasured");
    writeFileSync(join(project, "words.json"), JSON.stringify(WORDS));
    const imported = f(["caption", "import", "--track", id("t4"), "--words", "words.json", "--style", "preset:bold"]);
    assertEqual(imported.resolved.fonts.planned.map((p) => [p.key, p.fontSource.entry]), PINNED, "planned pins");
    assertEqual(imported.resolved.items, ["$cap1", "$cap2", "$cap3"], "caption blocks");
    // The font summary is published after the commit.
    const missing = await poll("FONT_MISSING in fin status", () => {
      const st = f(["status"]);
      const codes = st.warnings.filter((w) => w.code === "FONT_MISSING").map((w) => w.details.key);
      return codes.length === 2 ? st : undefined;
    }, 10_000);
    assertEqual(missing.fonts.missing.map((m) => [m.key, m.reason]), PINNED.map(([key]) => [key, "offline"]), "missing fonts");
    assertEqual(missing.fonts.unmeasured, ["cap1", "cap2", "cap3"].map((item) => ({ item: id(item), reason: "font missing" })), "unmeasured captions");
    const captionLines = (view) => view.lines.filter((l) => / C1 /.test(l));
    const offlineLines = captionLines(f(["view"]));
    assertEqual(offlineLines.length, 3, "caption lines in the view");
    for (const line of offlineLines) {
      if (!line.endsWith("(unmeasured: font missing)")) throw new Error(`caption line not marked unmeasured: ${line}`);
    }
    const before = frames(f);
    assertEngines(before.plans, "offline");
    const offlineCaptions = captionsOf(before.plans);
    if (offlineCaptions.length === 0 || offlineCaptions.some((c) => c.layout !== null || c.unmeasured?.reason !== "fontMissing")) {
      throw new Error(`offline captions should be unmeasured (fontMissing): ${JSON.stringify(offlineCaptions)}`);
    }
    const head = await exported(f);
    const recordsBefore = records(project);
    if (Object.keys(recordsBefore).length === 0) throw new Error("no exported records in the project folder");

    step(5, "online: the pinned fonts fetch by themselves, eval lays captions out, records unchanged");
    writeFileSync(settings, JSON.stringify(withAgentsOff({ fonts: { autoFetch: true } })));
    const cached = await poll("both pinned fonts cached", () => {
      const st = f(["fonts", "status"]);
      return st.autoFetch && st.files.every((file) => file.cache.kind === "cached") ? st : undefined;
    }, 15_000);
    assertEqual(cached.files.map((file) => [file.entry, file.cache.kind]), [["inter", "cached"], ["hebrew", "cached"]], "fonts status");
    assertEqual(["inter-bold.ttf", "hebrew.ttf"].map((n) => fonts.hitsOf(n)), [1, 1], "one download per font");
    // Font warnings only (`FONT_*`, `FONTS_*`): a host's other standing warnings stay, such as
    // Windows' `SANDBOX_DISABLED {reason: profileNotReady}` for the worker, hook and agent rows.
    // The timeout names what is left: a status line in the log is cut at 160 characters.
    let left = [];
    const fontWarnings = () => f(["status"]).warnings.filter((w) => /^FONTS?_/.test(w.code));
    await poll("no font warnings", () => (left = fontWarnings()).length === 0 || undefined, 10_000, () => `: ${JSON.stringify(left)}`);
    const online = frames(f);
    assertEngines(online.plans, "online");
    const onlineCaptions = captionsOf(online.plans);
    if (onlineCaptions.length === 0 || onlineCaptions.length !== offlineCaptions.length) {
      throw new Error(`online and offline plans should hold the same caption layers: ${onlineCaptions.length} online, ${offlineCaptions.length} offline`);
    }
    if (onlineCaptions.some((c) => !c.layout || c.unmeasured)) throw new Error(`online captions should be laid out: ${JSON.stringify(onlineCaptions)}`);
    // Only the caption layers changed (and the plan names the text engine that measured them).
    assertEqual(online.plans.map(({ plan }) => digest(withoutCaptions(plan))), before.plans.map(({ plan }) => digest(withoutCaptions(plan))), "non-caption layers");
    if (captionLines(f(["view"])).some((l) => l.includes("unmeasured"))) throw new Error("view still marks captions unmeasured");
    assertEqual(await exported(f), head, "no record written by fetching");
    assertEqual(records(project), recordsBefore, "records byte-identical before and after the fetch");

    step(6, "keyframed overlay opacity (easeOut); a dissolve between c1 and c3, crossfade on the linked audio");
    // A segment takes the EARLIER keyframe's interp, so easeOut goes on the first of the two.
    f(["keyframe", "set", id("img1"), "opacity", "--at", "0", "0", "--interp", "easeOut"]);
    f(["keyframe", "set", id("img1"), "opacity", "--at", "4s", "1"]);
    const dissolve = f(["transition", "set", "--between", id("c1"), id("c3"), "--kind", "dissolve", "--dur", "1s"]);
    assertEqual(
      dissolve.resolved.transitions.map((t) => [t.between, t.track]),
      [[[id("c1"), id("c3")], "t1"], [[id("c2"), id("c4")], "t2"]],
      "the dissolve and its linked audio crossfade",
    );
    assertEqual(dissolve.bindings, { $transition: id("tr1"), $transition2: id("tr2") }, "transition ids");

    step(7, "30 s; view, frame and audio plans equal the goldens");
    const status = f(["status"]);
    assertEqual(status.timelines.map((tl) => tl.end), ["30"], "timeline length");
    const view = f(["view"]);
    checkGolden("view.json", view);
    const final = frames(f);
    assertEngines(final.plans, "final");
    // The overlay (img1 from 1 s, keyframes at 0 and 4 s of the item) eases out: near 1 at 4.9 s
    // (not the linear 0.975), and at 1 s into the item the cubic-bezier(0, 0, 0.58, 1) value.
    const late = opacityAt(f, id("img1"), "4.9s");
    if (!(late > 0.99) || late === 0.975) throw new Error(`img1 opacity at 4.9s should be eased (> 0.99, not 0.975): ${late}`);
    const early = opacityAt(f, id("img1"), "2s");
    const wantEarly = cubicBezier(0, 0, 0.58, 1, 0.25);
    if (Math.abs(early - wantEarly) > 1e-3 || Math.abs(early - 0.25) < 0.05) {
      throw new Error(`img1 opacity 1 s into the item should be the eased ${wantEarly.toFixed(4)} (linear is 0.25): ${early}`);
    }
    checkGolden("frames.json", final.golden, { plans: final.plans });
    const audio = f(["eval", "audio", "--range", "0..30s"]).plan;
    checkGolden("audio.json", { range: "0..30s", sha256: digest(untag(audio)), items: audioSummary(audio) });
    if (!audio.items.some((i) => i.item === id("c7") && i.gain[0].db[0] === -6 && i.gain[0].shapes?.[0]?.kind === "fadeIn")) {
      throw new Error("the music should fade in at -6 dB");
    }

    step(8, "an overflowing caption is refused; deleting c3 prunes both transitions, undo restores them");
    const long = Array.from({ length: 40 }, (_, i) => `overflowing${i}`).join(" ");
    failure(raw(["caption", "set-text", id("cap1"), long]), "CAPTION_OVERFLOW", 3, "caption set-text");
    const deleted = f(["clip", "delete", id("c3")]);
    const removed = (diff) => diff.changes.filter((c) => c.kind === "transition" && c.change === "removed").map((c) => c.id);
    assertEqual(removed(deleted.diff), [id("tr1"), id("tr2")], "transitions pruned by deleting c3");
    if (f(["view"]).lines.some((l) => / tr\d+(_[0-9a-z]{4})? /.test(l))) throw new Error("a transition is left after deleting c3");
    f(["undo"]);
    const { rev, ...restored } = f(["view"]);
    assertEqual(restored, withoutRev(view), "view after undo");
    assertEqual(frames(f).golden, final.golden, "frames after undo");

    if (await realFonts(tmp)) log("real fonts: frames equal frames-real.json");
    log(`PASS reel in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    try {
      if (server) await stopServer(server);
    } finally {
      try {
        await fonts.close();
      } finally {
        removeTmp(tmp);
      }
    }
  }
}

/** The pins `caption import` plans: the bold preset's face, then the Hebrew fallback. */
const PINNED = [
  ["Inter|700|normal", "inter"],
  ["Test Hebrew|400|normal", "hebrew"],
];

const withoutRev = ({ rev, ...rest }) => rest;

/** A frame plan without its caption layers and text engine. */
function withoutCaptions(plan) {
  return { ...withoutEngine(plan), layers: plan.layers.filter((l) => !l.caption) };
}
