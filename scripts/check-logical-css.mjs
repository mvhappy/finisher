// Layout that only works left to right is refused (sp9 spec §11.1 "Layout", O18): the client and
// the design system are written with logical properties, so a right-to-left language needs no
// layout change. Read: the non-test source and stylesheets of `apps/client` and `packages/ui`.
//
// Refused, each as `<path>:<line>: LOGICAL_CSS: "<found>" is physical: write "<logical>"`:
// - Tailwind's physical utilities in any string of a source file, behind any variants: `ml-`, `mr-`,
//   `pl-`, `pr-` (and `scroll-`), `left-`, `right-`, `border-l`, `border-r`, `rounded-l`, `-r`,
//   `-tl`, `-tr`, `-bl`, `-br`, `text-left`, `text-right`, `float-` and `clear-left` and `-right`,
//   and an arbitrary property (`[margin-left:4px]`);
// - a stylesheet's physical properties (`margin-left`, `left`, `border-top-left-radius`, ...),
//   `text-align`, `float` and `clear` set to `left` or `right`, and the utilities of an `@apply`;
// - in source, a style property by its physical name (`marginLeft`, `borderLeftWidth`) wherever
//   it is written, and `left`, `right` and the three values in a `style` attribute or assigned to
//   `x.style` (a box's own `left` and `right` elsewhere are numbers, not layout).
//
// One escape: a utility under an `ltr:` or `rtl:` variant, which says that a side is meant.
// Not covered: the block axis (`mt-`, `top-`: every language shipped is written in lines from the
// top), `translate-x-*`, `origin-*` and `clip-path`, which have no logical form (README of
// packages/ui, "Right-to-left"), and a stylesheet's own `[dir]` rules.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { isTestFile, SOURCE, UNPARSED } from "./i18n/source.mjs";
import { sourceFindings } from "./logical-css/source.mjs";
import { cssFindings } from "./logical-css/stylesheet.mjs";
import { report, rootArg, walk } from "./walk.mjs";

export { logicalUtility } from "./logical-css/utilities.mjs";
export { cssFindings, sourceFindings };

const ROOTS = ["apps/client/", "packages/ui/"];

const HINT =
  "LOGICAL_CSS: layout mirrors for right-to-left languages (sp9 spec §11.1), so write the logical form. Where one side is meant in both directions, say so with an ltr: or rtl: variant;" +
  ' to centre, "inset-x-0 mx-auto" names no side.';

/** The gate's lines for the tree at `root`: one per finding, then what to do instead. */
export function violations(root) {
  const out = [];
  for (const path of walk(root)) {
    if (!ROOTS.some((r) => path.startsWith(r)) || isTestFile(path)) continue;
    const css = path.endsWith(".css");
    if (!css && !SOURCE.test(path)) continue;
    const text = readFileSync(join(root, path), "utf8");
    try {
      for (const f of css ? cssFindings(text) : sourceFindings(text, path)) {
        // Half an inset is the centring idiom, and beside a translate its logical twin is off centre when mirrored.
        const centre = /(?:left|right)-1\/2!?$/.test(f.found) ? ", or centre without a side (below)" : "";
        out.push(`${path}:${f.line}: LOGICAL_CSS: "${f.found}" is physical: write "${f.instead}"${centre}`);
      }
    } catch (e) {
      if (!(e instanceof SyntaxError)) throw e;
      out.push(`${path}:${e.loc?.line ?? 1}: LOGICAL_CSS: does not parse: ${e.message}`);
    }
  }
  const unparsed = out.some((line) => line.includes(": LOGICAL_CSS: does not parse: "));
  if (out.some((line) => line.includes(" is physical: "))) out.push(HINT);
  if (unparsed) out.push(`LOGICAL_CSS: ${UNPARSED}`);
  return out;
}

if (import.meta.main) report(violations(rootArg()));
