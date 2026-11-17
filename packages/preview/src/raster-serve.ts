/**
 * The raster worker's serving side (6F Decision 16, Task 10): run by the entry
 * `raster-worker.ts` in a throwaway worker; no side effects of its own. On [`Init`] it loads the
 * main build (the host's compiled module when given) and answers [`Ready`]; then one raster per
 * [`Request`]. A refusal is answered; anything else (a trap, a load that fails) is thrown out of
 * the handler, so it reaches the host as the worker's `error` and the host ends this worker.
 */
import { asLayerError, type Init, type Reply, type Request, type SvgRaster } from "./raster-host.ts";

/** The raster the worker side calls: the main build's `rasterSvg` (throws a `{code, …}` refusal; a trap throws a `RuntimeError`). */
export interface RasterEngine {
  rasterSvg(bytes: Uint8Array, verdict: string | undefined, scale: number): { width: number; height: number; display: { width: number; height: number }; rgba: Uint8Array };
}

/** What the worker side needs of its global scope (a `DedicatedWorkerGlobalScope`, or an adapter). */
export interface RasterScopeLike {
  postMessage(message: unknown, transfer?: Transferable[]): void;
  onmessage: ((e: { readonly data: unknown }) => void) | null;
  onmessageerror?: ((e: unknown) => void) | null;
}

/**
 * Serves rasters on `scope`: one request at a time. A refusal is answered; anything else (a trap,
 * a broken engine) is thrown out of the handler, so it reaches the host as the worker's `error`
 * and the host ends this worker.
 */
export function serveRasters(scope: RasterScopeLike, load: (module?: WebAssembly.Module) => Promise<RasterEngine>): void {
  let engine: Promise<RasterEngine> | undefined;
  const fail = (err: unknown) => {
    // Out of the promise chain, so the scope reports it as the worker's uncaught error.
    setTimeout(() => {
      throw err;
    });
  };
  // A message this worker cannot read: reported back, so the host ends this worker (review N8).
  scope.onmessageerror = () => scope.postMessage({ messageerror: true });
  scope.onmessage = (e) => {
    const init = e.data as Partial<Init>;
    if (init.init === true) {
      engine = load(init.module);
      engine.then(() => scope.postMessage({ ready: true }), fail);
      return;
    }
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
    }).catch(fail);
  };
}

/** The main build's raster, loaded beside this module (`dist/wasm/`, Decision 30: relative URLs only); `module`: compiled by the host. */
export async function loadEngine(module?: WebAssembly.Module): Promise<RasterEngine> {
  const glue = (await import(new URL("./wasm/fin_wasm.js", import.meta.url).href)) as { default: (o: { module_or_path: URL | WebAssembly.Module }) => Promise<unknown> } & RasterEngine;
  await glue.default({ module_or_path: module ?? new URL("./wasm/fin_wasm_bg.wasm", import.meta.url) });
  return { rasterSvg: (bytes, verdict, scale) => glue.rasterSvg(bytes, verdict, scale) };
}
