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
