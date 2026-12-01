/**
 * The provider seam (6F Decisions 5, 6, 16, 23): what turns one evaluated frame plan into a
 * picture on the player's canvas. Per rAF the player asks its provider to `draw` the
 * scheduler's frame (the plan's JSON from `Session.frame`); the provider answers what is on the
 * canvas now and which layers it left out, with the codes `fin look` gives them (`LookSkipped`).
 *
 * Providers, in the order the player tries them ([`PROVIDER_ORDER`]):
 * - `compositor`: `fin-wasm`'s WebGPU compositor in the render worker, each layer's picture from
 *   the frame ring, a raster, a Lottie frame, or the compositor itself (a group), then
 *   `render_to_canvas` (6F Task 9: `compositor-provider.ts`, a factory in the render worker's
 *   table, `render-worker.ts` `WORKER_PROVIDERS`). Its skips come from [`skipsFor`].
 * - `serverFrames`: `media.previewFrames` (Decision 22), lossless WebP drawn onto the canvas
 *   (`fallback/server-frames.ts`); the server's look pipeline draws every layer, and its skips
 *   are the server's own `LookSkipped`s. The only provider before Batch C, and the fallback's
 *   scrub (Decision 23).
 *
 * A provider resolves every draw it can answer, also when it keeps the last good frame up
 * (`stale`); it rejects only with an error the player acts on (`GPU_DEVICE_LOST`: remount once,
 * then the fallback).
 */
import lottieClient from "./lottie/client.json" with { type: "json" };
import type { CapTarget } from "./session/cap-urls.ts";
import type { FinErrorLike, PreviewRpc } from "./session/rpc.ts";
import type { GpuTimeReport } from "./gpu-time.ts";
import type { FramePlanLike, PlanLayerLike } from "./notices.ts";

export type ProviderName = "compositor" | "serverFrames";

/** The order providers are tried in: the first the render worker has and that has not failed. */
export const PROVIDER_ORDER: readonly ProviderName[] = ["compositor", "serverFrames"];

export interface DrawRequest {
  /** Increases with every request: a provider never draws an older one after a newer one. */
  readonly seq: number;
  /** The render tick (the pool's `SeekOptions.tick`). */
  readonly tick: number;
  /** The exact time to show (the scheduler's `Tick.time`, or a seek's position). */
  readonly time: string;
  /** Its timeline frame. */
  readonly frame: number;
  /** `Session.frame(timeline, time)` as JSON. */
  readonly planJson: string;
  readonly dragging: boolean;
  /** Playback: answer at once with what is held, fetch ahead (rather than wait for this frame). */
  readonly playing: boolean;
  /**
   * The session's state the plan is of: a number the player bumps on every new state (a snapshot
   * or an applied record). A provider that holds pictures keys them by it; absent: one state.
   */
  readonly state?: number;
  /**
   * `Session.captionRequestsJson(planJson)`: the request each measured caption of the plan was
   * measured with, by item (#860). Given only to a provider that draws captions itself (the
   * compositor's); absent: none.
   */
  readonly captionsJson?: string;
}

/** One layer the picture left out, as `fin look` reports it (`LookSkipped`). */
export interface Skipped {
  readonly at: string;
  readonly item: string;
  readonly kind: string;
  readonly code: string;
  readonly details: Readonly<Record<string, unknown>>;
  readonly drawn?: boolean;
}

export interface Drawn {
  readonly seq: number;
  /** The time the canvas shows now (the last good frame's when `stale`). */
  readonly time: string | null;
  readonly frame: number | null;
  /** The canvas does not show this request's frame. */
  readonly stale: boolean;
  readonly skipped: readonly Skipped[];
  /**
   * The render worker's own time for the draw, ms: from taking the request to just before it
   * posts the reply, so not the reply's way back (the canvas hold's send-ahead, `draw-hold.ts`).
   */
  readonly workMs?: number;
}

export interface Adapter {
  readonly vendor: number;
  readonly device: number;
  readonly description: string;
}

export interface ProviderReport {
  readonly ingest: "external" | "planes";
  readonly adapter: Adapter;
  readonly lottie: "client" | "server";
  /**
   * The compositor provider's Lottie draws while client Lottie is on: frames drawn; draws past the
   * size gate (drawn, or answered with the look's own verdict for the layer, such as
   * `FONT_UNPINNED`); and size refusals at a side already past the gate.
   */
  readonly lottieDraws?: { readonly drawn: number; readonly pastSizeGate: number; readonly sizeRefusedAfterPass: number };
  /** The codec of the proxies the provider's decoder pool has open (its `report().codec`: H.264 if any is; the preference while none is), where it has a pool (Decision 8). */
  readonly codec?: "av1" | "h264";
  /** The composite GPU time per frame (spec §14), while asked for (`ProviderContext.gpuTiming`, the compositor's): `gpu-time.ts`. */
  readonly gpuTime?: GpuTimeReport;
}

export interface FrameProvider {
  readonly name: ProviderName;
  draw(r: DrawRequest): Promise<Drawn>;
  report(): ProviderReport;
  close(): void;
}

/** What a provider draws on: the canvas (its 2D context, or the GPU's canvas context). */
export interface Surface {
  readonly width: number;
  readonly height: number;
  /** Shows `image` scaled to the whole surface. */
  show(image: unknown): void;
}

/** The bytes a provider reads through capability URLs (`CapUrls`). */
export interface FrameBytes {
  readAll(target: CapTarget, signal?: AbortSignal): Promise<Uint8Array>;
}

export interface ProviderContext {
  readonly rpc: Pick<PreviewRpc, "mediaPreviewFrames" | "mediaUrl" | "mediaProxy" | "jobsWatch" | "mediaSvgVerdict">;
  readonly bytes: FrameBytes;
  readonly projectId: string;
  readonly branch: string;
  readonly timeline: string;
  /** The timeline's rate (`"30"`, `"30000/1001"`). */
  readonly fps: string;
  /** The timeline's end (no frame is asked past it). */
  readonly end?: string | undefined;
  readonly surface: Surface;
  readonly onNotice: (n: FinErrorLike) => void;
  /** The render worker's transferred canvas (the compositor provider draws on it with WebGPU). */
  readonly canvas?: OffscreenCanvas;
  /** Each asset's kind and a video's display size, from the project at mount (the compositor provider's). */
  readonly assets?: Readonly<Record<string, { readonly kind: string; readonly display?: { readonly width: number; readonly height: number }; readonly fontFamilies?: readonly string[]; readonly size?: { readonly width: number; readonly height: number } }>>;
  /** `project.fonts` as JSON (the Lottie text slots' pins). */
  readonly fontPins?: string;
  /** Said once a compositor holds the canvas's WebGPU context (a later provider's surface then goes through a compositor). */
  readonly onCanvasTaken?: () => void;
  /** Time each composite on the GPU (the harness's budget rows; `ProviderReport.gpuTime`). */
  readonly gpuTiming?: boolean;
  /** The provider would draw the current frame differently now (a late font file landed): the player draws a paused picture again. */
  readonly onChanged?: () => void;
}

export type ProviderFactory = (ctx: ProviderContext) => Promise<FrameProvider>;

/**
 * Whether the player tries the compositor provider without being asked (`PlayerOptions.providers`):
 * false until the owner turns it on. Since #860 it draws every kind of layer the server's frames
 * do: measured captions in `fin-wasm` (`compositor-captions.ts`), checked SVGs through the raster
 * worker, Lottie layers through the Lottie worker while `LOTTIE_CLIENT` is on (Task 18's
 * passing pair).
 */
export const COMPOSITOR_BY_DEFAULT = false;

/** The providers the player tries, in order: `prefer` when given, else [`PROVIDER_ORDER`] (the compositor only when [`COMPOSITOR_BY_DEFAULT`]); only those `available`. */
export function engineOrder(available: readonly ProviderName[], prefer?: readonly ProviderName[]): ProviderName[] {
  const order = prefer ?? PROVIDER_ORDER.filter((n) => n !== "compositor" || COMPOSITOR_BY_DEFAULT);
  return order.filter((n) => available.includes(n));
}

/** The first of [`PROVIDER_ORDER`] among `available` that has not `failed`. */
export function chooseProvider(available: readonly ProviderName[], failed: ReadonlySet<ProviderName>): ProviderName | undefined {
  return PROVIDER_ORDER.find((n) => available.includes(n) && !failed.has(n));
}

// ---- Lottie: the client's dotlottie-web path, behind its switch (6F Decisions 19–21) ----

/**
 * Whether the client draws Lottie layers itself: `lottie/client.json` `{enabled}`, the data the
 * pair-lock gate (`scripts/check-lottie-pair.mjs`) reads too. On since Task 18 recorded a passing
 * T2 measurement (`third_party/lottie-pair.json`); off, every Lottie layer is the server's raster
 * (`media.previewFrames {layers}`, Decision 20 (4)) and the Lottie worker (`lottie/worker.ts`,
 * `lottie/host.ts`) is never started.
 */
export const LOTTIE_CLIENT: boolean = (lottieClient as { enabled?: unknown }).enabled === true;

/** Where a provider's Lottie layers come from (`ProviderReport.lottie`): the Lottie worker only when `enabled`. */
export function lottieSource(enabled: boolean = LOTTIE_CLIENT): "client" | "server" {
  return enabled ? "client" : "server";
}

/** No GPU adapter (the server-frames provider composites nothing here). */
export const NO_ADAPTER: Adapter = { vendor: 0, device: 0, description: "" };

// ---- Skips: the codes `fin look` gives a layer the client cannot draw ----

/** What the client knows of a plan's sources (for the compositor provider's skips). */
export interface LayerAvailability {
  /** The asset's kind in the model (`media`, `image`, `svg`, `lottieTemplate`, …). */
  assetKind(asset: string): string | undefined;
  /** The proxy the pool reads for a clip's asset. */
  proxy(asset: string): "ready" | "making" | "failed";
  /** `media.svgVerdict`'s state for an SVG asset's current bytes (6F Decision 16); undefined: none known. */
  svgVerdict(asset: string): "pass" | "fail" | "checking" | undefined;
  /** A graphic's Lottie raster can be had (dotlottie-web while `LOTTIE_CLIENT` is on, else `media.previewFrames {layers}`). */
  lottieRaster(item: string): boolean;
}

interface LayerOf extends PlanLayerLike {
  readonly source?: { readonly asset: string } | undefined;
  readonly graphic?: { readonly asset: string } | undefined;
  readonly caption?: { readonly layout: unknown; readonly unmeasured?: { readonly reason: string; readonly keys: readonly string[] } | undefined } | undefined;
}

/**
 * The layers of `plan` the client cannot draw, as `fin look` skips them
 * (`fin-workers/src/media/`): a caption with no layout is `CAPTIONS_UNMEASURED {reason, keys,
 * items}` (`captions_src.rs`); an SVG without a passing check of its bytes is `LAYER_UNAVAILABLE
 * {reason: svgUnchecked, asset, why: noVerdict, retryable: true}` (`svgs.rs`: no passing check is
 * listed for its bytes, a failed one included; look's one non-retryable case, `otherBytes`, is a
 * file that changed after its check, which the raster worker answers and `svg-layers.ts` forwards); a graphic with no Lottie raster is `LAYER_UNAVAILABLE {reason:
 * lottieUnmeasured, asset}` (Decision 20 (4)). A clip whose proxy is not ready is the reused
 * `PROXY_UNAVAILABLE {asset, tier}`: look falls back to the original there, which the browser is
 * never served (Decision 17). A nested item's children are walked.
 */
export function skipsFor(plan: FramePlanLike, a: LayerAvailability): Skipped[] {
  const out: Skipped[] = [];
  const skip = (l: PlanLayerLike, code: string, details: Record<string, unknown>): void => {
    out.push({ at: plan.t, item: l.item, kind: l.kind, code, details });
  };
  const walk = (layers: readonly PlanLayerLike[]): void => {
    for (const raw of layers) {
      const l = raw as LayerOf;
      if (l.children !== undefined) walk(l.children);
      if (l.kind === "clip" && l.source !== undefined && a.proxy(l.source.asset) !== "ready") {
        skip(l, "PROXY_UNAVAILABLE", { asset: l.source.asset, tier: "1080" });
      } else if (l.kind === "image" && l.source !== undefined && a.assetKind(l.source.asset) === "svg") {
        const v = a.svgVerdict(l.source.asset);
        if (v !== "pass") skip(l, "LAYER_UNAVAILABLE", { reason: "svgUnchecked", asset: l.source.asset, why: "noVerdict", retryable: true });
      } else if (l.kind === "caption" && l.caption !== undefined && (l.caption.layout === null || l.caption.layout === undefined)) {
        const u = l.caption.unmeasured;
        skip(l, "CAPTIONS_UNMEASURED", { reason: u?.reason ?? null, keys: [...(u?.keys ?? [])], items: [l.item] });
      } else if (l.kind === "graphic" && l.graphic !== undefined && !a.lottieRaster(l.item)) {
        skip(l, "LAYER_UNAVAILABLE", { reason: "lottieUnmeasured", asset: l.graphic.asset });
      }
    }
  };
  walk(plan.layers);
  return out;
}
