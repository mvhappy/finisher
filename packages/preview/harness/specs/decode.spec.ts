// 6F Task 13: the decode path in the browser. T3 (spec §13.4): the browser's WebCodecs AV1 decode
// of generated fixtures, copied out as I420, equals dav1d's planes frame by frame (AV1 decoding is
// normative). The frame-id row: the shipped `DecoderPool` (GOP fetches through `CapUrls` with byte
// ranges, `fin-wasm`'s demux and `frame_at`, the frame ring) shows, at each midpoint between two of
// the original's frames and a millionth of a tick either side, the frame `fin_media::frame_at` names,
// stepping forward (playback), backward (seeks) and as a fast drag (the 540 lane).
//
// The fixtures are made at run time by `fin-wasm`'s `decode_fixtures` example (SVT-AV1 pattern
// clips, dav1d's planes and the native `frame_at` answers; nothing is committed) and served by the
// spec with byte ranges at `/harness/decode-fixtures/`. A cold build of the example can outlast a
// test: build it first (`cargo build --release -p fin-wasm --example decode_fixtures`).
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { Page, Route } from "@playwright/test";
import type {} from "../harness.ts";
import { checkoutTarget } from "../../../../scripts/fetch-electron-ffmpeg.mjs";
import { expect, test } from "../fixtures.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const OUT = join(checkoutTarget(), "decode-fixtures");

interface NativeFrame {
  sha256: string;
  id: number | null;
  width: number;
  height: number;
}
interface Expectations {
  fixtures: Array<{ file: string; width: number; height: number; frames: NativeFrame[] }>;
  frameIds: { proxy: string; table: string; probes: Array<{ label: string; num: number; den: number; index: number; outOfRange: boolean }> };
}

let made: Expectations | undefined;
/** The fixtures and dav1d's answers, generated once per run. */
function fixtures(): Expectations {
  if (made !== undefined) return made;
  rmSync(OUT, { recursive: true, force: true });
  execFileSync("cargo", ["run", "-q", "--release", "-p", "fin-wasm", "--example", "decode_fixtures", "--", OUT], { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 1_200_000 });
  made = JSON.parse(readFileSync(join(OUT, "decode.json"), "utf8")) as Expectations;
  return made;
}

/** Serves `OUT`'s files at `decode-fixtures/` beside the page, honouring one `bytes=` range. */
async function serveFixtures(page: Page): Promise<void> {
  await page.route("**/harness/decode-fixtures/**", async (route: Route) => {
    const path = join(OUT, basename(new URL(route.request().url()).pathname));
    if (!existsSync(path)) return route.fulfill({ status: 404 });
    const body = readFileSync(path);
    const headers = { "Content-Type": "application/octet-stream", "Cross-Origin-Resource-Policy": "same-origin", "Accept-Ranges": "bytes" };
    const m = /^bytes=(\d+)-(\d*)$/.exec(route.request().headers()["range"] ?? "");
    if (m === null) return route.fulfill({ status: 200, headers, body });
    const from = Number(m[1]);
    const to = Math.min(m[2] === "" ? body.length - 1 : Number(m[2]), body.length - 1);
    if (from >= body.length) return route.fulfill({ status: 416, headers: { ...headers, "Content-Range": `bytes */${body.length}` } });
    return route.fulfill({ status: 206, headers: { ...headers, "Content-Range": `bytes ${from}-${to}/${body.length}` }, body: body.subarray(from, to + 1) });
  });
}

test.describe("decode", () => {
  test.beforeAll(() => {
    test.setTimeout(1_200_000);
    fixtures();
  });

  test("t3_av1_decode_bit_exact", async ({ opened }, info) => {
    const fx = fixtures();
    await serveFixtures(opened.page);
    for (const f of fx.fixtures) {
      const report = await opened.page.evaluate((file) => window.__harness.decode.t3(file), f.file);
      // Only a shell with no AV1 decoder skips (a missing API); a decode that differs fails.
      test.skip(!report.supported, `this shell does not decode ${report.codec} (VideoDecoder.isConfigSupported)`);
      info.annotations.push({ type: "t3", description: JSON.stringify({ file: f.file, codec: report.codec, frames: report.frames.length, format: report.frames[0]?.format }) });
      expect(report.frames.map((x) => x.index), f.file).toEqual(f.frames.map((_, i) => i));
      report.frames.forEach((got, i) => {
        const want = f.frames[i]!;
        expect(want.id, `${f.file}: dav1d's frame ${i} carries its id`).toBe(i);
        expect(got.format, `${f.file} frame ${i}`).toBe("I420");
        expect([got.width, got.height], `${f.file} frame ${i}`).toEqual([want.width, want.height]);
        expect(got.sha256, `${f.file} frame ${i}: the browser's planes equal dav1d's`).toBe(want.sha256);
      });
    }
  });

  test("frame_ids_through_proxy_midpoints", async ({ opened }, info) => {
    const fx = fixtures();
    await serveFixtures(opened.page);
    const probes = fx.frameIds.probes;
    const supported = await opened.page.evaluate(async () => typeof VideoDecoder !== "undefined" && (await VideoDecoder.isConfigSupported({ codec: "av01.0.04M.08", codedWidth: 192, codedHeight: 108 })).supported === true);
    test.skip(!supported, "this shell does not decode AV1 (VideoDecoder.isConfigSupported)");
    const passes = await opened.page.evaluate((o) => window.__harness.decode.frameIds(o), { proxy: fx.frameIds.proxy, table: fx.frameIds.table, probes: probes.map(({ label, num, den }) => ({ label, num, den })) });
    // The frame a hash shows is the one dav1d decoded to it, whose id is read from its pixels.
    const proxy = fx.fixtures.find((f) => f.file === fx.frameIds.proxy)!;
    const idOf = new Map(proxy.frames.map((f) => [f.sha256, f.id]));
    const byLabel = new Map(probes.map((p) => [p.label, p]));
    const check = (pass: string, answers: typeof passes.forward, tier: string) => {
      for (const a of answers) {
        const p = byLabel.get(a.label)!;
        const where = `${pass} ${a.label}`;
        // The browser's sampling rule is the native one (spec §10.2, Decision 11) ...
        expect(a.index, `${where}: frame_at in the browser`).toBe(p.index);
        expect(a.outOfRange, where).toBe(p.outOfRange);
        expect(a.stale, where).toBe(false);
        expect(a.tier, where).toBe(tier);
        // ... and the frame the pool shows for it is that frame: its id, read back.
        expect(a.frame?.sha256, `${where}: an I420 frame`).toBeTruthy();
        expect(idOf.get(a.frame!.sha256!), `${where}: the id shown`).toBe(p.index);
      }
    };
    expect(passes.forward).toHaveLength(probes.length);
    expect(passes.backward).toHaveLength(probes.length);
    expect(passes.drag).toHaveLength(probes.filter((p) => p.label.startsWith("mid ")).length);
    check("forward", passes.forward, "1080");
    check("backward", passes.backward, "1080");
    // A fast drag moves to the 540 lane (the fixture stands for both tiers): same frames.
    check("drag", passes.drag, "540");
    info.annotations.push({ type: "probes", description: `${probes.length} probe times, forward and backward, ${passes.drag.length} dragged` });
    // The probes cross every midpoint, so each original frame was shown at least once.
    expect(new Set(passes.forward.map((a) => a.index)).size).toBe(proxy.frames.length);
  });
});
