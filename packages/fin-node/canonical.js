// The content hash of an agent definition (crates/fin-node/src/canonical.rs; types in
// `canonical.d.ts`).
import { native, sync } from "./native.js";

/** The SHA-256 (hex) of `json`'s RFC 8785 canonical form. */
export function canonicalSha256(json) {
  return sync(() => native.canonicalSha256(json));
}
