// 6F Task 20: what every later harness spec stands on. The same six rows run in headless Chromium
// and in Electron (default build and open-codecs ffmpeg); each row says where it applies.
import type {} from "../harness.ts";
import { readRecords } from "../../../../scripts/fetch-electron-ffmpeg.mjs";
import { expect, test } from "../fixtures.ts";

const TOOLS = readRecords() as { electronFfmpeg: Record<string, { librarySha256: string } | undefined> };
/** The open-codecs library recorded for this host (Linux x64, macOS arm64, Windows x64). */
const OPEN_CODECS_SHA256 = TOOLS.electronFfmpeg[`${process.platform}-${process.arch}`]?.librarySha256;

test.describe("harness smoke", () => {
  test("cross_origin_isolated", async ({ opened, harness }) => {
    const { page } = opened;
    const report = await page.evaluate(() => window.__harness.isolation());
    expect(report.secureContext).toBe(true);
    expect(report.origin).toBe(harness.origin);
    expect(report.crossOriginIsolated).toBe(true);
    expect(report.sharedArrayBuffer).toBe(true);
    // Real shared memory, not only the constructor: what the PCM rings are made of.
    expect(report.sharedMemory).toBe(true);
    // The headers that make it so (Decision 24), read off the page's own document.
    const headers = await page.evaluate(async () => {
      const r = await fetch(location.href);
      return Object.fromEntries(["cross-origin-opener-policy", "cross-origin-embedder-policy", "cross-origin-resource-policy", "content-type"].map((h) => [h, r.headers.get(h)]));
    });
    expect(headers).toEqual({
      "cross-origin-opener-policy": "same-origin",
      "cross-origin-embedder-policy": "require-corp",
      "cross-origin-resource-policy": "same-origin",
      "content-type": "text/html; charset=utf-8",
    });
  });

  test("smoke_modules_load_relative", async ({ opened }) => {
    const report = await opened.page.evaluate(() => window.__harness.smokeModules());
    // A module worker and an audio worklet, each loaded by a relative URL; the worker imports the
    // wasm-bindgen glue relatively and instantiates the main wasm from a relative URL, the worklet
    // instantiates the import-free worklet wasm from bytes (it has no `fetch`).
    expect(report.worker.ok).toBe(true);
    expect(report.worker.memoryBytes).toBeGreaterThan(0);
    expect(report.worklet.ok).toBe(true);
    expect(report.worklet.exports.length).toBeGreaterThan(0);
    expect(report.worklet.imports).toBe(0);
    // Nothing else was fetched: the server serves the harness's smoke fixtures and Task 3's wasm only.
    const allowed = new Set([
      "/harness/",
      "/harness/harness.js",
      "/harness/smoke/worker.js",
      "/harness/smoke/worklet.js",
      "/harness/wasm/fin_wasm.js",
      "/harness/wasm/fin_wasm_bg.wasm",
      "/harness/wasm/fin_wasm_worklet.wasm",
    ]);
    const unexpected = report.resources.filter((p) => !allowed.has(p));
    expect(unexpected).toEqual([]);
    // (An audio worklet's own module load is not in resource timing: `worklet.ok` above is its proof.)
    for (const needed of ["/harness/smoke/worker.js", "/harness/wasm/fin_wasm.js", "/harness/wasm/fin_wasm_bg.wasm", "/harness/wasm/fin_wasm_worklet.wasm"]) {
      expect(report.resources, needed).toContain(needed);
    }
  });

  test("webgpu_adapter_reported", async ({ opened }, info) => {
    const report = await opened.page.evaluate(() => window.__harness.webgpu());
    info.annotations.push({ type: "webgpu", description: JSON.stringify(report) });
    // Linux CI always has the SwiftShader adapter, so a missing one fails there; elsewhere (a host with no
    // WebGPU) the row is skipped with a notice unless FIN_REQUIRE_BROWSER_GPU=1.
    if (!report.available && process.platform !== "linux" && process.env.FIN_REQUIRE_BROWSER_GPU !== "1") test.skip(true, `no WebGPU adapter here (${report.reason}); FIN_REQUIRE_BROWSER_GPU=1 makes this a failure`);
    expect(report.available, report.reason).toBe(true);
    expect(report.adapter?.vendor).toBeTruthy();
    expect(report.roundTrip).toBe(true);
    // On macOS and Windows the adapter is the machine's GPU (Metal, D3D12), never a fallback: without
    // `--enable-gpu` the headless shell takes SwiftShader on macOS (6F Task 24) and has no adapter on
    // Windows (Task 25), unless SwiftShader is asked for.
    if ((process.platform === "darwin" || process.platform === "win32") && process.env.FIN_HARNESS_SWIFTSHADER !== "1") {
      expect(report.adapter?.isFallbackAdapter, JSON.stringify(report.adapter)).toBe(false);
      // Apple silicon's GPU; an Intel Mac's is Intel's or AMD's.
      if (process.platform === "darwin" && process.arch === "arm64") expect(report.adapter?.vendor).toBe("apple");
    }
    // On Linux CI there is no GPU: the adapter is SwiftShader, a fallback adapter (Task 2's findings).
    if (process.platform === "linux" && process.env.FIN_HARNESS_EXPECT_GPU !== "1") {
      expect(report.adapter?.architecture).toMatch(/swiftshader/i);
      expect(report.adapter?.isFallbackAdapter).toBe(true);
    }
  });

  test("webcodecs_av1_decodes", async ({ opened }, info) => {
    const report = await opened.page.evaluate(() => window.__harness.av1Decode());
    info.annotations.push({ type: "av1", description: JSON.stringify({ codec: report.codec, chunks: report.chunks, decoded: report.decoded }) });
    expect(report.encoderSupported, "this shell cannot encode AV1, so no clip can be generated here").toBe(true);
    expect(report.decoderSupported).toBe(true);
    // A real decode: every generated frame comes back, at the clip's size, with its own colour.
    expect(report.chunks).toBe(report.frames);
    expect(report.decoded.length).toBe(report.frames);
    for (const f of report.decoded) {
      expect([f.width, f.height]).toEqual([report.width, report.height]);
      for (let c = 0; c < 3; c++) expect(Math.abs(f.rgb[c]! - f.expected[c]!), `frame ${f.index} channel ${c}: ${f.rgb} vs ${f.expected}`).toBeLessThanOrEqual(40);
    }
  });

  test("audio_worklet_loads", async ({ opened }) => {
    const report = await opened.page.evaluate(() => window.__harness.audioWorklet());
    // The worklet instantiated the import-free wasm and its first quanta were rendered by it.
    expect(report.rendered).toBe(true);
    expect(report.quanta).toBeGreaterThan(0);
    expect(report.expected).toEqual(report.samples);
  });

  test("electron_open_codecs_swapped", async ({ opened, shell }, info) => {
    test.skip(shell === "chromium", "an Electron row");
    expect(OPEN_CODECS_SHA256, `third_party/preview-tools.json records no open-codecs ffmpeg for ${process.platform}-${process.arch}`).toBeTruthy();
    // `isConfigSupported` for avc1 is a hint (a browser may ignore the hardware preference), never an
    // assertion. Asked first: on Windows the library loads with the media stack, outside the main process.
    const hints = await opened.page.evaluate(() => window.__harness.codecHints());
    const loaded = await opened.app!.evaluate(() => (globalThis as unknown as { __finHarness: { loadedFfmpeg(): { path?: string; sha256?: string } } }).__finHarness.loadedFfmpeg());
    expect(loaded.sha256, "the shell's mappings name no libffmpeg").toBeTruthy();
    info.annotations.push({ type: "codec-hints", description: JSON.stringify({ shell, ffmpeg: loaded, hints }) });
    if (shell === "electron-open-codecs") expect(loaded.sha256).toBe(OPEN_CODECS_SHA256);
    else expect(loaded.sha256).not.toBe(OPEN_CODECS_SHA256);
  });
});
