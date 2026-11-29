// #860: measured captions and the composite GPU time in the compositor provider. Each draw gives
// the compositor the plan's caption requests (`DrawRequest.captionsJson`, the session's
// `captionRequestsJson`) before it renders, and the pinned files of the requests' faces
// (fetched once through `fonts.url`, checked) through `setCaptionFonts`; a caption problem is
// one skip. Composite GPU timing is asked for only when the harness measures, and is reported
// with why where it is not available.
import { createHash } from "node:crypto";
import { describe, expect, it, vi } from "vitest";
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
  fetchBytes?: (url: string) => Promise<Uint8Array>;
  onChanged?: () => void;
  fontWaitMs?: number;
  fontPausedWaitMs?: number;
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
    ...(o.onChanged === undefined ? {} : { onChanged: o.onChanged }),
  } as unknown as ProviderContext;
  const files: Record<string, Uint8Array> = { [SHA_A]: FONT_A, [SHA_B]: FONT_B };
  const opts: CompositorOptions = {
    glue: { Compositor: { open: async () => c }, ProxyDemux: class {}, SourceFrames: class {}, rasterImage: () => ({ width: 1, height: 1, colour: "srgb", rgba: new Uint8Array(4) }), FetchedFonts: FakeFonts } as unknown as CompositorGlue,
    canvas: { width: 64, height: 36 } as OffscreenCanvas,
    canvasFormat: "bgra8unorm",
    assets: {},
    lottie: false,
    pool: { seek: async () => ({ frame: null, stale: true }) as never, close: () => undefined },
    fetchBytes: o.fetchBytes ?? (async (url: string) => files[url.split("/").pop()!]!),
    ...(o.gpuTiming === undefined ? {} : { gpuTiming: o.gpuTiming }),
    ...(o.fontWaitMs === undefined ? {} : { fontWaitMs: o.fontWaitMs }),
    ...(o.fontPausedWaitMs === undefined ? {} : { fontPausedWaitMs: o.fontPausedWaitMs }),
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

  it("a_playing_draw_waits_on_a_hanging_fetch_once_and_its_landing_is_said", async () => {
    vi.useFakeTimers();
    try {
      let land!: (b: Uint8Array) => void;
      const fonts = new FakeFonts();
      const set: string[][] = [];
      let landed = 0;
      const c = { setCaptionFonts: (f: FakeFonts) => void set.push([...f.files.keys()]), setCaptions: () => undefined };
      const feed = new CaptionFeed({ files: { get: () => new Promise<Uint8Array | undefined>((r) => (land = r)) }, fonts: () => fonts, onNotice: () => undefined, waitMs: 20, onLanded: () => void landed++ });
      let done = false;
      const first = feed.before(c as never, requests(SHA_A), true).then(() => (done = true));
      await vi.advanceTimersByTimeAsync(19);
      expect(done).toBe(false);
      await vi.advanceTimersByTimeAsync(1);
      await first;
      expect(set).toEqual([]);
      // The next playing draw does not wait on the same fetch at all.
      done = false;
      const second = feed.before(c as never, requests(SHA_A), true).then(() => (done = true));
      await vi.advanceTimersByTimeAsync(0);
      expect(done).toBe(true);
      await second;
      // It lands: said once, and the next draw sets it.
      land(FONT_A);
      await vi.advanceTimersByTimeAsync(0);
      expect(landed).toBe(1);
      await feed.before(c as never, requests(SHA_A), true);
      expect(set).toEqual([[SHA_A]]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a_draw_not_playing_waits_for_a_fetch_landing_in_time_and_draws_with_the_face", async () => {
    vi.useFakeTimers();
    try {
      let land!: (b: Uint8Array) => void;
      const fonts = new FakeFonts();
      const set: string[][] = [];
      let landed = 0;
      const c = { setCaptionFonts: (f: FakeFonts) => void set.push([...f.files.keys()]), setCaptions: () => undefined };
      const feed = new CaptionFeed({ files: { get: () => new Promise<Uint8Array | undefined>((r) => (land = r)) }, fonts: () => fonts, onNotice: () => undefined, waitMs: 20, pausedWaitMs: 5_000, onLanded: () => void landed++ });
      let done = false;
      const paused = feed.before(c as never, requests(SHA_A), false).then(() => (done = true));
      // Far past a playing draw's wait.
      await vi.advanceTimersByTimeAsync(4_000);
      expect(done).toBe(false);
      land(FONT_A);
      await paused;
      // Drawn with the face; nothing to redraw, as no draw went on without it.
      expect(set).toEqual([[SHA_A]]);
      expect(landed).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a_draw_not_playing_is_let_go_at_the_cap_and_the_landing_is_said", async () => {
    vi.useFakeTimers();
    try {
      let land!: (b: Uint8Array) => void;
      const fonts = new FakeFonts();
      const set: string[][] = [];
      let landed = 0;
      const c = { setCaptionFonts: (f: FakeFonts) => void set.push([...f.files.keys()]), setCaptions: () => undefined };
      const feed = new CaptionFeed({ files: { get: () => new Promise<Uint8Array | undefined>((r) => (land = r)) }, fonts: () => fonts, onNotice: () => undefined, waitMs: 20, onLanded: () => void landed++ });
      let done = false;
      const paused = feed.before(c as never, requests(SHA_A), false).then(() => (done = true));
      // The default cap, FONT_PAUSED_WAIT_MS.
      await vi.advanceTimersByTimeAsync(4_999);
      expect(done).toBe(false);
      await vi.advanceTimersByTimeAsync(1);
      await paused;
      expect(set).toEqual([]);
      // The fetch lands later: said, so the paused picture is drawn again, and that draw sets it.
      land(FONT_A);
      await vi.advanceTimersByTimeAsync(0);
      expect(landed).toBe(1);
      await feed.before(c as never, requests(SHA_A), false);
      expect(set).toEqual([[SHA_A]]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a_fetch_landing_after_close_signals_nothing", async () => {
    vi.useFakeTimers();
    try {
      let land!: (b: Uint8Array) => void;
      let landed = 0;
      const c = { setCaptionFonts: () => undefined, setCaptions: () => undefined };
      const feed = new CaptionFeed({ files: { get: () => new Promise<Uint8Array | undefined>((r) => (land = r)) }, fonts: () => new FakeFonts(), onNotice: () => undefined, waitMs: 20, onLanded: () => void landed++ });
      const playing = feed.before(c as never, requests(SHA_A), true);
      await vi.advanceTimersByTimeAsync(20);
      await playing;
      feed.close();
      land(FONT_A);
      await vi.advanceTimersByTimeAsync(0);
      expect(landed).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("an_aborted_signal_ends_the_wait_at_once", async () => {
    vi.useFakeTimers();
    try {
      const c = { setCaptionFonts: () => undefined, setCaptions: () => undefined };
      const feed = new CaptionFeed({ files: { get: () => new Promise<Uint8Array | undefined>(() => undefined) }, fonts: () => new FakeFonts(), onNotice: () => undefined });
      const ac = new AbortController();
      let done = false;
      let got: unknown;
      const paused = feed.before(c as never, requests(SHA_A), false, ac.signal).then((r) => ((got = r), (done = true)));
      await vi.advanceTimersByTimeAsync(100);
      expect(done).toBe(false);
      ac.abort();
      await vi.advanceTimersByTimeAsync(0);
      expect(done).toBe(true);
      // Said, so the caller drops the draw; one with nothing to wait on is not cut by the same signal.
      expect(got).toEqual({ refused: false, cut: true });
      expect(await feed.before(c as never, "{}", false, ac.signal)).toEqual({ refused: false, cut: false });
      await paused;
    } finally {
      vi.useRealTimers();
    }
  });

  it("a_superseded_draw_that_waited_on_no_font_is_still_drawn", async () => {
    // A scrub: each seek comes before the last draw is done. Without captions, or with their
    // fonts held, nothing is waited on, so every frame is drawn.
    const s = setup();
    const p = await s.open();
    const at = plan(caption("cap1", { lines: [] }));
    const [a, b] = await Promise.all([p.draw(req(1, plan())), p.draw(req(2, plan()))]);
    expect([a.stale, b.stale]).toEqual([false, false]);
    await p.draw(req(3, at, requests(SHA_A)));
    const [c, d] = await Promise.all([p.draw(req(4, at, requests(SHA_A))), p.draw(req(5, at, requests(SHA_A)))]);
    expect([c.stale, d.stale]).toEqual([false, false]);
    expect(s.calls.filter(([k]) => k === "render")).toHaveLength(5);
    p.close();
  });

  it("a_newer_draw_or_a_close_ends_an_older_draws_font_wait", async () => {
    // A paused seek onto a caption whose face hangs: a newer draw (play, another seek) does not
    // queue behind it. Real timers; the cap is far longer than the test.
    const s = setup({ fetchBytes: () => new Promise<Uint8Array>(() => undefined), fontPausedWaitMs: 60_000 });
    const p = await s.open();
    const at = plan(caption("cap1", { lines: [] }));
    const older = p.draw(req(1, at, requests(SHA_A)));
    await vi.waitFor(() => expect(s.fontsAsked).toEqual([SHA_A]));
    const newer = await p.draw(req(2, plan()));
    expect(newer.stale).toBe(false);
    // The older one is not drawn: one render, the newer's.
    expect(await older).toMatchObject({ seq: 1, stale: true });
    expect(s.calls.filter(([k]) => k === "render")).toHaveLength(1);
    // A close ends a wait too: the draw fails as a closed provider's, nothing more is drawn.
    const last = p.draw(req(3, at, requests(SHA_B)));
    await vi.waitFor(() => expect(s.fontsAsked).toEqual([SHA_A, SHA_B]));
    p.close();
    await expect(last).rejects.toMatchObject({ code: "INTERNAL", details: { where: "compositorProvider" } });
    expect(s.calls.filter(([k]) => k === "render")).toHaveLength(1);
  });

  it("a_paused_picture_left_without_a_late_face_is_drawn_again_with_it", async () => {
    // The provider end to end: a playing frame goes on without the face (its fontMissing skip);
    // the fetch lands after the wait, the player is told (`onChanged`) and redraws the paused
    // picture, which has the caption and no fontMissing skip.
    {
      let land!: () => void;
      let changed = 0;
      let fontsSet = false;
      const missing = { item: "cap1", kind: "caption", code: "CAPTIONS_UNMEASURED", details: { reason: "fontMissing", keys: [SHA_A], items: ["cap1"] } };
      const s = setup({
        fetchBytes: (url) => new Promise((r) => (land = () => r(url.endsWith(SHA_A) ? FONT_A : FONT_B))),
        onChanged: () => void changed++,
        render: async () => ({ skipped: fontsSet ? [] : [missing] }),
        fontWaitMs: 10,
      });
      const p = await s.open();
      const at = plan(caption("cap1", { lines: [] }));
      // Real timers, lower bounds only: the playing draw stops waiting after 10 ms.
      const d1 = await p.draw({ ...req(1, at, requests(SHA_A)), playing: true });
      expect(d1.skipped.map((x) => x.code)).toEqual(["CAPTIONS_UNMEASURED"]);
      fontsSet = true; // what the compositor draws once the fonts are set
      land();
      await vi.waitFor(() => expect(changed).toBe(1));
      // The player's redraw of the paused picture.
      const d2 = await p.draw(req(2, at, requests(SHA_A)));
      expect(d2.skipped).toEqual([]);
      expect(s.calls).toContainEqual(["fonts", [SHA_A]]);
      p.close();
    }
  });

  it("a_transient_set_captions_failure_is_offered_again_next_frame", async () => {
    const notices: unknown[] = [];
    let fail = true;
    const s = setup({
      setCaptions: (json) => {
        if (fail && json !== "{}") throw { code: "INTERNAL", message: "busy", details: { where: "test" } };
      },
      onNotice: (n) => void notices.push(n),
    });
    const p = await s.open();
    await p.draw(req(1, plan(caption("cap1", { lines: [] })), requests(SHA_A)));
    expect(notices).toMatchObject([{ code: "INTERNAL" }]);
    fail = false;
    await p.draw(req(2, plan(caption("cap1", { lines: [] })), requests(SHA_A)));
    // Not kept as refused: the same requests are set on the next frame.
    expect(s.calls.filter(([k]) => k === "captions").map(([, j]) => j)).toEqual([requests(SHA_A), "{}", requests(SHA_A)]);
    p.close();
  });

  it("a_refusal_whose_empty_fallback_throws_too_still_draws_and_is_kept", async () => {
    const notices: unknown[] = [];
    const s = setup({
      setCaptions: () => {
        throw { code: "MEDIA_LIMIT", message: "too much", details: { limit: "captionInput" } };
      },
      onNotice: (n) => void notices.push(n),
    });
    const p = await s.open();
    const d = await p.draw(req(1, plan(caption("cap1", { lines: [] })), requests(SHA_A)));
    // The frame draws with what the compositor holds; one notice, for the requests.
    expect(d.stale).toBe(false);
    expect(notices).toMatchObject([{ code: "MEDIA_LIMIT" }]);
    expect(s.calls.filter(([k]) => k !== "fonts")).toEqual([["captions", requests(SHA_A)], ["captions", "{}"], ["render"]]);
    // A refusal is kept: the same requests are not offered again.
    await p.draw(req(2, plan(caption("cap1", { lines: [] })), requests(SHA_A)));
    expect(s.calls.filter(([k]) => k === "captions")).toHaveLength(2);
    expect(notices).toHaveLength(1);
    p.close();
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
