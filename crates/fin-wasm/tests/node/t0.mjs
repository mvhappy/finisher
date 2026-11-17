// Node loader for the main (render-worker) build: the T0 corpus runs of Tasks 4, 10 extend this.
// Usage: `import { loadMain } from "./t0.mjs"`; run directly, it instantiates and prints the exports.
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
export const wasmDir = () => process.env.FIN_WASM_DIR ?? resolve(here, "../../../../packages/preview/dist/wasm");

/** The wasm-bindgen glue with the module instantiated synchronously (no fetch, no WebGPU needed). */
export async function loadMain(dir = wasmDir()) {
  const glue = await import(pathToFileURL(join(dir, "fin_wasm.js")).href);
  glue.initSync({ module: readFileSync(join(dir, "fin_wasm_bg.wasm")) });
  return glue;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const wasm = await loadMain();
  console.log(`fin-wasm main ${wasm.version()}: ${Object.keys(wasm).sort().join(", ")}`);
}

// Task 10: `raster_hashes_equal_under_wasm`: the raster corpus of `tests/rasters.rs` (its bytes in
// `tests/golden/rasters.json`) drawn by the main build's `rasterImage`/`rasterSvg`: every T0 case
// (PNG, WebP) equals its committed BLAKE3; JPEG and SVG (per architecture, 6D Decision 25) are
// printed for wasm32, informational. The SVG cases draw under a pass of their own bytes.
export const rastersGolden = () => JSON.parse(readFileSync(resolve(here, "../golden/rasters.json"), "utf8"));

/** One line per case; throws on the first T0 mismatch. */
export function rasterHashesEqualUnderWasm(wasm, golden = rastersGolden()) {
  const lines = [];
  for (const c of golden.cases) {
    const bytes = new Uint8Array(Buffer.from(c.bytes, "base64"));
    const r =
      c.kind === "svg"
        ? wasm.rasterSvg(bytes, JSON.stringify({ state: "pass", blake3: c.bytesBlake3, raster: c.checked }), c.scale)
        : wasm.rasterImage(bytes);
    const hash = wasm.blake3Hex(r.rgba);
    if (r.width !== c.width || r.height !== c.height) throw new Error(`${c.name}: ${r.width}×${r.height}, the golden has ${c.width}×${c.height}`);
    if (c.kind === "image" && r.colour !== c.colour) throw new Error(`${c.name}: colour ${r.colour}, the golden has ${c.colour}`);
    if (c.tier === "T0") {
      if (hash !== c.blake3) throw new Error(`raster_hashes_equal_under_wasm: ${c.name}: ${hash}, the committed T0 hash is ${c.blake3}`);
      lines.push(`ok ${c.name} T0 ${hash}`);
    } else {
      lines.push(`info ${c.name} wasm32 ${hash} (x86_64 ${c.arch?.x86_64 ?? "?"})`);
    }
  }
  return lines;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const wasm = await loadMain();
  for (const line of rasterHashesEqualUnderWasm(wasm)) console.log(line);
  console.log("raster_hashes_equal_under_wasm: ok");
}
