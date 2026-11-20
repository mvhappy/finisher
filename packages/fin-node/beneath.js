// Reading a small file beneath a root (arch D52, #324) over crates/fin-node/src/read_beneath.rs.
import { call, native } from "./native.js";

/** The bytes of `path` beneath `root`; see `beneath.d.ts`. */
export function readBeneath(root, path, maxBytes) {
  return call(native.readBeneath(root, path, maxBytes));
}
