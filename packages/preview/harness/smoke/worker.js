// Smoke fixture (6F Task 20), a module worker loaded by a relative URL: it imports the wasm-bindgen
// glue by a relative specifier and instantiates the main wasm from a relative URL (Decision 30:
// no bundler, no bare specifiers, no import map). The production render worker comes with Task 13.
import init from "../wasm/fin_wasm.js";

try {
  const out = await init({ module_or_path: new URL("../wasm/fin_wasm_bg.wasm", import.meta.url) });
  postMessage({
    ok: true,
    memoryBytes: out.memory.buffer.byteLength,
    resources: performance.getEntriesByType("resource").map((e) => new URL(e.name).pathname),
  });
} catch (e) {
  postMessage({ ok: false, error: String(e), memoryBytes: 0, resources: [] });
}
