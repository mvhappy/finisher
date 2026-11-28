/**
 * Checked SVGs in the compositor provider (6F Decision 16, #860). An SVG layer draws only behind a
 * passing `media.svgVerdict` of its asset's bytes, rasterised in a throwaway raster worker
 * (`raster-host.ts` `rasterSvgLayers`: one worker per batch, a 5 s deadline per layer):
 *
 * - **Verdicts** are asked per asset and kept by their answer: a `pass` or a `fail` is the
 *   answer for those bytes (their BLAKE3) and is not asked again; a running check (`checking`) is
 *   asked about again at most every [`SVG_CHECKING_REASK_MS`]; a refusal (`SVG_UNCHECKED`, a check
 *   that ended without a verdict, or no answer at all) after its `retryAfterMs`, else
 *   [`SVG_VERDICT_RETRY_MS`]. [`SvgLayers.state`] is what `skipsFor` reads: anything but a pass is
 *   the look's `LAYER_UNAVAILABLE {reason: svgUnchecked, why: noVerdict}`.
 * - **Rasters** are held by (BLAKE3, the ladder step of the layer's effective scale: `fin-media`
 *   `ladder_size`'s `⌈log(scale) / log(1.1)⌉`), so every scale the look would draw at one size is
 *   one raster. The passing layers of a frame not held yet go to the worker in one batch. A
 *   refusal (`SVG_UNSAFE`, `SVG_INVALID` from the pre-pass run again) is kept; a crash or a
 *   deadline (`LAYER_UNAVAILABLE {reason: rasterWorkerCrashed}`) is the layer's answer for
 *   [`SVG_CRASH_RETRY_MS`], so a hung SVG does not hold up every frame; bytes that are not the
 *   verdict's (`svgUnchecked {why: otherBytes}`: the file changed) drop the verdict and the bytes,
 *   asked again on the next frame.
 * - **Pictures**: the raster (premultiplied RGBA8, sRGB-encoded) is written into an `rgba8unorm`
 *   texture on the compositor's device and set with `importTexture` at the SVG's intrinsic
 *   (display) size, premultiplied ([`SvgTextures`]): `setPicture` takes no display size.
 */
import type { LayerError, SvgLayerJob, SvgLayerResult, SvgRaster, SvgVerdict } from "./raster-host.ts";

/** How often an SVG whose check is still running (`checking`) is asked about again. */
export const SVG_CHECKING_REASK_MS = 250;
/** How long a verdict the server refused without a `retryAfterMs` is not asked again. */
export const SVG_VERDICT_RETRY_MS = 5_000;
/** How long a raster worker's crash or deadline is a layer's answer before it is tried again. */
export const SVG_CRASH_RETRY_MS = 30_000;
/** `GPUTextureUsage.COPY_DST | GPUTextureUsage.TEXTURE_BINDING`. */
const TEXTURE_USAGE = 0x02 | 0x04;

/** One SVG layer of a frame: its item, asset and effective scale. */
export interface SvgLayerAsk {
  readonly item: string;
  readonly asset: string;
  readonly scale: number;
}

export interface SvgLayersOptions {
  /** `media.svgVerdict` of `asset` (its current bytes). */
  verdict(asset: string): Promise<SvgVerdict>;
  /** The asset's bytes (its capability URL). */
  bytes(asset: string): Promise<Uint8Array>;
  /** One batch in throwaway workers (`rasterSvgLayers`). */
  raster(jobs: readonly SvgLayerJob[]): Promise<SvgLayerResult[]>;
  /** The clock (ms; default `Date.now`). */
  now?(): number;
}

type Held = { readonly raster: SvgRaster } | { readonly error: LayerError; readonly until?: number };

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;

/** The ladder step of `scale` (`fin-media` `ladder_size`); one key for no step. */
const step = (scale: number): string => (Number.isFinite(scale) && scale > 0 ? String(Math.ceil(Math.log(scale) / Math.log(1.1))) : "none");

export class SvgLayers {
  readonly #o: SvgLayersOptions;
  /** Each asset's last verdict (none after a refusal), and when it may be asked again. */
  readonly #verdicts = new Map<string, { v?: SvgVerdict; until: number }>();
  readonly #bytes = new Map<string, Uint8Array>();
  /** Rasters and refusals by `blake3|step`. */
  readonly #rasters = new Map<string, Held>();

  constructor(o: SvgLayersOptions) {
    this.#o = o;
  }

  /** The state of `asset`'s held verdict (`skipsFor`'s `svgVerdict`). */
  state(asset: string): SvgVerdict["state"] | undefined {
    return this.#verdicts.get(asset)?.v?.state;
  }

  /** Each layer's raster, or the refusal it got; undefined for one with no passing verdict. In `layers`' order. */
  async rasters(layers: readonly SvgLayerAsk[]): Promise<Array<SvgRaster | LayerError | undefined>> {
    const now = this.#now();
    await Promise.all([...new Set(layers.map((l) => l.asset))].map((a) => this.#verdict(a, now)));
    const keyOf = (l: SvgLayerAsk): string | undefined => {
      const v = this.#verdicts.get(l.asset)?.v;
      return v?.state === "pass" ? `${v.blake3}|${step(l.scale)}` : undefined;
    };
    const jobs: Array<{ key: string; asset: string; job: SvgLayerJob }> = [];
    for (const l of layers) {
      const key = keyOf(l);
      if (key === undefined || jobs.some((j) => j.key === key)) continue;
      const held = this.#rasters.get(key);
      if (held !== undefined && !("until" in held && held.until !== undefined && held.until <= now)) continue;
      let bytes = this.#bytes.get(l.asset);
      if (bytes === undefined) {
        try {
          bytes = await this.#o.bytes(l.asset);
          this.#bytes.set(l.asset, bytes);
        } catch (e) {
          const f = isObj(e) && typeof e.code === "string" ? (e as unknown as LayerError) : undefined;
          this.#rasters.set(key, { error: { code: f?.code ?? "ORIGINALS_MISSING", message: f?.message ?? `the SVG ${l.asset} could not be read`, details: { ...(f?.details ?? { asset: l.asset, reason: "io" }) } }, until: now + SVG_VERDICT_RETRY_MS });
          continue;
        }
      }
      jobs.push({ key, asset: l.asset, job: { layer: l.item, bytes, verdict: this.#verdicts.get(l.asset)!.v!, scale: l.scale } });
    }
    if (jobs.length > 0) {
      const got = await this.#o.raster(jobs.map((j) => j.job));
      for (const [i, r] of got.entries()) this.#keep(jobs[i]!.key, jobs[i]!.asset, r, now);
    }
    return layers.map((l) => {
      const key = keyOf(l);
      const held = key === undefined ? undefined : this.#rasters.get(key);
      return held === undefined ? undefined : "raster" in held ? held.raster : held.error;
    });
  }

  #keep(key: string, asset: string, r: SvgLayerResult, now: number): void {
    if (r.ok) return void this.#rasters.set(key, { raster: r.raster });
    const d = r.error.details;
    if (d.reason === "rasterWorkerCrashed") return void this.#rasters.set(key, { error: r.error, until: now + SVG_CRASH_RETRY_MS });
    if (d.reason === "svgUnchecked" && d.why === "otherBytes") {
      // The file is not the verdict's bytes any more: both asked again on the next frame.
      this.#verdicts.delete(asset);
      this.#bytes.delete(asset);
      return void this.#rasters.set(key, { error: r.error, until: now });
    }
    this.#rasters.set(key, { error: r.error });
  }

  async #verdict(asset: string, now: number): Promise<void> {
    const had = this.#verdicts.get(asset);
    if (had !== undefined && (had.v?.state === "pass" || had.v?.state === "fail" || now < had.until)) return;
    try {
      this.#verdicts.set(asset, { v: await this.#o.verdict(asset), until: now + SVG_CHECKING_REASK_MS });
    } catch (e) {
      const after = isObj(e) && isObj(e.details) && typeof e.details.retryAfterMs === "number" ? e.details.retryAfterMs : SVG_VERDICT_RETRY_MS;
      this.#verdicts.set(asset, { until: now + after });
    }
  }

  #now(): number {
    return (this.#o.now ?? Date.now)();
  }
}

/** What [`SvgTextures`] uses of the compositor. */
export interface SvgTextureHost {
  device(): { readonly queue: { writeTexture(d: { texture: unknown }, data: Uint8Array, layout: unknown, size: unknown): void }; createTexture(d: unknown): { destroy(): void } };
  importTexture(key: string, texture: unknown, width: number, height: number, displayWidth: number, displayHeight: number, colour: string, premultiplied: boolean): void;
}

/** The SVG pictures' textures by picture key. */
export class SvgTextures {
  readonly #by = new Map<string, { raster: SvgRaster; texture: { destroy(): void } }>();

  /** `raster` set under `key` on `c` (written once into a texture of its size, premultiplied, at its display size). */
  set(c: SvgTextureHost, key: string, raster: SvgRaster): void {
    const had = this.#by.get(key);
    if (had?.raster === raster) return;
    const size = { width: raster.width, height: raster.height };
    const device = c.device();
    const texture = device.createTexture({ size, format: "rgba8unorm", usage: TEXTURE_USAGE });
    try {
      device.queue.writeTexture({ texture }, raster.rgba, { offset: 0, bytesPerRow: raster.width * 4, rowsPerImage: raster.height }, size);
      c.importTexture(key, texture, raster.width, raster.height, raster.display.width, raster.display.height, "srgb", true);
    } catch (e) {
      texture.destroy();
      throw e;
    }
    had?.texture.destroy();
    this.#by.set(key, { raster, texture });
  }

  /** Frees the textures of every key not in `keep` (pictures the compositor no longer holds). */
  keep(keep: { has(key: string): boolean }): void {
    for (const [k, t] of this.#by) {
      if (keep.has(k)) continue;
      t.texture.destroy();
      this.#by.delete(k);
    }
  }

  /** Frees them all (a closed provider, a lost device). */
  clear(): void {
    this.keep(new Set());
  }
}
