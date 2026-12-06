// Layout that only works left to right is refused (sp9 spec §11.1 "Layout", O18): the client and
// the design system are written with logical properties, so a right-to-left language needs no
// layout change. Read: the non-test source and stylesheets of `apps/client` and `packages/ui`.
//
// Refused, each as `<path>:<line>: LOGICAL_CSS: "<found>" is physical: write "<logical>"`:
// - Tailwind's physical utilities in any string of a source file, behind any variants
//   (logical-css/utilities.mjs): `ml-`, `mr-`, `pl-`, `pr-` (and `scroll-`), `left-`, `right-`,
//   `border-l`, `border-r`, `rounded-l`, `-r`, `-tl`, `-tr`, `-bl`, `-br`, `text-left`,
//   `text-right`, `float-` and `clear-left` and `-right`, and an arbitrary property or value
//   (`[margin-left:4px]`, `inset-[0_auto_0_0]`, `transition-[left]`);
// - a stylesheet's physical properties (`margin-left`, `left`, `border-top-left-radius`, ...),
//   a value that is a side (`text-align`, `justify-content`, `float`: `left` or `right`), a
//   four-value shorthand that names its sides, a transition of a physical property, and the
//   utilities of an `@apply` (logical-css/stylesheet.mjs, properties.mjs);
// - the same in a style written in source, in the places logical-css/source.mjs lists: a `style`
//   attribute, a `CSSProperties` object, `Object.assign(x.style, ...)`, `x.style.<property>`,
//   `setProperty` and `cssText`. An object that is none of these is not a style.
//
// The escapes say that a side is meant: a utility under an `ltr:` or `rtl:` variant, a
// stylesheet's rule under `[dir="rtl"]`, `[dir="ltr"]` or `:dir()`, and, for a position measured
// in pixels of the viewport or of a video frame, a style written at a call to `physicalStyle` of
// `@finisher/ui` (logical-css/source.mjs), where a position's own names pass (`left`, `right`,
// `inset`, a transition of them) and a side of margin, padding or border does not. There is no comment that silences a finding. Every
// string is read as classes, so a string that only looks like one ("left-1" as an id) takes
// another name: that is the cost of catching a table of classes.
// Not covered: the block axis (`mt-`, `top-`: every language shipped is written in lines from the
// top), and `translate-x-*`, `origin-*` and `clip-path`, which have no logical form (README of
// packages/ui, "Right-to-left").
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { isTestFile, SOURCE, UNPARSED } from "./i18n/source.mjs";
import { sourceFindings } from "./logical-css/source.mjs";
import { cssFindings } from "./logical-css/stylesheet.mjs";
import { report, rootArg, walk } from "./walk.mjs";

export { logicalUtility } from "./logical-css/utilities.mjs";
export { cssFindings, sourceFindings };

const ROOTS = ["apps/client/", "packages/ui/"];

const HINT = [
  "LOGICAL_CSS: layout mirrors for right-to-left languages (sp9 spec §11.1), so write the logical form. Where one side is meant in both directions, say so:" +
    ' an ltr: or rtl: variant on a utility (in @apply too: "@apply ltr:left-0 rtl:left-0"), or a [dir="rtl"] or :dir(rtl) selector in a stylesheet; to centre, "inset-x-0 mx-auto" names no side.',
  'LOGICAL_CSS: every string of a source file is read as classes, so a string that only looks like one ("left-1" as an id) takes another name.' +
    " A style has two ways out: for layout, the logical property the finding names; for a position measured in pixels of the viewport or of a video frame, which does not mirror," +
    " the object written at a call to physicalStyle of @finisher/ui: style={physicalStyle({ left: x, top: y })}." +
    " Only left, right, top, bottom, inset and a transition of them pass there: a side of margin, padding or border is layout." +
    " An object among the arguments of any other call in a style is read as a style, written there or named from a const of the file:" +
    " give a function that makes a style what was measured (toStyle(rect)), not an object that names sides.",
];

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
        // A constant far from any style says which call made it one.
        const reached = f.reached === undefined ? "" : ` (a style because line ${f.reached.line} gives it to ${f.reached.call})`;
        out.push(`${path}:${f.line}: LOGICAL_CSS: "${f.found}" is physical: write "${f.instead}"${centre}${reached}`);
      }
    } catch (e) {
      if (!(e instanceof SyntaxError)) throw e;
      out.push(`${path}:${e.loc?.line ?? 1}: LOGICAL_CSS: does not parse: ${e.message}`);
    }
  }
  const unparsed = out.some((line) => line.includes(": LOGICAL_CSS: does not parse: "));
  if (out.some((line) => line.includes(" is physical: "))) out.push(...HINT);
  if (unparsed) out.push(`LOGICAL_CSS: ${UNPARSED}`);
  return out;
}

if (import.meta.main) report(violations(rootArg()));
