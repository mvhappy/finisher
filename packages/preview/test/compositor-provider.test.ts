// 6F Task 9: the compositor provider (`compositor-provider.ts`) against a fake `fin-wasm`
// compositor, a fake RPC and a fake Lottie host: pictures by layer, the look's skip codes, the
// Lottie upload (straight, as it is), a lost device, and the player's provider order.
import { describe, expect, it } from "vitest";
import { type CompositorGlue, CompositorProvider, type CompositorOptions, lottieScale, resetMeasuredIngest, type WasmCompositor } from "../src/compositor-provider.ts";
import type { LottieJob, LottieResult } from "../src/lottie/host.ts";
import { engineOrder, type DrawRequest, type ProviderContext } from "../src/provider.ts";
import { CanvasSurfaces } from "../src/render-worker.ts";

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
  removed: string[];
  freed: number;
  attached: number;
  destroyed: number;
}

function fakeCompositor(calls: Calls, render: (plan: string) => Promise<{ skipped: unknown[] }>, o: { warm?: () => Promise<number>; importTexture?: () => void; readback?: () => Promise<unknown> } = {}): WasmCompositor {
  const queue = { writeTexture: (...a: unknown[]) => void calls.written.push(a) };
  return {
    attachCanvas: () => void calls.attached++,
    renderToCanvas: (p) => {
      calls.renders.push(p);
      return render(p) as never;
    },
    renderReadback: async () => (o.readback === undefined ? { rgba: new Uint8Array(0), skipped: [] } : (o.readback() as never)),
    setPicture: (...a) => void calls.pictures.push(a),
    setFrame: (...a) => void calls.pictures.push(["frame", ...a]),
    importVideoFrame: async () => undefined,
    importTexture: (...a) => {
      o.importTexture?.();
      calls.textures.push(a);
    },
    removePicture: (k) => void calls.removed.push(k),
    device: () => ({ queue, createTexture: (d: unknown) => (calls.created.push(d), { destroy: () => void calls.destroyed++ }) }) as never,
    adapterJson: () => JSON.stringify({ vendor: 4318, device: 7, name: "fake" }),
    warm: o.warm ?? (async () => 31),
    free: () => void calls.freed++,
    setCaptionFonts: () => undefined,
    setCaptions: () => undefined,
  };
}

interface SetupOptions {
  render?: (plan: string) => Promise<{ skipped: unknown[] }>;
  lottie?: (job: LottieJob) => Promise<LottieResult>;
  verdicts?: unknown[];
  warm?: () => Promise<number>;
  lottieModule?: () => Promise<WebAssembly.Module>;
  importTexture?: () => void;
  seek?: (asset: string, t: { num: number; den: number }, o: { reader?: string }) => Promise<unknown>;
  /** An injected pool reporting this codec for its open entries. */
  poolCodec?: "av1" | "h264";
  fonts?: Record<string, Uint8Array>;
  /** The first compositor's readbacks (the ingest measure's). */
  readback?: () => Promise<unknown>;
  /** What later opens give (a reopen after a lost device): a fresh fake, or a refusal. */
  reopen?: Array<"fresh" | "fail">;
  fetchBytes?: (url: string) => Promise<Uint8Array>;
  /** The provider's clock (ms). */
  now?: () => number;
  /** What a verdict asked after `verdicts` answers (default a pass of side 512). */
  verdictOf?: () => unknown;
  /** The proxy codec the provider is opened with (`CompositorOptions.codec`). */
  codec?: "av1" | "h264";
}

function setup(o: SetupOptions = {}) {
  const calls: Calls = { pictures: [], textures: [], renders: [], created: [], written: [], removed: [], freed: 0, attached: 0, destroyed: 0 };
  const asked: unknown[] = [];
  const fontsAsked: unknown[] = [];
  const read: unknown[] = [];
  let taken = 0;
  const c = fakeCompositor(calls, o.render ?? (async () => ({ skipped: [] })), { ...(o.warm === undefined ? {} : { warm: o.warm }), ...(o.importTexture === undefined ? {} : { importTexture: o.importTexture }), ...(o.readback === undefined ? {} : { readback: o.readback }) });
  const reopened: Calls[] = [];
  let opened = 0;
  const reopen = [...(o.reopen ?? [])];
  const glue = {
    Compositor: {
      open: async () => {
        if (opened++ === 0) return c;
        if (reopen.shift() === "fail") throw { code: "GPU_UNAVAILABLE", message: "no device", details: { choice: "webgpu", reason: "noDevice" } };
        const fresh: Calls = { pictures: [], textures: [], renders: [], created: [], written: [], removed: [], freed: 0, attached: 0, destroyed: 0 };
        reopened.push(fresh);
        return fakeCompositor(fresh, async () => ({ skipped: [] }));
      },
    },
    ProxyDemux: class {},
    SourceFrames: class {},
    rasterImage: (bytes: Uint8Array) => ({ width: 2, height: 1, colour: "srgb", rgba: new Uint8Array([bytes[0]!, 0, 0, 255, 0, 0, 0, 0]) }),
  } as unknown as CompositorGlue;
  const verdicts = [...(o.verdicts ?? [{ state: "pass", blake3: "b3", side: 512 }])];
  const ctx = {
    rpc: {
      mediaProxy: async () => ({}),
      jobsWatch: () => undefined,
      mediaTemplateVerdict: async (p: unknown) => (asked.push(p), verdicts.shift() ?? o.verdictOf?.() ?? { state: "pass", blake3: "b3", side: 512 }),
      fontsUrl: async (p: { sha256: string }) => (fontsAsked.push(p), { url: `/fonts/${p.sha256}`, expiresAt: 0 }),
    },
    bytes: { readAll: async (t: unknown) => (read.push(t), new Uint8Array([200])) },
    projectId: "p1",
    branch: "main",
    timeline: "tl1",
    fps: "30",
    surface: { width: 64, height: 36, show: () => undefined },
    onNotice: () => undefined,
    onCanvasTaken: () => void taken++,
  } as unknown as ProviderContext;
  const fonts = o.fonts ?? {};
  const opts: CompositorOptions = {
    glue,
    canvas: {} as OffscreenCanvas,
    canvasFormat: "bgra8unorm",
    assets: { a2: { kind: "image" }, a5: { kind: "svg" }, a3: { kind: "lottieTemplate", fontFamilies: ["Inter"] }, a7: { kind: "image" }, v1: { kind: "media", display: { width: 1920, height: 1080 } } },
    fontPins: JSON.stringify({ pins: Object.fromEntries(Object.keys(fonts).map((sha, i) => [`k${i}`, { family: i === 0 ? "Inter" : "Other", sha256: sha }])) }),
    fetchBytes: o.fetchBytes ?? (async (url: string) => fonts[url.split("/").pop()!]!),
    ...(o.now === undefined ? {} : { now: o.now }),
    ...(o.codec === undefined ? {} : { codec: o.codec }),
    ...(o.seek === undefined && o.poolCodec === undefined ? {} : { pool: { seek: (o.seek ?? (async () => ({ frame: null, stale: true }))) as never, close: () => undefined, ...(o.poolCodec === undefined ? {} : { report: () => ({ codec: o.poolCodec!, codecFallback: [], decoders: 0, ringFrames: [], lanes: 0 }) }) } }),
    ...(o.lottieModule === undefined ? {} : { lottieModule: o.lottieModule, lottieWorker: () => ({}) as Worker }),
    ...(o.lottie === undefined ? { lottie: o.lottieModule !== undefined } : { lottie: true, lottieHost: { draw: o.lottie, close: () => undefined } }),
  };
  return { calls, reopened, asked, fontsAsked, read, taken: () => taken, open: () => CompositorProvider.open(ctx, opts) };
}

/** A decoded frame as the planes ingest reads it (I420, `copyTo` filling the buffer with `fill`). */
const frameOf = (fill: number) => ({ format: "I420", codedWidth: 4, codedHeight: 2, visibleRect: { width: 4, height: 2 }, colorSpace: {}, copyTo: async (b: Uint8Array) => void b.fill(fill) });

const req = (seq: number, plan: unknown = PLAN): DrawRequest => ({ seq, tick: seq, time: "2", frame: 60, planJson: JSON.stringify(plan), dragging: false, playing: false });

describe("compositor provider", () => {
  it("reports_the_proxy_codec_it_asks_for", async () => {
    // Decision 8 (6F Task 24): before any proxy is open, the report names the probed preference.
    const p = await setup({ codec: "h264" }).open();
    expect(p.report().codec).toBe("h264");
    p.close();
  });

  it("reports_the_codec_of_the_open_proxies_not_the_preference", async () => {
    // 6F Task 25: a pool that accepts H.264 takes the server's own proxy, which may be AV1; the
    // report is the pool's (the open entries' codec), never the preference alone.
    const p = await setup({ codec: "h264", poolCodec: "av1" }).open();
    expect(p.report().codec).toBe("av1");
    p.close();
  });

  it("draws_image_layers_as_their_items_pictures_and_reports_look_skips", async () => {
    resetMeasuredIngest("planes");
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
    expect(p.report()).toEqual({ ingest: "planes", adapter: { vendor: 4318, device: 7, description: "fake" }, lottie: "server", codec: "av1" });
    // Held per asset, and set once: drawn again without reading the file or setting it again
    // (optional 5).
    await p.draw(req(2));
    expect(s.calls.pictures).toHaveLength(1);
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
    expect(jobs[0]!.draw).toEqual({ graphic: JSON.stringify((PLAN.layers[3] as { graphic: unknown }).graphic), scale: 0.5, pins: JSON.stringify({ pins: {} }), fonts: [], images: [] });
    expect(s.asked).toEqual([{ projectId: "p1", asset: "a3", branch: "main" }]);
    // One texture as `lottie/upload.ts` makes it, one `writeTexture` of the frame's own bytes, tight rows.
    expect(s.calls.created).toEqual([{ size: { width: 3, height: 2 }, format: "rgba8unorm", usage: 6 }]);
    expect(s.calls.written).toHaveLength(1);
    expect(s.calls.written[0]![1]).toBe(rgba);
    expect(s.calls.written[0]![2]).toEqual({ offset: 0, bytesPerRow: 12, rowsPerImage: 2 });
    // Handed over straight, sRGB, at its size, shown at the composition's display size.
    expect(s.calls.textures).toHaveLength(1);
    expect(s.calls.textures[0]!.slice(0, 1)).toEqual(["g1@0"]);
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
    let t = 0;
    const s = setup({ now: () => t, lottie: async (job) => ({ layer: job.layer, ok: false, error: { code: "TEMPLATE_UNCHECKED", message: "x", details: { reason: "noVerdict" } } }), verdicts: [{ state: "checking" }, { state: "checking" }] });
    const p = await s.open();
    await p.draw(req(1));
    t = 250;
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

const nested = (item: string, local: string, child: Record<string, unknown>) => ({ ...base, item, kind: "nested", track: "V1", local, nested: { timeline: "inner", time: local, resolution: { width: 64, height: 36 } }, children: [child] });
const clip = (local: string, time: string) => ({ ...base, item: "c1", kind: "clip", track: "V1", local, source: { asset: "v1", time } });

describe("compositor provider (review fixes)", () => {
  // B1: a compositor that fails to open after taking the canvas frees itself and says it took it.
  it("b1_a_failed_open_frees_the_compositor_and_marks_the_canvas_taken", async () => {
    const s = setup({ warm: async () => Promise.reject({ code: "GPU_DEVICE_LOST", message: "lost", details: {} }) });
    await expect(s.open()).rejects.toMatchObject({ code: "GPU_DEVICE_LOST" });
    expect(s.calls.attached).toBe(1);
    expect(s.taken()).toBe(1);
    expect(s.calls.freed).toBe(1);
    const t = setup({ lottieModule: async () => Promise.reject(new Error("no module")) });
    await expect(t.open()).rejects.toThrow("no module");
    expect(t.taken()).toBe(1);
    expect(t.calls.freed).toBe(1);
  });

  // B2: a layer skipped on a later frame draws nothing: its picture is removed.
  it("b2_a_lottie_refusal_after_a_drawn_frame_removes_the_picture", async () => {
    let n = 0;
    const rgba = new Uint8Array(4 * 4);
    const s = setup({
      lottie: async (job) => (++n === 1 ? { layer: job.layer, ok: true, frame: { width: 2, height: 2, display: { width: 2, height: 2 }, frame: 0, rgba } } : { layer: job.layer, ok: false, error: { code: "TEMPLATE_INVALID", message: "x", details: { reason: "tooLarge" } } }),
    });
    const p = await s.open();
    await p.draw(req(1));
    expect(s.calls.removed).not.toContain("g1@0");
    const d = await p.draw(req(2));
    expect(d.skipped.find((x) => x.item === "g1")?.code).toBe("TEMPLATE_INVALID");
    expect(s.calls.removed).toContain("g1@0");
    p.close();
  });

  it("b2_a_clip_with_no_frame_removes_its_picture_and_a_pending_decode_holds_the_last", async () => {
    resetMeasuredIngest("planes");
    const answers: unknown[] = [
      { frame: frameOf(1), index: 0, tier: "1080", stale: false, outOfRange: false },
      // Still decoding: the pool answers the reader's last good frame, stale; it is drawn.
      { frame: frameOf(1), index: 0, tier: "1080", stale: true, outOfRange: false, reason: "superseded" },
      { frame: null, index: null, tier: null, stale: true, outOfRange: false, reason: "proxyUnavailable" },
    ];
    const s = setup({ seek: async () => answers.shift() });
    const p = await s.open();
    const plan = { ...PLAN, layers: [clip("0", "0")] };
    await p.draw(req(1, plan));
    await p.draw(req(2, plan));
    expect(s.calls.removed).not.toContain("c1@0");
    expect(s.calls.pictures.filter((x) => x[0] === "frame")).toHaveLength(2);
    const d = await p.draw(req(3, plan));
    expect(d.skipped.map((x) => [x.item, x.code])).toEqual([["c1", "PROXY_UNAVAILABLE"]]);
    expect(s.calls.removed).toContain("c1@0");
    p.close();
  });

  it("b2_pictures_of_layers_no_longer_in_the_plan_are_removed", async () => {
    resetMeasuredIngest("planes");
    const s = setup({ seek: async () => ({ frame: frameOf(1), index: 0, tier: "1080", stale: false, outOfRange: false }) });
    const p = await s.open();
    await p.draw(req(1, { ...PLAN, layers: [clip("0", "0")] }));
    await p.draw(req(2, { ...PLAN, layers: [clip("1/30", "1/30")] }));
    expect(s.calls.removed).toEqual(["c1@0"]);
    p.close();
  });

  // B3: one timeline nested twice, at two times: two pictures, two decoder readers.
  it("b3_a_timeline_nested_twice_draws_each_instance_under_its_own_key_and_reader", async () => {
    resetMeasuredIngest("planes");
    const seeks: unknown[] = [];
    const s = setup({ seek: async (asset, t, o) => (seeks.push([asset, t, o.reader]), { frame: frameOf(t.num), index: t.num, tier: "1080", stale: false, outOfRange: false }) });
    const p = await s.open();
    await p.draw(req(1, { ...PLAN, layers: [nested("n1", "1", clip("1", "1")), nested("n2", "3", clip("3", "3"))] }));
    expect(seeks).toEqual([
      ["v1", { num: 1, den: 1 }, "n1/c1"],
      ["v1", { num: 3, den: 1 }, "n2/c1"],
    ]);
    const frames = s.calls.pictures.filter((x) => x[0] === "frame");
    expect(frames.map((x) => x[1])).toEqual(["c1@1", "c1@3"]);
    // Each instance's own planes, at the original's display size.
    expect(frames.map((x) => (x[5] as Uint8Array)[0])).toEqual([1, 3]);
    expect(frames.map((x) => [x[8], x[9]])).toEqual([[1920, 1080], [1920, 1080]]);
    p.close();
  });

  // B4: a texture the compositor refuses is the layer's skip, and nothing is left drawn.
  it("b4_a_refused_texture_is_the_layers_skip", async () => {
    const rgba = new Uint8Array(4 * 4);
    const s = setup({
      lottie: async (job) => ({ layer: job.layer, ok: true, frame: { width: 2, height: 2, display: { width: 2, height: 2 }, frame: 0, rgba } }),
      importTexture: () => {
        throw { code: "INVALID_ARGUMENT", message: "the texture is 3×2", details: { field: "texture", value: "3x2" } };
      },
    });
    const p = await s.open();
    const d = await p.draw(req(1));
    expect(d.skipped.filter((x) => x.item === "g1").map((x) => [x.code, x.details])).toEqual([["INVALID_ARGUMENT", { field: "texture", value: "3x2" }]]);
    expect(s.calls.removed).toContain("g1@0");
    p.close();
  });

  // Optional 1: the template's pinned fonts (once) and its image slots' bytes (each draw).
  it("lottie_draw_sends_pinned_fonts_once_and_slot_images", async () => {
    const inter = new TextEncoder().encode("inter font");
    const sha = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", inter)), (x) => x.toString(16).padStart(2, "0")).join("");
    const other = new TextEncoder().encode("other font");
    const otherSha = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", other)), (x) => x.toString(16).padStart(2, "0")).join("");
    const jobs: LottieJob[] = [];
    const rgba = new Uint8Array(4 * 4);
    const s = setup({ fonts: { [sha]: inter, [otherSha]: other }, lottie: async (job) => (jobs.push(job), { layer: job.layer, ok: true, frame: { width: 2, height: 2, display: { width: 2, height: 2 }, frame: 0, rgba } }) });
    const p = await s.open();
    const plan = { ...PLAN, layers: [{ ...base, item: "g1", kind: "graphic", track: "t4", graphic: { asset: "a3", time: "0", slots: { logo: { asset: "a7" }, title: "Hi" } } }] };
    await p.draw(req(1, plan));
    await p.draw(req(2, plan));
    expect(s.fontsAsked).toEqual([{ projectId: "p1", sha256: sha, branch: "main" }]);
    expect(jobs[0]!.draw.fonts).toEqual([[sha, inter]]);
    expect(jobs[1]!.draw.fonts).toEqual([]);
    expect(jobs.map((j) => j.draw.images)).toEqual([[["a7", new Uint8Array([200])]], [["a7", new Uint8Array([200])]]]);
    p.close();
  });

  // Optional 5: the Lottie upload texture is reused while its size holds, and destroyed on close.
  it("lottie_upload_texture_reused_while_its_size_holds", async () => {
    const sizes = [2, 2, 3];
    const s = setup({ lottie: async (job) => { const w = sizes.shift()!; return { layer: job.layer, ok: true, frame: { width: w, height: 2, display: { width: w, height: 2 }, frame: 0, rgba: new Uint8Array(w * 2 * 4) } }; } });
    const p = await s.open();
    await p.draw(req(1));
    await p.draw(req(2));
    expect(s.calls.created).toHaveLength(1);
    expect(s.calls.written).toHaveLength(2);
    await p.draw(req(3));
    expect(s.calls.created).toHaveLength(2);
    expect(s.calls.destroyed).toBe(1);
    p.close();
    expect(s.calls.destroyed).toBe(2);
  });
});

describe("canvas surfaces", () => {
  const fakeShow = (log: string[]) => async () => ({
    attachCanvas: () => void log.push("attach"),
    importBitmap: async () => void log.push("bitmap"),
    renderToCanvas: async () => void log.push("render"),
    free: () => void log.push("free"),
  });
  const canvas = (log: string[]) => ({ width: 8, height: 4, getContext: (k: string) => (log.push(`ctx ${k}`), k === "2d" ? { drawImage: () => void log.push("2d draw") } : null) }) as unknown as OffscreenCanvas;

  // B1: once a compositor has taken the canvas (even one that failed to open), the fallback's
  // frames are shown through a compositor of their own, never the 2D context it cannot have.
  it("b1_the_fallback_draws_through_a_compositor_once_the_canvas_is_taken", async () => {
    const log: string[] = [];
    const cs = new CanvasSurfaces(() => canvas(log), fakeShow(log));
    cs.taken();
    const surface = cs.surface();
    surface.show({});
    await new Promise((r) => setTimeout(r, 0));
    expect(log).toEqual(["attach", "bitmap", "render"]);
    // Optional 3: closing the surface frees its compositor.
    surface.close?.();
    await new Promise((r) => setTimeout(r, 0));
    expect(log.at(-1)).toBe("free");
  });

  it("a_canvas_never_taken_draws_in_2d", () => {
    const log: string[] = [];
    const cs = new CanvasSurfaces(() => canvas(log), fakeShow(log));
    cs.surface().show({});
    expect(log).toEqual(["ctx 2d", "2d draw"]);
  });

  // Optional 3: a compositor that failed is freed before another is opened.
  it("a_failed_show_frees_its_compositor_before_reopening", async () => {
    const log: string[] = [];
    let first = true;
    const open = async () => ({
      attachCanvas: () => void log.push("attach"),
      importBitmap: async () => {
        if (first) {
          first = false;
          throw { code: "GPU_DEVICE_LOST" };
        }
        log.push("bitmap");
      },
      renderToCanvas: async () => void log.push("render"),
      free: () => void log.push("free"),
    });
    const cs = new CanvasSurfaces(() => canvas(log), open);
    cs.taken();
    const surface = cs.surface();
    surface.show({});
    await new Promise((r) => setTimeout(r, 0));
    surface.show({});
    await new Promise((r) => setTimeout(r, 0));
    expect(log).toEqual(["attach", "free", "attach", "bitmap", "render"]);
  });
});

describe("compositor provider (re-check fixes)", () => {
  const lost = () => {
    let n = 0;
    // The measure's planes readback answers; its external one finds the device lost.
    return async () => (++n === 1 ? { rgba: new Uint8Array(0), skipped: [] } : Promise.reject({ code: "GPU_DEVICE_LOST", message: "lost", details: { reason: "destroyed" } }));
  };
  const good = async () => ({ frame: frameOf(1), index: 0, tier: "1080", stale: false, outOfRange: false });

  // N1: an image set before the first clip's measure lost the device is set again on the new compositor.
  it("n1_an_image_before_a_lost_measure_is_drawn_on_the_new_compositor", async () => {
    resetMeasuredIngest();
    const s = setup({ seek: good, readback: lost(), reopen: ["fresh"] });
    const p = await s.open();
    const plan = { ...PLAN, layers: [PLAN.layers[0]!, clip("0", "0")] };
    await p.draw(req(1, plan));
    expect(s.reopened).toHaveLength(1);
    const fresh = s.reopened[0]!;
    // Drawn on the new compositor in the same frame, and held there from then on.
    expect(fresh.pictures.filter((x) => x[0] === "img1")).toHaveLength(1);
    expect(fresh.renders).toHaveLength(1);
    expect(s.calls.renders).toHaveLength(0);
    await p.draw(req(2, plan));
    expect(fresh.pictures.filter((x) => x[0] === "img1")).toHaveLength(1);
    expect(fresh.removed).not.toContain("img1");
    expect(fresh.renders).toHaveLength(2);
    p.close();
  });

  // Optional 3: a reopen that fails leaves no freed compositor behind: every draw is GPU_DEVICE_LOST.
  it("a_failed_reopen_is_gpu_device_lost", async () => {
    resetMeasuredIngest();
    const s = setup({ seek: good, readback: lost(), reopen: ["fail"] });
    const p = await s.open();
    const plan = { ...PLAN, layers: [clip("0", "0")] };
    await expect(p.draw(req(1, plan))).rejects.toMatchObject({ code: "GPU_DEVICE_LOST" });
    await expect(p.draw(req(2, plan))).rejects.toMatchObject({ code: "GPU_DEVICE_LOST" });
    expect(s.calls.freed).toBe(1);
    p.close();
  });

  // Optional 1: a decode that failed is the layer's skip; only a pending or stalled one holds the last good frame.
  it("a_stale_answer_from_a_failed_decode_is_not_drawn", async () => {
    resetMeasuredIngest("planes");
    const answers: unknown[] = [
      { frame: frameOf(1), index: 0, tier: "1080", stale: false, outOfRange: false },
      { frame: frameOf(1), index: 0, tier: "1080", stale: true, outOfRange: false, reason: "stalled" },
      { frame: frameOf(1), index: 0, tier: "1080", stale: true, outOfRange: false, reason: "error" },
    ];
    const s = setup({ seek: async () => answers.shift() });
    const p = await s.open();
    const plan = { ...PLAN, layers: [clip("0", "0")] };
    await p.draw(req(1, plan));
    await p.draw(req(2, plan));
    expect(s.calls.removed).not.toContain("c1@0");
    await p.draw(req(3, plan));
    expect(s.calls.removed).toContain("c1@0");
    expect(s.calls.pictures.filter((x) => x[0] === "frame")).toHaveLength(2);
    p.close();
  });

  // Optional 2: a font is fetched and hashed once (held by SHA-256), and a fetch that failed is not tried again at once.
  it("fonts_are_fetched_once_and_a_failed_fetch_backs_off", async () => {
    const inter = new TextEncoder().encode("inter font");
    const sha = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", inter)), (x) => x.toString(16).padStart(2, "0")).join("");
    let fetches = 0;
    const jobs: LottieJob[] = [];
    // The worker refuses the first draws (the fonts are not taken as held), then draws.
    let n = 0;
    const s = setup({
      fonts: { [sha]: inter },
      fetchBytes: async () => (++fetches, inter),
      lottie: async (job) => (jobs.push(job), ++n < 3 ? { layer: job.layer, ok: false, error: { code: "TEMPLATE_INVALID", message: "x", details: { reason: "tooLarge" } } } : { layer: job.layer, ok: true, frame: { width: 2, height: 2, display: { width: 2, height: 2 }, frame: 0, rgba: new Uint8Array(16) } }),
    });
    const p = await s.open();
    for (let i = 1; i <= 4; i++) await p.draw(req(i));
    expect(fetches).toBe(1);
    expect(s.fontsAsked).toHaveLength(1);
    expect(jobs.slice(0, 3).map((j) => j.draw.fonts?.length)).toEqual([1, 1, 1]);
    expect(jobs[3]!.draw.fonts).toEqual([]);
    p.close();

    let failing = 0;
    const t = setup({ fonts: { [sha]: inter }, fetchBytes: async () => (++failing, Promise.reject(new Error("offline"))), lottie: async (job) => ({ layer: job.layer, ok: false, error: { code: "TEMPLATE_INVALID", message: "x", details: { reason: "tooLarge" } } }) });
    const q = await t.open();
    for (let i = 1; i <= 4; i++) await q.draw(req(i));
    expect(failing).toBe(1);
    q.close();
  });
});

describe("canvas surfaces (re-check fixes)", () => {
  // Optional 4: a compositor whose attach failed is freed.
  it("a_compositor_whose_attach_failed_is_freed", async () => {
    const log: string[] = [];
    const open = async () => ({
      attachCanvas: () => {
        log.push("attach");
        throw new Error("no context");
      },
      importBitmap: async () => void log.push("bitmap"),
      renderToCanvas: async () => void log.push("render"),
      free: () => void log.push("free"),
    });
    const cs = new CanvasSurfaces(() => ({ width: 8, height: 4, getContext: () => null }) as unknown as OffscreenCanvas, open);
    cs.taken();
    cs.surface().show({});
    await new Promise((r) => setTimeout(r, 0));
    expect(log).toEqual(["attach", "free"]);
  });
});

describe("lottie raster scale", () => {
  // The look's effective scale (`fin-workers` `lotties.rs` `effective_scale`): the fit base box over
  // the intrinsic width × the larger transform scale × the larger out / frame ratio.
  it("lottie_scale_is_the_looks_effective_scale", () => {
    const frame = { width: 1080, height: 1920 };
    const out = { width: 360, height: 640 };
    expect(lottieScale({ width: 512, height: 512 }, { fit: "contain", transform: { scale: [0.5, -0.25] } }, frame, out)).toBeCloseTo((1080 / 512) * 0.5 * (360 / 1080), 12);
    expect(lottieScale({ width: 512, height: 512 }, { fit: "cover", transform: { scale: [1, 1] } }, frame, out)).toBeCloseTo((1920 / 512) * (360 / 1080), 12);
    expect(lottieScale({ width: 512, height: 512 }, { fit: "none", transform: { scale: [2, 1] } }, frame, frame)).toBe(2);
    // No intrinsic size known: the fit counts as 1.
    expect(lottieScale(undefined, { transform: { scale: [0.5, 0.5] } }, frame, frame)).toBe(0.5);
  });

  it("the_draw_asks_the_effective_scale_and_keeps_a_size_refusals_side", async () => {
    const jobs: LottieJob[] = [];
    const refusal = { code: "TEMPLATE_UNCHECKED", message: "unchecked", details: { reason: "sizeUnchecked", side: 1024 } };
    let t = 0;
    const s = setup({ now: () => t, lottie: async (job) => (jobs.push(job), { layer: job.layer, ok: false, error: refusal }), verdicts: [{ state: "pass", blake3: "b3", side: 512 }, { state: "checking" }, { state: "checking" }] });
    const p = await s.open();
    await p.draw(req(1));
    t = 300;
    await p.draw(req(2));
    // The size refusal's side is asked again while its check runs (past its 250 ms), not dropped.
    expect(s.asked).toEqual([
      { projectId: "p1", asset: "a3", branch: "main" },
      { projectId: "p1", asset: "a3", branch: "main", side: 1024 },
      { projectId: "p1", asset: "a3", branch: "main", side: 1024 },
    ]);
    p.close();
  });
});

describe("lottie size classes", () => {
  // A size the first verdict does not cover, whose sized pass the server already holds: asked with
  // `{side}` and drawn again in the same frame, so the layer is never skipped for it.
  it("a_covered_size_draws_in_the_same_frame", async () => {
    const jobs: LottieJob[] = [];
    let n = 0;
    const refusal = { code: "TEMPLATE_UNCHECKED", message: "unchecked", details: { reason: "sizeUnchecked", side: 1024 } };
    const s = setup({
      verdicts: [{ state: "pass", blake3: "b3", side: 512 }, { state: "pass", blake3: "b3", side: 1024 }],
      lottie: async (job) => (jobs.push(job), ++n === 1 ? { layer: job.layer, ok: false, error: refusal } : { layer: job.layer, ok: true, frame: { width: 2, height: 2, display: { width: 2, height: 2 }, frame: 0, rgba: new Uint8Array(16) } }),
    });
    const p = await s.open();
    const d = await p.draw(req(1));
    expect(jobs.map((j) => j.verdict)).toEqual([{ state: "pass", blake3: "b3", side: 512 }, { state: "pass", blake3: "b3", side: 1024 }]);
    expect(d.skipped.filter((x) => x.item === "g1")).toEqual([]);
    expect(s.calls.textures).toHaveLength(1);
    p.close();
  });
});

describe("lottie size classes (waiting)", () => {
  // A sized answer that does not cover the side (its check ended without a pass) is kept for 30 s,
  // then asked again (with the side); the layer draws once the server's sized check has passed.
  it("an_uncovering_pass_is_asked_again_after_its_back_off_until_the_sized_check_passes", async () => {
    let t = 0;
    const refusal = { code: "TEMPLATE_UNCHECKED", message: "unchecked", details: { reason: "sizeUnchecked", side: 1024 } };
    const covered = (v: { side?: number } | undefined) => (v?.side ?? 0) >= 1024;
    const s = setup({
      now: () => t,
      verdicts: [{ state: "pass", blake3: "b3", side: 512 }, { state: "pass", blake3: "b3", side: 512 }, { state: "pass", blake3: "b3", side: 512 }, { state: "pass", blake3: "b3", side: 1024 }],
      lottie: async (job) => (covered(job.verdict as { side?: number }) ? { layer: job.layer, ok: true, frame: { width: 2, height: 2, display: { width: 2, height: 2 }, frame: 0, rgba: new Uint8Array(16) } } : { layer: job.layer, ok: false, error: refusal }),
    });
    const p = await s.open();
    const d1 = await p.draw(req(1));
    t = 30_001;
    const d2 = await p.draw(req(2));
    t = 60_002;
    const d3 = await p.draw(req(3));
    expect([d1, d2, d3].map((d) => d.skipped.some((x) => x.item === "g1"))).toEqual([true, true, false]);
    expect(s.asked).toHaveLength(4);
    expect(s.asked.slice(1).every((a) => (a as { side?: number }).side === 1024)).toBe(true);
    p.close();
  });
});

describe("lottie verdict back-off", () => {
  const refusal = { code: "TEMPLATE_UNCHECKED", message: "unchecked", details: { reason: "sizeUnchecked", side: 1024 } };
  const ok = (job: LottieJob): LottieResult => ({ layer: job.layer, ok: true, frame: { width: 2, height: 2, display: { width: 2, height: 2 }, frame: 0, rgba: new Uint8Array(16) } });
  const covers = (job: LottieJob) => ((job.verdict as { side?: number } | undefined)?.side ?? 0) >= 1024 && (job.verdict as { state?: string }).state === "pass";

  // A sized check still running is asked for again at most every 250 ms, not on every frame; once
  // it has passed, the next ask draws at once.
  it("a_running_sized_check_is_asked_again_every_250_ms", async () => {
    let t = 0;
    const s = setup({
      now: () => t,
      verdicts: [{ state: "pass", blake3: "b3", side: 512 }, { state: "checking" }, { state: "checking" }, { state: "pass", blake3: "b3", side: 1024 }],
      lottie: async (job) => (covers(job) ? ok(job) : { layer: job.layer, ok: false, error: refusal }),
    });
    const p = await s.open();
    const drawn: boolean[] = [];
    for (let i = 0; i < 12; i++) {
      t = i * 50;
      const d = await p.draw(req(i + 1));
      drawn.push(!d.skipped.some((x) => x.item === "g1"));
    }
    // Asked: the first verdict and the side at once (t 0), then the side at t 250 and t 500.
    expect(s.asked).toHaveLength(4);
    expect(drawn.indexOf(true)).toBe(10);
    expect(p.report().lottieDraws).toEqual({ drawn: 2, pastSizeGate: 2, sizeRefusedAfterPass: 0 });
    p.close();
  });

  // A sized answer that does not cover the side is the base pass while the side's check runs, or
  // after it ended without a pass (hung, failed, no worker): the client cannot tell them apart, so
  // it asks again on a doubling back-off from 250 ms, at most every 8 s, never on every frame.
  it("a_sized_check_that_does_not_cover_the_side_backs_off_doubling_to_8_s", async () => {
    let t = 0;
    const uncovered = { state: "pass", blake3: "b3", side: 512 };
    const s = setup({ now: () => t, verdicts: Array.from({ length: 40 }, () => uncovered), lottie: async (job) => ({ layer: job.layer, ok: false, error: refusal }) });
    const p = await s.open();
    const at: number[] = [];
    const before = () => s.asked.length;
    for (let i = 0; i < 4000; i++) {
      t = i * 50;
      const n = before();
      await p.draw(req(i + 1));
      if (s.asked.length > n) at.push(t);
    }
    // At t 0 (the base verdict and the side), then 250, 750, 1750, 3750, … each gap twice the last, up to 8 s.
    const gaps = at.slice(1).map((x, i) => x - at[i]!);
    expect(gaps.slice(0, 5)).toEqual([250, 500, 1000, 2000, 4000]);
    expect(gaps.every((g, i) => i === 0 || g >= gaps[i - 1]!)).toBe(true);
    expect(Math.max(...gaps)).toBe(8_000);
    // 200 s of playback at 20 fps: a handful of asks, not 4000.
    expect(s.asked.length).toBeLessThan(40);
    expect(p.report().lottieDraws).toEqual({ drawn: 0, pastSizeGate: 0, sizeRefusedAfterPass: 0 });
    p.close();
  });

  // The drawn signal: a size refusal after the layer drew at that side is counted.
  it("a_size_refusal_after_a_drawn_frame_is_counted", async () => {
    let n = 0;
    const s = setup({ verdicts: [{ state: "pass", blake3: "b3", side: 1024 }], lottie: async (job) => (++n === 2 ? { layer: job.layer, ok: false, error: refusal } : ok(job)) });
    const p = await s.open();
    await p.draw(req(1));
    await p.draw(req(2));
    await p.draw(req(3));
    // Drawn on frame 1; refused at the side it drew at on frame 2 (counted), drawn again there after
    // the side's verdict was asked; drawn on frame 3.
    expect(p.report().lottieDraws).toEqual({ drawn: 3, pastSizeGate: 3, sizeRefusedAfterPass: 1 });
    p.close();
  });
});

describe("lottie draws past the size gate", () => {
  // The look's own refusal of the layer (here `FONT_UNPINNED`: the layer not drawn, as the look) once
  // the size is covered counts as past the size gate, not as drawn.
  it("a_refusal_after_the_size_gate_counts_past_the_gate", async () => {
    const unpinned = { code: "FONT_UNPINNED", message: "x", details: { families: ["Inter"] }, pastGate: true as const };
    const s = setup({ verdicts: [{ state: "pass", blake3: "b3", side: 1024 }], lottie: async (job) => ({ layer: job.layer, ok: false, error: unpinned }) });
    const p = await s.open();
    await p.draw(req(1));
    await p.draw(req(2));
    expect(p.report().lottieDraws).toEqual({ drawn: 0, pastSizeGate: 2, sizeRefusedAfterPass: 0 });
    p.close();
  });
});

describe("lottie draws past the size gate (re-check)", () => {
  // A refusal before the gate (a failed bytes fetch, a closed host, the gate's own) is not past it,
  // and leaves the side drawn at unset: a later size refusal is not counted as after a pass.
  it("a_refusal_before_the_gate_is_not_past_it", async () => {
    const refusals = [
      { code: "ORIGINALS_MISSING", message: "x", details: { asset: "a3", reason: "io" } },
      { code: "INTERNAL", message: "x", details: { where: "lottieHost", reason: "closed", layer: "g1" } },
      { code: "TEMPLATE_INVALID", message: "x", details: { reason: "tooLarge", side: 1024 } },
      { code: "TEMPLATE_UNCHECKED", message: "x", details: { reason: "sizeUnchecked", side: 512 } },
    ];
    const s = setup({ verdicts: [{ state: "pass", blake3: "b3", side: 512 }], lottie: async (job) => ({ layer: job.layer, ok: false, error: refusals.shift() ?? { code: "TEMPLATE_UNCHECKED", message: "x", details: { reason: "sizeUnchecked", side: 512 } } }) });
    const p = await s.open();
    for (let i = 1; i <= 4; i++) await p.draw(req(i));
    expect(p.report().lottieDraws).toEqual({ drawn: 0, pastSizeGate: 0, sizeRefusedAfterPass: 0 });
    p.close();
  });

  // Optional 1: a draw resets the template's size back-off, so a refusal after it is asked about
  // again 250 ms later, not after the back-off reached before the draw.
  it("a_draw_resets_the_size_back_off", async () => {
    let t = 0;
    let serve = 512;
    let refuse = true;
    const refusal = { code: "TEMPLATE_UNCHECKED", message: "unchecked", details: { reason: "sizeUnchecked", side: 1024 } };
    const ok = (job: LottieJob): LottieResult => ({ layer: job.layer, ok: true, frame: { width: 2, height: 2, display: { width: 2, height: 2 }, frame: 0, rgba: new Uint8Array(16) } });
    const asks: number[] = [];
    // Every verdict asked answers the current `serve` side.
    const s = setup({ now: () => t, verdicts: [], verdictOf: () => ({ state: "pass", blake3: "b3", side: serve }), lottie: async (job) => (!refuse && ((job.verdict as { side?: number }).side ?? 0) >= 1024 ? ok(job) : { layer: job.layer, ok: false, error: refusal }) });
    const p = await s.open();
    const step = async (until: number) => {
      for (; t < until; t += 50) {
        const n = s.asked.length;
        await p.draw(req(t + 1));
        if (s.asked.length > n) asks.push(t);
      }
    };
    await step(20_000); // refused: the back-off grows to its cap
    serve = 1024;
    refuse = false;
    await step(40_000); // the covering pass comes: drawn
    refuse = true;
    const before = asks.length;
    const from = t;
    await step(60_000); // refused again at the same side
    const after = asks.slice(before);
    expect(p.report().lottieDraws?.drawn).toBeGreaterThan(0);
    expect(after[0]! - from).toBeLessThanOrEqual(300);
    p.close();
  });
});
