/**
 * The compositor provider (6F Task 9; Decisions 4, 5, 6, 19): `fin-wasm`'s WebGPU compositor in
 * the render worker, drawing each frame plan onto the worker's canvas (`renderToCanvas`: the
 * canvas's preferred format, `alphaMode: opaque`). Each layer's picture:
 *
 * - **clip**: the decoder pool's frame at the layer's source time (`decode/pool.ts`, the frame
 *   ring), ingested `external` or `planes` (`ingest.ts`). The choice is measured once per render
 *   worker on the first frame (`measureIngest`): `external` only where it is within T1 of the
 *   planes ingest. A copy that loses the device (Electron on SwiftShader) is `planes`, and the
 *   compositor is opened again. A proxy the pool cannot read is `PROXY_UNAVAILABLE`.
 * - **image**: `fin-wasm`'s `rasterImage` of the asset's file (the look's decode), held per asset.
 *   An SVG is the look's `svgUnchecked` skip here (the checked SVG raster is Task 10's raster
 *   worker, not yet wired to this provider).
 * - **graphic** (Lottie): only when `LOTTIE_CLIENT` (`lottie/client.json`, false until T2 passes):
 *   one `LottieHost` per mount on the host's compiled module. Per template the
 *   `media.templateVerdict` is asked (again while `checking`, and with `{side}` after a
 *   `sizeUnchecked` refusal). Each frame is written as it is into an `rgba8unorm` texture on the
 *   compositor's device (`lottie/upload.ts`) and handed over straight (`premultiplied: false`,
 *   premultiplied in the shader). A refusal is the layer's skip. Off, the layer is
 *   `lottieUnmeasured` (`skipsFor`).
 * - **caption**: a caption without a layout is `CAPTIONS_UNMEASURED` (`skipsFor`); a measured
 *   caption's raster is not drawn in the client yet (the compositor's `LAYER_UNAVAILABLE {reason:
 *   notYet}`).
 *
 * A group is the compositor's own. Skips carry the codes `fin look` gives (`LookSkipped`), the
 * compositor's merged under them. `GPU_DEVICE_LOST` rejects the draw: the player remounts once,
 * then falls back.
 *
 * **Keys** (review B2, B3): a picture is set under [`pictureKey`] (`item@local`, an image's item;
 * `fin-wasm` `core::compositor::picture_key` reads the same), so one timeline nested twice at two
 * times draws two pictures; a decoder reader is the layer's path in the plan (`n2/c1`), stable
 * from frame to frame. **A skip never draws**: a layer skipped this frame has its picture
 * removed, and so has every key of the frame before that this frame did not set. A clip whose
 * decode is still pending is drawn with the reader's last good frame (the pool answers it,
 * stale: spec §12's last good frame), not skipped; one with no frame at all is removed.
 */
import type { DemuxLike } from "./decode/gop-fetcher.ts";
import { DecoderPool, type FrameLike, type PoolCaps, type SourceFramesLike } from "./decode/pool.ts";
import { type Ingest, type IngestCompositor, importFrame, measureIngest } from "./ingest.ts";
import { LottieHost, type TemplateVerdict } from "./lottie/host.ts";
import { lottieUpload, writeLottieFrame } from "./lottie/upload.ts";
import type { FrameReply } from "./lottie/worker.ts";
import type { FramePlanLike, PlanLayerLike } from "./notices.ts";
import { type Adapter, type DrawRequest, type Drawn, type FrameProvider, LOTTIE_CLIENT, lottieSource, type ProviderContext, type ProviderReport, type Skipped, skipsFor } from "./provider.ts";
import type { FinErrorLike } from "./session/rpc.ts";

/** What the provider uses of `fin-wasm`'s `Compositor`. */
export interface WasmCompositor extends IngestCompositor {
  attachCanvas(canvas: OffscreenCanvas): void;
  renderToCanvas(planJson: string): Promise<{ readonly skipped: readonly RustSkipped[] }>;
  setPicture(key: string, width: number, height: number, colour: string, rgba: Uint8Array): void;
  importTexture(key: string, texture: unknown, width: number, height: number, displayWidth: number, displayHeight: number, colour: string, premultiplied: boolean): void;
  removePicture(key: string): void;
  device(): GpuDeviceLike;
  adapterJson(): string;
  warm(): Promise<number>;
  free(): void;
}
interface RustSkipped {
  readonly item: string;
  readonly kind: string;
  readonly code: string;
  readonly details: Readonly<Record<string, unknown>>;
  readonly drawn?: boolean;
}
/** A texture of the Lottie upload. */
interface UploadTexture {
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
}

/** An asset as the provider knows it from the project at open. */
export interface AssetInfo {
  readonly kind: string;
  /** A video's display size (the original's: a proxy is fitted as its original is). */
  readonly display?: { readonly width: number; readonly height: number };
  /** A Lottie template's font families (`LottieInfo.fonts`): the pins its text slots need. */
  readonly fontFamilies?: readonly string[];
  /** A Lottie template's intrinsic size (`LottieInfo.width`, `height`): its raster's effective scale. */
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
  /** The decoder pool to read clips from (tests); default one on the context. */
  readonly pool?: Pick<DecoderPool, "seek" | "close">;
  /** Reads a capability URL's bytes (default `fetch` against the worker's origin). */
  readonly fetchBytes?: (url: string) => Promise<Uint8Array>;
  /** The clock the back-offs are measured on (ms; default `Date.now`). */
  readonly now?: () => number;
}

interface Layer extends PlanLayerLike {
  readonly local?: string;
  readonly source?: { readonly asset: string; readonly time: string } | undefined;
  readonly graphic?: ({ readonly asset: string; readonly slots?: Readonly<Record<string, unknown>> } & Record<string, unknown>) | undefined;
  readonly transform?: { readonly scale?: readonly [number, number] } | undefined;
  readonly fit?: string;
}

/**
 * The scale a Lottie template of `intrinsic` size is drawn at in an output of `out` (the look's
 * `effective_scale`, `fin-workers` `lotties.rs`, as an SVG's): the `fit` base box over the intrinsic
 * width, × the larger transform scale, × the larger `out / frame` ratio. With no intrinsic size
 * known, the fit counts as 1.
 */
export function lottieScale(
  intrinsic: { readonly width: number; readonly height: number } | undefined,
  l: { readonly fit?: string; readonly transform?: { readonly scale?: readonly number[] } | undefined },
  frame: { readonly width: number; readonly height: number },
  out: { readonly width: number; readonly height: number },
): number {
  let fit = 1;
  if (intrinsic !== undefined) {
    const [dw, dh] = [Math.max(intrinsic.width, 1), Math.max(intrinsic.height, 1)];
    fit = l.fit === "none" ? 1 : l.fit === "cover" ? Math.max(frame.width / dw, frame.height / dh) : Math.min(frame.width / dw, frame.height / dh);
  }
  const [sx = 1, sy = 1] = l.transform?.scale ?? [1, 1];
  const ratio = Math.max(out.width / Math.max(frame.width, 1), out.height / Math.max(frame.height, 1));
  return fit * Math.max(Math.abs(sx), Math.abs(sy)) * ratio;
}

/** The key a layer's picture is set under: `item@local`, an image's item (`fin-wasm` `core::compositor::picture_key`). */
export function pictureKey(l: { readonly item: string; readonly kind: string; readonly local?: string }): string {
  return l.kind === "image" ? l.item : `${l.item}@${l.local ?? "0"}`;
}

/** The ingest this worker measured (once per render worker: the browser and OS do not change). */
let measured: Ingest | undefined;

const parseQ = (s: string): { num: number; den: number } => {
  const [n, d = "1"] = s.split("/");
  return { num: Number(n), den: Number(d) };
};

/** Every layer with its path in the plan (`parent/child`: unique, and stable from frame to frame). */
function flatten(layers: readonly PlanLayerLike[], at = "", out: Array<{ l: Layer; path: string }> = []): Array<{ l: Layer; path: string }> {
  for (const l of layers) {
    const path = at === "" ? l.item : `${at}/${l.item}`;
    out.push({ l: l as Layer, path });
    if (l.children !== undefined) flatten(l.children, path, out);
  }
  return out;
}

const finError = (e: unknown): FinErrorLike | undefined => (typeof e === "object" && e !== null && typeof (e as FinErrorLike).code === "string" ? (e as FinErrorLike) : undefined);

/** How long a font file that could not be fetched (or was not the pin's bytes) is not asked for again. */
const FONT_RETRY_MS = 30_000;
/** How often a template whose sized check is still running (`checking`) is asked about again. */
const CHECKING_REASK_MS = 250;
/** How long a sized answer that does not cover the side asked (its check ended without a pass: hung, failed, no worker) is kept before the side is asked about again. */
const SIZE_RETRY_MS = 30_000;

const hex = (b: ArrayBuffer): string => Array.from(new Uint8Array(b), (x) => x.toString(16).padStart(2, "0")).join("");

type Raster = { width: number; height: number; colour: string; rgba: Uint8Array };
type Skip = (l: Layer, code: string, d: Record<string, unknown>) => void;

export class CompositorProvider implements FrameProvider {
  readonly name = "compositor" as const;
  readonly #ctx: ProviderContext;
  readonly #o: CompositorOptions;
  /** `undefined` once a reopen after a lost device failed: every draw is then `GPU_DEVICE_LOST`. */
  #c: WasmCompositor | undefined;
  #adapter: Adapter;
  readonly #pool: Pick<DecoderPool, "seek" | "close">;
  readonly #images = new Map<string, Raster | FinErrorLike>();
  readonly #lottie: Pick<LottieHost, "draw" | "close"> | undefined;
  /** Each template's last verdict, when it was asked, and when a size-refused pass may be asked again. */
  readonly #verdicts = new Map<string, { v: TemplateVerdict; at: number; retryAt?: number }>();
  /** The largest side each template was drawn at (a verdict's), and the Lottie draws counted for the report. */
  readonly #drawnSide = new Map<string, number>();
  readonly #lottieDraws = { drawn: 0, sizeRefusedAfterPass: 0 };
  /** The largest raster side a template's draws were refused for (`sizeUnchecked`): every verdict asked for it carries it, so its sized check is the one waited for. */
  readonly #sides = new Map<string, number>();
  /** The Lottie upload textures by layer path, reused while the frame size holds. */
  readonly #uploads = new Map<string, { texture: UploadTexture; width: number; height: number }>();
  /** The font files the Lottie worker holds (by SHA-256), and the slot images' bytes by asset. */
  readonly #fontsSent = new Set<string>();
  readonly #slotImages = new Map<string, Uint8Array>();
  /** Font files by SHA-256, fetched and checked once; a fetch that failed is not tried again before its time. */
  readonly #fontBytes = new Map<string, Uint8Array>();
  readonly #fontRetryAt = new Map<string, number>();
  /** The keys set last frame, and what each holds (an image raster set once is not set again). */
  #held = new Map<string, unknown>();
  #queue: Promise<unknown> = Promise.resolve();
  #last: { seq: number; time: string | null; frame: number | null } = { seq: -1, time: null, frame: null };
  #closed = false;

  private constructor(ctx: ProviderContext, o: CompositorOptions, c: WasmCompositor, lottie: Pick<LottieHost, "draw" | "close"> | undefined) {
    this.#ctx = ctx;
    this.#o = o;
    this.#c = c;
    this.#adapter = adapterOf(c);
    this.#lottie = lottie;
    this.#pool =
      o.pool ??
      new DecoderPool({
        rpc: ctx.rpc,
        caps: ctx.bytes as unknown as PoolCaps,
        projectId: ctx.projectId,
        branch: ctx.branch,
        codec: "av1",
        createDemux: (len) => new o.glue.ProxyDemux(len),
        createSourceFrames: (bin) => new o.glue.SourceFrames(bin),
        onEvent: (e) => {
          if (e.type === "notice") ctx.onNotice(e.notice);
        },
      });
  }

  /**
   * Opens WebGPU on `o.canvas`, warms the pipelines and, when `LOTTIE_CLIENT`, the Lottie host. The
   * canvas is the compositor's from `attachCanvas` on (`ctx.onCanvasTaken`), even when the open then
   * fails; a compositor that fails to open is freed (review B1).
   */
  static async open(ctx: ProviderContext, o: CompositorOptions): Promise<CompositorProvider> {
    const c = await openOn(o, ctx.onCanvasTaken);
    try {
      const on = o.lottie ?? LOTTIE_CLIENT;
      let host: Pick<LottieHost, "draw" | "close"> | undefined = on ? o.lottieHost : undefined;
      if (on && host === undefined) {
        if (o.lottieModule === undefined || o.lottieWorker === undefined) throw { code: "INTERNAL", message: "client Lottie needs the compiled module and the Lottie worker", details: { where: "compositorProvider" } };
        const spawn = o.lottieWorker;
        host = new LottieHost({ module: await o.lottieModule(), spawn: () => spawn() as never, enabled: true });
      }
      return new CompositorProvider(ctx, o, c, host);
    } catch (e) {
      freeQuietly(c);
      throw e;
    }
  }

  draw(r: DrawRequest): Promise<Drawn> {
    const run = this.#queue.then(() => this.#draw(r));
    this.#queue = run.catch(() => undefined);
    return run;
  }

  async #draw(r: DrawRequest): Promise<Drawn> {
    if (this.#closed) throw { code: "INTERNAL", message: "draw on a closed provider", details: { where: "compositorProvider" } };
    this.#gpu();
    // Never an older request after a newer one.
    if (r.seq < this.#last.seq) return { seq: r.seq, time: this.#last.time, frame: this.#last.frame, stale: true, skipped: [] };
    const plan = JSON.parse(r.planJson) as FramePlanLike;
    let pass = await this.#collect(plan, r);
    // The first clip's measure lost the device and opened another compositor (N1): every picture
    // this frame set went to the old one, so the frame is gathered again on the new one.
    if (pass.c !== this.#c) pass = await this.#collect(plan, r);
    const { skips, set, lottieDrawn } = pass;
    const look = skipsFor(plan, {
      assetKind: (a) => this.#kind(a),
      proxy: () => "ready",
      svgVerdict: () => undefined,
      lottieRaster: (item) => lottieDrawn.has(item),
    });
    for (const s of look) if (!skips.some((x) => x.item === s.item)) skips.push(s);
    // Last frame's keys this frame does not hold, and this frame's skipped ones, draw nothing.
    for (const k of this.#held.keys()) if (!set.has(k)) this.#gpu().removePicture(k);
    for (const k of set.keys()) if (k.startsWith("!")) this.#gpu().removePicture(k.slice(1));
    this.#held = new Map([...set].filter(([k]) => !k.startsWith("!")));
    const drawn = await this.#gpu().renderToCanvas(r.planJson);
    // The compositor's own skips (a layer with no picture, a part it draws without), under the look's codes.
    for (const s of drawn.skipped) {
      if (s.drawn !== true && skips.some((x) => x.item === s.item && x.drawn !== true)) continue;
      skips.push({ at: plan.t, item: s.item, kind: s.kind, code: s.code, details: s.details, ...(s.drawn === true ? { drawn: true } : {}) });
    }
    this.#last = { seq: r.seq, time: r.time, frame: r.frame };
    return { seq: r.seq, time: r.time, frame: r.frame, stale: false, skipped: skips };
  }

  /** Every layer's picture of `plan` set on the compositor: what each key holds (`!key`: skipped), the skips, the Lottie layers drawn, and the compositor it was all set on. */
  async #collect(plan: FramePlanLike, r: DrawRequest): Promise<{ skips: Skipped[]; set: Map<string, unknown>; lottieDrawn: Set<string>; c: WasmCompositor | undefined }> {
    const c = this.#c;
    const skips: Skipped[] = [];
    const set = new Map<string, unknown>();
    const lottieDrawn = new Set<string>();
    const skip: Skip = (l, code, details) => void skips.push({ at: plan.t, item: l.item, kind: l.kind, code, details });
    for (const { l, path } of flatten(plan.layers)) {
      const key = pictureKey(l);
      const before = skips.length;
      let held: unknown;
      if (l.kind === "clip" && l.source !== undefined) held = await this.#clip(l, path, key, r, skip);
      else if (l.kind === "image" && l.source !== undefined && this.#kind(l.source.asset) !== "svg") held = await this.#image(l, key, skip);
      else if (l.kind === "graphic" && l.graphic !== undefined && this.#lottie !== undefined) {
        held = await this.#graphic(l, path, key, plan, skip);
        if (held !== undefined) lottieDrawn.add(l.item);
      }
      // A skip never draws: a key skipped this frame stays out even if another instance set it.
      if (held !== undefined && skips.length === before && !set.has(`!${key}`)) set.set(key, held);
      else {
        set.delete(key);
        set.set(`!${key}`, true);
      }
    }
    return { skips, set, lottieDrawn, c };
  }

  #kind(asset: string): string | undefined {
    return this.#o.assets?.[asset]?.kind;
  }

  /** The compositor, or `GPU_DEVICE_LOST` when a reopen after a lost device failed. */
  #gpu(): WasmCompositor {
    if (this.#c === undefined) throw { code: "GPU_DEVICE_LOST", message: "the compositor's device was lost and none could be opened again", details: { reason: "reopenFailed" } };
    return this.#c;
  }

  /** A clip's frame under `key` (its reader the layer's path); what it holds, or undefined when there is none. */
  async #clip(l: Layer, path: string, key: string, r: DrawRequest, skip: Skip): Promise<unknown> {
    const asset = l.source!.asset;
    const a = await this.#pool.seek(asset, parseQ(l.source!.time), { dragging: r.dragging, reader: path, tick: r.tick });
    // A decode that failed (`error`: the pool's notice names it) is not held: the layer draws
    // nothing and is the compositor's skip. Only a pending or stalled one holds the last good frame.
    if (a.frame === null || (a.stale && a.reason === "error")) {
      if (a.reason === "proxyUnavailable") skip(l, "PROXY_UNAVAILABLE", { asset, tier: "1080" });
      return undefined;
    }
    const frame = a.frame as FrameLike as unknown as VideoFrame;
    if (measured === undefined) await this.#measure(frame);
    await importFrame(this.#gpu(), key, frame, measured!, this.#o.assets?.[asset]?.display);
    return frame;
  }

  /** The once-per-worker ingest measure; a device the copy lost is replaced. */
  async #measure(frame: VideoFrame): Promise<void> {
    const m = await measureIngest(this.#gpu(), frame);
    measured = m.ingest;
    if (m.lost === true) {
      freeQuietly(this.#gpu());
      this.#c = undefined;
      try {
        this.#c = await openOn(this.#o, undefined);
      } catch (e) {
        // No compositor is left: the player remounts once, then falls back.
        throw { code: "GPU_DEVICE_LOST", message: `the device was lost and none could be opened again (${String((e as { message?: unknown })?.message ?? e)})`, details: { reason: "reopenFailed" } };
      }
      this.#adapter = adapterOf(this.#c);
      this.#held.clear();
      for (const u of this.#uploads.values()) u.texture.destroy();
      this.#uploads.clear();
    } else {
      this.#gpu().removePicture("ingest probe");
    }
  }

  /** An image's raster under `key`, set only when it is not the one held there already. */
  async #image(l: Layer, key: string, skip: Skip): Promise<unknown> {
    const asset = l.source!.asset;
    let raster = this.#images.get(asset);
    if (raster === undefined) {
      try {
        const bytes = await this.#ctx.bytes.readAll({ projectId: this.#ctx.projectId, asset, branch: this.#ctx.branch });
        raster = this.#o.glue.rasterImage(bytes);
      } catch (e) {
        raster = finError(e) ?? { code: "ORIGINALS_MISSING", message: `the image ${asset} could not be read`, details: { asset, reason: "io" } };
      }
      this.#images.set(asset, raster);
    }
    if ("code" in raster) {
      skip(l, raster.code, { ...(raster.details ?? {}) });
      return undefined;
    }
    if (this.#held.get(key) !== raster) this.#gpu().setPicture(key, raster.width, raster.height, raster.colour, raster.rgba);
    return raster;
  }

  /** A Lottie layer's frame onto a texture of the compositor's device under `key`; what it holds, or undefined after a refusal (the layer's skip). */
  async #graphic(l: Layer, path: string, key: string, plan: FramePlanLike, skip: Skip): Promise<unknown> {
    const asset = l.graphic!.asset;
    const verdict = await this.#verdict(asset);
    const frame = (plan as { resolution?: { width: number; height: number } }).resolution ?? { width: 1, height: 1 };
    const cv = this.#o.canvas as { width?: number; height?: number };
    const out = typeof cv.width === "number" && typeof cv.height === "number" ? { width: cv.width, height: cv.height } : frame;
    const scale = Math.max(lottieScale(this.#o.assets?.[asset]?.size, l, frame, out), 1e-6);
    const fonts = await this.#fonts(asset);
    const images = await this.#slotBytes(l.graphic!.slots);
    const job = (v: TemplateVerdict) => ({
      layer: l.item,
      asset,
      verdict: v,
      bytes: () => this.#ctx.bytes.readAll({ projectId: this.#ctx.projectId, asset, branch: this.#ctx.branch }),
      draw: { graphic: JSON.stringify(l.graphic), scale, pins: this.#o.fontPins ?? "{}", fonts, images },
    });
    let used = verdict;
    let got = await this.#lottie!.draw(job(verdict));
    if (!got.ok) {
      const side = got.error.details.side;
      // Refused at a side it was drawn at before: the report says so (a sized check that stopped covering it).
      if (got.error.code === "TEMPLATE_UNCHECKED" && got.error.details.reason === "sizeUnchecked" && typeof side === "number" && side <= (this.#drawnSide.get(asset) ?? 0)) this.#lottieDraws.sizeRefusedAfterPass++;
      if (got.error.code === "TEMPLATE_UNCHECKED" && got.error.details.reason === "sizeUnchecked" && typeof side === "number" && side > (this.#sides.get(asset) ?? 0)) {
        // A size the pass does not cover: its sized check is asked for (and started) from now on;
        // a pass the server already holds for it is drawn in this same frame.
        this.#sides.set(asset, side);
        this.#verdicts.delete(asset);
        const sized = await this.#verdict(asset);
        if (sized.state === "pass") {
          used = sized;
          got = await this.#lottie!.draw(job(sized));
        }
      }
    }
    // A size still refused by a pass that does not cover it: asked about again (with the side) after
    // SIZE_RETRY_MS. A check still running is asked about again sooner (#verdict).
    if (!got.ok && got.error.code === "TEMPLATE_UNCHECKED" && got.error.details.reason === "sizeUnchecked") {
      const h = this.#verdicts.get(asset);
      if (h !== undefined && h.v.state !== "checking" && h.retryAt === undefined) h.retryAt = this.#now() + SIZE_RETRY_MS;
    }
    if (!got.ok) {
      // A worker that crashed held no fonts any more: the next one is sent them again.
      if (got.error.details.reason === "rasterWorkerCrashed") this.#fontsSent.clear();
      skip(l, got.error.code, { ...got.error.details });
      return undefined;
    }
    for (const [sha] of fonts) this.#fontsSent.add(sha);
    this.#lottieDraws.drawn++;
    this.#drawnSide.set(asset, Math.max(this.#drawnSide.get(asset) ?? 0, (used as { side?: number }).side ?? 0));
    try {
      return this.#upload(path, key, got.frame);
    } catch (e) {
      const f = finError(e) ?? { code: "INTERNAL", message: String((e as Error)?.message ?? e), details: { where: "importTexture" } };
      skip(l, f.code, { ...(f.details ?? {}) });
      return undefined;
    }
  }

  /**
   * Template `asset`'s verdict (with the largest refused side, when there is one). A check still
   * running is asked about again at most every [`CHECKING_REASK_MS`]; a pass is kept, unless a draw
   * found it does not cover the side, when it is asked about again after [`SIZE_RETRY_MS`].
   */
  async #verdict(asset: string): Promise<TemplateVerdict> {
    const side = this.#sides.get(asset);
    const had = this.#verdicts.get(asset);
    const now = this.#now();
    if (had !== undefined) {
      if (had.v.state === "checking") {
        if (now - had.at < CHECKING_REASK_MS) return had.v;
      } else if (had.retryAt === undefined || now < had.retryAt) return had.v;
    }
    const rpc = this.#ctx.rpc as unknown as { mediaTemplateVerdict(p: { projectId: string; asset: string; branch: string; side?: number }): Promise<TemplateVerdict> };
    const v = await rpc.mediaTemplateVerdict({ projectId: this.#ctx.projectId, asset, branch: this.#ctx.branch, ...(side === undefined ? {} : { side }) });
    this.#verdicts.set(asset, { v, at: now });
    return v;
  }

  #now(): number {
    return (this.#o.now ?? Date.now)();
  }

  /** The pinned font files of template `asset`'s families the Lottie worker does not hold yet (`fonts.url`, checked against their SHA-256); one that cannot be had is left out (the worker's measurer refuses the text). */
  async #fonts(asset: string): Promise<Array<[string, Uint8Array]>> {
    const families = new Set(this.#o.assets?.[asset]?.fontFamilies ?? []);
    if (families.size === 0) return [];
    let pins: Record<string, { family?: string; sha256?: string }> = {};
    try {
      pins = (JSON.parse(this.#o.fontPins ?? "{}") as { pins?: typeof pins }).pins ?? {};
    } catch {
      return [];
    }
    const rpc = this.#ctx.rpc as unknown as { fontsUrl?(p: { projectId: string; sha256: string; branch: string }): Promise<{ url: string }> };
    const out: Array<[string, Uint8Array]> = [];
    for (const pin of Object.values(pins)) {
      const sha = pin.sha256;
      if (sha === undefined || pin.family === undefined || !families.has(pin.family) || this.#fontsSent.has(sha) || out.some(([s]) => s === sha)) continue;
      const held = this.#fontBytes.get(sha);
      if (held !== undefined) {
        out.push([sha, held]);
        continue;
      }
      if ((this.#fontRetryAt.get(sha) ?? 0) > Date.now()) continue;
      try {
        const { url } = await rpc.fontsUrl!({ projectId: this.#ctx.projectId, sha256: sha, branch: this.#ctx.branch });
        const bytes = await (this.#o.fetchBytes ?? fetchBytes)(url);
        if (hex(await crypto.subtle.digest("SHA-256", bytes as BufferSource)) !== sha) throw new Error("the bytes are not the pin's");
        this.#fontBytes.set(sha, bytes);
        this.#fontRetryAt.delete(sha);
        out.push([sha, bytes]);
      } catch {
        // Left out (the text slot's own refusal names it), and not asked again before FONT_RETRY_MS.
        this.#fontRetryAt.set(sha, Date.now() + FONT_RETRY_MS);
      }
    }
    return out;
  }

  /** The bytes of every `{asset}` value of a graphic's slots (held per asset), for the worker's image slots. */
  async #slotBytes(slots: Readonly<Record<string, unknown>> | undefined): Promise<Array<[string, Uint8Array]>> {
    const out: Array<[string, Uint8Array]> = [];
    for (const v of Object.values(slots ?? {})) {
      const asset = typeof v === "object" && v !== null && typeof (v as { asset?: unknown }).asset === "string" ? (v as { asset: string }).asset : undefined;
      if (asset === undefined || out.some(([a]) => a === asset)) continue;
      let bytes = this.#slotImages.get(asset);
      if (bytes === undefined) {
        try {
          bytes = await this.#ctx.bytes.readAll({ projectId: this.#ctx.projectId, asset, branch: this.#ctx.branch });
          this.#slotImages.set(asset, bytes);
        } catch {
          continue;
        }
      }
      out.push([asset, bytes]);
    }
    return out;
  }

  /** `frame` written as it is (`lottie/upload.ts`) into the layer's upload texture (a new one when its size changed), handed over straight under `key`. */
  #upload(path: string, key: string, frame: FrameReply): UploadTexture {
    const device = this.#gpu().device();
    const u = lottieUpload(frame);
    let t = this.#uploads.get(path);
    if (t === undefined || t.width !== frame.width || t.height !== frame.height) {
      t?.texture.destroy();
      t = { texture: device.createTexture(u.texture), width: frame.width, height: frame.height };
      this.#uploads.set(path, t);
    }
    const picture = writeLottieFrame(device.queue, t.texture, frame);
    this.#gpu().importTexture(key, t.texture, picture.size.width, picture.size.height, picture.display.width, picture.display.height, "srgb", picture.premultiplied);
    return t.texture;
  }

  report(): ProviderReport {
    return { ingest: measured ?? "planes", adapter: this.#adapter, lottie: lottieSource(this.#lottie !== undefined), ...(this.#lottie === undefined ? {} : { lottieDraws: { ...this.#lottieDraws } }) };
  }

  close(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#pool.close();
    this.#lottie?.close();
    for (const u of this.#uploads.values()) u.texture.destroy();
    this.#uploads.clear();
    void this.#queue.finally(() => {
      if (this.#c !== undefined) freeQuietly(this.#c);
      this.#c = undefined;
    });
  }
}

/** Frees `c`; one a failed render left borrowed is let go. */
function freeQuietly(c: WasmCompositor): void {
  try {
    c.free();
  } catch {
    // Borrowed by the render that failed.
  }
}

async function fetchBytes(url: string): Promise<Uint8Array> {
  const origin = (globalThis as { location?: { origin: string } }).location?.origin ?? "http://localhost";
  const res = await fetch(new URL(url, origin));
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return new Uint8Array(await res.arrayBuffer());
}

/** A compositor on `o.canvas`, warmed; `taken` is told once the canvas is its (review B1). A compositor that fails is freed. */
async function openOn(o: CompositorOptions, taken: (() => void) | undefined): Promise<WasmCompositor> {
  const c = await o.glue.Compositor.open(o.canvasFormat);
  try {
    c.attachCanvas(o.canvas);
    taken?.();
    await c.warm();
    return c;
  } catch (e) {
    freeQuietly(c);
    throw e;
  }
}

function adapterOf(c: WasmCompositor): Adapter {
  const a = JSON.parse(c.adapterJson()) as { vendor?: number; device?: number; name?: string };
  return { vendor: a.vendor ?? 0, device: a.device ?? 0, description: a.name ?? "" };
}

/** For tests: forget the measured ingest, or set it. */
export function resetMeasuredIngest(to?: Ingest): void {
  measured = to;
}
