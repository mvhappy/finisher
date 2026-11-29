/**
 * The main build's caption bindings (#860): what a provider calls so `fin-wasm`'s compositor
 * draws the plan's measured captions itself (`crates/fin-wasm/src/core/captions.rs`), from the
 * render worker's fetched fonts and each caption's request, exactly as `fin look` draws them.
 *
 * Per frame, in this order:
 * 1. main thread: `planJson = session.frameJson(timeline, t)`, then
 *    `requestsJson = session.captionRequestsJson(planJson)` (the request each measured caption
 *    was measured with, by item: `{}` when the plan has none), both sent with the draw;
 * 2. render worker: `compositor.setCaptions(requestsJson)`, then `compositor.renderToCanvas(planJson)`.
 *
 * Fonts: `compositor.setCaptionFonts(fonts)` with the worker's `FetchedFonts` (every pinned file
 * fetched through `fonts.url`), again whenever a file is added; the compositor keeps a copy.
 * Without a request a measured caption is `LAYER_UNAVAILABLE {reason: notYet}`; without its
 * files it is `CAPTIONS_UNMEASURED {reason: fontMissing, keys}` (SHA-256s). Neither call needs a
 * picture key: captions are never `setPicture`d.
 */

/** A `FetchedFonts` of the main build (opaque here). */
export interface CaptionFontsLike {
  insert(sha256: string, bytes: Uint8Array): void;
  has(sha256: string): boolean;
  readonly size: number;
}

/** What the session adds for captions. */
export interface CaptionSessionLike {
  /** `{[item]: TextRequest}` of `planJson`'s measured captions, as JSON. */
  captionRequestsJson(planJson: string): string;
}

/** What the compositor adds for captions. */
export interface CaptionCompositorLike {
  /** Shapes and draws captions with these files from now on (a copy). */
  setCaptionFonts(fonts: CaptionFontsLike): void;
  /** The next plan's caption requests (`captionRequestsJson`'s answer); throws `INVALID_FORMAT`. */
  setCaptions(requestsJson: string): void;
}

/** One word quad of a caption raster. */
export interface CaptionQuadRaster {
  readonly word: number;
  readonly rect: readonly [number, number, number, number];
  readonly centre: readonly [number, number];
  readonly width: number;
  readonly height: number;
  readonly rgba: Uint8Array;
}

/** `rasterCaption`'s answer: the uncached raster the compositor draws (T0 runs, diagnostics). */
export interface CaptionRaster {
  readonly width: number;
  readonly height: number;
  /** Frame px of the bitmap's top-left corner. */
  readonly origin: readonly [number, number];
  readonly rgba: Uint8Array;
  readonly quads: readonly CaptionQuadRaster[];
}

/** The main build's free function. */
export interface CaptionRasterGlue {
  rasterCaption(captionJson: string, requestJson: string, fonts: CaptionFontsLike, scale: number, quads: boolean): CaptionRaster;
}
