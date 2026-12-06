// check-logical-css.mjs, Tailwind's physical utilities: a class that names a side, behind any
// variants, with the logical class to write. An `ltr:` or `rtl:` variant says a side is meant.
import { logicalProperty, logicalShorthand, logicalTransition, logicalValue, SIDE } from "./properties.mjs";

/** The values a spacing or inset utility takes: a number, `px`, `auto`, `full`, or an arbitrary or variable one. */
const VALUE = String.raw`(?:\d|px$|auto$|full$|\[|\()`;

/** An arbitrary value as CSS writes it, and back: Tailwind writes a space as `_`. */
const spaced = (value) => value.replaceAll("_", " ");
const joined = (value) => value.replaceAll(" ", "_");

/** An arbitrary property (`[margin-left:4px]`) rewritten, or null when it is not physical. */
function logicalArbitrary(property, value) {
  const logical = logicalProperty(property);
  if (logical !== null) return `[${logical}:${value}]`;
  const side = logicalValue(property, value);
  if (side !== null) return `[${property}:${side}]`;
  const moved = logicalTransition(property, spaced(value));
  if (moved !== null) return `[${property}:${joined(moved)}]`;
  return logicalShorthand(property, spaced(value))?.map(([p, v]) => `[${p}:${joined(v)}]`).join(" ") ?? null;
}

/** The utilities that take a box or a radius as an arbitrary value, with the shorthand each sets and the four utilities to write instead. */
const SHORTHAND = {
  inset: ["inset", ["top", "bottom", "start", "end"]],
  m: ["margin", ["mt", "mb", "ms", "me"]],
  p: ["padding", ["pt", "pb", "ps", "pe"]],
  "scroll-m": ["scroll-margin", ["scroll-mt", "scroll-mb", "scroll-ms", "scroll-me"]],
  "scroll-p": ["scroll-padding", ["scroll-pt", "scroll-pb", "scroll-ps", "scroll-pe"]],
  border: ["border-width", ["border-t", "border-b", "border-s", "border-e"]],
  rounded: ["border-radius", ["rounded-ss", "rounded-se", "rounded-ee", "rounded-es"]],
};

/** A four-value arbitrary box or radius (`inset-[0_auto_0_0]`) as its four utilities, or null when it names no side. */
function logicalBox(utility, value) {
  const [property, names] = SHORTHAND[utility];
  const pairs = logicalShorthand(property, spaced(value));
  if (pairs === null) return null;
  // A radius is its four corners; a box is its block pair and its inline pair, two values each.
  const values = property === "border-radius" ? pairs.map(([, v]) => joined(v)) : pairs.flatMap(([, v]) => v.split(" "));
  return values.map((v, i) => `${names[i]}-[${v}]`).join(" ");
}

/** An arbitrary transition (`transition-[left,opacity]`) with its physical properties made logical, or null. */
function logicalMoved(value) {
  const moved = logicalTransition("transition-property", value);
  return moved === null ? null : `transition-[${moved}]`;
}

const UTILITIES = [
  [new RegExp(`^(scroll-)?([mp])([lr])-(${VALUE}.*)$`), (m) => `${m[1] ?? ""}${m[2]}${SIDE[m[3]]}-${m[4]}`],
  [new RegExp(`^(left|right)-(${VALUE}.*)$`), (m) => `${SIDE[m[1]]}-${m[2]}`],
  [/^(border|rounded)-([lr])(-.+)?$/, (m) => `${m[1]}-${SIDE[m[2]]}${m[3] ?? ""}`],
  [/^rounded-(tl|tr|bl|br)(-.+)?$/, (m) => `rounded-${SIDE[m[1]]}${m[2] ?? ""}`],
  [/^(text|float|clear)-(left|right)$/, (m) => `${m[1]}-${SIDE[m[2]]}`],
  [/^\[([a-z-]+):(.*)\]$/, (m) => logicalArbitrary(m[1], m[2])],
  [/^(inset|m|p|scroll-m|scroll-p|border|rounded)-\[(.*)\]$/, (m) => logicalBox(m[1], m[2])],
  [/^transition-\[(.*)\]$/, (m) => logicalMoved(m[1])],
];

/** `token` cut at the colons that separate variants: not those inside a variant's brackets. */
function variantsOf(token) {
  const parts = [];
  let depth = 0;
  let from = 0;
  for (let i = 0; i < token.length; i++) {
    const c = token[i];
    if (c === "[" || c === "(") depth++;
    else if (c === "]" || c === ")") depth--;
    else if (c === ":" && depth === 0) {
      parts.push(token.slice(from, i));
      from = i + 1;
    }
  }
  parts.push(token.slice(from));
  return parts;
}

/** The logical class to write for `token` when it is a physical utility; null for every other word. */
export function logicalUtility(token) {
  const parts = variantsOf(token);
  const last = parts.pop();
  if (parts.includes("ltr") || parts.includes("rtl")) return null;
  const [, lead, utility, trail] = /^(!?-?)(.*?)(!?)$/.exec(last);
  for (const [pattern, write] of UTILITIES) {
    const m = pattern.exec(utility);
    const logical = m === null ? null : write(m);
    // One class, or the several that replace a shorthand: each behind the same variants.
    if (logical !== null) return logical.split(" ").map((one) => [...parts, `${lead}${one}${trail}`].join(":")).join(" ");
  }
  return null;
}

/** The physical utilities among the words of `text`: where each starts and how many line breaks come before it. */
export function* utilitiesIn(text) {
  for (const m of text.matchAll(/\S+/g)) {
    const instead = logicalUtility(m[0]);
    if (instead !== null) yield { found: m[0], instead, at: m.index, down: text.slice(0, m.index).split("\n").length - 1 };
  }
}
