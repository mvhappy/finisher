/**
 * One Lottie template in the Lottie worker (6F Task 17, Decision 19): `fin-wasm` says what to
 * draw (`core::lottie_frame`: the frame, the raster size, the template to load with its text
 * slots drawn by `fin-captions`, the slot document), dotlottie-web draws it, and this module only
 * moves those answers between the two. No rule is computed here:
 *
 * - **Size.** The raster is the ladder size of the layer's effective scale (`rasterSize`, 6D
 *   Decision 3), the dotlottie-web surface is set to exactly that, and the player never sizes
 *   from an element (no canvas: a plain render surface, `devicePixelRatio: 1`, no auto-resize),
 *   so a CSS size or bounding rect never reaches it (arch §27.10).
 * - **Template.** Loaded again only when its texts change (`textsKey`, the native worker's key:
 *   the texts, their scale and the pins), as `fin-workers`' `media/lotties.rs` reloads it.
 * - **Slots.** The document `slotDocument` built is applied as it is (`setSlots` of its parsed
 *   JSON: the same values, the same ids); none clears back to the template's own (`clearSlots`),
 *   as the native worker's `clear_slots`. After a change the
 *   frame is stepped off and back, as the native shim does (thorvg skips a frame it is on, so a
 *   slot applied since would not be built).
 * - **Frame.** `frame(graphic, totalFrames)`: the frame rule over the count thorvg reports.
 * - **Pixels.** dotlottie-web's raw `buffer` (straight RGBA8, thorvg `ABGR8888S`), copied out;
 *   the consumer premultiplies it on the way into the compositor (Decision 19:
 *   `copyExternalImageToTexture` of an `ImageBitmap`, premultiplied). A canvas `getImageData`
 *   read is never used (Decision 20 (2)).
 */
import type { DotLottie } from "@lottiefiles/dotlottie-web";

export interface Size {
  readonly width: number;
  readonly height: number;
}

/** One template as the main build's `LottieTemplate` answers it (`fin-wasm` `bindings/lottie.rs`). */
export interface LottieTemplateLike {
  /** The composition's size (the picture's display size). */
  intrinsic(): Size;
  /** The ladder size of `scale` (at most 8192 a side). */
  rasterSize(scale: number): Size;
  /** The frame to draw of `graphic` in a template of `total` frames (thorvg's count). */
  frame(graphic: string, total: number): number;
  /** The image slots the plan sets: `[slot, asset]`, whose bytes `slotDocument` decodes. */
  imageAssets(graphic: string): [string, string][];
  /** The key of the texts drawn at `raster` with `pins` (the project's font pins as JSON). */
  textsKey(graphic: string, raster: Size, pins: string): string;
  /** The template to load: its text slots drawn by `fin-captions` at `raster`. */
  instantiate(graphic: string, raster: Size, pins: string, fonts: unknown): string;
  /** Throws the look's `TEMPLATE_INVALID`/`TEMPLATE_UNCHECKED {sizeUnchecked}` unless the listed classes cover `raster`. */
  sizeGate(raster: Size, side: number, refusedSide?: number, refusedReason?: string): void;
  /** The slot document (thorvg's slot JSON) at `raster`, `undefined` for the template's own values. */
  slotDocument(graphic: string, raster: Size, images: Map<string, Uint8Array>): string | undefined;
  free(): void;
}

/** What one draw needs: the graphic plan (`Layer.graphic` as JSON), the scale, the fonts. */
export interface LottieDraw {
  /** `GraphicPlan` JSON: `{asset, time, slots}`. */
  readonly graphic: string;
  /** The layer's effective scale (base box × transform × `out / timeline`), as the look's. */
  readonly scale: number;
  /** The project's font pins (`project.fonts`) as JSON. */
  readonly pins: string;
  /** The main build's `FetchedFonts` (the pinned files fetched). */
  readonly fonts: unknown;
  /** Image slot assets' bytes by asset id (`imageAssets` says which). */
  readonly images: Map<string, Uint8Array>;
  /** The size classes the template's verdict covers (`media.templateVerdict`'s pass). */
  readonly checked: Checked;
}

/** What a template's pass covers: the largest class with a kept pass, and its smallest kept refusal. */
export interface Checked {
  readonly side: number;
  readonly sizeRefusal?: { readonly side: number; readonly reason: string };
}

export interface LottieFrame {
  readonly width: number;
  readonly height: number;
  /** The composition's size: the picture's display size. */
  readonly display: Size;
  readonly frame: number;
  /** Straight (un-premultiplied) RGBA8, row-major, tight: dotlottie-web's raw buffer, copied. */
  readonly rgba: Uint8Array;
}

/** What this module needs of dotlottie-web's player. */
export type PlayerLike = Pick<DotLottie, "load" | "setFrame" | "setSlots" | "clearSlots" | "resize" | "totalFrames" | "buffer" | "addEventListener" | "removeEventListener" | "destroy">;

/**
 * A dotlottie-web player drawing on `surface` (a plain `{width, height}` render surface), loading
 * `config` first. The first load must be the constructor's: dotlottie-web 0.82.1 drops a `load()`
 * made before its wasm is ready.
 */
export type MakePlayer = (surface: { width: number; height: number }, config: Record<string, unknown>) => PlayerLike;

/** The player's fixed configuration: no playback, the frame stretched to the surface as the native shim draws it. */
export const PLAYER_CONFIG: Readonly<Omit<Parameters<DotLottie["load"]>[0], "data" | "src">> = {
  autoplay: false,
  loop: false,
  layout: { fit: "fill", align: [0, 0] },
  renderConfig: { devicePixelRatio: 1, autoResize: false, freezeOnOffscreen: false },
};

const err = (code: string, message: string, details: Record<string, unknown>) => Object.assign(new Error(message), { code, details });

/** Resolves on the player's `load`; rejects with `TEMPLATE_INVALID {reason: loadFailed}` on `loadError`. */
function loaded(p: PlayerLike): Promise<void> {
  return new Promise((resolve, reject) => {
    const ok = () => {
      off();
      resolve();
    };
    const bad = (e: { error?: unknown }) => {
      off();
      reject(err("TEMPLATE_INVALID", `dotlottie-web refused the template: ${String((e.error as Error | undefined)?.message ?? e.error)}`, { reason: "loadFailed" }));
    };
    const off = () => {
      p.removeEventListener("load", ok);
      p.removeEventListener("loadError", bad as never);
    };
    p.addEventListener("load", ok);
    p.addEventListener("loadError", bad as never);
  });
}

/** One template's player and what it holds applied (its texts' key, its slot document). */
export class LottieLayer {
  readonly #t: LottieTemplateLike;
  readonly #make: MakePlayer;
  readonly #surface = { width: 1, height: 1 };
  #player: PlayerLike | undefined;
  #texts: string | undefined;
  #slots: string | undefined | null = null;

  constructor(template: LottieTemplateLike, make: MakePlayer) {
    this.#t = template;
    this.#make = make;
  }

  /** The image assets a draw of `graphic` needs bytes for. */
  imageAssets(graphic: string): string[] {
    return [...new Set(this.#t.imageAssets(graphic).map(([, a]) => a))];
  }

  /** The frame `d` asks for, drawn. */
  async draw(d: LottieDraw): Promise<LottieFrame> {
    const raster = this.#t.rasterSize(d.scale);
    // The look's size classes (#238): a raster its verdicts do not cover is not drawn.
    this.#t.sizeGate(raster, d.checked.side, d.checked.sizeRefusal?.side, d.checked.sizeRefusal?.reason);
    const key = this.#t.textsKey(d.graphic, raster, d.pins);
    if (this.#player === undefined || key !== this.#texts) {
      const json = this.#t.instantiate(d.graphic, raster, d.pins, d.fonts);
      this.#setSurface(raster);
      const config = { ...PLAYER_CONFIG, data: json };
      if (this.#player === undefined) {
        const p = this.#make(this.#surface, config);
        this.#player = p;
        await loaded(p);
      } else {
        const done = loaded(this.#player);
        this.#player.load(config);
        await done;
      }
      this.#texts = key;
      // A new load holds the template's own slot values.
      this.#slots = undefined;
    }
    const p = this.#player;
    if (this.#surface.width !== raster.width || this.#surface.height !== raster.height) {
      this.#setSurface(raster);
      p.resize();
    }
    const doc = this.#t.slotDocument(d.graphic, raster, d.images);
    const changed = doc !== this.#slots;
    if (changed) {
      // As natively: a document replaces the one applied, none clears back to the template's own.
      if (doc === undefined) p.clearSlots();
      else p.setSlots(JSON.parse(doc) as Record<string, unknown>);
      this.#slots = doc;
    }
    const total = p.totalFrames;
    const frame = this.#t.frame(d.graphic, total);
    if (changed) p.setFrame(frame + 0.5 < total ? frame + 0.5 : frame - 0.5);
    p.setFrame(frame);
    const buf = p.buffer;
    const n = raster.width * raster.height * 4;
    if (buf === null || buf.length !== n) throw err("TEMPLATE_INVALID", `dotlottie-web drew no ${raster.width} × ${raster.height} frame`, { reason: "renderFailed", frame });
    return { width: raster.width, height: raster.height, display: this.#t.intrinsic(), frame, rgba: buf.slice() };
  }

  #setSurface(s: Size): void {
    this.#surface.width = s.width;
    this.#surface.height = s.height;
  }

  close(): void {
    this.#player?.destroy();
    this.#player = undefined;
    this.#t.free();
  }
}
