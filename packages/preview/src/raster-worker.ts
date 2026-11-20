/**
 * The raster worker's entry (6F Decision 16, Task 10): a module worker that serves SVG rasters
 * (`raster-serve.ts`) and nothing else. Only ever started as
 * `new Worker(new URL("./raster-worker.js", import.meta.url), {type: "module"})`; never import it
 * (the host is `raster-host.ts`).
 */
import { loadEngine, type RasterScopeLike, serveRasters } from "./raster-serve.ts";

serveRasters(globalThis as unknown as RasterScopeLike, loadEngine);
