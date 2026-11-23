// Ending an agent/MCP credential for every store write of this process (crates/fin-node/src/lib.rs
// `end_credential`; types in `credential.d.ts`).
import { native, sync } from "./native.js";

/** Ends an agent/MCP credential (`<kind>:<id>`) for every store write of this process (5A Task 9). */
export function endCredential(credential) {
  sync(() => native.endCredential(credential));
}
