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
import { isTestFile, nameOf, parseSource, SOURCE, UNPARSED, walk as visit } from "./i18n/source.mjs";
import { report, rootArg, walk } from "./walk.mjs";

const ROOTS = ["apps/client/", "packages/ui/"];
const SIDE = { left: "start", right: "end", l: "s", r: "e", tl: "ss", tr: "se", bl: "es", br: "ee", top: "start", bottom: "end" };
/** The values a spacing or inset utility takes: a number, `px`, `auto`, `full`, or an arbitrary or variable one. */
const VALUE = String.raw`(?:\d|px$|auto$|full$|\[|\()`;

/** The logical property for a physical CSS property, or null. */
export function logicalProperty(name) {
  let m;
  if (name === "left" || name === "right") return `inset-inline-${SIDE[name]}`;
  if ((m = /^(margin|padding|scroll-margin|scroll-padding)-(left|right)$/.exec(name))) return `${m[1]}-inline-${SIDE[m[2]]}`;
  if ((m = /^border-(left|right)(-width|-style|-color)?$/.exec(name))) return `border-inline-${SIDE[m[1]]}${m[2] ?? ""}`;
  if ((m = /^border-(top|bottom)-(left|right)-radius$/.exec(name))) return `border-${SIDE[m[1]]}-${SIDE[m[2]]}-radius`;
  return null;
}

/** The logical value where `property` takes a side as its value (`text-align: left`), or null. */
export function logicalValue(property, value) {
  if (value !== "left" && value !== "right") return null;
  if (property === "text-align") return SIDE[value];
  if (property === "float" || property === "clear") return `inline-${SIDE[value]}`;
  return null;
}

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
function* utilitiesIn(text) {
  for (const m of text.matchAll(/\S+/g)) {
    const instead = logicalUtility(m[0]);
    if (instead !== null) yield { found: m[0], instead, at: m.index, down: text.slice(0, m.index).split("\n").length - 1 };
  }
}

const kebab = (name) => name.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
const camel = (name) => name.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
/** Names no object but a style has: refused wherever they are written. */
const STYLE_ONLY = /^(margin|padding|scrollMargin|scrollPadding|border)(Top|Bottom)?(Left|Right)/;

/** The findings of a source file, `{ line, found, instead }`, in the order they are written. Throws on a file that does not parse. */
export function sourceFindings(text, path) {
  const out = [];
  const add = (node, found, instead, offset = 0, down = 0) => out.push({ at: node.start + offset, line: node.loc.start.line + down, found, instead });
  // A style property by its name, and by its value where the value is a side.
  const property = (node, name, value, inStyle) => {
    if (name === undefined || (!inStyle && !STYLE_ONLY.test(name))) return;
    const css = kebab(name);
    const logical = logicalProperty(css);
    if (logical !== null) add(node, name, camel(logical));
    const side = value?.type === "StringLiteral" ? logicalValue(css, value.value) : null;
    if (side !== null) add(node, `${name}: "${value.value}"`, `${name}: "${side}"`);
  };
  visit(parseSource(text, path), (node, above) => {
    if (node.type === "StringLiteral") for (const u of utilitiesIn(node.value)) add(node, u.found, u.instead, u.at + 1);
    else if (node.type === "TemplateElement") for (const u of utilitiesIn(node.value.raw)) add(node, u.found, u.instead, u.at, u.down);
    else if (node.type === "ObjectProperty") {
      const inStyle = above.some((n) => n.type === "JSXAttribute" && nameOf(n.name) === "style");
      property(node, nameOf(node.key, node.computed), node.value, inStyle);
    } else if (node.type === "AssignmentExpression" && node.left.type === "MemberExpression" && node.left.object.type === "MemberExpression") {
      if (nameOf(node.left.object.property, node.left.object.computed) === "style") property(node, nameOf(node.left.property, node.left.computed), node.right, true);
    }
  });
  return out.sort((a, b) => a.at - b.at).map(({ line, found, instead }) => ({ line, found, instead }));
}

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
