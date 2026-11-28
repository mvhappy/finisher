// #860 review B1, B2, O2 (re-check B1): `SvgLayers`' verdicts and its raster budget. Rasters are held by the
// checked bytes' BLAKE3 and the clamped raster size, in one least-recently-used budget of bytes
// with the SVGs' own bytes; a texture holds a raster's pixels once it is set (the CPU copy goes).
import { describe, expect, it } from "vitest";
import type { SvgLayerJob, SvgLayerResult, SvgVerdict } from "../src/raster-host.ts";
import { SVG_RASTER_BUDGET_BYTES, SVG_VERDICT_RETRY_MS, SvgLayers, type SvgTextureHost, svgRasterSize } from "../src/svg-layers.ts";

const pass = (blake3: string, w = 4096, h = 2048): SvgVerdict => ({ state: "pass", blake3, raster: { width: w, height: h } });

function fixture(o: { budgetBytes?: number; verdicts?: Record<string, SvgVerdict>; bytes?: (asset: string) => Uint8Array; now?: () => number } = {}) {
  const asked: string[] = [];
  const read: string[] = [];
  const jobs: SvgLayerJob[] = [];
  const layers = new SvgLayers({
    verdict: async (a) => (asked.push(a), o.verdicts?.[a] ?? pass(`b-${a}`)),
    bytes: async (a) => (read.push(a), o.bytes?.(a) ?? new Uint8Array(100)),
    // A raster at the layer's ladder size (as `fin-wasm` draws it), intrinsic 40 × 20.
    raster: async (js): Promise<SvgLayerResult[]> =>
      js.map((j) => {
        jobs.push(j);
        const size = svgRasterSize({ width: 40, height: 20 }, j.scale, j.verdict!.raster!)!;
        return { layer: j.layer, ok: true, raster: { width: size.width, height: size.height, display: { width: 40, height: 20 }, rgba: new Uint8Array(size.width * size.height * 4) } };
      }),
    ...(o.budgetBytes === undefined ? {} : { budgetBytes: o.budgetBytes }),
    ...(o.now === undefined ? {} : { now: o.now }),
  });
  const destroyed: unknown[] = [];
  const host: SvgTextureHost = {
    device: () => ({ queue: { writeTexture: () => undefined }, createTexture: () => { const t = { destroy: () => void destroyed.push(t) }; return t; } }),
    importTexture: () => undefined,
  };
  const ask = (asset: string, scale: number) => ({ item: asset, asset, scale, intrinsic: { width: 40, height: 20 } });
  return { layers, asked, read, jobs, destroyed, host, ask };
}

describe("svg layers", () => {
  it("svg_raster_size_is_the_ladder_size_clamped_to_the_checked_raster", () => {
    // `fin-media` `ladder_size`: ⌈40 × 1.1⁵⌉ × ⌈20 × 1.1⁵⌉ at 1.6 (step 5), at most 4096 and the check's raster.
    expect(svgRasterSize({ width: 40, height: 20 }, 1.6, { width: 4096, height: 2048 })).toEqual({ width: 65, height: 33 });
    expect(svgRasterSize({ width: 40, height: 20 }, 1, { width: 4096, height: 2048 })).toEqual({ width: 40, height: 20 });
    expect(svgRasterSize({ width: 4000, height: 20 }, 2, { width: 4096, height: 21 })).toEqual({ width: 4096, height: 21 });
    expect(svgRasterSize({ width: 40, height: 20 }, 0, { width: 4096, height: 2048 })).toBeUndefined();
  });

  it("steps_clamped_to_one_size_share_one_raster", async () => {
    // A check that drew 50 × 25: every scale past 1.25 is clamped to it.
    const f = fixture({ verdicts: { a: pass("b-a", 50, 25) } });
    const got = await f.layers.rasters([f.ask("a", 2), f.ask("a", 3)]);
    expect(f.jobs).toHaveLength(1);
    expect(got[0]).toBe(got[1]);
    await f.layers.rasters([f.ask("a", 5)]);
    expect(f.jobs).toHaveLength(1);
  });

  it("the_budget_is_kept_and_evicts_the_least_recently_used_raster", async () => {
    // Each raster at scale 1 is 40 × 20 × 4 = 3200 bytes, each SVG's bytes 100: room for three of each.
    const f = fixture({ budgetBytes: 3 * 3300 });
    expect(SVG_RASTER_BUDGET_BYTES).toBe(128 * 1024 * 1024);
    const pic = async (asset: string) => {
      const [p] = await f.layers.rasters([f.ask(asset, 1)]);
      f.layers.picture(f.host, asset, p as never, undefined);
    };
    for (const a of ["a", "b", "c"]) await pic(a);
    expect(f.layers.heldBytes()).toBeLessThanOrEqual(3 * 3300);
    await pic("a"); // `a` used again: `b` is now the least recently used
    expect(f.jobs).toHaveLength(3);
    await pic("d");
    expect(f.layers.heldBytes()).toBeLessThanOrEqual(3 * 3300);
    expect(f.destroyed).toHaveLength(1); // b's texture
    await pic("a");
    await pic("c");
    expect(f.jobs).toHaveLength(4);
    await pic("b"); // pushed out: rasterised again
    expect(f.jobs).toHaveLength(5);
    expect(f.jobs.at(-1)!.layer).toBe("b");
  });

  it("a_frame_that_needs_more_than_the_budget_keeps_its_own_rasters_for_that_frame", async () => {
    // Two 3200-byte rasters against a 3300-byte budget: the frame keeps both past the trim.
    const f = fixture({ budgetBytes: 3300 });
    const got = await f.layers.rasters([f.ask("a", 1), f.ask("b", 1)]);
    expect(got.every((r) => r !== undefined && "raster" in r)).toBe(true);
    expect(f.layers.heldBytes()).toBeGreaterThanOrEqual(2 * 3200);
    // The same frame again draws from what it kept: no new raster.
    await f.layers.rasters([f.ask("a", 1), f.ask("b", 1)]);
    expect(f.jobs).toHaveLength(2);
  });

  it("a_rasters_cpu_copy_is_dropped_once_its_texture_holds_it", async () => {
    const f = fixture();
    const [p] = await f.layers.rasters([f.ask("a", 1)]);
    expect((p as { raster: { rgba: Uint8Array } }).raster.rgba.length).toBe(3200);
    const held = f.layers.picture(f.host, "a", p as never, undefined);
    const [again] = await f.layers.rasters([f.ask("a", 1)]);
    expect((again as { raster: { rgba: Uint8Array } }).raster.rgba.length).toBe(0);
    // Set again under the same key: the texture held, nothing written.
    expect(f.layers.picture(f.host, "a", again as never, held)).toBe(held);
    // Another picture key shares the texture.
    expect(f.layers.picture(f.host, "a2", again as never, undefined)).toBe(held);
    // A lost device drops the textures, and the rasters whose copy went: rasterised again.
    f.layers.lostDevice();
    expect(f.destroyed).toHaveLength(1);
    await f.layers.rasters([f.ask("a", 1)]);
    expect(f.jobs).toHaveLength(2);
  });

  it("an_svgs_bytes_are_in_the_budget_too", async () => {
    // Room for one raster and its bytes: the bytes of `a` go once `b` comes.
    const f = fixture({ budgetBytes: 3300 });
    const [p] = await f.layers.rasters([f.ask("a", 1)]);
    f.layers.picture(f.host, "a", p as never, undefined);
    await f.layers.rasters([f.ask("b", 1)]);
    await f.layers.rasters([f.ask("a", 2)]);
    expect(f.read).toEqual(["a", "b", "a"]);
  });

  it("a_kept_pass_or_fail_is_asked_again_after_its_retry_and_the_same_bytes_keep_their_raster", async () => {
    let now = 0;
    const f = fixture({ verdicts: { a: pass("b-a"), u: { state: "fail", blake3: "b-u", code: "SVG_UNSAFE" } }, now: () => now });
    await f.layers.rasters([f.ask("a", 1), f.ask("u", 1)]);
    now = SVG_VERDICT_RETRY_MS - 1;
    await f.layers.rasters([f.ask("a", 1), f.ask("u", 1)]);
    expect(f.asked).toEqual(["a", "u"]);
    now = SVG_VERDICT_RETRY_MS;
    await f.layers.rasters([f.ask("a", 1), f.ask("u", 1)]);
    expect(f.asked).toEqual(["a", "u", "a", "u"]);
    // The same bytes (the same BLAKE3): the raster held still draws, nothing read again.
    expect(f.read).toEqual(["a"]);
    expect(f.jobs).toHaveLength(1);
  });

  it("a_replaced_svg_draws_its_new_bytes_without_a_remount", async () => {
    // `asset.update` points `a` at another file: its next verdict names other bytes.
    let now = 0;
    let file = "v1";
    const verdicts: Record<string, SvgVerdict> = { a: pass("b-v1") };
    const f = fixture({ verdicts, bytes: () => new TextEncoder().encode(file), now: () => now });
    await f.layers.rasters([f.ask("a", 1)]);
    file = "v2";
    verdicts.a = pass("b-v2");
    now = SVG_VERDICT_RETRY_MS;
    const [p] = await f.layers.rasters([f.ask("a", 1)]);
    expect(p).toMatchObject({ key: expect.stringMatching(/^b-v2\|/) });
    // The old file's bytes went with its verdict: the new ones are read and rasterised.
    expect(f.read).toEqual(["a", "a"]);
    expect(f.jobs.map((j) => [new TextDecoder().decode(j.bytes), j.verdict!.blake3])).toEqual([["v1", "b-v1"], ["v2", "b-v2"]]);
  });

  it("a_fixed_svg_draws_without_a_remount", async () => {
    let now = 0;
    const verdicts: Record<string, SvgVerdict> = { a: { state: "fail", blake3: "b-bad", code: "SVG_UNSAFE" } };
    const f = fixture({ verdicts, now: () => now });
    expect(await f.layers.rasters([f.ask("a", 1)])).toEqual([undefined]);
    expect(f.layers.state("a")).toBe("fail");
    verdicts.a = pass("b-fixed");
    now = SVG_VERDICT_RETRY_MS;
    const [p] = await f.layers.rasters([f.ask("a", 1)]);
    expect(f.layers.state("a")).toBe("pass");
    expect(p).toMatchObject({ key: expect.stringMatching(/^b-fixed\|/) });
  });
});
