// The digest of a `plugin.ui.contributions` answer (plan 8K Task 7; fc §6.4): BLAKE3 (hex) of
// the answer's canonical JSON without `digest` itself, as `plugin.commands`' list digest is
// (`commandsDigest`). Equal answers have equal digests whatever the order a manifest wrote its
// keys in, so a client keeps what it has while the digest holds; enabling, disabling or updating
// a plugin offered in the project, or a client asking for other surfaces, changes it.
import type { PluginUiContributions } from "@finisher/core-types";
import { blake3Hex } from "@finisher/fin-node";
import { canonicalJson } from "../../agent/approvals/index.ts";

/** The digest of an answer's body (everything but `digest`). */
export function uiDigest(body: Omit<PluginUiContributions, "digest">): string {
  return blake3Hex(Buffer.from(canonicalJson(body), "utf8"));
}
