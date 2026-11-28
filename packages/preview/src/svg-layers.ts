/**
 * Checked SVGs in the compositor provider (6F Decision 16, #860). An SVG layer draws only behind a
 * passing `media.svgVerdict` of its asset's bytes, rasterised in a throwaway raster worker
 * (`raster-host.ts` `rasterSvgLayers`: one worker per batch, a 5 s deadline per layer):
 *
 * - **Verdicts** are asked per asset. A `pass`, and a `fail` with the check's own code
 *   (`SVG_UNSAFE`, `SVG_INVALID`), are kept until the asset's fingerprint changes (the provider's
 *   asset table, the project's at open). A `fail` with `ASSET_CHANGED` (the server's answer for
 *   a check that ended as the file moved under it, kept 30 s there) and a refusal (`SVG_UNCHECKED`,
 *   or no answer at all) are asked again after the refusal's `retryAfterMs`, else
 *   [`SVG_VERDICT_RETRY_MS`]; a running check (`checking`) at most every
 *   [`SVG_CHECKING_REASK_MS`]. [`SvgLayers.state`] is what `skipsFor` reads: anything but a pass
 *   is the look's `LAYER_UNAVAILABLE {reason: svgUnchecked, why: noVerdict}`.
 * - **Rasters** are held by (BLAKE3, the raster's size: [`svgRasterSize`], `fin-wasm`'s ladder
 *   size of the layer's effective scale clamped to the checked raster), so every scale drawn at
 *   one size is one raster. The passing layers of a frame not held yet go to the worker in one
 *   batch. A refusal (`SVG_UNSAFE`, `SVG_INVALID` from the pre-pass run again) is kept; a crash
 *   or a deadline, or a worker or module that could not be had (`LAYER_UNAVAILABLE {reason:
 *   rasterWorkerCrashed}`, `cause: load` for the last), is the layer's answer for
 *   [`SVG_CRASH_RETRY_MS`], so a hung SVG does not hold up every frame; bytes that are not the
 *   verdict's (`svgUnchecked {why: otherBytes}`: the file changed) drop the verdict and the bytes,
 *   asked again on the next frame, and the skip is the look's (`asset`, `retryable: false`).
 * - **Budget**: rasters and the SVGs' own bytes share one least-recently-used budget of
 *   [`SVG_RASTER_BUDGET_BYTES`] (a raster counts its RGBA8 size, on the CPU until its texture
 *   holds it, then on the GPU). A frame's own entries are never pushed out by that frame.
 * - **Pictures**: a raster (premultiplied RGBA8, sRGB-encoded) is written once into an
 *   `rgba8unorm` texture on the compositor's device, its CPU copy then dropped, and set with
 *   `importTexture` at the SVG's intrinsic (display) size, premultiplied, under every picture key
 *   that draws it ([`SvgLayers.picture`]): `setPicture` takes no display size. A texture lives as
 *   long as its raster is in the budget; a lost device drops them all.
 */
import type { LayerError, SvgLayerJob, SvgLayerResult, SvgRaster, SvgVerdict } from "./raster-host.ts";

/** How often an SVG whose check is still running (`checking`) is asked about again. */
export const SVG_CHECKING_REASK_MS = 250;
/** How long a verdict refused without a `retryAfterMs`, or a `fail` with `ASSET_CHANGED`, is not asked again (the server's own window, `svg-verdict.ts`). */
export const SVG_VERDICT_RETRY_MS = 30_000;
/** How long a raster worker's crash or deadline is a layer's answer before it is tried again. */
export const SVG_CRASH_RETRY_MS = 30_000;
/** The bytes the held rasters and SVG files may take (least recently used out first). */
export const SVG_RASTER_BUDGET_BYTES = 128 * 1024 * 1024;
/** The largest SVG raster side (`fin-graphics` `svg::MAX_RASTER_SIDE`). */
const SVG_MAX_RASTER_SIDE = 4096;
/** What a held refusal counts against the budget. */
const ERROR_BYTES = 256;
/** `GPUTextureUsage.COPY_DST | GPUTextureUsage.TEXTURE_BINDING`. */
const TEXTURE_USAGE = 0x02 | 0x04;
const EMPTY = new Uint8Array(0);

type Size = { readonly width: number; readonly height: number };

/** One SVG layer of a frame: its item, asset, effective scale and the SVG's intrinsic size. */
export interface SvgLayerAsk {
  readonly item: string;
  readonly asset: string;
  readonly scale: number;
  readonly intrinsic?: Size | undefined;
}

export interface SvgLayersOptions {
  /** `media.svgVerdict` of `asset` (its current bytes). */
  verdict(asset: string): Promise<SvgVerdict>;
  /** The asset's bytes (its capability URL). */
  bytes(asset: string): Promise<Uint8Array>;
  /** One batch in throwaway workers (`rasterSvgLayers`). */
  raster(jobs: readonly SvgLayerJob[]): Promise<SvgLayerResult[]>;
  /** The asset's fingerprint as the provider knows it: a kept verdict holds while it does. */
  fingerprint?(asset: string): string | undefined;
  /** The budget (default [`SVG_RASTER_BUDGET_BYTES`]). */
  budgetBytes?: number;
  /** The clock (ms; default `Date.now`). */
  now?(): number;
}

/** What [`SvgLayers.picture`] uses of the compositor. */
export interface SvgTextureHost {
  device(): { readonly queue: { writeTexture(d: { texture: unknown }, data: Uint8Array, layout: unknown, size: unknown): void }; createTexture(d: unknown): { destroy(): void } };
  importTexture(key: string, texture: unknown, width: number, height: number, displayWidth: number, displayHeight: number, colour: string, premultiplied: boolean): void;
}

type Texture = { destroy(): void };
/** A held raster: its pixels until a texture holds them. */
export interface SvgPicture {
  readonly key: string;
  raster: SvgRaster;
  texture?: Texture;
}
type Held = { readonly src: Uint8Array } | SvgPicture | { readonly error: LayerError; readonly until?: number };

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;

/**
 * The raster size of an SVG of `intrinsic` size at `scale` (`fin-wasm` `rasters::svg`): the ladder
 * size (`fin-media` `ladder_size`, steps of 1.1×, at most 4096 a side) clamped to the raster the
 * check drew; undefined for a scale with no step. Computed with the platform's `Math`, not
 * `libm`: at an exact step boundary it may be a step off the worker's, which only costs a raster.
 */
export function svgRasterSize(intrinsic: Size, scale: number, checked: Size): Size | undefined {
  if (!Number.isFinite(scale) || scale <= 0) return undefined;
  const factor = 1.1 ** Math.ceil(Math.log(scale) / Math.log(1.1));
  const axis = (v: number, most: number) => Math.min(Math.min(Math.max(Math.ceil(v * factor), 1), SVG_MAX_RASTER_SIDE), most);
  return { width: axis(intrinsic.width, checked.width), height: axis(intrinsic.height, checked.height) };
}

/** A map in least-recently-used order with a byte budget. */
class Budget {
  readonly #m = new Map<string, { v: Held; bytes: number }>();
  #total = 0;
  readonly #limit: number;
  constructor(limit: number) {
    this.#limit = limit;
  }

  get(k: string): Held | undefined {
    const e = this.#m.get(k);
    if (e === undefined) return undefined;
    this.#m.delete(k);
    this.#m.set(k, e);
    return e.v;
  }
  set(k: string, v: Held, bytes: number): void {
    this.delete(k);
    this.#m.set(k, { v, bytes });
    this.#total += bytes;
  }
  delete(k: string): void {
    const e = this.#m.get(k);
    if (e === undefined) return;
    this.#m.delete(k);
    this.#total -= e.bytes;
    if ("texture" in e.v) e.v.texture?.destroy();
  }
  /** Least recently used out first, until within the limit; `keep` stays. */
  trim(keep: ReadonlySet<string>): void {
    for (const k of [...this.#m.keys()]) {
      if (this.#total <= this.#limit) return;
      if (!keep.has(k)) this.delete(k);
    }
  }
  entries(): Array<[string, Held]> {
    return [...this.#m].map(([k, e]) => [k, e.v]);
  }
  get total(): number {
    return this.#total;
  }
}

export class SvgLayers {
  readonly #o: SvgLayersOptions;
  /** Each asset's last verdict (none after a refusal), the fingerprint it was asked at, and when it may be asked again. */
  readonly #verdicts = new Map<string, { v?: SvgVerdict; fp?: string | undefined; until: number }>();
  /** Rasters and refusals by `blake3|size`, the SVGs' bytes by `src|asset`. */
  readonly #held: Budget;

  constructor(o: SvgLayersOptions) {
    this.#o = o;
    this.#held = new Budget(o.budgetBytes ?? SVG_RASTER_BUDGET_BYTES);
  }

  /** The state of `asset`'s held verdict (`skipsFor`'s `svgVerdict`). */
  state(asset: string): SvgVerdict["state"] | undefined {
    return this.#verdicts.get(asset)?.v?.state;
  }

  /** The bytes held against the budget (tests). */
  heldBytes(): number {
    return this.#held.total;
  }

  /** Each layer's raster, or the refusal it got; undefined for one with no passing verdict. In `layers`' order. */
  async rasters(layers: readonly SvgLayerAsk[]): Promise<Array<SvgPicture | LayerError | undefined>> {
    const now = this.#now();
    await Promise.all([...new Set(layers.map((l) => l.asset))].map((a) => this.#verdict(a, now)));
    const keyOf = (l: SvgLayerAsk): string | undefined => {
      const v = this.#verdicts.get(l.asset)?.v;
      if (v?.state !== "pass") return undefined;
      const size = l.intrinsic === undefined || v.raster === undefined ? undefined : svgRasterSize(l.intrinsic, l.scale, v.raster);
      // No intrinsic size: the ladder step alone.
      const step = Number.isFinite(l.scale) && l.scale > 0 ? String(Math.ceil(Math.log(l.scale) / Math.log(1.1))) : "none";
      return size === undefined ? `${v.blake3}|step ${step}` : `${v.blake3}|${size.width}x${size.height}`;
    };
    // Keyed before the batch: an `otherBytes` answer drops the verdict, and is still this frame's answer.
    const keys = layers.map(keyOf);
    const used = new Set<string>();
    const jobs: Array<{ key: string; asset: string; job: SvgLayerJob }> = [];
    for (const [i, l] of layers.entries()) {
      const key = keys[i];
      if (key === undefined || used.has(key)) continue;
      used.add(key);
      const held = this.#held.get(key);
      if (held !== undefined && !("until" in held && held.until !== undefined && held.until <= now)) continue;
      const src = `src|${l.asset}`;
      used.add(src);
      const had = this.#held.get(src);
      let bytes = had !== undefined && "src" in had ? had.src : undefined;
      if (bytes === undefined) {
        try {
          bytes = await this.#o.bytes(l.asset);
          this.#held.set(src, { src: bytes }, bytes.byteLength);
        } catch (e) {
          const f = isObj(e) && typeof e.code === "string" ? (e as unknown as LayerError) : undefined;
          this.#held.set(key, { error: { code: f?.code ?? "ORIGINALS_MISSING", message: f?.message ?? `the SVG ${l.asset} could not be read`, details: { ...(f?.details ?? { asset: l.asset, reason: "io" }) } }, until: now + SVG_VERDICT_RETRY_MS }, ERROR_BYTES);
          continue;
        }
      }
      jobs.push({ key, asset: l.asset, job: { layer: l.item, bytes, verdict: this.#verdicts.get(l.asset)!.v!, scale: l.scale } });
    }
    if (jobs.length > 0) {
      let got: SvgLayerResult[];
      try {
        got = await this.#o.raster(jobs.map((j) => j.job));
      } catch (e) {
        // The worker or its module could not be had: each layer's own crash (as `rasterSvgLayers`' load deadline), the frame drawn without it.
        const detail = String((e as { message?: unknown })?.message ?? e);
        got = jobs.map(({ job }) => ({ layer: job.layer, ok: false, error: { code: "LAYER_UNAVAILABLE", message: `the raster worker for SVG layer ${job.layer} could not be loaded`, details: { reason: "rasterWorkerCrashed", layer: job.layer, cause: "load", detail } } }));
      }
      for (const [i, r] of got.entries()) this.#keep(jobs[i]!.key, jobs[i]!.asset, r, now);
    }
    const out = keys.map((key) => {
      const held = key === undefined ? undefined : this.#held.get(key);
      return held === undefined || "src" in held ? undefined : "error" in held ? held.error : held;
    });
    this.#held.trim(used);
    return out;
  }

  /**
   * `p` set under picture `key` on `c`: written once into a texture of its size (its CPU copy then
   * dropped), imported premultiplied at its display size unless `held` (what `key` holds now) is
   * that texture already. Returns the texture.
   */
  picture(c: SvgTextureHost, key: string, p: SvgPicture, held: unknown): unknown {
    const r = p.raster;
    if (p.texture === undefined) {
      const size = { width: r.width, height: r.height };
      const device = c.device();
      const texture = device.createTexture({ size, format: "rgba8unorm", usage: TEXTURE_USAGE });
      try {
        device.queue.writeTexture({ texture }, r.rgba, { offset: 0, bytesPerRow: r.width * 4, rowsPerImage: r.height }, size);
      } catch (e) {
        texture.destroy();
        throw e;
      }
      p.texture = texture;
      p.raster = { ...r, rgba: EMPTY };
    }
    if (held !== p.texture) c.importTexture(key, p.texture, r.width, r.height, r.display.width, r.display.height, "srgb", true);
    return p.texture;
  }

  /** The device was lost: its textures go, and so do the rasters only they held (rasterised again). */
  lostDevice(): void {
    for (const [k, h] of this.#held.entries()) if ("texture" in h && h.texture !== undefined) this.#held.delete(k);
  }

  /** Frees every texture (a closed provider). */
  clear(): void {
    this.lostDevice();
  }

  #keep(key: string, asset: string, r: SvgLayerResult, now: number): void {
    if (r.ok) return void this.#held.set(key, { key, raster: r.raster }, r.raster.width * r.raster.height * 4);
    const d = r.error.details;
    if (d.reason === "rasterWorkerCrashed") return void this.#held.set(key, { error: r.error, until: now + SVG_CRASH_RETRY_MS }, ERROR_BYTES);
    if (d.reason === "svgUnchecked" && d.why === "otherBytes") {
      // The file is not the verdict's bytes any more: both asked again on the next frame. The
      // skip is the look's (`svgs.rs` `unchecked`): it names the asset and is not retryable.
      this.#verdicts.delete(asset);
      this.#held.delete(`src|${asset}`);
      return void this.#held.set(key, { error: { ...r.error, details: { ...d, asset, retryable: false } }, until: now }, ERROR_BYTES);
    }
    this.#held.set(key, { error: r.error }, ERROR_BYTES);
  }

  async #verdict(asset: string, now: number): Promise<void> {
    const had = this.#verdicts.get(asset);
    const fp = this.#o.fingerprint?.(asset);
    if (had !== undefined && had.fp !== fp) {
      // Another file: its verdict and bytes are asked again.
      this.#verdicts.delete(asset);
      this.#held.delete(`src|${asset}`);
    } else if (had !== undefined) {
      const kept = had.v?.state === "pass" || (had.v?.state === "fail" && had.v.code !== "ASSET_CHANGED");
      if (kept || now < had.until) return;
    }
    try {
      const v = await this.#o.verdict(asset);
      const wait = v.state === "fail" ? SVG_VERDICT_RETRY_MS : SVG_CHECKING_REASK_MS;
      this.#verdicts.set(asset, { v, fp, until: now + wait });
    } catch (e) {
      const after = isObj(e) && isObj(e.details) && typeof e.details.retryAfterMs === "number" ? e.details.retryAfterMs : SVG_VERDICT_RETRY_MS;
      this.#verdicts.set(asset, { fp, until: now + after });
    }
  }

  #now(): number {
    return (this.#o.now ?? Date.now)();
  }
}
