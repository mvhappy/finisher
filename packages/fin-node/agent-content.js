// Role and saved-prompt files checked in Rust (crates/fin-node/src/agent_content.rs; types in
// `agent-content.d.ts`).
import { native, sync } from "./native.js";

/** A role file's text: `{ok: true, definition, sha256}` or `{ok: false, field, reason, message}`. */
export function parseRole(json) {
  return JSON.parse(sync(() => native.parseRole(json)));
}

/** A saved prompt's text, answered as `parseRole`'s. */
export function parseSavedPrompt(json) {
  return JSON.parse(sync(() => native.parseSavedPrompt(json)));
}

/** A pack's role file: `parseRole`'s answer with the role's qualified `id` (`<pack>:<name>`). */
export function packRole(pack, json) {
  return JSON.parse(sync(() => native.packRole(pack, json)));
}

/** An installed plugin's agent-facing content, read from its folder (8J Tasks 9 to 11; types in `agent-content.d.ts`). */
export function packAgentContent(dir) {
  return JSON.parse(sync(() => native.packAgentContent(dir)));
}
