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
  setPicture(asset: string, width: number, height: number, colour: string, rgba: Uint8Array): void;
  importTexture(asset: string, texture: unknown, width: number, height: number, displayWidth: number, displayHeight: number, colour: string, premultiplied: boolean): void;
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
/** What the Lottie upload uses of a `GPUDevice`. */
export interface GpuDeviceLike {
  readonly queue: Parameters<typeof writeLottieFrame>[0];
  createTexture(d: ReturnType<typeof lottieUpload>["texture"]): { destroy(): void };
}

/** What the provider loads of `fin-wasm`'s main build. */
export interface CompositorGlue {
  Compositor: { open(canvasFormat: string): Promise<WasmCompositor> };
  ProxyDemux: new (len: number) => DemuxLike;
  SourceFrames: new (tableBin: Uint8Array) => SourceFramesLike;
  rasterImage(bytes: Uint8Array): { width: number; height: number; colour: string; rgba: Uint8Array };
}

/** What the provider is opened with beyond the render worker's context. */
export interface CompositorOptions {
  readonly glue: CompositorGlue;
  readonly canvas: OffscreenCanvas;
  /** `navigator.gpu.getPreferredCanvasFormat()`. */
  readonly canvasFormat: string;
  /** Each asset's kind and, for video, its display size (the project at open). */
  readonly assets?: Readonly<Record<string, { readonly kind: string; readonly display?: { readonly width: number; readonly height: number } }>>;
  /** `project.fonts` as JSON (the Lottie text slots' pins). */
  readonly fontPins?: string;
  /** The compiled main build for the Lottie worker (`raster-host.ts` `compileMain`); only when `LOTTIE_CLIENT`. */
  readonly lottieModule?: () => Promise<WebAssembly.Module>;
  readonly lottieWorker?: () => Worker;
  /** Default `LOTTIE_CLIENT`. */
  readonly lottie?: boolean;
  /** The Lottie host to use (tests); default one on `lottieModule` and `lottieWorker`. */
  readonly lottieHost?: Pick<LottieHost, "draw" | "close">;
}

interface Layer extends PlanLayerLike {
  readonly source?: { readonly asset: string; readonly time: string } | undefined;
  readonly graphic?: ({ readonly asset: string } & Record<string, unknown>) | undefined;
  readonly transform?: { readonly scale?: readonly [number, number] } | undefined;
}

/** The ingest this worker measured (once per render worker: the browser and OS do not change). */
let measured: Ingest | undefined;

const parseQ = (s: string): { num: number; den: number } => {
  const [n, d = "1"] = s.split("/");
  return { num: Number(n), den: Number(d) };
};

function flatten(layers: readonly PlanLayerLike[], out: Layer[] = []): Layer[] {
  for (const l of layers) {
    out.push(l as Layer);
    if (l.children !== undefined) flatten(l.children, out);
  }
  return out;
}

const finError = (e: unknown): FinErrorLike | undefined => (typeof e === "object" && e !== null && typeof (e as FinErrorLike).code === "string" ? (e as FinErrorLike) : undefined);

export class CompositorProvider implements FrameProvider {
  readonly name = "compositor" as const;
  readonly #ctx: ProviderContext;
  readonly #o: CompositorOptions;
  #c: WasmCompositor;
  #adapter: Adapter;
  readonly #pool: DecoderPool;
  readonly #images = new Map<string, { width: number; height: number; colour: string; rgba: Uint8Array } | FinErrorLike>();
  readonly #lottie: Pick<LottieHost, "draw" | "close"> | undefined;
  readonly #verdicts = new Map<string, TemplateVerdict>();
  /** Lottie textures by item, destroyed when replaced. */
  readonly #textures = new Map<string, { destroy(): void }>();
  #queue: Promise<unknown> = Promise.resolve();
  #last: { seq: number; time: string | null; frame: number | null } = { seq: -1, time: null, frame: null };
  #closed = false;

  private constructor(ctx: ProviderContext, o: CompositorOptions, c: WasmCompositor, lottie: Pick<LottieHost, "draw" | "close"> | undefined) {
    this.#ctx = ctx;
    this.#o = o;
    this.#c = c;
    this.#adapter = adapterOf(c);
    this.#lottie = lottie;
    this.#pool = new DecoderPool({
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

  /** Opens WebGPU on `o.canvas`, warms the pipelines and, when `LOTTIE_CLIENT`, the Lottie host. */
  static async open(ctx: ProviderContext, o: CompositorOptions): Promise<CompositorProvider> {
    const c = await openOn(o);
    const on = o.lottie ?? LOTTIE_CLIENT;
    let host: Pick<LottieHost, "draw" | "close"> | undefined = on ? o.lottieHost : undefined;
    if (on && host === undefined) {
      if (o.lottieModule === undefined || o.lottieWorker === undefined) throw { code: "INTERNAL", message: "client Lottie needs the compiled module and the Lottie worker", details: { where: "compositorProvider" } };
      const spawn = o.lottieWorker;
      host = new LottieHost({ module: await o.lottieModule(), spawn: () => spawn() as never, enabled: true });
    }
    return new CompositorProvider(ctx, o, c, host);
  }

  draw(r: DrawRequest): Promise<Drawn> {
    const run = this.#queue.then(() => this.#draw(r));
    this.#queue = run.catch(() => undefined);
    return run;
  }

  async #draw(r: DrawRequest): Promise<Drawn> {
    if (this.#closed) throw { code: "INTERNAL", message: "draw on a closed provider", details: { where: "compositorProvider" } };
    // Never an older request after a newer one.
    if (r.seq < this.#last.seq) return { seq: r.seq, time: this.#last.time, frame: this.#last.frame, stale: true, skipped: [] };
    const plan = JSON.parse(r.planJson) as FramePlanLike;
    const skips: Skipped[] = [];
    const skip = (l: Layer, code: string, details: Record<string, unknown>): void => void skips.push({ at: plan.t, item: l.item, kind: l.kind, code, details });
    const lottieDrawn = new Set<string>();
    for (const l of flatten(plan.layers)) {
      if (l.kind === "clip" && l.source !== undefined) await this.#clip(l, r, skip);
      else if (l.kind === "image" && l.source !== undefined && this.#kind(l.source.asset) !== "svg") await this.#image(l, skip);
      else if (l.kind === "graphic" && l.graphic !== undefined && this.#lottie !== undefined && (await this.#graphic(l, skip))) lottieDrawn.add(l.item);
    }
    const look = skipsFor(plan, {
      assetKind: (a) => this.#kind(a),
      proxy: () => "ready",
      svgVerdict: () => undefined,
      lottieRaster: (item) => lottieDrawn.has(item),
    });
    for (const s of look) if (!skips.some((x) => x.item === s.item)) skips.push(s);
    const drawn = await this.#c.renderToCanvas(r.planJson);
    // The compositor's own skips (a layer with no picture, a part it draws without), under the look's codes.
    for (const s of drawn.skipped) {
      if (s.drawn !== true && skips.some((x) => x.item === s.item && x.drawn !== true)) continue;
      skips.push({ at: plan.t, item: s.item, kind: s.kind, code: s.code, details: s.details, ...(s.drawn === true ? { drawn: true } : {}) });
    }
    this.#last = { seq: r.seq, time: r.time, frame: r.frame };
    return { seq: r.seq, time: r.time, frame: r.frame, stale: false, skipped: skips };
  }

  #kind(asset: string): string | undefined {
    return this.#o.assets?.[asset]?.kind;
  }

  async #clip(l: Layer, r: DrawRequest, skip: (l: Layer, code: string, d: Record<string, unknown>) => void): Promise<void> {
    const asset = l.source!.asset;
    const a = await this.#pool.seek(asset, parseQ(l.source!.time), { dragging: r.dragging, reader: l.item, tick: r.tick });
    if (a.frame === null) {
      if (a.reason === "proxyUnavailable") skip(l, "PROXY_UNAVAILABLE", { asset, tier: "1080" });
      return;
    }
    const frame = a.frame as FrameLike as unknown as VideoFrame;
    if (measured === undefined) await this.#measure(frame);
    await importFrame(this.#c, l.item, frame, measured!, this.#o.assets?.[asset]?.display);
  }

  /** The once-per-worker ingest measure; a device the copy lost is replaced. */
  async #measure(frame: VideoFrame): Promise<void> {
    const m = await measureIngest(this.#c, frame);
    measured = m.ingest;
    if (m.lost === true) {
      try {
        this.#c.free();
      } catch {
        // Borrowed by the render that failed.
      }
      this.#c = await openOn(this.#o);
      this.#adapter = adapterOf(this.#c);
    }
  }

  async #image(l: Layer, skip: (l: Layer, code: string, d: Record<string, unknown>) => void): Promise<void> {
    const asset = l.source!.asset;
    let held = this.#images.get(asset);
    if (held === undefined) {
      try {
        const bytes = await this.#ctx.bytes.readAll({ projectId: this.#ctx.projectId, asset, branch: this.#ctx.branch });
        held = this.#o.glue.rasterImage(bytes);
      } catch (e) {
        held = finError(e) ?? { code: "ORIGINALS_MISSING", message: `the image ${asset} could not be read`, details: { asset, reason: "io" } };
      }
      this.#images.set(asset, held);
    }
    if ("code" in held) return skip(l, held.code, { ...(held.details ?? {}) });
    this.#c.setPicture(l.item, held.width, held.height, held.colour, held.rgba);
  }

  /** A Lottie layer's frame onto a texture of the compositor's device; whether it was drawn. Refusals are the layer's skip. */
  async #graphic(l: Layer, skip: (l: Layer, code: string, d: Record<string, unknown>) => void): Promise<boolean> {
    const asset = l.graphic!.asset;
    const verdict = await this.#verdict(asset, undefined);
    const scale = Math.max(...(l.transform?.scale ?? [1, 1]).map(Math.abs), 1e-6);
    const job = (v: TemplateVerdict) => ({
      layer: l.item,
      asset,
      verdict: v,
      bytes: () => this.#ctx.bytes.readAll({ projectId: this.#ctx.projectId, asset, branch: this.#ctx.branch }),
      draw: { graphic: JSON.stringify(l.graphic), scale, pins: this.#o.fontPins ?? "{}" },
    });
    const got = await this.#lottie!.draw(job(verdict));
    if (!got.ok && got.error.code === "TEMPLATE_UNCHECKED" && got.error.details.reason === "sizeUnchecked") {
      this.#verdicts.delete(asset);
      await this.#verdict(asset, got.error.details.side as number | undefined);
    }
    if (!got.ok) {
      skip(l, got.error.code, { ...got.error.details });
      return false;
    }
    this.#upload(l.item, got.frame);
    return true;
  }

  async #verdict(asset: string, side: number | undefined): Promise<TemplateVerdict> {
    const had = this.#verdicts.get(asset);
    if (had !== undefined && had.state !== "checking") return had;
    const rpc = this.#ctx.rpc as unknown as { mediaTemplateVerdict(p: { projectId: string; asset: string; branch: string; side?: number }): Promise<TemplateVerdict> };
    const v = await rpc.mediaTemplateVerdict({ projectId: this.#ctx.projectId, asset, branch: this.#ctx.branch, ...(side === undefined ? {} : { side }) });
    this.#verdicts.set(asset, v);
    return v;
  }

  /** `frame` written as it is into a new `rgba8unorm` texture (`lottie/upload.ts`), handed over straight. */
  #upload(item: string, frame: FrameReply): void {
    const device = this.#c.device();
    const u = lottieUpload(frame);
    const texture = device.createTexture(u.texture);
    const picture = writeLottieFrame(device.queue, texture, frame);
    this.#c.importTexture(item, texture, picture.size.width, picture.size.height, picture.display.width, picture.display.height, "srgb", picture.premultiplied);
    this.#textures.get(item)?.destroy();
    this.#textures.set(item, texture);
  }

  report(): ProviderReport {
    return { ingest: measured ?? "planes", adapter: this.#adapter, lottie: lottieSource(this.#lottie !== undefined) };
  }

  close(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#pool.close();
    this.#lottie?.close();
    for (const t of this.#textures.values()) t.destroy();
    this.#textures.clear();
    void this.#queue.finally(() => {
      try {
        this.#c.free();
      } catch {
        // A failed render left it borrowed.
      }
    });
  }
}

async function openOn(o: CompositorOptions): Promise<WasmCompositor> {
  const c = await o.glue.Compositor.open(o.canvasFormat);
  c.attachCanvas(o.canvas);
  await c.warm();
  return c;
}

function adapterOf(c: WasmCompositor): Adapter {
  const a = JSON.parse(c.adapterJson()) as { vendor?: number; device?: number; name?: string };
  return { vendor: a.vendor ?? 0, device: a.device ?? 0, description: a.name ?? "" };
}

/** For tests: forget the measured ingest. */
export function resetMeasuredIngest(): void {
  measured = undefined;
}
