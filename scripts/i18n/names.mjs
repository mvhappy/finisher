// check-i18n.mjs, what makes a written string text for a person: the names that say so, and how
// a literal is read in each kind of position. A lane's only way out of a false positive is an
// edit here, so the rules that go by a name are strict and the rule that guesses is precise: it
// refuses only what is almost certainly words, and leaves the rest to the pseudo-locale run.
//
// An attribute is read by the element it is written on:
// 1. An HTML or SVG element (a lower-case tag): only the names the browser shows, DOM_TEXT and
//    ARIA's text attributes. Nothing else there is text. The same names are read when they are
//    given to `setAttribute`.
// 2. A component's prop that is text by its name: an exact name (TEXT_NAME, COMPONENT_TEXT) is
//    refused; a name that only ends in a text word (`showTitle`, `alignText`) is refused unless
//    its value is one lower-case token, which is an option's name.
// 3. A component's other props: refused only when the value is two or more words of letters
//    (`emptyState="nothing here"`). One token passes whatever its case (`side="Left"`).
// Where the name is exact (1, and 2's exact names) the value is shown as it is written, so a
// digit is text like a letter (`label="42"`: a number a person reads is formatted by `Intl`), as
// it is in JSX text and in an object's text property. Where the gate guesses (a name that only
// ends in a text word, and 3) a value without a letter is not words. Punctuation alone is never
// text. Not read at all: `data-*`, ARIA's states and references, and NOT_READ.

const TEXT_ARIA = new Set(["aria-label", "aria-description", "aria-placeholder", "aria-roledescription", "aria-valuetext", "aria-braillelabel", "aria-brailleroledescription"]);
/** The attributes of an HTML or SVG element that a person reads. */
const DOM_TEXT = new Set(["title", "alt", "placeholder", "label", "children"]);
/** Text by its name wherever it is written: a component's prop, an object's property, a default, an assignment. */
const TEXT_NAME = new Set(["title", "alt", "placeholder", "label", "sublabel", "tooltip", "toolTip", "description", "children", "textContent", "innerText", "innerHTML", "__html", "ariaLabel", "ariaDescription", "ariaPlaceholder", "ariaRoleDescription", "ariaValueText"]);
/** Text by its name as a component's prop and inside such a prop's object. Elsewhere these name log and wire payloads. */
const COMPONENT_TEXT = new Set(["text", "message", "content", "heading", "caption", "hint", "summary"]);
const TEXT_SUFFIX = /(Label|Title|Text|Placeholder|Description|Tooltip)$/;
/** A component's props that hold words no person reads: what only the browser or React reads, an id for tests, a font's name. */
const NOT_READ = new Set(["className", "class", "key", "rel", "preserveAspectRatio", "testId", "fontFamily"]);

/**
 * Names of products, the same in every language: Finisher, and the agents and services whose marks
 * packages/ui/src/lib/brands.ts draws. Only the name alone passes, as the whole value of its
 * position: "Open Finisher" is a message, and so is the name beside a value.
 */
const NAMES = new Set(["Finisher", "Claude", "Codex", "OpenAI", "fal.ai", "OpenRouter"]);

const LETTER = /\p{L}/u;
const LETTER_OR_DIGIT = /[\p{L}\p{N}]/u;
/** One lower-case token: an option's name (`hover`, `top-start`). */
const TOKEN = /^[\p{Ll}\p{N}_-]+$/u;
/** A word of letters, with the punctuation a sentence puts around it. */
const WORD = /^[("“‘'¿¡]*[\p{L}\p{M}]+(?:['’][\p{L}\p{M}]+)*[.,;:!?…)"”’']*$/u;
/** What stands for a template's expression among its words. */
const HOLE = "\u0000";

/** Whether `name` is an attribute of an HTML or SVG element that a person reads. */
export const isDomText = (name) => DOM_TEXT.has(name) || TEXT_ARIA.has(name);

/** Whether `tag`, the name node of a JSX element, is an HTML or SVG element: a lower-case tag. */
export const isIntrinsic = (tag) => tag.type === "JSXNamespacedName" || (tag.type === "JSXIdentifier" && /^[a-z]/.test(tag.name));

/**
 * How a name makes a property, a default or an assignment text: "text" (an exact name), "option"
 * (it only ends in a text word), or undefined. `inProp`: inside a component's prop.
 */
export function nameMode(name, inProp = false) {
  if (TEXT_NAME.has(name) || TEXT_ARIA.has(name) || (inProp && COMPONENT_TEXT.has(name))) return "text";
  return TEXT_SUFFIX.test(name) ? "option" : undefined;
}

/** How the literal of the attribute `name` is read: "text", "option", "words", or undefined when it is not read. */
export function attributeMode(name, intrinsic) {
  if (name === undefined || name.startsWith("data-")) return undefined;
  if (intrinsic) return isDomText(name) ? "text" : undefined;
  const mode = nameMode(name, true);
  if (mode !== undefined) return mode;
  return name.startsWith("aria-") || NOT_READ.has(name) ? undefined : "words";
}

/** Whether the words written between a template's expressions are two or more, each of letters only. */
function isWords(parts) {
  const words = parts.join(HOLE).split(/\s+/).filter((word) => word !== "" && word !== HOLE);
  return words.length >= 2 && words.every((word) => WORD.test(word));
}

/**
 * Whether `text`, written between a template's `parts`, is a literal under `mode`: "text" (any
 * letter or digit: what is shown as it is written), "option" (a letter, unless it is one
 * lower-case token) or "words" (two or more, of letters). `alone`: the text is the whole value
 * of its position, where a product's name passes.
 */
export function reads(mode, text, parts = [text], alone = true) {
  if (alone && NAMES.has(text.trim())) return false;
  if (mode === "text") return parts.some((part) => LETTER_OR_DIGIT.test(part));
  if (!parts.some((part) => LETTER.test(part))) return false;
  return mode === "option" ? !TOKEN.test(parts.join("").trim()) : isWords(parts);
}
