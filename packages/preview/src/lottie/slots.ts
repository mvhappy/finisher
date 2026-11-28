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
 * - **Template and budget.** `prepareFrame` takes the look's per-frame steps on one budget
 *   (`fin_graphics::lottie::frame`): the template loaded again only when its texts change (the
 *   texts, their scale and the pins), and the slot document rebuilt only when its slot key
 *   changes, as `fin-workers`' `media/lotties.rs` does.
 * - **Slots.** The document `slotDocument` built is applied as it is (`setSlots` of its parsed
 *   JSON: the same values, the same ids); none clears back to the template's own (`clearSlots`),
 *   as the native worker's `clear_slots`. After a change the
 *   frame is stepped off and back, as the native shim does (thorvg skips a frame it is on, so a
 *   slot applied since would not be built).
 * - **Frame.** `frame(graphic, totalFrames)`: the frame rule over the count thorvg reports.
 * - **Pixels.** dotlottie-web's raw `buffer` (straight RGBA8, thorvg `ABGR8888S`), copied out;
 *   the consumer uploads it as it is and the compositor's ingest premultiplies it (`upload.ts`,
 *   Decision 19). A canvas `getImageData` read is never used (Decision 20 (2)).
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
  /** The image slots the plan sets: `[slot, asset]`, whose bytes `prepareFrame` decodes. */
  imageAssets(graphic: string): [string, string][];
  /** Throws the look's `TEMPLATE_INVALID`/`TEMPLATE_UNCHECKED {sizeUnchecked}` unless the listed classes cover `raster`. */
  sizeGate(raster: Size, side: number, refusedSide?: number, refusedReason?: string): void;
  /**
   * One frame of `graphic` at `raster` within the look's one frame budget (`fin_graphics::lottie::frame`):
   * the template to load when its texts changed (drawn by `fin-captions` over `fonts`, the pins
   * `pins`), then the slot document to apply (`set`), the template's own values (`clear`) or the
   * one applied (`keep`); or, after a `load`, the frame's refusal (`error`). Throws a refusal
   * before anything is to load.
   */
  prepareFrame(graphic: string, raster: Size, pins: string, fonts: unknown, images: Map<string, Uint8Array>): FrameWork;
  /** The loaded template is gone (its load failed): the next frame loads it again. */
  forget(): void;
  free(): void;
}

/** What `prepareFrame` tells the player to do. */
export interface FrameWork {
  readonly load?: string;
  readonly slots?: "keep" | "clear" | { readonly set: string };
  readonly error?: unknown;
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
    // Past the gate: a refusal from here on says so (`pastGate`), so the compositor provider tells
    // a frame the gate let through from one it stopped.
    try {
      const w = this.#t.prepareFrame(d.graphic, raster, d.pins, d.fonts, d.images);
      if (w.load !== undefined) {
        this.#setSurface(raster);
        const config = { ...PLAYER_CONFIG, data: w.load };
        try {
          if (this.#player === undefined) {
            const p = this.#make(this.#surface, config);
            this.#player = p;
            await loaded(p);
          } else {
            const done = loaded(this.#player);
            this.#player.load(config);
            await done;
          }
        } catch (e) {
          this.#t.forget();
          throw e;
        }
      }
      const p = this.#player;
      if (p === undefined) throw err("INTERNAL", "no template is loaded for this frame", { where: "lottieWorker" });
      if (this.#surface.width !== raster.width || this.#surface.height !== raster.height) {
        this.#setSurface(raster);
        p.resize();
      }
      // Refused after its load (the look keeps the loaded template too).
      if (w.error !== undefined) throw w.error;
      const slots = w.slots ?? "keep";
      // As natively: a document replaces the one applied, none clears back to the template's own.
      if (slots === "clear") p.clearSlots();
      else if (slots !== "keep") p.setSlots(JSON.parse(slots.set) as Record<string, unknown>);
      const changed = w.load !== undefined || slots !== "keep";
      const total = p.totalFrames;
      const frame = this.#t.frame(d.graphic, total);
      if (changed) p.setFrame(frame + 0.5 < total ? frame + 0.5 : frame - 0.5);
      p.setFrame(frame);
      const buf = p.buffer;
      const n = raster.width * raster.height * 4;
      if (buf === null || buf.length !== n) throw err("TEMPLATE_INVALID", `dotlottie-web drew no ${raster.width} × ${raster.height} frame`, { reason: "renderFailed", frame });
      // The one copy of the frame: dotlottie-web's buffer is a view of its wasm memory (the
      // renderer's canvas), and this copy is the raster the frame budget's canvas cost already
      // counts (`budget::canvas_cost`: raster and canvas); it is transferred, never copied again.
      return { width: raster.width, height: raster.height, display: this.#t.intrinsic(), frame, rgba: buf.slice() };
    } catch (e) {
      throw pastGate(e);
    }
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

/** `e` tagged as a refusal from past the size gate (a `{code, message}` object; anything else as it is). */
function pastGate(e: unknown): unknown {
  return typeof e === "object" && e !== null && typeof (e as { code?: unknown }).code === "string" ? { ...(e as object), pastGate: true } : e;
}
