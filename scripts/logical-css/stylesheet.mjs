// check-logical-css.mjs, a stylesheet: its physical properties and values, and the utilities of
// an `@apply`.
import { logicalProperty, logicalValue } from "./properties.mjs";
import { utilitiesIn } from "./utilities.mjs";

const CSS_PROPERTY = /(?<![\w.#@$-])([a-z-]*(?:left|right)[a-z-]*)\s*:/g;
const CSS_VALUE = /(?<![\w.#@$-])(text-align|float|clear)\s*:\s*(left|right)\b/g;

/** The findings of a stylesheet, `{ line, found, instead }`. Comments are not read. */
export function cssFindings(text) {
  const out = [];
  const lines = text.replace(/\/\*[\s\S]*?\*\//g, (comment) => comment.replace(/[^\n]/g, " ")).split("\n");
  lines.forEach((code, i) => {
    const found = [];
    for (const m of code.matchAll(CSS_PROPERTY)) if (logicalProperty(m[1]) !== null) found.push({ at: m.index, found: m[1], instead: logicalProperty(m[1]) });
    for (const m of code.matchAll(CSS_VALUE)) found.push({ at: m.index, found: `${m[1]}: ${m[2]}`, instead: `${m[1]}: ${logicalValue(m[1], m[2])}` });
    const apply = /@apply\s+([^;]*)/.exec(code);
    if (apply !== null) for (const u of utilitiesIn(apply[1])) found.push({ at: apply.index + u.at, found: u.found, instead: u.instead });
    for (const f of found.sort((a, b) => a.at - b.at)) out.push({ line: i + 1, found: f.found, instead: f.instead });
  });
  return out;
}
