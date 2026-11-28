// 6F Tasks 24–25 (spec §12 *(verify)*, Decision 8): WebCodecs H.264 decode on the host's OS
// decoder, in Chromium, Electron and Electron with the open-codecs ffmpeg. A frame-id clip is made
// at run time by the OS encoder (`fin-codecs`' `make_fixture --codec h264`: VideoToolbox on
// macOS, Media Foundation on Windows; nothing is committed), demuxed by `fin-wasm` and decoded by
// `VideoDecoder` in the page with no preference (what the shipped pool asks), with
// `prefer-hardware` and, recorded only, with `prefer-software` (is there a software fallback?);
// each frame's id is read from its Y plane. Which decoder ran is read from
// Chromium's media log over CDP (`kVideoDecoderName`, `kIsPlatformVideoDecoder`; Task 2's method,
// `third_party/preview-tools.json` `videoDecoderInMediaLog`), never assumed from JavaScript.
//
// The row's answer is recorded as JSON test output (`h264.json`) in every shell. It gates: every
// frame back in order with its own id wherever the shell decodes H.264 at all; under
// `FIN_REQUIRE_HW_DECODE=1`, a platform (hardware) decoder in Chromium and the default Electron.
// The open-codecs Electron build is the question spec §12 asks, so its answer is recorded, not
// required: a "no" means the desktop app takes AV1 proxies only.
//
// A host with no OS H.264 encoder (Linux until 6B-2) skips. A cold build of the example can outlast
// the test: build it first (`cargo build --release -p fin-codecs --features testing --example make_fixture`).
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { CDPSession } from "@playwright/test";
import type {} from "../harness.ts";
import type { H264Report } from "../h264-rows.ts";
import { checkoutTarget } from "../../../../scripts/fetch-electron-ffmpeg.mjs";
import { serveDir, serveParityWasm } from "../corpus.ts";
import { expect, test } from "../fixtures.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const OUT = join(checkoutTarget(), "h264-fixtures");

/** The clips: the `1080` proxy tier's size, in order and with B-frames (reordered output). */
const CLIPS = [
  { file: "h264-1080.mp4", args: ["--size", "1920x1080", "--frames", "60"] },
  { file: "h264-1080-bframes.mp4", args: ["--size", "1920x1080", "--frames", "60", "--b-frames"] },
] as const;

const osEncoder = process.platform === "darwin" || process.platform === "win32";

let made = false;
function makeClips(): void {
  if (made) return;
  rmSync(OUT, { recursive: true, force: true });
  mkdirSync(OUT, { recursive: true });
  for (const c of CLIPS) {
    execFileSync("cargo", ["run", "-q", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", join(OUT, c.file), "--codec", "h264", ...c.args], { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 1_200_000 });
  }
  made = true;
}

interface DecoderSeen {
  name: string | null;
  platform: boolean | null;
  messages: string[];
}

/**
 * Collects every WebCodecs player's decoder properties and messages from the media log; `take()`
 * returns the players with a decoder seen since the last call and forgets them.
 */
async function mediaLog(cdp: CDPSession): Promise<{ take(): DecoderSeen[] }> {
  const players = new Map<string, DecoderSeen>();
  const at = (id: string) => {
    let p = players.get(id);
    if (p === undefined) players.set(id, (p = { name: null, platform: null, messages: [] }));
    return p;
  };
  cdp.on("Media.playerPropertiesChanged", (e: { playerId: string; properties: Array<{ name: string; value: string }> }) => {
    for (const { name, value } of e.properties) {
      if (name === "kVideoDecoderName") at(e.playerId).name = value;
      if (name === "kIsPlatformVideoDecoder") at(e.playerId).platform = value === "true";
    }
  });
  cdp.on("Media.playerMessagesLogged", (e: { playerId: string; messages: Array<{ level: string; message: string }> }) => {
    for (const m of e.messages) at(e.playerId).messages.push(`${m.level}: ${m.message}`);
  });
  await cdp.send("Media.enable");
  return {
    take() {
      const seen = [...players.values()].filter((p) => p.name !== null);
      players.clear();
      return seen;
    },
  };
}

test.describe("h264", () => {
  test.skip(!osEncoder, "no OS H.264 encoder on this host to make the clip (VideoToolbox, Media Foundation)");
  test.beforeAll(() => {
    test.setTimeout(1_200_000);
    makeClips();
  });

  test("h264_hardware_decode", async ({ opened, shell }, info) => {
    makeClips();
    const { page } = opened;
    await serveParityWasm(page);
    await serveDir(page, "h264-fixtures", OUT);
    const log = await mediaLog(await page.context().newCDPSession(page));
    const rows: Array<{ file: string; hardwareAcceleration: string; report: Omit<H264Report, "frames"> & { ids: number; inOrder: boolean; formats: string[] }; decoders: DecoderSeen[] }> = [];
    for (const clip of CLIPS) {
      for (const hw of ["no-preference", "prefer-hardware", "prefer-software"] as const) {
        log.take();
        const report = await page.evaluate(([file, h]) => window.__harness.h264.decode(file, h), [clip.file, hw] as const);
        // Properties arrive on the media log a moment after the decoder reports them.
        await page.waitForTimeout(500);
        const decoders = log.take();
        const { frames, ...rest } = report;
        const inOrder = frames.length === report.samples && frames.every((f, i) => f.index === i && f.id === i);
        rows.push({ file: clip.file, hardwareAcceleration: hw, report: { ...rest, ids: frames.filter((f) => f.id !== null).length, inOrder, formats: [...new Set(frames.map((f) => String(f.format)))] }, decoders });
        // A shell that decodes H.264 at all gives every frame back in presentation order, each with its own id.
        if (report.error === null && frames.length > 0) {
          expect(frames.map((f) => f.index), `${shell} ${clip.file} ${hw}: the frames in order`).toEqual(frames.map((_, i) => i));
          expect(frames.map((f) => f.id), `${shell} ${clip.file} ${hw}: each frame's own id`).toEqual(frames.map((_, i) => i));
          expect(frames.length, `${shell} ${clip.file} ${hw}: every sample decoded`).toBe(report.samples);
        }
      }
    }
    const row = { shell, platform: `${process.platform}-${process.arch}`, rows };
    writeFileSync(info.outputPath("h264.json"), JSON.stringify(row, null, 2));
    await info.attach("h264.json", { path: info.outputPath("h264.json"), contentType: "application/json" });
    const verdict = rows.map((r) => `${r.file} ${r.hardwareAcceleration}: ${r.report.error ?? (r.report.inOrder ? "decoded" : "wrong frames")}, decoder ${r.decoders.map((d) => `${d.name}${d.platform ? " (platform)" : ""}`).join(", ") || "none logged"}`);
    info.annotations.push({ type: "h264", description: verdict.join("; ") });
    console.log(`h264 [${shell}]\n  ${verdict.join("\n  ")}`);
    if (process.env.FIN_REQUIRE_HW_DECODE === "1" && shell !== "electron-open-codecs") {
      // `prefer-software` is recorded only: whether the shell has a software H.264 decoder to fall back on.
      for (const r of rows.filter((x) => x.hardwareAcceleration !== "prefer-software")) {
        expect(r.report.error, `${shell} ${r.file} ${r.hardwareAcceleration}`).toBeNull();
        expect(r.report.inOrder, `${shell} ${r.file} ${r.hardwareAcceleration}`).toBe(true);
        expect(r.decoders.some((d) => d.platform === true), `${shell} ${r.file} ${r.hardwareAcceleration}: a platform decoder (FIN_REQUIRE_HW_DECODE=1): ${JSON.stringify(r.decoders)}`).toBe(true);
      }
    }
  });
});
