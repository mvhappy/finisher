// Reading and creating a small file beneath a root (arch D52, #324) over
// crates/fin-node/src/read_beneath.rs and create_beneath.rs; making a folder beneath it (#396);
// both writes check the root's recorded identity on its open handle (#620).
import { call, native } from "./native.js";

/** The bytes of `path` beneath `root`; see `beneath.d.ts`. */
export function readBeneath(root, path, maxBytes) {
  return call(native.readBeneath(root, path, maxBytes));
}

/** Creates `path` beneath `root` holding `bytes`; see `beneath.d.ts`. */
export function createBeneath(root, path, bytes, expect) {
  return call(native.createBeneath(root, path, bytes, expect));
}

/** Makes the folder `path` beneath `root`, and those on the way; see `beneath.d.ts`. */
export function mkdirBeneath(root, path, expect) {
  return call(native.mkdirBeneath(root, path, expect));
}
