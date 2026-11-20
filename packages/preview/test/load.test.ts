import { existsSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { describe, expect, it } from "vitest";

// The wasm build is `node scripts/build-wasm.mjs` (needs the pinned wasm-bindgen CLI), so these
// rows skip with a notice where nobody ran it; `FIN_REQUIRE_WASM=1` makes them fail instead.
const dist = process.env.FIN_WASM_DIR ?? join(import.meta.dirname, "..", "dist", "wasm");
const required = process.env.FIN_REQUIRE_WASM === "1";
const built = existsSync(join(dist, "fin_wasm.js")) && existsSync(join(dist, "fin_wasm_bg.wasm"));
if (!built && !required) console.warn(`@finisher/preview: ${dist} has no wasm build: skipping (run \`node scripts/build-wasm.mjs\`; FIN_REQUIRE_WASM=1 fails instead)`);

describe("the main wasm build", () => {
  it.skipIf(!built && !required)("node_instantiates_main_without_webgpu", async () => {
    expect(built, `${dist} has no wasm build (FIN_REQUIRE_WASM=1)`).toBe(true);
    expect((globalThis.navigator as { gpu?: unknown } | undefined)?.gpu).toBeUndefined();
    const glue = (await import(pathToFileURL(join(dist, "fin_wasm.js")).href)) as {
      initSync(o: { module: Uint8Array }): unknown;
      version(): string;
    };
    const { readFileSync } = await import("node:fs");
    glue.initSync({ module: readFileSync(join(dist, "fin_wasm_bg.wasm")) });
    expect(glue.version()).toMatch(/^\d+\.\d+\.\d+/);
  });
});
