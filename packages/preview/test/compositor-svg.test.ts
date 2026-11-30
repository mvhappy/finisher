// #860 (6F Decision 16): checked SVGs in the compositor provider. Each SVG asset's
// `media.svgVerdict` is kept 30 s, then asked again (a running check after 250 ms), so a fixed or
// replaced SVG draws without a remount;
// the passing layers of a frame rasterise in one throwaway raster worker (`rasterSvgLayers`, a 5 s
// deadline per layer) and are set with their display size; a missing, failing or timed-out SVG is
// `LAYER_UNAVAILABLE` with the look's reason.
import { describe, expect, it } from "vitest";
import { type CompositorGlue, CompositorProvider, type CompositorOptions, resetMeasuredIngest, type WasmCompositor } from "../src/compositor-provider.ts";
import type { DrawRequest, ProviderContext } from "../src/provider.ts";
import { pictureContext } from "../src/mount.ts";
import type { RasterWorkerLike } from "../src/raster-host.ts";
import { SVG_CRASH_RETRY_MS, SVG_VERDICT_RETRY_MS } from "../src/svg-layers.ts";

const base = { blend: "normal", crop: { top: 0, left: 0, right: 0, bottom: 0 }, opacity: 1, local: "0", transform: { scale: [1, 1] } };
const svg = (item: string, asset: string, scale = 1) => ({ ...base, transform: { scale: [scale, scale] }, item, kind: "image", track: "t1", source: { asset, time: "0" } });
const plan = (...layers: unknown[]) => ({ t: "2", timeline: "tl1", resolution: { width: 64, height: 36 }, layers });
const req = (seq: number, p: unknown): DrawRequest => ({ seq, tick: seq, time: "2", frame: 60, planJson: JSON.stringify(p), dragging: false, playing: false });

const VERDICTS: Record<string, unknown> = {
  ok: { state: "pass", blake3: "b-ok", raster: { width: 4096, height: 2048 } },
  ok2: { state: "pass", blake3: "b-ok2", raster: { width: 4096, height: 2048 } },
  bad: { state: "fail", blake3: "b-bad", code: "SVG_UNSAFE" },
  slow: { state: "checking", blake3: "b-slow" },
  hang: { state: "pass", blake3: "b-hang", raster: { width: 4096, height: 2048 } },
  other: { state: "pass", blake3: "b-other", raster: { width: 4096, height: 2048 } },
};

interface SetupOptions {
  now?: () => number;
  verdict?: (asset: string) => Promise<unknown>;
  /** The worker: none at all, or the default fake. */
  worker?: false;
  rasterModule?: () => Promise<WebAssembly.Module>;
  bytes?: (asset: string) => Promise<Uint8Array>;
  /** The fake raster's size at a layer's scale (default 4 × 2). */
  size?: (scale: number) => [number, number];
}

function setup(o: SetupOptions = {}) {
  const imported: unknown[][] = [];
  const created: unknown[] = [];
  const written: unknown[][] = [];
  const removed: string[] = [];
  let destroyed = 0;
  const c: WasmCompositor = {
    attachCanvas: () => undefined,
    renderToCanvas: async () => ({ skipped: [] }),
    renderReadback: async () => ({ rgba: new Uint8Array(0), skipped: [] }),
    setPicture: () => undefined,
    setFrame: () => undefined,
    importVideoFrame: async () => undefined,
    importTexture: (...a: unknown[]) => void imported.push(a),
    removePicture: (k: string) => void removed.push(k),
    device: () => ({ queue: { writeTexture: (...a: unknown[]) => void written.push(a) }, createTexture: (d: unknown) => (created.push(d), { destroy: () => void destroyed++ }) }) as never,
    adapterJson: () => "{}",
    warm: async () => 1,
    free: () => undefined,
    setCaptionFonts: () => undefined,
    setCaptions: () => undefined,
  } as unknown as WasmCompositor;
  const asked: string[] = [];
  const read: string[] = [];
  const spawned: Array<{ terminated: boolean; requests: unknown[] }> = [];
  const rasterWorker = (): RasterWorkerLike => {
    const rec = { terminated: false, requests: [] as unknown[] };
    spawned.push(rec);
    const w: RasterWorkerLike = {
      onmessage: null,
      onerror: null,
      terminate: () => void (rec.terminated = true),
      postMessage(m) {
        if ((m as { init?: boolean }).init === true) return void queueMicrotask(() => w.onmessage?.({ data: { ready: true } }));
        const r = m as { id: number; bytes: Uint8Array; verdict?: string; scale: number };
        rec.requests.push({ text: new TextDecoder().decode(r.bytes), verdict: r.verdict === undefined ? undefined : JSON.parse(r.verdict), scale: r.scale });
        const text = new TextDecoder().decode(r.bytes);
        if (text === "hang") return; // never answers: the deadline ends it
        // The raster's own check: the file is not the verdict's bytes (`fin-wasm` `rasters.rs`).
        if (text === "other") return void queueMicrotask(() => w.onmessage?.({ data: { id: r.id, ok: false, error: { code: "LAYER_UNAVAILABLE", message: "x", details: { reason: "svgUnchecked", why: "otherBytes", retryable: true } } } }));
        const [width, height] = o.size?.(r.scale) ?? [4, 2];
        const rgba = new Uint8Array(width * height * 4).fill(r.id + 1);
        queueMicrotask(() => w.onmessage?.({ data: { id: r.id, ok: true, raster: { width, height, display: { width: 40, height: 20 }, rgba } } }));
      },
    };
    return w;
  };
  const ctx = {
    rpc: { mediaProxy: async () => ({}), jobsWatch: () => undefined, mediaSvgVerdict: async (p: { asset: string }) => (asked.push(p.asset), o.verdict === undefined ? VERDICTS[p.asset] : o.verdict(p.asset)) },
    bytes: { readAll: async (t: { asset: string }) => (read.push(t.asset), o.bytes === undefined ? new TextEncoder().encode(t.asset) : o.bytes(t.asset)) },
    projectId: "p1",
    branch: "main",
    timeline: "tl1",
    fps: "30",
    surface: { width: 64, height: 36, show: () => undefined },
    onNotice: () => undefined,
  } as unknown as ProviderContext;
  const opts: CompositorOptions = {
    glue: { Compositor: { open: async () => c }, ProxyDemux: class {}, SourceFrames: class {}, rasterImage: () => ({ width: 1, height: 1, colour: "srgb", rgba: new Uint8Array(4) }) } as unknown as CompositorGlue,
    canvas: { width: 64, height: 36 } as OffscreenCanvas,
    canvasFormat: "bgra8unorm",
    assets: Object.fromEntries(Object.keys(VERDICTS).map((a) => [a, { kind: "svg", size: { width: 40, height: 20 } }])),
    lottie: false,
    pool: { seek: async () => ({ frame: null, stale: true }) as never, close: () => undefined },
    ...(o.worker === false ? {} : { rasterWorker }),
    ...(o.rasterModule === undefined ? {} : { rasterModule: o.rasterModule }),
    rasterDeadlineMs: 30,
    ...(o.now === undefined ? {} : { now: o.now }),
  };
  return { imported, created, written, removed, destroyed: () => destroyed, asked, read, spawned, open: () => CompositorProvider.open(ctx, opts) };
}

const reasons = (d: { skipped: readonly { item: string; code: string; details: Readonly<Record<string, unknown>> }[] }) => d.skipped.map((s) => [s.item, s.code, s.details.reason, s.details.why ?? s.details.cause]);

describe("compositor provider: checked SVGs", () => {
  it("a_passing_svg_is_rasterised_in_the_worker_and_set_at_its_display_size", async () => {
    resetMeasuredIngest("planes");
    const s = setup();
    const p = await s.open();
    const d = await p.draw(req(1, plan(svg("s1", "ok"))));
    expect(reasons(d)).toEqual([]);
    // The verdict went to the worker with the bytes and the look's effective scale (fit 64/40 = 1.6 on a 64 × 36 canvas).
    expect(s.spawned).toHaveLength(1);
    expect(s.spawned[0]!.requests).toEqual([{ text: "ok", verdict: VERDICTS.ok, scale: Math.min(64 / 40, 36 / 20) }]);
    expect(s.spawned[0]!.terminated).toBe(true);
    // Premultiplied RGBA8 into an rgba8unorm texture, set under the item at the SVG's own size.
    expect(s.created).toEqual([{ size: { width: 4, height: 2 }, format: "rgba8unorm", usage: 6 }]);
    expect(s.written).toHaveLength(1);
    expect(s.written[0]![2]).toEqual({ offset: 0, bytesPerRow: 16, rowsPerImage: 2 });
    expect(s.imported.map((a) => [a[0], a[2], a[3], a[4], a[5], a[6], a[7]])).toEqual([["s1", 4, 2, 40, 20, "srgb", true]]);
    // Drawn again: the verdict and the raster are held (asked once per bytes), nothing set again.
    const again = await p.draw(req(2, plan(svg("s1", "ok"))));
    expect(reasons(again)).toEqual([]);
    expect(s.asked).toEqual(["ok"]);
    expect(s.spawned).toHaveLength(1);
    expect(s.imported).toHaveLength(1);
    expect(s.removed).not.toContain("s1");
    p.close();
    expect(s.destroyed()).toBe(1);
  });

  it("svg_layers_of_a_frame_share_one_raster_worker", async () => {
    const s = setup();
    const p = await s.open();
    const d = await p.draw(req(1, plan(svg("s1", "ok"), svg("s2", "ok2"), svg("s3", "ok", 2))));
    expect(reasons(d)).toEqual([]);
    expect(s.spawned).toHaveLength(1);
    // s3 is another step of the ladder: its own raster.
    expect(s.spawned[0]!.requests).toHaveLength(3);
    expect(s.imported.map((a) => a[0])).toEqual(["s1", "s2", "s3"]);
    // A scale in the same ladder step reuses the raster.
    await p.draw(req(2, plan(svg("s1", "ok", 1.005))));
    expect(s.spawned).toHaveLength(1);
    p.close();
  });

  it("a_failing_svg_is_svg_unchecked_and_never_rasterised", async () => {
    const s = setup();
    const p = await s.open();
    for (let i = 1; i <= 2; i++) {
      const d = await p.draw(req(i, plan(svg("s1", "bad"))));
      expect(reasons(d)).toEqual([["s1", "LAYER_UNAVAILABLE", "svgUnchecked", "noVerdict"]]);
    }
    expect(s.asked).toEqual(["bad"]);
    expect(s.spawned).toHaveLength(0);
    expect(s.imported).toHaveLength(0);
    p.close();
  });

  it("an_svg_without_a_verdict_is_asked_again_after_250ms", async () => {
    let now = 0;
    const answers: Record<string, unknown[]> = { slow: [VERDICTS.slow, VERDICTS.slow, { state: "pass", blake3: "b-slow", raster: { width: 4096, height: 2048 } }] };
    const s = setup({ now: () => now, verdict: async (a) => answers[a]!.shift() });
    const p = await s.open();
    const d = await p.draw(req(1, plan(svg("s1", "slow"))));
    expect(reasons(d)).toEqual([["s1", "LAYER_UNAVAILABLE", "svgUnchecked", "noVerdict"]]);
    now = 100;
    await p.draw(req(2, plan(svg("s1", "slow"))));
    expect(s.asked).toHaveLength(1);
    now = 300;
    await p.draw(req(3, plan(svg("s1", "slow"))));
    expect(s.asked).toHaveLength(2);
    now = 600;
    const drawn = await p.draw(req(4, plan(svg("s1", "slow"))));
    expect(s.asked).toHaveLength(3);
    expect(reasons(drawn)).toEqual([]);
    expect(s.imported.map((a) => a[0])).toEqual(["s1"]);
    p.close();
  });

  it("a_verdict_the_server_refused_is_svg_unchecked_until_its_retry", async () => {
    let now = 0;
    let n = 0;
    const s = setup({ now: () => now, verdict: async () => (n++ === 0 ? Promise.reject({ code: "SVG_UNCHECKED", message: "x", details: { reason: "failed", retryable: true, retryAfterMs: 1_000 } }) : VERDICTS.ok) });
    const p = await s.open();
    expect(reasons(await p.draw(req(1, plan(svg("s1", "ok")))))).toEqual([["s1", "LAYER_UNAVAILABLE", "svgUnchecked", "noVerdict"]]);
    now = 500;
    await p.draw(req(2, plan(svg("s1", "ok"))));
    expect(s.asked).toHaveLength(1);
    now = 1_000;
    expect(reasons(await p.draw(req(3, plan(svg("s1", "ok")))))).toEqual([]);
    expect(s.asked).toHaveLength(2);
    p.close();
  });

  it("an_svg_past_its_deadline_is_raster_worker_crashed_for_that_layer_only", async () => {
    let now = 0;
    const s = setup({ now: () => now });
    const p = await s.open();
    const d = await p.draw(req(1, plan(svg("s1", "hang"), svg("s2", "ok"))));
    expect(reasons(d)).toEqual([["s1", "LAYER_UNAVAILABLE", "rasterWorkerCrashed", "timeout"]]);
    // The hung worker was ended and the batch went on in a fresh one.
    expect(s.spawned).toHaveLength(2);
    expect(s.spawned.every((w) => w.terminated)).toBe(true);
    expect(s.imported.map((a) => a[0])).toEqual(["s2"]);
    // Not tried again on every frame: the crash is kept a while.
    now = 1_000;
    expect(reasons(await p.draw(req(2, plan(svg("s1", "hang")))))).toEqual([["s1", "LAYER_UNAVAILABLE", "rasterWorkerCrashed", "timeout"]]);
    expect(s.spawned).toHaveLength(2);
    p.close();
  });

  it("an_asset_changed_fail_is_asked_again_after_30s_and_a_pass_draws", async () => {
    // The server's `{fail, ASSET_CHANGED}` is the answer of a check that ended without a verdict
    // (the fingerprint moved under it), kept 30 s there: never this client's answer for good.
    let now = 0;
    const answers: unknown[] = [{ state: "fail", blake3: "b-ok", code: "ASSET_CHANGED" }, VERDICTS.ok];
    const s = setup({ now: () => now, verdict: async () => answers.shift() });
    const p = await s.open();
    expect(reasons(await p.draw(req(1, plan(svg("s1", "ok")))))).toEqual([["s1", "LAYER_UNAVAILABLE", "svgUnchecked", "noVerdict"]]);
    now = SVG_VERDICT_RETRY_MS - 1;
    await p.draw(req(2, plan(svg("s1", "ok"))));
    expect(s.asked).toHaveLength(1);
    now = SVG_VERDICT_RETRY_MS;
    expect(reasons(await p.draw(req(3, plan(svg("s1", "ok")))))).toEqual([]);
    expect(s.asked).toHaveLength(2);
    expect(s.imported.map((a) => a[0])).toEqual(["s1"]);
    p.close();
  });

  it("a_raster_module_that_fails_to_load_is_raster_worker_crashed_for_each_svg_layer_for_30s", async () => {
    let now = 0;
    let loads = 0;
    const s = setup({ now: () => now, rasterModule: async () => (loads++, Promise.reject(new Error("no wasm"))) });
    const p = await s.open();
    const crashed = [
      ["s1", "LAYER_UNAVAILABLE", "rasterWorkerCrashed", "load"],
      ["s2", "LAYER_UNAVAILABLE", "rasterWorkerCrashed", "load"],
    ];
    // Each SVG layer's own skip; the frame itself draws (no rejection).
    expect(reasons(await p.draw(req(1, plan(svg("s1", "ok"), svg("s2", "ok2")))))).toEqual(crashed);
    expect(loads).toBe(1);
    now = SVG_CRASH_RETRY_MS - 1;
    expect(reasons(await p.draw(req(2, plan(svg("s1", "ok"), svg("s2", "ok2")))))).toEqual(crashed);
    expect(loads).toBe(1);
    now = SVG_CRASH_RETRY_MS;
    await p.draw(req(3, plan(svg("s1", "ok"), svg("s2", "ok2"))));
    expect(loads).toBe(2);
    expect(s.spawned).toHaveLength(0);
    p.close();
  });

  it("no_raster_worker_is_raster_worker_crashed_load_for_each_svg_layer", async () => {
    const s = setup({ worker: false });
    const p = await s.open();
    expect(reasons(await p.draw(req(1, plan(svg("s1", "ok"), svg("s2", "ok2")))))).toEqual([
      ["s1", "LAYER_UNAVAILABLE", "rasterWorkerCrashed", "load"],
      ["s2", "LAYER_UNAVAILABLE", "rasterWorkerCrashed", "load"],
    ]);
    expect(s.imported).toHaveLength(0);
    p.close();
  });

  it("other_bytes_is_the_looks_skip_and_drops_the_verdict_and_bytes_until_the_next_frame", async () => {
    const s = setup();
    const p = await s.open();
    const d = await p.draw(req(1, plan(svg("s1", "other"))));
    // As `fin look` sends it (`svgs.rs` `unchecked`): the asset, and not retryable.
    expect(d.skipped.map((x) => [x.item, x.code, x.details])).toEqual([["s1", "LAYER_UNAVAILABLE", { reason: "svgUnchecked", asset: "other", why: "otherBytes", retryable: false }]]);
    expect(s.asked).toEqual(["other"]);
    expect(s.read).toEqual(["other"]);
    // The next frame asks the verdict and reads the bytes again.
    await p.draw(req(2, plan(svg("s1", "other"))));
    expect(s.asked).toEqual(["other", "other"]);
    expect(s.read).toEqual(["other", "other"]);
    p.close();
  });

  it("a_crash_is_tried_again_after_30s", async () => {
    let now = 0;
    const s = setup({ now: () => now });
    const p = await s.open();
    await p.draw(req(1, plan(svg("s1", "hang"))));
    expect(s.spawned).toHaveLength(1);
    now = SVG_CRASH_RETRY_MS - 1;
    await p.draw(req(2, plan(svg("s1", "hang"))));
    expect(s.spawned).toHaveLength(1);
    now = SVG_CRASH_RETRY_MS;
    expect(reasons(await p.draw(req(3, plan(svg("s1", "hang")))))).toEqual([["s1", "LAYER_UNAVAILABLE", "rasterWorkerCrashed", "timeout"]]);
    expect(s.spawned).toHaveLength(2);
    p.close();
  });

  it("a_bytes_read_failure_is_the_layers_skip_and_read_again_after_its_retry", async () => {
    let now = 0;
    let fail = true;
    const s = setup({ now: () => now, bytes: async (a) => (fail ? Promise.reject(new Error("gone")) : new TextEncoder().encode(a)) });
    const p = await s.open();
    expect(reasons(await p.draw(req(1, plan(svg("s1", "ok")))))).toEqual([["s1", "ORIGINALS_MISSING", "io", undefined]]);
    fail = false;
    now = SVG_VERDICT_RETRY_MS - 1;
    expect(reasons(await p.draw(req(2, plan(svg("s1", "ok")))))).toEqual([["s1", "ORIGINALS_MISSING", "io", undefined]]);
    expect(s.read).toHaveLength(1);
    now = SVG_VERDICT_RETRY_MS;
    expect(reasons(await p.draw(req(3, plan(svg("s1", "ok")))))).toEqual([]);
    expect(s.read).toHaveLength(2);
    expect(s.imported.map((a) => a[0])).toEqual(["s1"]);
    p.close();
  });

  it("a_replaced_or_fixed_svg_draws_its_new_bytes_without_a_remount", async () => {
    let now = 0;
    const files: Record<string, string> = { ok: "ok-v1", bad: "bad-v1" };
    const verdicts: Record<string, unknown> = { ok: { state: "pass", blake3: "b-ok-v1", raster: { width: 4096, height: 2048 } }, bad: { state: "fail", blake3: "b-bad-v1", code: "SVG_UNSAFE" } };
    const s = setup({ now: () => now, verdict: async (a) => verdicts[a], bytes: async (a) => new TextEncoder().encode(files[a]) });
    const p = await s.open();
    const frame = () => plan(svg("s1", "ok"), svg("s2", "bad"));
    expect(reasons(await p.draw(req(1, frame())))).toEqual([["s2", "LAYER_UNAVAILABLE", "svgUnchecked", "noVerdict"]]);
    // `asset.update` replaces ok's file; bad's file is fixed. The provider's asset table never sees either.
    files.ok = "ok-v2";
    files.bad = "bad-v2";
    verdicts.ok = { state: "pass", blake3: "b-ok-v2", raster: { width: 4096, height: 2048 } };
    verdicts.bad = { state: "pass", blake3: "b-bad-v2", raster: { width: 4096, height: 2048 } };
    now = SVG_VERDICT_RETRY_MS - 1;
    expect(reasons(await p.draw(req(2, frame())))).toEqual([["s2", "LAYER_UNAVAILABLE", "svgUnchecked", "noVerdict"]]);
    now = SVG_VERDICT_RETRY_MS;
    expect(reasons(await p.draw(req(3, frame())))).toEqual([]);
    const rastered = s.spawned.flatMap((w) => w.requests as Array<{ text: string; verdict: { blake3: string } }>).map((q) => [q.text, q.verdict.blake3]);
    expect(rastered).toEqual([["ok-v1", "b-ok-v1"], ["ok-v2", "b-ok-v2"], ["bad-v2", "b-bad-v2"]]);
    expect(s.imported.map((a) => a[0])).toEqual(["s1", "s1", "s2"]);
    p.close();
  });

  it("a_layer_that_leaves_the_frame_loses_its_picture_and_its_texture_is_freed_on_close", async () => {
    const s = setup();
    const p = await s.open();
    await p.draw(req(1, plan(svg("s1", "ok"), svg("s2", "ok2"))));
    expect(s.created).toHaveLength(2);
    // s2 left: its picture is removed; its texture stays in the raster budget, so it comes back with no raster and no upload.
    await p.draw(req(2, plan(svg("s1", "ok"))));
    expect(s.removed).toContain("s2");
    expect(s.removed).not.toContain("s1");
    await p.draw(req(3, plan(svg("s1", "ok"), svg("s2", "ok2"))));
    expect(s.spawned).toHaveLength(1);
    expect(s.created).toHaveLength(2);
    expect(s.imported.map((a) => a[0])).toEqual(["s1", "s2", "s2"]);
    p.close();
    expect(s.destroyed()).toBe(2);
  });

  it("two_instances_of_one_svg_item_at_two_steps_draw_its_larger_raster", async () => {
    // An image's picture is keyed by its item (`pictureKey`, as `fin-wasm` reads it), so the item
    // nested twice holds one picture: the larger raster, which the smaller instance draws downscaled.
    const s = setup({ size: (scale) => [Math.ceil(4 * scale), Math.ceil(2 * scale)] });
    const p = await s.open();
    const nest = (item: string, child: unknown) => ({ ...base, item, kind: "nested", track: "t0", children: [child] });
    // The smaller instance first: the first raster asked is not the one drawn.
    const d = await p.draw(req(1, plan(nest("n1", svg("s1", "ok", 1)), nest("n2", svg("s1", "ok", 2)))));
    expect(reasons(d).filter(([item]) => item === "s1")).toEqual([]);
    expect(s.spawned[0]!.requests).toHaveLength(2);
    const big = Math.ceil(4 * 2 * Math.min(64 / 40, 36 / 20));
    expect(s.imported.filter((a) => a[0] === "s1").map((a) => a[2])).toEqual([big]);
    p.close();
  });

  it("an_svg_assets_intrinsic_size_is_its_raster_scales", () => {
    const project = { assets: { s1: { kind: "svg", fingerprint: "fp2:s1", image: { width: 40, height: 20 } }, i1: { kind: "image", fingerprint: "fp2:i1", image: { width: 8, height: 8 } } } };
    expect(pictureContext(project as never).assets).toEqual({ s1: { kind: "svg", size: { width: 40, height: 20 } }, i1: { kind: "image" } });
  });
});
