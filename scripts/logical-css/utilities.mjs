// check-logical-css.mjs, Tailwind's physical utilities: a class that names a side, behind any
// variants, with the logical class to write. An `ltr:` or `rtl:` variant says a side is meant.
import { logicalProperty, logicalValue, SIDE } from "./properties.mjs";

/** The values a spacing or inset utility takes: a number, `px`, `auto`, `full`, or an arbitrary or variable one. */
const VALUE = String.raw`(?:\d|px$|auto$|full$|\[|\()`;

/** An arbitrary property (`[margin-left:4px]`) rewritten, or null when it is not physical. */
function logicalArbitrary(property, value) {
  const logical = logicalProperty(property);
  if (logical !== null) return `[${logical}:${value}]`;
  const side = logicalValue(property, value);
  return side === null ? null : `[${property}:${side}]`;
}

const UTILITIES = [
  [new RegExp(`^(scroll-)?([mp])([lr])-(${VALUE}.*)$`), (m) => `${m[1] ?? ""}${m[2]}${SIDE[m[3]]}-${m[4]}`],
  [new RegExp(`^(left|right)-(${VALUE}.*)$`), (m) => `${SIDE[m[1]]}-${m[2]}`],
  [/^(border|rounded)-([lr])(-.+)?$/, (m) => `${m[1]}-${SIDE[m[2]]}${m[3] ?? ""}`],
  [/^rounded-(tl|tr|bl|br)(-.+)?$/, (m) => `rounded-${SIDE[m[1]]}${m[2] ?? ""}`],
  [/^(text|float|clear)-(left|right)$/, (m) => `${m[1]}-${SIDE[m[2]]}`],
  [/^\[([a-z-]+):(.*)\]$/, (m) => logicalArbitrary(m[1], m[2])],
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
    if (logical !== null) return [...parts, `${lead}${logical}${trail}`].join(":");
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
