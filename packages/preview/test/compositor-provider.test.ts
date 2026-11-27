// 6F Task 9: the compositor provider (`compositor-provider.ts`) against a fake `fin-wasm`
// compositor, a fake RPC and a fake Lottie host: pictures by layer, the look's skip codes, the
// Lottie upload (straight, as it is), a lost device, and the player's provider order.
import { describe, expect, it } from "vitest";
import { type CompositorGlue, CompositorProvider, type CompositorOptions, resetMeasuredIngest, type WasmCompositor } from "../src/compositor-provider.ts";
import type { LottieJob, LottieResult } from "../src/lottie/host.ts";
import { engineOrder, type DrawRequest, type ProviderContext } from "../src/provider.ts";

const base = { blend: "normal", crop: { top: 0, left: 0, right: 0, bottom: 0 }, opacity: 1, local: "0", transform: { scale: [0.5, 0.5] } };
const PLAN = {
  t: "2",
  timeline: "tl1",
  resolution: { width: 64, height: 36 },
  layers: [
    { ...base, item: "img1", kind: "image", track: "t1", source: { asset: "a2", time: "0" } },
    { ...base, item: "svg1", kind: "image", track: "t2", source: { asset: "a5", time: "0" } },
    { ...base, item: "cap1", kind: "caption", track: "t3", caption: { layout: null, unmeasured: { reason: "fontMissing", keys: ["Inter|700|normal"] } } },
    { ...base, item: "g1", kind: "graphic", track: "t4", graphic: { asset: "a3", slots: {} } },
  ],
};

interface Calls {
  pictures: unknown[][];
  textures: unknown[][];
  renders: string[];
  created: unknown[];
  written: unknown[][];
}

function fakeCompositor(calls: Calls, render: (plan: string) => Promise<{ skipped: unknown[] }>): WasmCompositor {
  const queue = { writeTexture: (...a: unknown[]) => void calls.written.push(a) };
  return {
    attachCanvas: () => undefined,
    renderToCanvas: (p) => {
      calls.renders.push(p);
      return render(p) as never;
    },
    renderReadback: async () => ({ rgba: new Uint8Array(0), skipped: [] }),
    setPicture: (...a) => void calls.pictures.push(a),
    setFrame: () => undefined,
    importVideoFrame: () => undefined,
    importTexture: (...a) => void calls.textures.push(a),
    device: () => ({ queue, createTexture: (d: unknown) => (calls.created.push(d), { destroy: () => undefined }) }) as never,
    adapterJson: () => JSON.stringify({ vendor: 4318, device: 7, name: "fake" }),
    warm: async () => 31,
    free: () => undefined,
  };
}

function setup(o: { render?: (plan: string) => Promise<{ skipped: unknown[] }>; lottie?: (job: LottieJob) => Promise<LottieResult>; verdicts?: unknown[] } = {}) {
  const calls: Calls = { pictures: [], textures: [], renders: [], created: [], written: [] };
  const asked: unknown[] = [];
  const c = fakeCompositor(calls, o.render ?? (async () => ({ skipped: [] })));
  const glue = {
    Compositor: { open: async () => c },
    ProxyDemux: class {},
    SourceFrames: class {},
    rasterImage: (bytes: Uint8Array) => ({ width: 2, height: 1, colour: "srgb", rgba: new Uint8Array([bytes[0]!, 0, 0, 255, 0, 0, 0, 0]) }),
  } as unknown as CompositorGlue;
  const verdicts = [...(o.verdicts ?? [{ state: "pass", blake3: "b3", side: 512 }])];
  const ctx = {
    rpc: { mediaProxy: async () => ({}), jobsWatch: () => undefined, mediaTemplateVerdict: async (p: unknown) => (asked.push(p), verdicts.shift() ?? { state: "pass", blake3: "b3", side: 512 }) },
    bytes: { readAll: async () => new Uint8Array([200]) },
    projectId: "p1",
    branch: "main",
    timeline: "tl1",
    fps: "30",
    surface: { width: 64, height: 36, show: () => undefined },
    onNotice: () => undefined,
  } as unknown as ProviderContext;
  const opts: CompositorOptions = {
    glue,
    canvas: {} as OffscreenCanvas,
    canvasFormat: "bgra8unorm",
    assets: { a2: { kind: "image" }, a5: { kind: "svg" }, a3: { kind: "lottieTemplate" } },
    fontPins: "{}",
    ...(o.lottie === undefined ? { lottie: false } : { lottie: true, lottieHost: { draw: o.lottie, close: () => undefined } }),
  };
  return { calls, asked, open: () => CompositorProvider.open(ctx, opts) };
}

const req = (seq: number, plan: unknown = PLAN): DrawRequest => ({ seq, tick: seq, time: "2", frame: 60, planJson: JSON.stringify(plan), dragging: false, playing: false });

describe("compositor provider", () => {
  it("draws_image_layers_as_their_items_pictures_and_reports_look_skips", async () => {
    resetMeasuredIngest();
    // The compositor's own skip of the caption (no picture) is the look's code instead.
    const s = setup({ render: async () => ({ skipped: [{ item: "cap1", kind: "caption", code: "LAYER_UNAVAILABLE", details: { reason: "notYet", asset: "" } }] }) });
    const p = await s.open();
    const d = await p.draw(req(1));
    expect(d.stale).toBe(false);
    expect(s.calls.renders).toHaveLength(1);
    expect(s.calls.pictures).toEqual([["img1", 2, 1, "srgb", new Uint8Array([200, 0, 0, 255, 0, 0, 0, 0])]]);
    expect(d.skipped.map((x) => [x.item, x.code, x.details.reason])).toEqual([
      ["svg1", "LAYER_UNAVAILABLE", "svgUnchecked"],
      ["cap1", "CAPTIONS_UNMEASURED", "fontMissing"],
      ["g1", "LAYER_UNAVAILABLE", "lottieUnmeasured"],
    ]);
    expect(p.report()).toEqual({ ingest: "planes", adapter: { vendor: 4318, device: 7, description: "fake" }, lottie: "server" });
    // Held per asset: drawn again without reading the file again.
    await p.draw(req(2));
    expect(s.calls.pictures).toHaveLength(2);
    p.close();
  });

  it("lottie_frame_uploaded_straight_as_it_is", async () => {
    const rgba = new Uint8Array(3 * 2 * 4).map((_, i) => (i * 37) % 256);
    const jobs: LottieJob[] = [];
    const s = setup({ lottie: async (job) => (jobs.push(job), { layer: job.layer, ok: true, frame: { width: 3, height: 2, display: { width: 30, height: 20 }, frame: 4, rgba } }) });
    const p = await s.open();
    const d = await p.draw(req(1));
    expect(jobs).toHaveLength(1);
    expect(jobs[0]!.verdict).toEqual({ state: "pass", blake3: "b3", side: 512 });
    expect(jobs[0]!.draw).toEqual({ graphic: JSON.stringify((PLAN.layers[3] as { graphic: unknown }).graphic), scale: 0.5, pins: "{}" });
    expect(s.asked).toEqual([{ projectId: "p1", asset: "a3", branch: "main" }]);
    // One texture as `lottie/upload.ts` makes it, one `writeTexture` of the frame's own bytes, tight rows.
    expect(s.calls.created).toEqual([{ size: { width: 3, height: 2 }, format: "rgba8unorm", usage: 6 }]);
    expect(s.calls.written).toHaveLength(1);
    expect(s.calls.written[0]![1]).toBe(rgba);
    expect(s.calls.written[0]![2]).toEqual({ offset: 0, bytesPerRow: 12, rowsPerImage: 2 });
    // Handed over straight, sRGB, at its size, shown at the composition's display size.
    expect(s.calls.textures).toHaveLength(1);
    expect(s.calls.textures[0]!.slice(0, 1)).toEqual(["g1"]);
    expect(s.calls.textures[0]!.slice(2)).toEqual([3, 2, 30, 20, "srgb", false]);
    expect(d.skipped.some((x) => x.item === "g1")).toBe(false);
    expect(p.report().lottie).toBe("client");
    p.close();
  });

  it("lottie_refusal_is_the_layers_skip_and_a_size_refusal_asks_the_sized_check", async () => {
    const refusal = { code: "TEMPLATE_UNCHECKED", message: "unchecked", details: { reason: "sizeUnchecked", side: 1024 } };
    const s = setup({ lottie: async (job) => ({ layer: job.layer, ok: false, error: refusal }) });
    const p = await s.open();
    const d = await p.draw(req(1));
    expect(d.skipped.filter((x) => x.item === "g1").map((x) => [x.code, x.details])).toEqual([["TEMPLATE_UNCHECKED", { reason: "sizeUnchecked", side: 1024 }]]);
    expect(s.asked).toEqual([{ projectId: "p1", asset: "a3", branch: "main" }, { projectId: "p1", asset: "a3", branch: "main", side: 1024 }]);
    expect(s.calls.textures).toEqual([]);
    p.close();
  });

  it("a_checking_verdict_is_asked_again", async () => {
    const s = setup({ lottie: async (job) => ({ layer: job.layer, ok: false, error: { code: "TEMPLATE_UNCHECKED", message: "x", details: { reason: "noVerdict" } } }), verdicts: [{ state: "checking" }, { state: "checking" }] });
    const p = await s.open();
    await p.draw(req(1));
    await p.draw(req(2));
    expect(s.asked).toHaveLength(2);
    p.close();
  });

  it("a_lost_device_rejects_the_draw", async () => {
    const s = setup({ render: async () => Promise.reject({ code: "GPU_DEVICE_LOST", message: "lost", details: { reason: "unknown" } }) });
    const p = await s.open();
    await expect(p.draw(req(1))).rejects.toMatchObject({ code: "GPU_DEVICE_LOST" });
    p.close();
  });

  it("an_older_request_answers_stale_with_what_is_shown", async () => {
    const s = setup();
    const p = await s.open();
    await p.draw(req(5));
    const old = await p.draw(req(3));
    expect(old).toEqual({ seq: 3, time: "2", frame: 60, stale: true, skipped: [] });
    expect(s.calls.renders).toHaveLength(1);
    p.close();
  });
});

describe("provider order", () => {
  it("server_frames_by_default_compositor_when_asked", () => {
    expect(engineOrder(["compositor", "serverFrames"])).toEqual(["serverFrames"]);
    expect(engineOrder(["compositor", "serverFrames"], ["compositor", "serverFrames"])).toEqual(["compositor", "serverFrames"]);
    expect(engineOrder(["serverFrames"], ["compositor"])).toEqual([]);
  });
});
