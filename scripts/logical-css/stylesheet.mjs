// check-logical-css.mjs, a stylesheet: its physical properties and values, a four-value shorthand
// that names its sides, a transition of a physical property, and the utilities of an `@apply`.
import { logicalProperty, logicalShorthand, logicalTransition, logicalValue } from "./properties.mjs";
import { utilitiesIn } from "./utilities.mjs";

/** A declaration on one line: a property, not a custom one and not part of a selector, and its value. */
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

/** The findings of a stylesheet, `{ line, found, instead }`. Comments are not read. */
export function cssFindings(text) {
  const out = [];
  const lines = text.replace(/\/\*[\s\S]*?\*\//g, (comment) => comment.replace(/[^\n]/g, " ")).split("\n");
  lines.forEach((code, i) => {
    const found = [];
    for (const m of code.matchAll(DECLARATION)) for (const f of declarationFindings(m[1], m[2].trim())) found.push({ at: m.index, ...f });
    const apply = /@apply\s+([^;]*)/.exec(code);
    if (apply !== null) for (const u of utilitiesIn(apply[1])) found.push({ at: apply.index + u.at, found: u.found, instead: u.instead });
    for (const f of found.sort((a, b) => a.at - b.at)) out.push({ line: i + 1, found: f.found, instead: f.instead });
  });
  return out;
}
