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
import type { Page } from "@playwright/test";
import type {} from "../harness.ts";
import type { FrameSeen, VideoState } from "../player-rows.ts";
import type { PlayerReport } from "../player.ts";
import { expect, type RunningHarness, test } from "../fixtures.ts";
import { END_FRAME, type Reel, reel } from "../reel.ts";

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
