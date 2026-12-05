// check-logical-css.mjs, a stylesheet: its physical properties and values, a four-value shorthand
// that names its sides, a transition of a physical property, and the utilities of an `@apply`.
// Its escape is a rule under `[dir="rtl"]`, `[dir="ltr"]` or `:dir()`, which says a side is meant.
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

/** A selector that says a side is meant: `[dir="rtl"]`, `[dir=ltr]`, `:dir(rtl)`. */
const MEANT = /\[dir\s*=\s*["']?(?:rtl|ltr)["']?\s*\]|:dir\(\s*(?:rtl|ltr)\s*\)/;

/** Where the rules under such a selector are, `[from, to]` each: the stylesheet's escape, the rules nested in one included. */
function meantRanges(code) {
  const ranges = [];
  const open = [];
  let from = 0;
  for (let i = 0; i < code.length; i++) {
    if (code[i] === "{") {
      open.push({ at: i, meant: open.at(-1)?.meant === true || MEANT.test(code.slice(from, i)) });
      from = i + 1;
    } else if (code[i] === "}") {
      const rule = open.pop();
      if (rule?.meant === true && open.at(-1)?.meant !== true) ranges.push([rule.at, i]);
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
  let start = 0;
  code.split("\n").forEach((line, i) => {
    const found = [];
    for (const m of line.matchAll(DECLARATION)) for (const f of declarationFindings(m[1], m[2].trim())) found.push({ at: m.index, ...f });
    const apply = /@apply\s+([^;]*)/.exec(line);
    if (apply !== null) for (const u of utilitiesIn(apply[1])) found.push({ at: apply.index + u.at, found: u.found, instead: u.instead });
    const meant = (at) => ranges.some(([from, to]) => from < start + at && start + at < to);
    for (const f of found.filter((f) => !meant(f.at)).sort((a, b) => a.at - b.at)) out.push({ line: i + 1, found: f.found, instead: f.instead });
    start += line.length + 1;
  });
  return out;
}
