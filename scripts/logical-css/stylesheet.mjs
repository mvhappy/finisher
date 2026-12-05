// check-logical-css.mjs, a stylesheet: its physical properties and values, a four-value shorthand
// that names its sides, a transition of a physical property, and the utilities of an `@apply`.
// A declaration is read to its `;`, over as many lines as it is written on.
// Its escape is a rule under `[dir="rtl"]`, `[dir="ltr"]` or `:dir()`, which says a side is meant:
// every selector of the rule's list carries one, or the rule is read.
import { logicalProperty, logicalShorthand, logicalTransition, logicalValue, pieces } from "./properties.mjs";
import { utilitiesIn } from "./utilities.mjs";

/** A declaration: a property, not a custom one and not part of a selector, and its value to the `;`. */
const DECLARATION = /(?<![\w.#@$-])([a-z-]+)\s*:\s*([^;{}]*)/g;

/** The findings of one declaration, `{ found, instead }`. */
function declarationFindings(property, value) {
  const out = [];
  const logical = logicalProperty(property);
  if (logical !== null) out.push({ found: property, instead: logical });
  const side = logicalValue(property, value);
  if (side !== null) out.push({ found: `${property}: ${value}`, instead: `${property}: ${side}` });
  const moved = logicalTransition(property, value);
  if (moved !== null) out.push({ found: `${property}: ${value}`, instead: `${property}: ${moved}` });
  const pairs = logicalShorthand(property, value);
  if (pairs !== null) out.push({ found: `${property}: ${value}`, instead: pairs.map(([p, v]) => `${p}: ${v}`).join("; ") });
  return out;
}

/** A selector that says a side is meant: `[dir="rtl"]`, `[dir=ltr]`, `:dir(rtl)`. */
const MEANT = /\[dir\s*=\s*["']?(?:rtl|ltr)["']?\s*\]|:dir\(\s*(?:rtl|ltr)\s*\)/;

/** Where the rules under such a selector are, `[from, to]` each: the stylesheet's escape. A rule's range holds the rules nested in it. */
function meantRanges(code) {
  const ranges = [];
  const open = [];
  let from = 0;
  for (let i = 0; i < code.length; i++) {
    if (code[i] === "{") {
      const selectors = pieces(code.slice(from, i), /,/);
      open.push({ at: i, meant: selectors.length > 0 && selectors.every((selector) => MEANT.test(selector)) });
      from = i + 1;
    } else if (code[i] === "}") {
      const rule = open.pop();
      if (rule?.meant === true) ranges.push([rule.at, i]);
      from = i + 1;
    } else if (code[i] === ";") from = i + 1;
  }
  return ranges;
}

/** The findings of a stylesheet, `{ line, found, instead }`. Comments are not read, nor a rule under `[dir]` or `:dir()`. */
export function cssFindings(text) {
  const out = [];
  const code = text.replace(/\/\*[\s\S]*?\*\//g, (comment) => comment.replace(/[^\n]/g, " "));
  const ranges = meantRanges(code);
  const found = [];
  for (const m of code.matchAll(DECLARATION)) for (const f of declarationFindings(m[1], m[2].trim().replace(/\s+/g, " "))) found.push({ at: m.index, ...f });
  for (const apply of code.matchAll(/@apply\s+([^;}]*)/g)) for (const u of utilitiesIn(apply[1])) found.push({ at: apply.index + apply[0].length - apply[1].length + u.at, found: u.found, instead: u.instead });
  const meant = (at) => ranges.some(([from, to]) => from < at && at < to);
  const lineOf = (at) => code.slice(0, at).split("\n").length;
  for (const f of found.filter((f) => !meant(f.at)).sort((a, b) => a.at - b.at)) out.push({ line: lineOf(f.at), found: f.found, instead: f.instead });
  return out;
}
