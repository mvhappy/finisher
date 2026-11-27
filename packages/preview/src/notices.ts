/**
 * What the player tells its host (6F Global Constraints, Decision 23): errors are
 * `{code, message, details, fix?}`; a **notice** has the same shape and is never thrown.
 *
 * - `PREVIEW_UNSUPPORTED {missing}`: `mount` refuses a page without every API the engine needs,
 *   listed in the order of [`PREVIEW_APIS`]; its fix names the fallback player (`mountFallback`).
 * - `LAYER_UNAVAILABLE {reason: noCompositor, item, kind, part?, drawn?}`: what the fallback's
 *   `<video>` playback cannot draw (spec §12: "captions and graphics are absent, and the player
 *   says so"): every layer but the one clip it shows, and that clip's effects, masks and
 *   transitions (`part`, with `drawn: true`: the clip is there, that part of it is not).
 * - `PREVIEW_STALLED`, `PROXY_UNAVAILABLE`, `GPU_DEVICE_LOST`, look's skip codes: raised by the
 *   pieces that see them (pool, feeder, worklet, providers) and kept here.
 *
 * [`NoticeLog`] keeps each distinct notice once (by code, item, asset, reason, part, what, then
 * and where), in the order raised, so a condition that holds on every frame is reported once, not 60 times a second.
 */
import type { FinErrorLike } from "./session/rpc.ts";

export interface Notice extends FinErrorLike {
  readonly details: Readonly<Record<string, unknown>>;
}

/** Every API `mount` needs, in the order `PREVIEW_UNSUPPORTED {missing}` lists them. */
export const PREVIEW_APIS = ["webgpu", "webcodecs", "crossOriginIsolated", "audioWorklet", "offscreenCanvas"] as const;
export type PreviewApi = (typeof PREVIEW_APIS)[number];

/** The globals the check reads (a window, or a fake in tests). */
export interface ApiScope {
  readonly navigator?: { readonly gpu?: unknown } | undefined;
  readonly VideoDecoder?: unknown;
  readonly AudioDecoder?: unknown;
  readonly EncodedVideoChunk?: unknown;
  readonly crossOriginIsolated?: boolean | undefined;
  readonly AudioWorkletNode?: unknown;
  readonly OffscreenCanvas?: unknown;
  readonly HTMLCanvasElement?: { readonly prototype?: { readonly transferControlToOffscreen?: unknown } } | undefined;
}

/**
 * The APIs `scope` lacks. WebCodecs is both halves (`VideoDecoder` for the pool, `AudioDecoder`
 * for the proxies' Opus audio); `crossOriginIsolated` is what `SharedArrayBuffer` and the audio
 * rings need; `offscreenCanvas` is the transfer of the page's canvas to the render worker.
 */
export function missingApis(scope: ApiScope = globalThis as ApiScope): PreviewApi[] {
  const fn = (v: unknown): boolean => typeof v === "function";
  const has: Record<PreviewApi, boolean> = {
    webgpu: scope.navigator?.gpu !== undefined && scope.navigator.gpu !== null,
    webcodecs: fn(scope.VideoDecoder) && fn(scope.AudioDecoder) && fn(scope.EncodedVideoChunk),
    crossOriginIsolated: scope.crossOriginIsolated === true,
    audioWorklet: fn(scope.AudioWorkletNode),
    offscreenCanvas: fn(scope.OffscreenCanvas) && fn(scope.HTMLCanvasElement?.prototype?.transferControlToOffscreen),
  };
  return PREVIEW_APIS.filter((api) => !has[api]);
}

/** `PREVIEW_UNSUPPORTED {missing}`: what `mount` throws; the page mounts the fallback instead. */
export function unsupported(missing: readonly PreviewApi[]): FinErrorLike {
  return {
    code: "PREVIEW_UNSUPPORTED",
    message: `this browser lacks what the preview engine needs: ${missing.join(", ")}`,
    details: { missing: [...missing] },
    fix: missing.includes("webgpu")
      ? "use mountFallback: server-rendered scrub frames and the 540 proxy in a <video> element, without compositing"
      : "serve the page cross-origin isolated in a browser with WebCodecs and AudioWorklet, or use mountFallback",
  };
}

/** What `absentLayers` reads of a frame plan's layer (fin-core's JSON). */
export interface PlanLayerLike {
  readonly item: string;
  readonly kind: string;
  readonly effects?: readonly unknown[] | undefined;
  readonly mask?: unknown;
  readonly transition?: unknown;
  readonly children?: readonly PlanLayerLike[] | undefined;
}

export interface FramePlanLike {
  readonly t: string;
  readonly layers: readonly PlanLayerLike[];
}

const NO_COMPOSITOR = "noCompositor";

/**
 * The fallback's absent layers in `plan` while the `<video>` shows the clip `shown` (or nothing):
 * every other layer (a nested item's children with it), and the parts of the shown clip only a
 * compositor draws.
 */
export function absentLayers(plan: FramePlanLike, shown: string | null): Notice[] {
  const out: Notice[] = [];
  const absent = (l: PlanLayerLike, part?: string): Notice => ({
    code: "LAYER_UNAVAILABLE",
    message: part === undefined ? `${l.kind} ${l.item} is not drawn without the compositor` : `the ${part} of ${l.kind} ${l.item} are not drawn without the compositor`,
    details: part === undefined ? { reason: NO_COMPOSITOR, item: l.item, kind: l.kind } : { reason: NO_COMPOSITOR, item: l.item, kind: l.kind, part, drawn: true },
    fix: "open the preview in a browser with WebGPU for the composited picture",
  });
  for (const l of plan.layers) {
    if (l.item !== shown) {
      out.push(absent(l));
      continue;
    }
    if ((l.effects?.length ?? 0) > 0) out.push(absent(l, "effects"));
    if (l.mask !== undefined) out.push(absent(l, "mask"));
    if (l.transition !== undefined) out.push(absent(l, "transition"));
  }
  return out;
}

/** The identity a notice is kept by. */
export function noticeKey(n: FinErrorLike): string {
  const d = (n.details ?? {}) as Record<string, unknown>;
  const k = (x: unknown): string => (typeof x === "string" || typeof x === "number" ? String(x) : "");
  return [n.code, k(d.item), k(d.asset), k(d.reason), k(d.part), k(d.what), k(d.then), k(d.where)].join("\u0000");
}

export class NoticeLog {
  readonly #seen = new Set<string>();
  readonly #list: Notice[] = [];
  readonly #listeners = new Set<(n: Notice) => void>();

  /** Keeps `n` unless an equal one is kept; true when it is new (its listeners heard it). */
  add(n: FinErrorLike): boolean {
    const key = noticeKey(n);
    if (this.#seen.has(key)) return false;
    this.#seen.add(key);
    const kept: Notice = { ...n, details: (n.details ?? {}) as Record<string, unknown> };
    this.#list.push(kept);
    for (const f of this.#listeners) {
      try {
        f(kept);
      } catch (e) {
        queueMicrotask(() => {
          throw e;
        });
      }
    }
    return true;
  }

  list(): Notice[] {
    return [...this.#list];
  }

  on(f: (n: Notice) => void): () => void {
    this.#listeners.add(f);
    return () => this.#listeners.delete(f);
  }
}
