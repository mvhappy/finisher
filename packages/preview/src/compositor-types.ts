// The compositor provider's types (`compositor-provider.ts`): what it uses of `fin-wasm`'s main
// build and compositor, and the options it is opened with.
import type { CaptionCompositorLike, CaptionFontsLike } from "./captions.ts";
import type { DemuxLike } from "./decode/gop-fetcher.ts";
import type { DecoderPool, SourceFramesLike } from "./decode/pool.ts";
import type { IngestCompositor } from "./ingest.ts";
import type { LottieHost } from "./lottie/host.ts";
import type { lottieUpload, writeLottieFrame } from "./lottie/upload.ts";
import type { ProxyCodec } from "./probe.ts";
import type { RasterWorkerLike } from "./raster-host.ts";

/** What the provider uses of `fin-wasm`'s `Compositor`. */
export interface WasmCompositor extends IngestCompositor, CaptionCompositorLike {
  attachCanvas(canvas: OffscreenCanvas): void;
  renderToCanvas(planJson: string): Promise<{ readonly skipped: readonly RustSkipped[] }>;
  setPicture(key: string, width: number, height: number, colour: string, rgba: Uint8Array): void;
  importTexture(key: string, texture: unknown, width: number, height: number, displayWidth: number, displayHeight: number, colour: string, premultiplied: boolean): void;
  removePicture(key: string): void;
  device(): GpuDeviceLike;
  adapterJson(): string;
  warm(): Promise<number>;
  free(): void;
  /** Composite GPU timing (#860): `undefined` once on, else why not (`noTimestampQuery`). */
  setGpuTiming?(on: boolean): string | undefined;
  /** The composite GPU times (ms) landed since the last call. */
  takeGpuTimes?(): Float64Array;
}
export interface RustSkipped {
  readonly item: string;
  readonly kind: string;
  readonly code: string;
  readonly details: Readonly<Record<string, unknown>>;
  readonly drawn?: boolean;
}
/** A texture of the Lottie upload. */
export interface UploadTexture {
  destroy(): void;
}
/** What the Lottie upload uses of a `GPUDevice`. */
export interface GpuDeviceLike {
  readonly queue: Parameters<typeof writeLottieFrame>[0];
  createTexture(d: ReturnType<typeof lottieUpload>["texture"]): UploadTexture;
}

/** What the provider loads of `fin-wasm`'s main build. */
export interface CompositorGlue {
  Compositor: { open(canvasFormat: string): Promise<WasmCompositor> };
  ProxyDemux: new (len: number) => DemuxLike;
  SourceFrames: new (tableBin: Uint8Array) => SourceFramesLike;
  rasterImage(bytes: Uint8Array): { width: number; height: number; colour: string; rgba: Uint8Array };
  /** The main build's `FetchedFonts`: the caption fonts the compositor draws with (#860). */
  FetchedFonts: new () => CaptionFontsLike;
}

/** An asset as the provider knows it from the project at open. */
export interface AssetInfo {
  readonly kind: string;
  /** A video's display size (the original's: a proxy is fitted as its original is). */
  readonly display?: { readonly width: number; readonly height: number };
  /** A Lottie template's font families (`LottieInfo.fonts`): the pins its text slots need. */
  readonly fontFamilies?: readonly string[];
  /** A Lottie template's intrinsic size (`LottieInfo.width`, `height`), or an SVG's (`ImageInfo`): its raster's effective scale. */
  readonly size?: { readonly width: number; readonly height: number };
}

/** What the provider is opened with beyond the render worker's context. */
export interface CompositorOptions {
  readonly glue: CompositorGlue;
  readonly canvas: OffscreenCanvas;
  /** `navigator.gpu.getPreferredCanvasFormat()`. */
  readonly canvasFormat: string;
  readonly assets?: Readonly<Record<string, AssetInfo>>;
  /** `project.fonts` as JSON (the Lottie text slots' pins). */
  readonly fontPins?: string;
  /** The compiled main build for the Lottie worker (`raster-host.ts` `compileMain`); only when `LOTTIE_CLIENT`. */
  readonly lottieModule?: () => Promise<WebAssembly.Module>;
  readonly lottieWorker?: () => Worker;
  /** Default `LOTTIE_CLIENT`. */
  readonly lottie?: boolean;
  /** The Lottie host to use (tests); default one on `lottieModule` and `lottieWorker`. */
  readonly lottieHost?: Pick<LottieHost, "draw" | "close">;
  /** A fresh raster worker for a batch of SVG layers (`raster-worker.ts`, Decision 16); absent, a passing SVG is `rasterWorkerCrashed {cause: load}`. */
  readonly rasterWorker?: () => RasterWorkerLike;
  /** The compiled main build each raster worker instantiates (`raster-host.ts` `compileMain`). */
  readonly rasterModule?: () => Promise<WebAssembly.Module>;
  /** Each SVG layer's raster deadline (tests; default `RASTER_DEADLINE_MS`). */
  readonly rasterDeadlineMs?: number;
  /** Whether the default pool accepts the server's H.264 (`h264`) or asks for AV1 (`probe.ts` `proxyCodecHere`, Decision 8); default AV1. */
  readonly codec?: ProxyCodec;
  /** The decoder pool to read clips from (tests); default one on the context. */
  readonly pool?: Pick<DecoderPool, "seek" | "close"> & Partial<Pick<DecoderPool, "report">>;
  /** Reads a capability URL's bytes (default `fetch` against the worker's origin). */
  readonly fetchBytes?: (url: string, signal?: AbortSignal) => Promise<Uint8Array>;
  /** The clock the back-offs are measured on (ms; default `Date.now`). */
  readonly now?: () => number;
  /** Time each composite on the GPU (the harness's budget rows, #860); default off. */
  readonly gpuTiming?: boolean;
  /** How long a playing draw waits on a font file's first fetch (tests; default `FONT_WAIT_MS`). */
  readonly fontWaitMs?: number;
  /** How long a draw that is not playing waits on a font file's fetch (tests; default `FONT_PAUSED_WAIT_MS`). */
  readonly fontPausedWaitMs?: number;
}
