// 6F Task 16: the player in the browser. The project is the e2e reel (`scripts/e2e/reel.mjs`,
// steps 1–4 and 6: three clips of an A/V shot with linked audio, one at 3/2, a PNG overlay with
// eased opacity keyframes, a dotLottie graphic with a slot, a WAV music bed, Latin and Hebrew
// captions, a dissolve; its shot and music generated here, below, as decodable media), built by `fin` alone against the run's server, with font fetching
// off (no network: the captions stay unmeasured, as the reel's offline step leaves them).
//
// Before 6F Batch C there is no compositor in the browser, so the engine's video is the
// server-frames provider (`media.previewFrames`, the look pipeline): what these rows prove now is
// the player's own machinery — the mount check, the render worker and its RPC bridge, the audio
// clock driving the frames (the real worklet mixer playing the reel's audio), server frames shown
// in order to the end, the last good frame kept through a refused scrub, and the fallback's
// server-frames scrub and `<video>` playback. When the compositor provider lands, the same rows
// run on it (the report names the provider; the frame-id parity rows are Task 21's).
//
// Needs (beside the shared harness builds): fin-node's `test-hooks` build (the fixture writers;
// the server is started with `FIN_NODE_BINARY_DIR` pointing at it) and the release `fin`.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import type {} from "../harness.ts";
import type { FrameSeen, VideoState } from "../player-rows.ts";
import type { PlayerReport } from "../player.ts";

/** The e2e scenarios' fixture writers (fin-node's `test-hooks` build) and id helpers: untyped `.mjs`. */
interface E2eHelpers {
  writeFixtureOf(kind: string, path: string): Promise<void>;
  tagged(tag: string): (id: string) => string;
  tagOf(value: unknown): string;
}
const E2E: string = "../../../../scripts/e2e/";
async function e2e(): Promise<E2eHelpers> {
  const [fx, ids] = await Promise.all([import(new URL(`${E2E}fixture.mjs`, import.meta.url).href), import(new URL(`${E2E}ids.mjs`, import.meta.url).href)]);
  return { ...fx, ...ids } as E2eHelpers;
}
import { expect, type RunningHarness, test } from "../fixtures.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const WORDS = [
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
/** The reel's golden frame times (`reel.mjs` `FRAME_TIMES`), as rationals. */
const LOOK_TIMES = ["0", "1/2", "49/10", "49/5", "12", "20", "299/10"];
const END_FRAME = 30 * 30 - 1;

interface Reel {
  projectId: string;
  timeline: string;
  dir: string;
  shot: string;
  /** Codes `media.previewFrames` (the look pipeline) skips at the golden times: the ones expected. */
  expected: string[];
}

const reels = new Map<string, Promise<Reel>>();

/** The reel, built once per server. */
function reel(h: RunningHarness): Promise<Reel> {
  let r = reels.get(h.origin);
  if (r === undefined) reels.set(h.origin, (r = buildReel(h)));
  return r;
}

/** The music bed: 16-bit mono 48 kHz, a 330 Hz tone (the reel's `wav:30` fixture holds no samples). */
function writeMusic(path: string, seconds: number): void {
  const rate = 48_000;
  const frames = seconds * rate;
  const data = Buffer.alloc(frames * 2);
  for (let i = 0; i < frames; i++) data.writeInt16LE(Math.round(0.3 * Math.sin((2 * Math.PI * 330 * i) / rate) * 32767), i * 2);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVEfmt ", 8);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(1, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * 2, 28);
  h.writeUInt16LE(2, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  writeFileSync(path, Buffer.concat([h, data]));
}

/**
 * The shot: 15 s of a generated AV1 pattern clip with a stereo tone (`make_fixture --audio`), in
 * place of the reel's H.264 fixture, which no decoder on Linux reads (no proxy, no look frame).
 */
function writeShot(path: string): void {
  const args = ["run", "-q", "--locked", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", path, "--frames", "450", "--size", "320x180", "--rate", "30", "--audio"];
  execFileSync("cargo", args, { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 900_000 });
}

async function buildReel(h: RunningHarness): Promise<Reel> {
  // No network: background font fetching off (the server re-reads its settings while it runs).
  const settingsPath = join(h.serverData, "settings.json");
  const settings = JSON.parse(readFileSync(settingsPath, "utf8")) as Record<string, unknown>;
  writeFileSync(settingsPath, JSON.stringify({ ...settings, fonts: { autoFetch: false } }));
  const { writeFixtureOf, tagged, tagOf } = await e2e();
  const dir = join(h.projectRoot, "reel");
  h.fin(["project", "create", dir, "--name", "Reel"], { cwd: h.projectRoot });
  const f = (args: string[]) => h.fin(args, { cwd: dir }) as Record<string, any>;
  const tracks = ["audio", "caption", "video"].map((kind) => f(["track", "add", "--kind", kind]).bindings.$track as string);
  const id = tagged(tagOf(tracks[0]));
  writeShot(join(dir, "shot.mp4"));
  await writeFixtureOf("png", join(dir, "logo.png"));
  await writeFixtureOf("dotlottie", join(dir, "title.lottie"));
  writeMusic(join(dir, "music.wav"), 30);
  for (const p of ["shot.mp4", "logo.png", "title.lottie", "music.wav"]) f(["asset", "add", p]);
  for (const a of [["--at", "0", "--dur", "10s"], ["--at", "end", "--in", "2s", "--dur", "6s"], ["--at", "end", "--in", "1s", "--dur", "14s"]]) f(["clip", "insert", "--track", "t1", "--asset", id("a1"), ...a]);
  f(["param", "set", id("c3"), "speed", "3/2"]);
  f(["param", "set", id("c4"), "speed", "3/2"]);
  f(["image", "insert", "--track", id("t5"), "--at", "1s", "--asset", id("a2"), "--dur", "5s"]);
  f(["graphic", "insert", "--track", id("t5"), "--at", "8s", "--template", id("a3"), "--slot", "title=Reel"]);
  f(["clip", "insert", "--track", id("t3"), "--at", "0", "--asset", id("a4"), "--dur", "30s"]);
  f(["param", "set", id("c7"), "audio.gain", "-6dB"]);
  writeFileSync(join(dir, "words.json"), JSON.stringify(WORDS));
  f(["caption", "import", "--track", id("t4"), "--words", "words.json", "--style", "preset:bold"]);
  f(["keyframe", "set", id("img1"), "opacity", "--at", "0", "0", "--interp", "easeOut"]);
  f(["keyframe", "set", id("img1"), "opacity", "--at", "4s", "1"]);
  f(["transition", "set", "--between", id("c1"), id("c3"), "--kind", "dissolve", "--dur", "1s"]);
  const { projects } = await h.call<{ projects: Array<{ projectId: string; dir?: string }> }>("project.list", {});
  const projectId = projects.find((p) => p.dir === dir)?.projectId;
  if (projectId === undefined) throw new Error(`project.list has no project at ${dir}`);
  const snap = await h.call<{ project: { timelines: Array<{ id: string }> } }>("snapshot.get", { projectId, branch: "main" });
  const timeline = snap.project.timelines[0]!.id;
  // The shot's audio and video (Opus in its 540 proxy) and the music's pcm48, made before playing.
  f(["media", "proxy", id("a1")]);
  await h.call("media.pcm", { projectId, asset: id("a4") });
  const look = await h.call<{ skipped?: Array<{ code: string }> }>("media.previewFrames", { projectId, timeline, branch: "main", at: LOOK_TIMES, maxSide: 640 });
  return { projectId, timeline, dir, shot: id("a1"), expected: [...new Set((look.skipped ?? []).map((s) => s.code))].sort() };
}

async function open(page: Page, h: RunningHarness, r: Reel, fallback = false): Promise<PlayerReport> {
  await page.exposeFunction("__finTicket", () => h.ticket());
  return page.evaluate((o) => window.__harness.player.mount(o), { ws: `${h.origin.replace(/^http/, "ws")}/rpc`, projectId: r.projectId, timeline: r.timeline, width: 360, height: 640, fallback });
}

/** The canvas's pixels as the page shows them (a clip of the page: Electron's element screenshots wait for a stability its headless window never reports). */
async function canvasShot(page: Page): Promise<Buffer> {
  const box = await page.locator("#player").boundingBox();
  if (box === null) throw new Error("the player's canvas is not laid out");
  return page.screenshot({ clip: box, animations: "disabled" });
}

/** The codes of the player's notices, without the ones the fallback adds by design. */
const codes = (notices: unknown[]): string[] => [...new Set(notices.map((n) => (n as { code: string }).code))].sort();

test.describe("player", () => {
  test.beforeEach(({ harness }) => {
    test.setTimeout(600_000);
    return reel(harness).then(() => undefined);
  });

  test("plays_reel_60s_no_errors", async ({ opened, harness }, info) => {
    const r = await reel(harness);
    const page = opened.page;
    const mounted = await open(page, harness, r);
    expect(mounted.mode).toBe("engine");
    // Before Batch C the render worker's only provider is server frames.
    expect(["compositor", "serverFrames"]).toContain(mounted.provider);
    await page.evaluate(() => window.__harness.player.seek("0"));
    await page.evaluate(() => window.__harness.player.play());
    // 30 s of reel in real time, within 60 s of wall time.
    const ended = await page.evaluate(() => window.__harness.player.until("ended", 60_000));
    // At the end the player shows the reel's last frame (drawn after the clock passes the end).
    await expect.poll(async () => (await page.evaluate(() => window.__harness.player.seen())).frames.at(-1)?.frame, { timeout: 15_000 }).toBe(END_FRAME);
    const { frames, notices, report } = await page.evaluate(() => window.__harness.player.seen());
    await page.evaluate(() => window.__harness.player.close());
    info.annotations.push({ type: "playback", description: JSON.stringify({ provider: report.provider, audioPath: report.audioPath, frames: report.frames, shown: frames.length, scheduler: report.scheduler && { cadenceMs: report.scheduler.cadenceMs, lateFrames: report.scheduler.lateFrames, stalls: report.scheduler.stalls }, expected: r.expected, notices: codes(notices) }) });
    expect(ended.state, JSON.stringify(ended.notices)).toBe("ended");
    const ids = frames.map((x: FrameSeen) => x.frame);
    // Frame ids in order: never back, from the first frame to the reel's last.
    expect(ids[0]).toBe(0);
    expect(ids.at(-1)).toBe(END_FRAME);
    expect(ids.every((n, i) => i === 0 || n >= ids[i - 1]!), JSON.stringify(ids)).toBe(true);
    // Liveness, not a rate: server frames skip what they cannot draw in time (the counts are
    // recorded above); at least one new frame per two seconds of reel.
    expect(ids.length).toBeGreaterThanOrEqual(15);
    // Notices only the expected ones: what the look pipeline itself skips in this reel.
    expect(codes(notices).filter((c) => !r.expected.includes(c)), JSON.stringify(notices)).toEqual([]);
    expect(report.audioPath).toMatch(/^(worklet|mixAhead)$/);
  });

  // 6F Task 9: the compositor provider, asked for (`PlayerOptions.providers`; not the default
  // until it draws every kind of layer server frames do). Each seek draws the frame through
  // `fin-wasm`'s WebGPU compositor onto the canvas: the clips through the measured ingest (on this
  // host's SwiftShader the external copy fails, so `planes`), the image raster; what it cannot draw
  // yet is reported with the look's codes.
  test("compositor_provider_draws", async ({ opened, harness, shell }, info) => {
    const r = await reel(harness);
    const page = opened.page;
    await page.exposeFunction("__finTicket", () => harness.ticket());
    const mounted = await page.evaluate((o) => window.__harness.player.mount(o), { ws: `${harness.origin.replace(/^http/, "ws")}/rpc`, projectId: r.projectId, timeline: r.timeline, width: 360, height: 640, providers: ["compositor" as const] });
    expect(mounted.mode).toBe("engine");
    expect(mounted.provider).toBe("compositor");
    // Pixels where the shell's page can be captured (Chromium: Electron's headless window composites nothing).
    const pixels = shell === "chromium";
    const before = pixels ? await canvasShot(page) : null;
    for (const t of ["0", "1", "5", "8"]) await page.evaluate((x) => window.__harness.player.seek(x), t);
    const after = pixels ? await canvasShot(page) : null;
    const { frames, notices, report } = await page.evaluate(() => window.__harness.player.seen());
    await page.evaluate(() => window.__harness.player.close());
    info.annotations.push({ type: "compositor", description: JSON.stringify({ provider: report.provider, ingest: report.ingest, adapter: report.adapter, lottie: report.lottie, frames: report.frames, shown: frames.map((f: FrameSeen) => [f.frame, f.stale ?? false]), notices: notices.map((n) => { const x = n as { code: string; details?: { reason?: string; kind?: string } }; return [x.code, x.details?.reason, x.details?.kind]; }) }) });
    expect(report.provider).toBe("compositor");
    expect(report.ingest).toMatch(/^(external|planes)$/);
    expect(frames.some((f: FrameSeen) => f.stale !== true), "a frame was drawn").toBe(true);
    if (after !== null && before !== null) expect(after.equals(before), "the canvas changed").toBe(false);
    // No clip or image of the reel is left out: their pictures are the client's.
    const left = notices.filter((n) => ["clip", "image"].includes(String((n as { details?: { kind?: string } }).details?.kind)));
    expect(left, JSON.stringify(left)).toEqual([]);
    expect(notices.filter((n) => (n as { code: string }).code === "GPU_DEVICE_LOST"), "the device stays").toEqual([]);
  });

  test("scrub_keeps_last_good_frame", async ({ opened, harness, shell }, info) => {
    const r = await reel(harness);
    const page = opened.page;
    await open(page, harness, r);
    // What the canvas shows, by the player's frame events (every shell) and by its pixels where
    // the shell's page can be captured (Chromium: Electron's headless window produces no frames).
    const pixels = shell === "chromium";
    if (!pixels) info.annotations.push({ type: "pixels", description: `not compared in ${shell}: its headless window composites nothing to capture` });
    const shot = async (): Promise<Buffer | null> => (pixels ? canvasShot(page) : null);
    const shownTime = async (): Promise<string | null | undefined> => (await page.evaluate(() => window.__harness.player.seen())).frames.at(-1)?.time;
    await page.evaluate(() => window.__harness.player.seek("5"));
    expect(await shownTime()).toBe("5");
    const good = await shot();
    // A time the server refuses (past the reel's end): the frame stays up, a notice says why.
    const refused = await page.evaluate(() => window.__harness.player.seek("99"));
    expect(refused.frames.stale).toBeGreaterThan(0);
    expect(refused.notices.length).toBeGreaterThan(0);
    expect(await shownTime()).toBe("5");
    expect(await shot()).toEqual(good);
    // A drag: the newest seek wins, and shows what a seek to it alone shows.
    await page.evaluate(() => window.__harness.player.drag(["1", "2", "3", "4", "6", "8", "10", "12"]));
    expect(await shownTime()).toBe("12");
    const dragged = await shot();
    if (pixels) expect(dragged).not.toEqual(good);
    await page.evaluate(() => window.__harness.player.seek("5"));
    expect(await shot()).toEqual(good);
    await page.evaluate(() => window.__harness.player.seek("12"));
    expect(await shot()).toEqual(dragged);
    await page.evaluate(() => window.__harness.player.close());
  });

  test("server_frames_fallback_end_to_end", async ({ opened, harness, shell }, info) => {
    const r = await reel(harness);
    const page = opened.page;
    const mounted = await open(page, harness, r, true);
    expect(mounted).toMatchObject({ mode: "fallback", provider: "serverFrames", audioPath: "videoElement" });
    // Scrub: a server frame on the canvas (its pixels compared where the page can be captured).
    const shown = async (): Promise<string | null | undefined> => (await page.evaluate(() => window.__harness.player.seen())).frames.at(-1)?.time;
    await page.evaluate(() => window.__harness.player.seek("12"));
    expect(await shown()).toBe("12");
    const at12 = shell === "chromium" ? await canvasShot(page) : null;
    await page.evaluate(() => window.__harness.player.seek("2"));
    expect(await shown()).toBe("2");
    if (at12 !== null) expect(await canvasShot(page)).not.toEqual(at12);
    // Playback: the shot's 540 proxy in the `<video>` beside the canvas, the canvas hidden.
    await page.evaluate(() => window.__harness.player.play());
    await expect.poll(async () => {
      const v = (await page.evaluate(() => window.__harness.player.video())) as VideoState | null;
      return v !== null && !v.paused && v.currentTime > 2.5;
    }, { timeout: 30_000 }).toBe(true);
    const playing = (await page.evaluate(() => window.__harness.player.video())) as VideoState;
    expect(playing.display).toBe("");
    expect(playing.canvasDisplay).toBe("none");
    expect(new URL(playing.src).pathname).toMatch(/^\/media\//);
    await page.waitForTimeout(1_500);
    const paused = await page.evaluate(() => window.__harness.player.pause());
    const after = (await page.evaluate(() => window.__harness.player.video())) as VideoState;
    expect(after).toMatchObject({ paused: true, display: "none", canvasDisplay: "" });
    const { frames, notices } = await page.evaluate(() => window.__harness.player.seen());
    await page.evaluate(() => window.__harness.player.close());
    info.annotations.push({ type: "fallback", description: JSON.stringify({ frames: frames.length, state: paused.state, notices: codes(notices) }) });
    // Time moved forward through the clip, read back from the element.
    const played = frames.filter((x: FrameSeen) => x.provider === "videoElement").map((x: FrameSeen) => x.frame);
    expect(played.length).toBeGreaterThan(10);
    expect(played.every((n, i) => i === 0 || n >= played[i - 1]!)).toBe(true);
    // The reel's overlay, graphic and captions are absent without the compositor, and said so.
    const absent = notices.filter((n) => (n as { code: string; details: { reason?: string } }).code === "LAYER_UNAVAILABLE" && (n as { details: { reason?: string } }).details.reason === "noCompositor").map((n) => (n as { details: { kind: string } }).details.kind);
    expect(absent).toEqual(expect.arrayContaining(["image", "caption"]));
  });
});
