/**
 * The raster worker's host (6F Decision 16, Task 10): SVG layers rasterise in `fin-wasm` only in a
 * **throwaway worker**, spawned per batch of SVG layers and terminated after them, each layer
 * under a 5 s deadline that starts once the worker is ready (its load, the main build compiled
 * or instantiated, has its own [`RASTER_LOAD_DEADLINE_MS`]). A trap (a wasm `unreachable`, a stack overflow, an out-of-memory abort)
 * or a deadline passed ends that worker and is `LAYER_UNAVAILABLE {reason: rasterWorkerCrashed}`
 * for that layer only: the batch goes on in a fresh worker and the player keeps playing. A layer
 * the raster refuses (`LAYER_UNAVAILABLE {reason: svgUnchecked}` without a passing verdict of the
 * same bytes, `SVG_UNSAFE` from the pre-pass run again) is that refusal, and the worker is kept.
 *
 * This module has no side effects (the render and Lottie workers import it); the worker side is
 * `raster-serve.ts`, run by the entry `raster-worker.ts`
 * (`new Worker(new URL("./raster-worker.js", import.meta.url), {type: "module"})`). Compile the
 * main build once ([`compileMain`]) and pass it as `module`: each fresh worker then only
 * instantiates it.
 */

/** Each layer's deadline in the raster worker (Decision 16), from the worker's `ready`. */
export const RASTER_DEADLINE_MS = 5_000;
/** A fresh worker's load (the glue imported, the main build instantiated) until `ready`. */
export const RASTER_LOAD_DEADLINE_MS = 30_000;

/** A `media.svgVerdict` answer (`@finisher/contracts` `MediaSvgVerdictSuccess`). */
export interface SvgVerdict {
  readonly state: "pass" | "fail" | "checking";
  readonly blake3: string;
  readonly raster?: { readonly width: number; readonly height: number } | undefined;
  readonly code?: string | undefined;
}

/** One SVG layer to rasterise: its bytes (from the asset's capability URL), its verdict and scale. */
export interface SvgLayerJob {
  readonly layer: string;
  readonly bytes: Uint8Array;
  /** Absent: no verdict is known (the raster answers `svgUnchecked`). */
  readonly verdict?: SvgVerdict;
  /** The layer's effective scale (base box × transform × `out / timeline`), as the look's. */
  readonly scale: number;
}

export interface SvgRaster {
  readonly width: number;
  readonly height: number;
  /** The SVG's intrinsic size: the picture's display size. */
  readonly display: { readonly width: number; readonly height: number };
  /** Premultiplied RGBA8, row-major, tight. */
  readonly rgba: Uint8Array;
}

export interface LayerError {
  readonly code: string;
  readonly message: string;
  readonly details: Record<string, unknown>;
  readonly fix?: string;
}

export type SvgLayerResult = { readonly layer: string; readonly ok: true; readonly raster: SvgRaster } | { readonly layer: string; readonly ok: false; readonly error: LayerError };

/** What the host needs of a worker (a DOM `Worker`, or an adapter over another). */
export interface RasterWorkerLike {
  postMessage(message: unknown, transfer?: Transferable[]): void;
  terminate(): void;
  onmessage: ((e: { readonly data: unknown }) => void) | null;
  onerror: ((e: unknown) => void) | null;
  onmessageerror?: ((e: unknown) => void) | null;
}

export interface RasterHostOptions {
  /** A fresh raster worker (the browser: a module worker of this file). */
  readonly spawn: () => RasterWorkerLike;
  /** Each layer's deadline (default [`RASTER_DEADLINE_MS`]). */
  readonly deadlineMs?: number;
  /** A worker's load deadline (default [`RASTER_LOAD_DEADLINE_MS`]). */
  readonly loadDeadlineMs?: number;
  /** The main build, compiled once ([`compileMain`]), posted to each fresh worker. */
  readonly module?: WebAssembly.Module;
}

/** Host → worker: first, once. */
export interface Init {
  readonly init: true;
  readonly module?: WebAssembly.Module;
}

/** Host → worker: one layer. */
export interface Request {
  readonly id: number;
  readonly bytes: Uint8Array;
  readonly verdict?: string;
  readonly scale: number;
}

/** Worker → host: loaded (after [`Init`]), then one per [`Request`]. */
export type Ready = { readonly ready: true };
export type Reply = { readonly id: number; readonly ok: true; readonly raster: SvgRaster } | { readonly id: number; readonly ok: false; readonly error: LayerError };

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;

/** A refusal the raster answered (`{code, message, details}`), as opposed to a crash. */
export function asLayerError(e: unknown): LayerError | undefined {
  if (!isObj(e) || typeof e.code !== "string" || typeof e.message !== "string") return undefined;
  return { code: e.code, message: e.message, details: isObj(e.details) ? e.details : {}, ...(typeof e.fix === "string" ? { fix: e.fix } : {}) };
}

type Cause = "trap" | "timeout" | "load";
type Crash = { readonly crash: Cause; readonly detail?: string };

function crashed(layer: string, cause: Cause, detail?: string): LayerError {
  const message =
    cause === "timeout" ? `the SVG layer ${layer} took longer than its raster deadline` : cause === "load" ? `the raster worker for SVG layer ${layer} did not load in time` : `the raster worker of SVG layer ${layer} crashed`;
  return {
    code: "LAYER_UNAVAILABLE",
    message,
    details: { reason: "rasterWorkerCrashed", layer, cause, ...(detail === undefined ? {} : { detail }) },
  };
}

/**
 * Rasterises `jobs` in throwaway workers: one worker for the batch, replaced after a crash or a
 * deadline (that layer is `rasterWorkerCrashed`, the rest go on), terminated at the end. Resolves
 * with one result per job, in order; never rejects for a layer's sake.
 */
export async function rasterSvgLayers(jobs: readonly SvgLayerJob[], o: RasterHostOptions): Promise<SvgLayerResult[]> {
  const deadline = o.deadlineMs ?? RASTER_DEADLINE_MS;
  const loadDeadline = o.loadDeadlineMs ?? RASTER_LOAD_DEADLINE_MS;
  const results: SvgLayerResult[] = [];
  let worker: RasterWorkerLike | undefined;
  const drop = () => {
    if (worker === undefined) return;
    worker.onmessage = null;
    worker.onerror = null;
    if (worker.onmessageerror !== undefined) worker.onmessageerror = null;
    worker.terminate();
    worker = undefined;
  };
  /** Posts `message` and waits for the first reply `pick` accepts, a crash, or `ms`. */
  /** `broken`: what a worker error or `messageerror` during this exchange is (`load` before `ready`). */
  const exchange = <T>(w: RasterWorkerLike, message: unknown, transfer: Transferable[], ms: number, late: Cause, broken: Cause, pick: (data: unknown) => T | undefined) =>
    new Promise<T | Crash>((resolve) => {
      const timer = setTimeout(() => resolve({ crash: late }), ms);
      const done = (r: T | Crash) => {
        clearTimeout(timer);
        resolve(r);
      };
      w.onmessage = (e) => {
        // The worker could not read a message of ours (its `messageerror`, reported back).
        if (isObj(e.data) && e.data.messageerror === true) return done({ crash: broken, detail: "messageerror" });
        const got = pick(e.data);
        if (got !== undefined) done(got);
      };
      w.onerror = (e) => done({ crash: broken, detail: String(isObj(e) && "message" in e ? e.message : e) });
      if ("onmessageerror" in w) w.onmessageerror = () => done({ crash: broken, detail: "messageerror" });
      w.postMessage(message, transfer);
    });
  /** A load that failed or timed out: the batch's remaining layers fail at once with it (review N8). */
  let loadFailed: Crash | undefined;
  try {
    for (const [id, job] of jobs.entries()) {
      let answer: Reply | Crash | undefined = loadFailed;
      if (answer === undefined && worker === undefined) {
        const w = o.spawn();
        worker = w;
        const init: Init = { init: true, ...(o.module === undefined ? {} : { module: o.module }) };
        // The load is not the layer's: its deadline starts at `ready` (review S4).
        const ready = await exchange(w, init, [], loadDeadline, "load", "load", (d) => (isObj(d) && d.ready === true ? (d as Ready) : undefined));
        if ("crash" in ready) answer = loadFailed = ready;
      }
      if (answer === undefined && worker !== undefined) {
        // A copy, so a crash leaves the caller's bytes whole.
        const bytes = job.bytes.slice();
        const req: Request = { id, bytes, scale: job.scale, ...(job.verdict === undefined ? {} : { verdict: JSON.stringify(job.verdict) }) };
        answer = await exchange(worker, req, [bytes.buffer as ArrayBuffer], deadline, "timeout", "trap", (d) => (isObj(d) && d.id === id ? (d as Reply) : undefined));
      }
      if (answer === undefined) answer = { crash: "load" };
      if ("crash" in answer) {
        drop();
        results.push({ layer: job.layer, ok: false, error: crashed(job.layer, answer.crash, answer.detail) });
      } else if (answer.ok) {
        results.push({ layer: job.layer, ok: true, raster: answer.raster });
      } else {
        results.push({ layer: job.layer, ok: false, error: answer.error });
      }
    }
  } finally {
    drop();
  }
  return results;
}

/** The main build compiled once in the host (streamed from beside this module, Decision 30). */
export function compileMain(url = new URL("./wasm/fin_wasm_bg.wasm", import.meta.url)): Promise<WebAssembly.Module> {
  return WebAssembly.compileStreaming(fetch(url));
}

