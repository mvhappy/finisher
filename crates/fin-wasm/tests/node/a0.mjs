// Node loader for the worklet build: the A0 corpus runs of Task 7 extend this. The module imports
// nothing, so it instantiates with no import object, as an AudioWorkletGlobalScope would.
// Usage: `import { loadWorklet } from "./a0.mjs"`; run directly, it instantiates and prints the exports.
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
export const wasmDir = () => process.env.FIN_WASM_DIR ?? resolve(here, "../../../../packages/preview/dist/wasm");

export function loadWorklet(dir = wasmDir()) {
  const module = new WebAssembly.Module(readFileSync(join(dir, "fin_wasm_worklet.wasm")));
  const imports = WebAssembly.Module.imports(module);
  if (imports.length) throw new Error(`the worklet module imports ${JSON.stringify(imports)}`);
  const instance = new WebAssembly.Instance(module, {});
  return { module, instance, exports: instance.exports };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  console.log(`fin-wasm worklet: ${Object.keys(loadWorklet().exports).sort().join(", ")}`);
}
