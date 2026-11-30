/**
 * The render worker (6F Decisions 5, 6): the page's canvas, transferred as an `OffscreenCanvas`,
 * the providers that draw on it, and the audio feeder (`AudioDecoder`, the PCM rings) run here;
 * the session, the scheduler (`getOutputTimestamp`, Element Timing) and the `AudioWorkletNode`
 * stay on the main thread. The worker calls the page's `PreviewRpc` back across the same port
 * (`rpc/port.ts`).
 *
 * **Providers** ([`WORKER_PROVIDERS`]): `compositor` (6F Task 9, `compositor-provider.ts`:
 * `fin-wasm`'s WebGPU compositor on this canvas, the decoder pool, the rasters and, behind
 * `LOTTIE_CLIENT`, the Lottie worker), which the player picks first (`provider.ts`
 * `PROVIDER_ORDER`), and `serverFrames`. A canvas has one context kind: the 2D surface is taken
 * only when a provider first shows an image on it, so the compositor can take WebGPU's; once it
 * has, a later server-frames provider shows its images through a compositor of its own
 * ([`gpuSurface`]).
 *
 * **The presentation probe** measures the main thread's DOM paint (6F Task 15): the worker's
 * canvas reaches the screen in the same compositor frame as a DOM change made in the rAF that
 * asked for the picture only when the worker has drawn it by then. The player therefore asks for
 * a frame in its rAF and counts a draw as on time when it lands before that rAF's
 * `displayAtMs`; one later is reported late (`PlayerReport.frames.late`), never hidden.
 *
 * Messages (`{rw: …}`, beside the RPC bridge's `{rpc: …}`): main → worker `hello`, `canvas`,
 * `open {name, ctx}`, `draw {pid, req}`, `close {pid}`, `audioPlan {json, assets}`,
 * `audioPlayhead {t}`, `audioAhead {module, sample}`, `audioClose`; worker → main `reply {id,
 * value | error}`, `notice`, `changed` (a provider's `onChanged`), `worklet {msg, transfer?}` (a message for the `AudioWorkletNode`'s
 * port: the main thread forwards it).
 */
import { AudioFeeder, type AudioPlanLike } from "./audio/feeder.ts";
import { MixAhead } from "./audio/mix-ahead.ts";
import { instantiate, type SourceRing } from "./audio/worklet.ts";
import { proxyOpusTrack, type ProxyDemuxLike, sourcesFor } from "./audio/sources.ts";
import { type CompositorGlue, type CompositorOptions, CompositorProvider } from "./compositor-provider.ts";
import { proxyCodecHere } from "./probe.ts";
import { ServerFrames } from "./fallback/server-frames.ts";
import { compileMain, type RasterWorkerLike } from "./raster-host.ts";
import type { DrawRequest, Drawn, FrameProvider, ProviderContext, ProviderFactory, ProviderName, ProviderReport, Surface } from "./provider.ts";
import { portRpc, servePort } from "./rpc/port.ts";
import { CapUrls } from "./session/cap-urls.ts";
import { type FinErrorLike, isFinError, type PreviewRpc } from "./session/rpc.ts";

/** What the main thread tells the worker about the provider it opens. */
export interface OpenContext {
  readonly projectId: string;
  readonly branch: string;
  readonly timeline: string;
  readonly fps: string;
  readonly end?: string;
  /** Each asset's kind and a video's display size (the compositor provider's), from the project at mount. */
  readonly assets?: ProviderContext["assets"];
  /** `project.fonts` as JSON (the Lottie text slots' pins). */
  readonly fontPins?: string;
  /** Time each composite on the GPU (`ProviderContext.gpuTiming`). */
  readonly gpuTiming?: boolean;
}

/** The compositor provider on the transferred canvas (`compositor-provider.ts`). */
async function compositor(ctx: ProviderContext): Promise<FrameProvider> {
  const gpu = (globalThis as { navigator?: { gpu?: { getPreferredCanvasFormat(): string } } }).navigator?.gpu;
  if (ctx.canvas === undefined || gpu === undefined) throw { code: "PREVIEW_UNSUPPORTED", message: "the compositor needs WebGPU and the transferred canvas", details: { missing: ["webgpu"] } };
  const g = (await wasm()) as unknown as CompositorGlue;
  return CompositorProvider.open(ctx, await compositorOptions(ctx, ctx.canvas, gpu.getPreferredCanvasFormat(), g));
}

/**
 * The compositor provider's options: the canvas, the project's assets and fonts, the Lottie and
 * raster workers (one compile of the main build for both), and the probed proxy codec (Decision 8).
 */
export async function compositorOptions(ctx: Pick<ProviderContext, "assets" | "fontPins" | "gpuTiming">, canvas: OffscreenCanvas, canvasFormat: string, glue: CompositorGlue): Promise<CompositorOptions> {
  const main = new URL("./wasm/fin_wasm_bg.wasm", import.meta.url);
  let compiled: Promise<WebAssembly.Module> | undefined;
  const module = (): Promise<WebAssembly.Module> => (compiled ??= compileMain(main).catch((e: unknown) => ((compiled = undefined), Promise.reject(e))));
  return {
    glue,
    canvas,
    canvasFormat,
    ...(ctx.assets === undefined ? {} : { assets: ctx.assets }),
    ...(ctx.fontPins === undefined ? {} : { fontPins: ctx.fontPins }),
    ...(ctx.gpuTiming === true ? { gpuTiming: true } : {}),
    lottieModule: module,
    lottieWorker: () => new Worker(new URL("./lottie/worker.js", import.meta.url), { type: "module" }),
    rasterModule: module,
    rasterWorker: () => new Worker(new URL("./raster-worker.js", import.meta.url), { type: "module" }) as unknown as RasterWorkerLike,
    codec: await proxyCodecHere(),
  };
}

/** The providers this build's worker has. */
export const WORKER_PROVIDERS: Partial<Record<ProviderName, ProviderFactory>> = {
  compositor,
  serverFrames: async (ctx) => new ServerFrames(ctx),
};

interface PortLike {
  postMessage(m: unknown, transfer?: Transferable[]): void;
  addEventListener(type: "message", f: (e: MessageEvent) => void): void;
  removeEventListener(type: "message", f: (e: MessageEvent) => void): void;
  start?(): void;
}

export interface WorkerOptions {
  readonly providers?: Partial<Record<ProviderName, ProviderFactory>>;
  /** The surface providers draw on (default: the transferred canvas's 2D context). */
  readonly surface?: () => Surface;
  /** Opens the compositor a surface over a canvas WebGPU holds shows its images through (tests; default `fin-wasm`'s). */
  readonly gpuShow?: () => Promise<ShowCompositor>;
  /** The HTTP origin capability URLs are relative to (default `location.origin`). */
  readonly origin?: string;
}

type Rw = { rw: string; id?: number } & Record<string, unknown>;

/** A 2D surface over a transferred canvas: each image scaled to the whole canvas (the context taken on the first image). */
export function canvasSurface(canvas: { width: number; height: number; getContext(k: "2d"): unknown }): Surface {
  type G = { drawImage(img: unknown, x: number, y: number, w: number, h: number): void } | null;
  let g: G | undefined;
  return {
    get width() {
      return canvas.width;
    },
    get height() {
      return canvas.height;
    },
    show(img) {
      g ??= canvas.getContext("2d") as G;
      g?.drawImage(img, 0, 0, canvas.width, canvas.height);
    },
  };
}

/** One full-canvas image layer of `asset` (a server frame shown through the compositor). */
function showPlan(asset: string, width: number, height: number): string {
  const layer = { item: "shown", kind: "image", track: "V1", local: "0", source: { asset, time: "0" }, transform: { position: [0, 0], scale: [1, 1], rotation: 0, anchor: [0.5, 0.5] }, crop: { left: 0, right: 0, top: 0, bottom: 0 }, opacity: 1, blend: "normal" };
  return JSON.stringify({ timeline: "shown", t: "0", resolution: { width, height }, layers: [layer] });
}

/** What a surface uses of a compositor of its own. */
export interface ShowCompositor {
  attachCanvas(c: OffscreenCanvas): void;
  importBitmap(key: string, b: unknown, colour: string, w: number, h: number): Promise<void>;
  renderToCanvas(planJson: string): Promise<unknown>;
  free(): void;
}

/** A surface that can let go of what it holds. */
type ClosableSurface = Surface & { close(): void };

/**
 * A surface over a canvas WebGPU already holds (a compositor provider took it): each image (an
 * `ImageBitmap`) copied into a compositor of its own and drawn over the whole canvas. Opened on the
 * first image; one image at a time, the latest kept while one draws; a failure leaves the last
 * good frame up (spec §12), and the compositor that failed is freed before another is opened.
 * `close` frees it.
 */
export function gpuSurface(canvas: OffscreenCanvas, open: () => Promise<ShowCompositor>): ClosableSurface {
  let c: Promise<ShowCompositor> | undefined;
  let busy = false;
  let next: unknown;
  let closed = false;
  const drop = (): void => {
    const was = c;
    c = undefined;
    void was?.then((x) => {
      try {
        x.free();
      } catch {
        // Borrowed by the call that failed.
      }
    }, () => undefined);
  };
  const draw = async (img: unknown): Promise<void> => {
    busy = true;
    try {
      c ??= open().then((x) => {
        try {
          x.attachCanvas(canvas);
        } catch (e) {
          try {
            x.free();
          } catch {
            // Borrowed by the call that failed.
          }
          throw e;
        }
        return x;
      });
      const k = await c;
      await k.importBitmap("shown", img, "srgb", 0, 0);
      await k.renderToCanvas(showPlan("shown", canvas.width, canvas.height));
    } catch {
      drop();
    } finally {
      busy = false;
    }
    if (next !== undefined && !closed) {
      const n = next;
      next = undefined;
      void draw(n);
    }
  };
  return {
    get width() {
      return canvas.width;
    },
    get height() {
      return canvas.height;
    },
    show(img) {
      if (closed) return;
      if (busy) next = img;
      else void draw(img);
    },
    close() {
      closed = true;
      next = undefined;
      drop();
    },
  };
}

/**
 * The surfaces providers draw on over the transferred canvas (review B1). A canvas has one context
 * kind: until a compositor provider has taken its WebGPU context (`taken`, said once its compositor
 * has attached, even if it then fails to open), a provider gets the 2D surface; after, a
 * [`gpuSurface`] of its own, opened through `open`.
 */
export class CanvasSurfaces {
  readonly #canvas: () => OffscreenCanvas | undefined;
  readonly #open: () => Promise<ShowCompositor>;
  #taken = false;

  constructor(canvas: () => OffscreenCanvas | undefined, open: () => Promise<ShowCompositor>) {
    this.#canvas = canvas;
    this.#open = open;
  }

  /** A compositor holds the canvas's WebGPU context now. */
  taken(): void {
    this.#taken = true;
  }

  surface(): Surface & { close?(): void } {
    const cv = this.#canvas();
    if (cv === undefined) return { width: 0, height: 0, show: () => undefined };
    return this.#taken ? gpuSurface(cv, this.#open) : canvasSurface(cv as never);
  }
}

const errorOf = (e: unknown): FinErrorLike => (isFinError(e) ? { code: e.code, message: e.message, details: e.details ?? {}, ...(e.fix === undefined ? {} : { fix: e.fix }) } : { code: "INTERNAL", message: String((e as Error)?.message ?? e), details: { where: "renderWorker" } });

/** The worker's side: providers, the canvas and the audio feeder, served on `port`. */
export function serveRenderWorker(port: PortLike, o: WorkerOptions = {}): () => void {
  const rpc = portRpc(port);
  const providers = o.providers ?? WORKER_PROVIDERS;
  const origin = o.origin ?? (globalThis as { location?: { origin: string } }).location?.origin ?? "http://localhost";
  const caps = new CapUrls({ rpc, baseUrl: origin });
  const open = new Map<number, FrameProvider>();
  let canvas: OffscreenCanvas | undefined;
  const surfaces = new CanvasSurfaces(
    () => canvas,
    o.gpuShow ?? (async () => ((await wasm()) as unknown as { Compositor: { open(f: string): Promise<ShowCompositor> } }).Compositor.open(navigator.gpu.getPreferredCanvasFormat())),
  );
  /** Each open provider's surface, closed with it. */
  const surfaceOf = new Map<number, Surface & { close?(): void }>();
  let audio: WorkerAudio | undefined;
  let pids = 0;
  const reply = (id: number | undefined, value: unknown): void => port.postMessage({ rw: "reply", id, value });
  const fail = (id: number | undefined, e: unknown): void => port.postMessage({ rw: "reply", id, error: errorOf(e) });
  const notice = (n: FinErrorLike): void => port.postMessage({ rw: "notice", notice: errorOf(n) });
  const surface = (): Surface & { close?(): void } => o.surface?.() ?? surfaces.surface();
  const onMessage = async (e: MessageEvent): Promise<void> => {
    const m = e.data as Rw;
    if (m === null || typeof m !== "object" || typeof m.rw !== "string") return;
    try {
      switch (m.rw) {
        case "hello":
          return reply(m.id, Object.keys(providers).filter((k) => providers[k as ProviderName] !== undefined));
        case "canvas":
          canvas = m.canvas as OffscreenCanvas;
          return reply(m.id, true);
        case "open": {
          const make = providers[m.name as ProviderName];
          if (make === undefined) throw { code: "INTERNAL", message: `this render worker has no ${String(m.name)} provider`, details: { where: "renderWorker", provider: m.name } };
          const ctx = m.ctx as OpenContext;
          const s = surface();
          let p: FrameProvider;
          try {
            p = await make({ ...ctx, rpc, bytes: caps, surface: s, onNotice: notice, onCanvasTaken: () => surfaces.taken(), onChanged: () => port.postMessage({ rw: "changed" }), ...(canvas === undefined ? {} : { canvas }) } as ProviderContext);
          } catch (err) {
            s.close?.();
            throw err;
          }
          const pid = ++pids;
          open.set(pid, p);
          surfaceOf.set(pid, s);
          return reply(m.id, { pid, report: p.report() });
        }
        case "draw": {
          const p = open.get(m.pid as number);
          if (p === undefined) throw { code: "INTERNAL", message: "draw on a closed provider", details: { pid: m.pid } };
          // Timed here, both providers alike: the canvas commits with the task that posts the
          // reply (or later), so the send to the commit takes at least this (the canvas hold).
          const t0 = performance.now();
          const d = await p.draw(m.req as DrawRequest);
          const report = p.report();
          return reply(m.id, { drawn: { ...d, workMs: performance.now() - t0 }, report });
        }
        case "close":
          open.get(m.pid as number)?.close();
          open.delete(m.pid as number);
          surfaceOf.get(m.pid as number)?.close?.();
          surfaceOf.delete(m.pid as number);
          return;
        case "audioPlan":
          audio ??= new WorkerAudio(port, rpc as PreviewRpc, caps, m.target as AudioTarget, notice);
          return reply(m.id, await audio.setPlan(m.json as string, m.t as number));
        case "audioPlayhead":
          return audio?.setPlayhead(m.t as number, m.at as number | undefined);
        case "audioAhead":
          return reply(m.id, audio?.mixAhead(m.module as WebAssembly.Module, m.json as string, m.sample as number) ?? false);
        case "audioClose":
          audio?.close();
          audio = undefined;
          return;
      }
    } catch (err) {
      fail(m.id, err);
    }
  };
  const listener = (e: MessageEvent): void => void onMessage(e);
  port.addEventListener("message", listener);
  port.start?.();
  return () => {
    port.removeEventListener("message", listener);
    for (const p of open.values()) p.close();
    open.clear();
    for (const s of surfaceOf.values()) s.close?.();
    surfaceOf.clear();
    audio?.close();
  };
}

// ---- The audio feeder, in the worker ----

/** Which project the audio is read from, and each asset's audio as the snapshot holds it. */
export interface AudioTarget {
  readonly projectId: string;
  readonly branch: string;
  readonly assets: Readonly<Record<string, { readonly channels: number; readonly video: boolean }>>;
}

const ringsOf = (sources: readonly SourceRing[]) => sources.map((s) => ({ asset: s.asset, channels: s.channels, spans: s.spans.map((x) => x.buffer) }));

/** Not a literal: `dist/wasm/`'s glue, which the type check never sees. */
const WASM_GLUE: string = "./wasm/fin_wasm.js";

class WorkerAudio {
  readonly #feeder: AudioFeeder;
  readonly #port: PortLike;
  #sources: SourceRing[] = [];
  #ahead: MixAhead | undefined;
  readonly #closed = new AbortController();

  constructor(port: PortLike, rpc: PreviewRpc, caps: CapUrls, target: AudioTarget, onNotice: (n: FinErrorLike) => void) {
    this.#port = port;
    const decoding = typeof AudioDecoder === "function" ? { decoder: (init: unknown) => new AudioDecoder(init as AudioDecoderInit) as never, chunk: (c: unknown) => new EncodedAudioChunk(c as EncodedAudioChunkInit) } : undefined;
    const closed = this.#closed.signal;
    const open = sourcesFor({ rpc, caps, projectId: target.projectId, branch: target.branch, assets: target.assets, ...(decoding === undefined ? {} : { decoding }), onNotice, proxyAudio: (asset, making) => proxyAudio(rpc, caps, target, asset, closed, making) });
    this.#feeder = new AudioFeeder({
      open: (asset, signal, making) => open(asset, signal, making),
      onNotice,
      onSpans: (asset, spans) => this.#post({ type: "spans", asset, spans: spans.map((s) => s.buffer) }),
      onSource: (s) => {
        this.#sources.push(s);
        this.#post({ type: "source", asset: s.asset, channels: s.channels, spans: s.spans.map((x) => x.buffer) });
      },
    });
  }

  #post(msg: unknown): void {
    this.#port.postMessage({ rw: "worklet", msg });
  }

  /**
   * The plan's sources (those open within the grace), as the worklet's `plan` message takes them,
   * with the rings filled around timeline second `t` first: the mixer's first quantum reads them.
   */
  async setPlan(json: string, t: number): Promise<unknown> {
    const plan = JSON.parse(json) as AudioPlanLike;
    this.#sources = await this.#feeder.setPlan(plan);
    this.#feeder.setPlayhead(t);
    await this.#feeder.pump();
    return ringsOf(this.#sources);
  }

  /** The playhead (timeline seconds) and the timeline sample the worklet has reached (mix-ahead pumps to it). */
  setPlayhead(t: number, at?: number): void {
    this.#feeder.setPlayhead(t);
    void this.#feeder.pump();
    if (this.#ahead !== undefined && at !== undefined) this.#ahead.pump(at);
  }

  /** Decision 14's switch: the same mixer here, 100 ms ahead; the worklet copies its output. */
  mixAhead(module: WebAssembly.Module, json: string, sample: number): boolean {
    this.#ahead ??= new MixAhead(instantiate(module));
    this.#ahead.load(json, this.#sources, sample);
    this.#ahead.pump(sample, 64);
    this.#post({ type: "play", out: this.#ahead.out.buffer, at: sample });
    return true;
  }

  close(): void {
    this.#closed.abort();
    this.#feeder.close();
  }
}

interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  ProxyDemux: new (len: number) => ProxyDemuxLike & { free(): void };
}
let glue: Promise<Glue> | undefined;
function wasm(): Promise<Glue> {
  return (glue ??= (async () => {
    const g = (await import(new URL(WASM_GLUE, import.meta.url).href)) as Glue;
    await g.default({ module_or_path: new URL("./wasm/fin_wasm_bg.wasm", import.meta.url) });
    return g;
  })());
}

/**
 * A video asset's Opus track: its `540` proxy (`media.proxy`, `wait: false`), demuxed by `fin-wasm`.
 * No codec is named: the Opus track is the same in either proxy, so the server's own choice (the
 * one `fin media proxy` makes: H.264 where a hardware encoder exists, 6F Task 24) is ready soonest.
 * While none is ready it calls `making` at each ask (the caller tells it once) and asks again in 1 s.
 */
export async function proxyAudio(rpc: Pick<PreviewRpc, "mediaProxy">, caps: Pick<CapUrls, "readRangeSized" | "readRange">, t: AudioTarget, asset: string, signal: AbortSignal, making?: (job?: string | null) => void) {
  for (;;) {
    signal.throwIfAborted();
    const p = await rpc.mediaProxy({ projectId: t.projectId, asset, branch: t.branch, tier: "540", wait: false });
    if (p.state === "ready") {
      const target = { key: p.key, file: "proxy.mp4" };
      const { total } = await caps.readRangeSized(target, 0, 1);
      const g = await wasm();
      return proxyOpusTrack(new g.ProxyDemux(total), total, (from, to, signal) => caps.readRange(target, from, to, signal));
    }
    making?.(p.job);
    await new Promise((r) => setTimeout(r, 1_000));
  }
}

// ---- The main thread's side ----

/** A provider in the render worker, driven from the main thread. */
class RemoteProvider implements FrameProvider {
  readonly name: ProviderName;
  readonly #client: RenderWorkerClient;
  readonly #pid: number;
  #report: ProviderReport;

  constructor(client: RenderWorkerClient, name: ProviderName, pid: number, report: ProviderReport) {
    this.#client = client;
    this.name = name;
    this.#pid = pid;
    this.#report = report;
  }

  async draw(r: DrawRequest): Promise<Drawn> {
    const v = (await this.#client.request({ rw: "draw", pid: this.#pid, req: r })) as { drawn: Drawn; report: ProviderReport };
    this.#report = v.report;
    return v.drawn;
  }

  report(): ProviderReport {
    return this.#report;
  }

  close(): void {
    this.#client.send({ rw: "close", pid: this.#pid });
  }
}

/** The main thread's handle on a render worker's port: its RPC served, its providers and audio. */
export class RenderWorkerClient {
  readonly #port: PortLike;
  readonly #stop: () => void;
  readonly #waiting = new Map<number, { ok(v: unknown): void; err(e: unknown): void }>();
  #next = 1;
  onNotice: (n: FinErrorLike) => void = () => undefined;
  onWorklet: (msg: unknown) => void = () => undefined;
  /** A provider would draw the current frame differently now (`ProviderContext.onChanged`). */
  onChanged: () => void = () => undefined;
  readonly #listener: (e: MessageEvent) => void;

  constructor(port: PortLike, rpc: Partial<PreviewRpc>) {
    this.#port = port;
    this.#stop = servePort(port, rpc as Record<string, unknown>);
    this.#listener = (e) => {
      const m = e.data as Rw;
      if (m === null || typeof m !== "object") return;
      if (m.rw === "notice") return this.onNotice(m.notice as FinErrorLike);
      if (m.rw === "changed") return this.onChanged();
      if (m.rw === "worklet") return this.onWorklet(m.msg);
      if (m.rw !== "reply") return;
      const w = this.#waiting.get(m.id!);
      if (w === undefined) return;
      this.#waiting.delete(m.id!);
      if ("error" in m) w.err(m.error);
      else w.ok(m.value);
    };
    port.addEventListener("message", this.#listener);
    port.start?.();
  }

  request(m: Rw, transfer: Transferable[] = []): Promise<unknown> {
    const id = this.#next++;
    return new Promise((ok, err) => {
      this.#waiting.set(id, { ok, err });
      this.#port.postMessage({ ...m, id }, transfer);
    });
  }

  send(m: Rw, transfer: Transferable[] = []): void {
    this.#port.postMessage(m, transfer);
  }

  /** The providers the worker has. */
  async providers(): Promise<ProviderName[]> {
    return (await this.request({ rw: "hello" })) as ProviderName[];
  }

  async canvas(c: OffscreenCanvas): Promise<void> {
    await this.request({ rw: "canvas", canvas: c }, [c as unknown as Transferable]);
  }

  async provider(name: ProviderName, ctx: OpenContext): Promise<FrameProvider> {
    const v = (await this.request({ rw: "open", name, ctx })) as { pid: number; report: ProviderReport };
    return new RemoteProvider(this, name, v.pid, v.report);
  }

  close(): void {
    this.#port.removeEventListener("message", this.#listener);
    this.#stop();
    for (const w of this.#waiting.values()) w.err({ code: "PREVIEW_SESSION_CLOSED", message: "the player closed", details: {} });
    this.#waiting.clear();
  }
}

// The worker's entry: loaded as a module worker, it serves its own scope.
const scope = globalThis as unknown as { WorkerGlobalScope?: unknown; postMessage?: unknown; addEventListener?: unknown };
if (typeof scope.WorkerGlobalScope === "function" && globalThis instanceof (scope.WorkerGlobalScope as new () => object)) {
  serveRenderWorker(globalThis as unknown as PortLike);
}
