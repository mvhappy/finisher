// #860: measured captions and the composite GPU time in the compositor provider. Each draw gives
// the compositor the plan's caption requests (`DrawRequest.captionsJson`, the session's
// `captionRequestsJson`) before it renders, and the pinned files of the requests' faces
// (fetched once through `fonts.url`, checked) through `setCaptionFonts`; a caption problem is
// one skip. Composite GPU timing is asked for only when the harness measures, and is reported
// with why where it is not available.
import { createHash } from "node:crypto";
import { describe, expect, it } from "vitest";
import { CaptionFeed } from "../src/compositor-captions.ts";
import { type CompositorGlue, CompositorProvider, type CompositorOptions, resetMeasuredIngest, type WasmCompositor } from "../src/compositor-provider.ts";
import type { DrawRequest, ProviderContext } from "../src/provider.ts";

const base = { blend: "normal", crop: { top: 0, left: 0, right: 0, bottom: 0 }, opacity: 1, local: "0", transform: { scale: [1, 1] } };
const caption = (item: string, layout: unknown, unmeasured?: unknown) => ({ ...base, item, kind: "caption", track: "t3", caption: { layout, words: [], ...(unmeasured === undefined ? {} : { unmeasured }) } });
const plan = (...layers: unknown[]) => ({ t: "2", timeline: "tl1", resolution: { width: 64, height: 36 }, layers });
const req = (seq: number, p: unknown, captionsJson?: string): DrawRequest => ({ seq, tick: seq, time: "2", frame: 60, planJson: JSON.stringify(p), dragging: false, playing: false, ...(captionsJson === undefined ? {} : { captionsJson }) });

const FONT_A = new Uint8Array([1, 2, 3]);
const FONT_B = new Uint8Array([4, 5, 6]);
const sha = (b: Uint8Array) => createHash("sha256").update(b).digest("hex");
const SHA_A = sha(FONT_A);
const SHA_B = sha(FONT_B);
const face = (s: string) => ({ sha256: s, face: 0, family: "TestLatin", weight: 700, italic: false });
const requests = (...shas: string[]) => JSON.stringify({ cap1: { words: ["Morning"], style: {}, faces: shas.map(face) } });

class FakeFonts {
  readonly files = new Map<string, Uint8Array>();
  insert(s: string, b: Uint8Array): void {
    this.files.set(s, b);
  }
  has(s: string): boolean {
    return this.files.has(s);
  }
  get size(): number {
    return this.files.size;
  }
}

interface SetupOptions {
  render?: (plan: string) => Promise<{ skipped: unknown[] }>;
  setCaptions?: (json: string) => void;
  gpuTiming?: boolean;
  /** What `setGpuTiming(true)` answers (a reason, or undefined: on); absent: the method is missing. */
  timing?: { reason?: string };
  times?: number[][];
  onNotice?: (n: unknown) => void;
}

function setup(o: SetupOptions = {}) {
  const calls: Array<[string, ...unknown[]]> = [];
  const fontsAsked: string[] = [];
  const times = [...(o.times ?? [])];
  const c = {
    attachCanvas: () => undefined,
    renderToCanvas: async (p: string) => (calls.push(["render"]), o.render === undefined ? { skipped: [] } : o.render(p)),
    renderReadback: async () => ({ rgba: new Uint8Array(0), skipped: [] }),
    setPicture: () => undefined,
    setFrame: () => undefined,
    importVideoFrame: async () => undefined,
    importTexture: () => undefined,
    removePicture: () => undefined,
    device: () => ({}) as never,
    adapterJson: () => "{}",
    warm: async () => 1,
    free: () => undefined,
    setCaptionFonts: (f: FakeFonts) => void calls.push(["fonts", [...f.files.keys()].sort()]),
    setCaptions: (json: string) => {
      calls.push(["captions", json]);
      o.setCaptions?.(json);
    },
    ...(o.timing === undefined ? {} : { setGpuTiming: (on: boolean) => (calls.push(["timing", on]), o.timing!.reason), takeGpuTimes: () => new Float64Array(times.shift() ?? []) }),
  } as unknown as WasmCompositor;
  const ctx = {
    rpc: { mediaProxy: async () => ({}), jobsWatch: () => undefined, fontsUrl: async (p: { sha256: string }) => (fontsAsked.push(p.sha256), { url: `/fonts/${p.sha256}`, expiresAt: 0 }) },
    bytes: { readAll: async () => new Uint8Array(0) },
    projectId: "p1",
    branch: "main",
    timeline: "tl1",
    fps: "30",
    surface: { width: 64, height: 36, show: () => undefined },
    onNotice: o.onNotice ?? (() => undefined),
  } as unknown as ProviderContext;
  const files: Record<string, Uint8Array> = { [SHA_A]: FONT_A, [SHA_B]: FONT_B };
  const opts: CompositorOptions = {
    glue: { Compositor: { open: async () => c }, ProxyDemux: class {}, SourceFrames: class {}, rasterImage: () => ({ width: 1, height: 1, colour: "srgb", rgba: new Uint8Array(4) }), FetchedFonts: FakeFonts } as unknown as CompositorGlue,
    canvas: { width: 64, height: 36 } as OffscreenCanvas,
    canvasFormat: "bgra8unorm",
    assets: {},
    lottie: false,
    pool: { seek: async () => ({ frame: null, stale: true }) as never, close: () => undefined },
    fetchBytes: async (url: string) => files[url.split("/").pop()!]!,
    ...(o.gpuTiming === undefined ? {} : { gpuTiming: o.gpuTiming }),
  };
  return { calls, fontsAsked, open: () => CompositorProvider.open(ctx, opts) };
}

describe("compositor provider: captions", () => {
  it("a_measured_captions_request_and_its_fonts_go_to_the_compositor_before_it_renders", async () => {
    resetMeasuredIngest("planes");
    const s = setup();
    const p = await s.open();
    const layout = { lines: [] };
    const d = await p.draw(req(1, plan(caption("cap1", layout)), requests(SHA_A)));
    expect(d.skipped).toEqual([]);
    // The request's face fetched and checked, set, then the requests, then the render.
    expect(s.fontsAsked).toEqual([SHA_A]);
    expect(s.calls).toEqual([["fonts", [SHA_A]], ["captions", requests(SHA_A)], ["render"]]);
    // Next frame, same requests: nothing fetched or set again.
    s.calls.length = 0;
    await p.draw(req(2, plan(caption("cap1", layout)), requests(SHA_A)));
    expect(s.calls).toEqual([["render"]]);
    // A request with another face: that file fetched and the fonts set again, both held.
    s.calls.length = 0;
    await p.draw(req(3, plan(caption("cap1", layout)), requests(SHA_A, SHA_B)));
    expect(s.fontsAsked).toEqual([SHA_A, SHA_B]);
    expect(s.calls).toEqual([["fonts", [SHA_A, SHA_B].sort()], ["captions", requests(SHA_A, SHA_B)], ["render"]]);
    p.close();
  });

  it("a_draw_without_requests_clears_the_last_ones", async () => {
    const s = setup();
    const p = await s.open();
    await p.draw(req(1, plan(caption("cap1", { lines: [] })), requests(SHA_A)));
    s.calls.length = 0;
    await p.draw(req(2, plan()));
    // No caption this frame: no request carried over to it, and no font fetched.
    expect(s.calls).toEqual([["captions", "{}"], ["render"]]);
    expect(s.fontsAsked).toEqual([SHA_A]);
    p.close();
  });

  it("an_unmeasured_caption_is_one_skip_though_the_compositor_reports_it_too", async () => {
    const unmeasured = { reason: "fontMissing", keys: ["TestLatin|700|normal"] };
    const s = setup({ render: async () => ({ skipped: [{ item: "cap1", kind: "caption", code: "CAPTIONS_UNMEASURED", details: { reason: "fontMissing", keys: ["TestLatin|700|normal"], items: ["cap1"] } }] }) });
    const p = await s.open();
    const d = await p.draw(req(1, plan(caption("cap1", null, unmeasured)), "{}"));
    expect(d.skipped.map((x) => [x.item, x.code, x.details.reason])).toEqual([["cap1", "CAPTIONS_UNMEASURED", "fontMissing"]]);
    p.close();
  });

  it("a_face_the_worker_lacks_is_the_compositors_one_skip", async () => {
    // Measured on the page, but this file cannot be had in the worker: the compositor's
    // `CAPTIONS_UNMEASURED {fontMissing}` (keys are SHA-256s), once.
    const missing = "f".repeat(64);
    const s = setup({ render: async () => ({ skipped: [{ item: "cap1", kind: "caption", code: "CAPTIONS_UNMEASURED", details: { reason: "fontMissing", keys: [missing], items: ["cap1"] } }] }) });
    const p = await s.open();
    const d = await p.draw(req(1, plan(caption("cap1", { lines: [] })), requests(missing)));
    expect(d.skipped.map((x) => [x.item, x.code, x.details.keys])).toEqual([["cap1", "CAPTIONS_UNMEASURED", [missing]]]);
    // Nothing went in, so no fonts were set.
    expect(s.calls.filter(([k]) => k === "fonts")).toEqual([]);
    p.close();
  });

  it("requests_the_compositor_refuses_are_one_notice_and_the_frame_still_draws", async () => {
    const notices: unknown[] = [];
    const notYet = { item: "cap1", kind: "caption", code: "LAYER_UNAVAILABLE", details: { reason: "notYet", why: "noCaptionRequest" } };
    const s = setup({
      setCaptions: (json) => {
        if (json !== "{}") throw { code: "INVALID_FORMAT", message: "bad", details: { what: "captionRequests" } };
      },
      render: async () => ({ skipped: [notYet] }),
      onNotice: (n) => void notices.push(n),
    });
    const p = await s.open();
    const d = await p.draw(req(1, plan(caption("cap1", { lines: [] })), "not json"));
    expect(d.stale).toBe(false);
    expect(notices).toMatchObject([{ code: "INVALID_FORMAT", details: { what: "captionRequests" } }]);
    // The refusal is the report: the caption's `notYet` is not a second one.
    expect(d.skipped).toEqual([]);
    // The last requests are not kept: the frame drew with none.
    expect(s.calls.filter(([k]) => k === "captions").map(([, j]) => j)).toEqual(["not json", "{}"]);
    // The same requests next frame: not offered again, still no second report.
    const again = await p.draw(req(2, plan(caption("cap1", { lines: [] })), "not json"));
    expect(again.skipped).toEqual([]);
    expect(notices).toHaveLength(1);
    expect(s.calls.filter(([k]) => k === "captions")).toHaveLength(2);
    // Requests it takes: a `notYet` is the compositor's own skip again.
    const ok = await p.draw(req(3, plan(caption("cap1", { lines: [] })), "{}"));
    expect(ok.skipped.map((x) => x.code)).toEqual(["LAYER_UNAVAILABLE"]);
    p.close();
  });

  it("a_hanging_font_fetch_holds_a_draw_up_once_and_its_file_is_set_when_it_lands", async () => {
    let land!: (b: Uint8Array) => void;
    const fonts = new FakeFonts();
    const set: string[][] = [];
    const c = { setCaptionFonts: (f: FakeFonts) => void set.push([...f.files.keys()]), setCaptions: () => undefined };
    const feed = new CaptionFeed({ files: { get: () => new Promise<Uint8Array | undefined>((r) => (land = r)) }, fonts: () => fonts, onNotice: () => undefined, waitMs: 20 });
    const t0 = Date.now();
    await feed.before(c as never, requests(SHA_A));
    expect(Date.now() - t0).toBeGreaterThanOrEqual(15);
    expect(set).toEqual([]);
    // The next draw does not wait on the same fetch again.
    const t1 = Date.now();
    await feed.before(c as never, requests(SHA_A));
    expect(Date.now() - t1).toBeLessThan(15);
    land(FONT_A);
    await new Promise((r) => setTimeout(r, 0));
    await feed.before(c as never, requests(SHA_A));
    expect(set).toEqual([[SHA_A]]);
  });
});

describe("compositor provider: composite GPU time", () => {
  it("off_unless_asked_nothing_is_timed_or_reported", async () => {
    const s = setup({ timing: {} });
    const p = await s.open();
    await p.draw(req(1, plan()));
    expect(s.calls.some(([k]) => k === "timing")).toBe(false);
    expect(p.report().gpuTime).toBeUndefined();
    p.close();
  });

  it("asked_for_each_frames_time_is_kept_and_summarised", async () => {
    const s = setup({ gpuTiming: true, timing: {}, times: [[], [1, 3], [2]] });
    const p = await s.open();
    expect(s.calls).toContainEqual(["timing", true]);
    expect(p.report().gpuTime).toEqual({ available: true, frames: 0 });
    for (let i = 1; i <= 3; i++) await p.draw(req(i, plan()));
    expect(p.report().gpuTime).toEqual({ available: true, frames: 3, p50Ms: 2, p95Ms: 3, maxMs: 3 });
    p.close();
  });

  it("an_adapter_without_timestamps_is_reported_not_available_with_why", async () => {
    const s = setup({ gpuTiming: true, timing: { reason: "noTimestampQuery" } });
    const p = await s.open();
    await p.draw(req(1, plan()));
    expect(p.report().gpuTime).toEqual({ available: false, reason: "noTimestampQuery" });
    p.close();
  });

  it("a_build_without_timing_is_reported_not_available", async () => {
    const s = setup({ gpuTiming: true });
    const p = await s.open();
    expect(p.report().gpuTime).toEqual({ available: false, reason: "noTimingApi" });
    p.close();
  });
});
