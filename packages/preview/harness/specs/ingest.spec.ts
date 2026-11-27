// 6F Task 9 (Decision 4): the two ingests of a decoded frame in the browser. A generated AV1
// frame-id clip (`fin-wasm`'s `ingest_fixtures` example: SVT-AV1, BT.709 limited) is decoded by
// WebCodecs and drawn by `fin-wasm`'s WebGPU compositor (SwiftShader on Linux CI) through
// `copyExternalImageToTexture` (`external`) and through `VideoFrame.copyTo` planes and the YUV
// ingest native uses (`planes`), two plans a frame (a clip filling the frame; the clip scaled,
// turned and faded onto a smaller output).
//
// - `external_copy_t1`: the two ingests compared on every frame and plan, and the shipped
//   `measureIngest` (the compositor provider's per-mount check) picks `external` only where the
//   copy is within T1 of the planes ingest, else `planes`; its choice is the `ingest` the report
//   records. Measured on the Linux harness (SwiftShader, `gpuArgs`' flags): Chromium and both
//   Electron builds take `copyExternalImageToTexture(VideoFrame)` but leave the texture invalid (the
//   frame drawn from it fails validation), so the choice is `planes` (without Vulkan and ANGLE on
//   SwiftShader, Chromium throws "Failed to copy content from video element" and Electron loses the
//   device). A shell that copies must be within T1 on every row to be `external`. An `ImageBitmap`
//   copy of the same frame (not a shipped path) is recorded beside it.
// - `planes_ingest_equals_native_ingest`: the planes path within T1 of the CPU reference of the
//   same planes (rendered natively from dav1d's decode, which the browser's equals byte for byte:
//   checked here too, T3), every frame and plan, every shell.
//
// The fixtures are made once per run (nothing is committed) and served at `ingest-fixtures/`. A
// cold build of the example can outlast a test: build it first (`cargo build --release -p fin-wasm
// --features parity --example ingest_fixtures`).
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { Page, Route } from "@playwright/test";
import type {} from "../harness.ts";
import type { IngestPlan, IngestReport } from "../ingest-rows.ts";
import { checkoutTarget } from "../../../../scripts/fetch-electron-ffmpeg.mjs";
import { expect, test } from "../fixtures.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const OUT = join(checkoutTarget(), "ingest-fixtures");

interface Fixtures {
  file: string;
  width: number;
  height: number;
  colour: unknown;
  frames: string[];
  plans: IngestPlan[];
}

let made: Fixtures | undefined;
function fixtures(): Fixtures {
  if (made !== undefined) return made;
  rmSync(OUT, { recursive: true, force: true });
  execFileSync("cargo", ["run", "-q", "--release", "-p", "fin-wasm", "--features", "parity", "--example", "ingest_fixtures", "--", OUT], { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 1_200_000 });
  made = JSON.parse(readFileSync(join(OUT, "ingest.json"), "utf8")) as Fixtures;
  return made;
}

async function serveFixtures(page: Page): Promise<void> {
  await page.route("**/harness/ingest-fixtures/**", async (route: Route) => {
    const path = join(OUT, basename(new URL(route.request().url()).pathname));
    if (!existsSync(path)) return route.fulfill({ status: 404 });
    return route.fulfill({ status: 200, headers: { "Content-Type": "application/octet-stream", "Cross-Origin-Resource-Policy": "same-origin" }, body: readFileSync(path) });
  });
}

const reports = new Map<string, IngestReport>();
/** The page's rows, once per shell. */
async function report(page: Page, shell: string): Promise<IngestReport> {
  const had = reports.get(shell);
  if (had !== undefined) return had;
  const fx = fixtures();
  await serveFixtures(page);
  const r = await page.evaluate((o) => window.__harness.ingest.rows(o), { file: fx.file, plans: fx.plans });
  reports.set(shell, r);
  return r;
}

const show = (m: { psnr: number; maxAbs: number; over2: number } | string | null | undefined): string =>
  m === null || m === undefined ? "refused" : typeof m === "string" ? `refused (${m})` : `${m.psnr === null || m.psnr === Infinity ? "inf" : m.psnr.toFixed(2)} dB, max ${m.maxAbs}, over2 ${m.over2.toFixed(5)}`;
const within = (m: { psnr: number | null; maxAbs: number; over2: number }): boolean => m.over2 <= 0.001 && m.maxAbs <= 8 && (m.psnr === null || m.psnr >= 50);

test.describe("ingest", () => {
  test.beforeAll(() => {
    test.setTimeout(1_200_000);
    fixtures();
  });

  test("planes_ingest_equals_native_ingest", async ({ opened, shell }, info) => {
    const fx = fixtures();
    const r = await report(opened.page, shell);
    test.skip(!r.supported, `this shell does not decode ${r.codec} (VideoDecoder.isConfigSupported)`);
    expect(r.planes, "the browser's planes are dav1d's (T3)").toEqual(fx.frames);
    expect(r.colour, "the planes ingest reads the clip's tags").toEqual(fx.colour);
    expect(r.rows!.length).toBe(fx.frames.length * fx.plans.length);
    for (const row of r.rows!) {
      info.annotations.push({ type: "planes", description: `${row.frame}/${row.plan}: ${show(row.planesVsReference)}` });
      expect(within(row.planesVsReference), `frame ${row.frame} ${row.plan}: planes vs the CPU reference, ${show(row.planesVsReference)}`).toBe(true);
    }
  });

  // The Lottie upload on a GPU (Task 17's hand-off, never exercised on a GPU before): a straight
  // frame written by `lottie/upload.ts` into a texture on the compositor's device and drawn as
  // `premultiplied: false` is within T1 of the same frame premultiplied as native does it. Client
  // Lottie stays off (`lottie/client.json`); this row drives the upload directly.
  test("lottie_frame_upload_t1", async ({ opened }, info) => {
    const rows = await opened.page.evaluate(() => window.__harness.ingest.lottieUpload());
    expect(rows.length).toBe(2);
    for (const r of rows) {
      info.annotations.push({ type: "lottie", description: `${r.plan}: ${show(r.t1)}` });
      expect(within(r.t1), `${r.plan}: ${show(r.t1)}`).toBe(true);
    }
  });

  // Task 9 review B2–B4 on the real compositor (see `ingest-rows.ts` `reviewRows`).
  test("pictures_by_key_removed_and_checked", async ({ opened }, info) => {
    const r = (await opened.page.evaluate(() => window.__harness.ingest.review())) as {
      removed: { drawn: number[]; after: number[]; skipped: unknown[] };
      nested: { left: number[]; right: number[]; skipped: number };
      texture: { size: unknown; format: unknown; right: unknown; drawn: number[] };
    };
    info.annotations.push({ type: "review", description: JSON.stringify(r) });
    // B2: a removed picture draws nothing (opaque black) and the layer is skipped.
    expect(r.removed.drawn).toEqual([255, 0, 0, 255]);
    expect(r.removed.after).toEqual([0, 0, 0, 255]);
    expect(r.removed.skipped).toEqual([["c1", "LAYER_UNAVAILABLE", "notYet"]]);
    // B3: one timeline nested twice at two times draws each instance's own picture.
    expect(r.nested.left).toEqual([255, 0, 0, 255]);
    expect(r.nested.right).toEqual([0, 255, 0, 255]);
    expect(r.nested.skipped).toBe(0);
    // B4: a texture that is not what the call says is refused; one that is draws.
    expect(r.texture.size).toEqual({ code: "INVALID_ARGUMENT", details: { field: "texture", value: "3x2" } });
    expect(r.texture.format).toMatchObject({ code: "UNSUPPORTED_PIXEL_FORMAT", details: { format: "bgra8unorm" } });
    expect(r.texture.right).toBeNull();
    expect(r.texture.drawn).toEqual([0, 0, 255, 255]);
  });

  test("external_copy_t1", async ({ opened, shell }, info) => {
    const r = await report(opened.page, shell);
    test.skip(!r.supported, `this shell does not decode ${r.codec} (VideoDecoder.isConfigSupported)`);
    info.annotations.push({ type: "ingest", description: JSON.stringify({ shell, ingest: r.measure!.ingest, t1: r.measure!.t1, canvasFormat: r.canvasFormat, adapter: r.adapter }) });
    for (const row of r.rows!) {
      info.annotations.push({ type: "external", description: `${row.frame}/${row.plan}: vs planes ${row.refused === undefined ? show(row.externalVsPlanes) : show(row.refused)}; vs reference ${show(row.externalVsReference)}; ImageBitmap vs planes ${show(row.bitmapVsPlanes)}` });
    }
    const m = r.measure!;
    // The shipped check's choice agrees with what it measures: a refused copy, or one outside T1, is `planes`.
    expect(m.ingest, `measureIngest ${m.refused ?? show(m.t1)}`).toBe(m.t1 !== null && within(m.t1) ? "external" : "planes");
    // `external` is chosen only where the copy is within T1 on every frame and plan.
    const copies = r.rows!.every((row) => row.externalVsPlanes !== null && within(row.externalVsPlanes));
    if (m.ingest === "external") expect(copies, "external within T1 on every row").toBe(true);
    if (m.ingest === "planes" && m.refused === undefined && shell === "chromium") {
      for (const row of r.rows!) expect(row.externalVsPlanes === null || within(row.externalVsPlanes), `frame ${row.frame} ${row.plan}: external vs planes, ${show(row.externalVsPlanes)}`).toBe(true);
    }
  });
});
