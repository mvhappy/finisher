// check-logical-css.mjs, a source file: the classes in its strings and the styles it writes.
import { nameOf, parseSource, walk as visit } from "../i18n/source.mjs";
import { logicalProperty, logicalValue } from "./properties.mjs";
import { utilitiesIn } from "./utilities.mjs";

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
