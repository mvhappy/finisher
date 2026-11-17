/**
 * The raster worker (6F Decision 16, Task 10): SVG layers rasterise in `fin-wasm` only in a
 * **throwaway worker**, spawned per batch of SVG layers and terminated after them, each layer
 * under a 5 s deadline. A trap (a wasm `unreachable`, a stack overflow, an out-of-memory abort)
 * or a deadline passed ends that worker and is `LAYER_UNAVAILABLE {reason: rasterWorkerCrashed}`
 * for that layer only: the batch goes on in a fresh worker and the player keeps playing. A layer
 * the raster refuses (`LAYER_UNAVAILABLE {reason: svgUnchecked}` without a passing verdict of the
 * same bytes, `SVG_UNSAFE` from the pre-pass run again) is that refusal, and the worker is kept.
 *
 * The same module is both sides: imported, it is the host ([`rasterSvgLayers`]); run as a module
 * worker (`new Worker(new URL("./raster-worker.js", import.meta.url), {type: "module"})`), it
 * serves rasters from the main build's `rasterSvg` ([`serveRasters`], [`loadEngine`]).
 */

/** Each layer's deadline in the raster worker (Decision 16). */
export const RASTER_DEADLINE_MS = 5_000;

/** A `media.svgVerdict` answer (`@finisher/contracts` `MediaSvgVerdictSuccess`). */
export interface SvgVerdict {
  readonly state: "pass" | "fail" | "checking";
  readonly blake3: string;
  readonly raster?: { readonly width: number; readonly height: number };
  readonly code?: string;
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
}

/** Host → worker. */
interface Request {
  readonly id: number;
  readonly bytes: Uint8Array;
  readonly verdict?: string;
  readonly scale: number;
}

/** Worker → host. */
type Reply = { readonly id: number; readonly ok: true; readonly raster: SvgRaster } | { readonly id: number; readonly ok: false; readonly error: LayerError };

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;

/** A refusal the raster answered (`{code, message, details}`), as opposed to a crash. */
function asLayerError(e: unknown): LayerError | undefined {
  if (!isObj(e) || typeof e.code !== "string" || typeof e.message !== "string") return undefined;
  return { code: e.code, message: e.message, details: isObj(e.details) ? e.details : {}, ...(typeof e.fix === "string" ? { fix: e.fix } : {}) };
}

function crashed(layer: string, cause: "trap" | "timeout", detail?: string): LayerError {
  return {
    code: "LAYER_UNAVAILABLE",
    message: cause === "timeout" ? `the SVG layer ${layer} took longer than its raster deadline` : `the raster worker of SVG layer ${layer} crashed`,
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
  try {
    for (const [id, job] of jobs.entries()) {
      const w = (worker ??= o.spawn());
      const answer = await new Promise<Reply | { readonly crash: "trap" | "timeout"; readonly detail?: string }>((resolve) => {
        const timer = setTimeout(() => resolve({ crash: "timeout" }), deadline);
        const done = (r: Reply | { readonly crash: "trap" | "timeout"; readonly detail?: string }) => {
          clearTimeout(timer);
          resolve(r);
        };
        w.onmessage = (e) => {
          if (isObj(e.data) && e.data.id === id) done(e.data as Reply);
        };
        w.onerror = (e) => done({ crash: "trap", detail: String(isObj(e) && "message" in e ? e.message : e) });
        if ("onmessageerror" in w) w.onmessageerror = () => done({ crash: "trap", detail: "messageerror" });
        // A copy, so a crash leaves the caller's bytes whole and the retry-free path is simple.
        const bytes = job.bytes.slice();
        const req: Request = { id, bytes, scale: job.scale, ...(job.verdict === undefined ? {} : { verdict: JSON.stringify(job.verdict) }) };
        w.postMessage(req, [bytes.buffer as ArrayBuffer]);
      });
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

/** The raster the worker side calls: the main build's `rasterSvg` (throws a `{code, …}` refusal; a trap throws a `RuntimeError`). */
export interface RasterEngine {
  rasterSvg(bytes: Uint8Array, verdict: string | undefined, scale: number): { width: number; height: number; display: { width: number; height: number }; rgba: Uint8Array };
}

/** What the worker side needs of its global scope (a `DedicatedWorkerGlobalScope`, or an adapter). */
export interface RasterScopeLike {
  postMessage(message: unknown, transfer?: Transferable[]): void;
  onmessage: ((e: { readonly data: unknown }) => void) | null;
}

/**
 * Serves rasters on `scope`: one request at a time. A refusal is answered; anything else (a trap,
 * a broken engine) is thrown out of the handler, so it reaches the host as the worker's `error`
 * and the host ends this worker.
 */
export function serveRasters(scope: RasterScopeLike, load: () => Promise<RasterEngine>): void {
  let engine: Promise<RasterEngine> | undefined;
  scope.onmessage = (e) => {
    const req = e.data as Request;
    engine ??= load();
    void engine.then((en) => {
      let raster: SvgRaster;
      try {
        const r = en.rasterSvg(req.bytes, req.verdict, req.scale);
        raster = { width: r.width, height: r.height, display: { width: r.display.width, height: r.display.height }, rgba: r.rgba };
      } catch (err) {
        const refusal = asLayerError(err);
        if (refusal === undefined) throw err;
        scope.postMessage({ id: req.id, ok: false, error: refusal } satisfies Reply);
        return;
      }
      scope.postMessage({ id: req.id, ok: true, raster } satisfies Reply, [raster.rgba.buffer as ArrayBuffer]);
    }).catch((err: unknown) => {
      // Out of the promise chain, so the scope reports it as the worker's uncaught error.
      setTimeout(() => {
        throw err;
      });
    });
  };
}

/** The main build's raster, loaded beside this module (`dist/wasm/`, Decision 30: relative URLs only). */
export async function loadEngine(): Promise<RasterEngine> {
  const glue = (await import(new URL("./wasm/fin_wasm.js", import.meta.url).href)) as { default: (o: { module_or_path: URL }) => Promise<unknown> } & RasterEngine;
  await glue.default({ module_or_path: new URL("./wasm/fin_wasm_bg.wasm", import.meta.url) });
  return { rasterSvg: (bytes, verdict, scale) => glue.rasterSvg(bytes, verdict, scale) };
}

// Run as a worker: serve. Imported anywhere else (the host, Node, tests): nothing happens.
const scope = globalThis as { WorkerGlobalScope?: abstract new () => unknown };
if (typeof scope.WorkerGlobalScope === "function" && globalThis instanceof scope.WorkerGlobalScope) {
  serveRasters(globalThis as unknown as RasterScopeLike, loadEngine);
}
