// A raster worker for `raster-worker.test.ts` (Node `worker_threads`, types stripped by Node):
// the real worker side (`serveRasters`) over an engine whose raster is a test wasm that traps
// (`unreachable`) for bytes starting `T`, refuses for bytes starting `E` (`svgUnchecked`) and
// draws a 1×1 picture otherwise.
import { parentPort } from "node:worker_threads";
import { type RasterScopeLike, serveRasters } from "../../src/raster-worker.ts";

// (module (func (export "raster") unreachable))
const TRAP = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03, 0x02, 0x01, 0x00, 0x07, 0x0a, 0x01, 0x06, 0x72, 0x61, 0x73, 0x74, 0x65, 0x72,
  0x00, 0x00, 0x0a, 0x05, 0x01, 0x03, 0x00, 0x00, 0x0b,
]);

const port = parentPort;
if (port === null) throw new Error("run me as a worker");
const scope: RasterScopeLike = {
  onmessage: null,
  postMessage: (m, transfer) => port.postMessage(m, transfer as never),
};
port.on("message", (data: unknown) => scope.onmessage?.({ data }));
serveRasters(scope, async () => {
  const { instance } = await WebAssembly.instantiate(TRAP);
  const trap = instance.exports.raster as () => void;
  return {
    rasterSvg(bytes) {
      if (bytes[0] === 0x54) trap();
      if (bytes[0] === 0x45) throw { code: "LAYER_UNAVAILABLE", message: "no verdict", details: { reason: "svgUnchecked" } };
      return { width: 1, height: 1, display: { width: 8, height: 8 }, rgba: new Uint8Array([1, 2, 3, 4]) };
    },
  };
});
