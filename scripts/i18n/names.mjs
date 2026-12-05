// check-i18n.mjs, what makes a written string text for a person: the names that say so, and how
// a literal is read in each kind of position.
export const TEXT_ARIA = new Set(["aria-label", "aria-description", "aria-placeholder", "aria-roledescription", "aria-valuetext", "aria-braillelabel", "aria-brailleroledescription"]);
const TEXT_SUFFIX = /(Label|Title|Text|Placeholder|Description|Tooltip)$/;
const TEXT_NAME = new Set(["title", "alt", "placeholder", "label", "sublabel", "tooltip", "toolTip", "description", "textContent", "ariaLabel", "ariaDescription", "ariaPlaceholder", "ariaRoleDescription", "ariaValueText"]);
/** Attributes only the browser or React reads. */
const NOT_READ = new Set(["className", "class", "key", "rel", "style", "d", "viewBox", "points", "transform", "preserveAspectRatio"]);

/**
 * Names of products, the same in every language: Finisher, and the agents and services whose marks
 * packages/ui/src/lib/brands.ts draws. Only the name alone passes: "Open Finisher" is a message.
 */
const NAMES = new Set(["Finisher", "Claude", "Codex", "OpenAI", "fal.ai", "OpenRouter"]);

const STRICT = /[\p{L}\p{N}]/u;
/** A capital and then small letters ("Play"), or a space between two words. A token in capitals (POST, UTC, H264) is a name for the program. */
const WORDS = /^\p{Lu}\p{Ll}|[\p{L}\p{N}]\s+[\p{L}\p{N}]/u;

export const isTextName = (name) => TEXT_NAME.has(name) || TEXT_ARIA.has(name) || TEXT_SUFFIX.test(name);

/** How an attribute's literal is read: "strict", "words", or undefined when it is not read. */
export function attributeMode(name) {
  if (name === undefined || name.startsWith("data-")) return undefined;
  if (isTextName(name)) return "strict";
  if (name.startsWith("aria-") || NOT_READ.has(name)) return undefined;
  return "words";
}

/** Whether `text`, written between a template's `parts`, is a literal under `mode`. */
export function reads(mode, text, parts = [text]) {
  if (!parts.some((part) => STRICT.test(part)) || NAMES.has(text.trim())) return false;
  return mode === "strict" || WORDS.test(text.trim());
}
