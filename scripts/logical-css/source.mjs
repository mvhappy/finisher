// check-logical-css.mjs, a source file: the classes in its strings and the styles it writes.
//
// Every string is read as classes. A style is read in these places and no other:
// - the object of a `style` attribute, also through a condition, and `style={name}` followed to
//   a `const` of the same file;
// - an object annotated with, or that `satisfies`, `CSSProperties`;
// - what follows the first argument of `Object.assign(<x>.style, ...)`;
// - the first argument of `<x>.style.setProperty`, with its value;
// - an assignment to `<x>.style.<property>`, and the text assigned to `<x>.style.cssText`.
// A value is read when it is written as a string or a template: a side (`textAlign: "left"`), a
// four-value shorthand that names its sides, a transition of a physical property. An object that is none of these
// is not a style: a box's own `left` and `right`, a constant for canvas drawing
// (`{ paddingLeft: 12 }`), what is destructured from a computed style.
import { nameOf, parseSource, unwrap, walk as visit } from "../i18n/source.mjs";
import { logicalProperty, logicalShorthand, logicalTransition, logicalValue } from "./properties.mjs";
import { cssFindings } from "./stylesheet.mjs";
import { utilitiesIn } from "./utilities.mjs";

const kebab = (name) => name.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
const camel = (name) => name.replace(/-([a-z])/g, (_, c) => c.toUpperCase());

/** Whether a type is `CSSProperties`, by that name or as a member (`React.CSSProperties`). */
function isStyleType(annotation) {
  const type = annotation?.type === "TSTypeAnnotation" ? annotation.typeAnnotation : annotation;
  if (type?.type !== "TSTypeReference") return false;
  const name = type.typeName.type === "TSQualifiedName" ? type.typeName.right : type.typeName;
  return name.name === "CSSProperties";
}

/** Whether `node` is `<x>.style`. */
const isStyleOf = (node) => (node?.type === "MemberExpression" || node?.type === "OptionalMemberExpression") && nameOf(node.property, node.computed) === "style";

/** The findings of a source file, `{ line, found, instead }`, in the order they are written. Throws on a file that does not parse. */
export function sourceFindings(text, path) {
  const out = [];
  const add = (node, found, instead, offset = 0, down = 0) => out.push({ at: node.start + offset, line: node.loc.start.line + down, found, instead });
  const ast = parseSource(text, path);

  const constants = new Map();
  visit(ast, (node, above) => {
    if (node.type === "VariableDeclarator" && node.id.type === "Identifier" && node.init !== null && above.at(-1).kind === "const") constants.set(node.id.name, [...(constants.get(node.id.name) ?? []), node.init]);
  });

  /** What a value is written as: its text, with the source of a template's expressions in their places; undefined when it is not written. */
  const written = (value) => {
    const at = unwrap(value);
    if (at?.type === "StringLiteral") return at.value;
    if (at?.type !== "TemplateLiteral") return undefined;
    return at.quasis.map((q, i) => (q.value.cooked ?? q.value.raw) + (i < at.expressions.length ? `\${${text.slice(at.expressions[i].start, at.expressions[i].end).replace(/\s+/g, "")}}` : "")).join("");
  };

  /** A style property by its name, and by its value where the value is a side. `name` is camel case as an object writes it, or `css`: CSS's own, as `setProperty` takes it. */
  const property = (node, name, value, { css: asCss = false } = {}) => {
    const css = asCss ? name : kebab(name);
    const same = (logical) => (asCss ? logical : camel(logical));
    const logical = logicalProperty(css);
    if (logical !== null) add(node, name, same(logical));
    const given = written(value);
    const found = `${name}: "${given}"`;
    const side = logicalValue(css, given);
    if (side !== null) add(node, found, `${name}: "${side}"`);
    const moved = logicalTransition(css, given);
    if (moved !== null) add(node, found, `${name}: "${moved}"`);
    const pairs = logicalShorthand(css, given);
    if (pairs !== null) add(node, found, pairs.map(([p, v]) => `${same(p)}: "${v}"`).join(", "));
  };

  const read = new Set();
  /** Reads the style a value is: an object, either side of a condition, or the file's constant of that name. */
  const style = (value, followed = new Set()) => {
    const at = unwrap(value);
    if (at === null || at === undefined) return;
    if (at.type === "JSXExpressionContainer") style(at.expression, followed);
    else if (at.type === "ConditionalExpression") [at.consequent, at.alternate].forEach((side) => style(side, followed));
    else if (at.type === "LogicalExpression") [at.left, at.right].forEach((side) => style(side, followed));
    else if (at.type === "Identifier" && !followed.has(at.name)) for (const init of constants.get(at.name) ?? []) style(init, new Set([...followed, at.name]));
    else if (at.type === "ObjectExpression" && !read.has(at)) {
      read.add(at);
      for (const p of at.properties) {
        const name = p.type === "ObjectProperty" ? nameOf(p.key, p.computed) : undefined;
        if (name !== undefined) property(p, name, p.value);
      }
    }
  };

  visit(ast, (node) => {
    if (node.type === "StringLiteral") for (const u of utilitiesIn(node.value)) add(node, u.found, u.instead, u.at + 1);
    else if (node.type === "TemplateElement") for (const u of utilitiesIn(node.value.raw)) add(node, u.found, u.instead, u.at, u.down);
    else if (node.type === "JSXAttribute" && nameOf(node.name) === "style") style(node.value);
    else if (node.type === "VariableDeclarator" && isStyleType(node.id.typeAnnotation)) style(node.init);
    else if (node.type === "TSSatisfiesExpression" && isStyleType(node.typeAnnotation)) style(node.expression);
    else if (node.type === "CallExpression" || node.type === "OptionalCallExpression") {
      const callee = unwrap(node.callee);
      const name = callee.type === "MemberExpression" || callee.type === "OptionalMemberExpression" ? nameOf(callee.property, callee.computed) : undefined;
      if (name === "assign" && unwrap(callee.object).type === "Identifier" && unwrap(callee.object).name === "Object" && isStyleOf(unwrap(node.arguments[0]))) node.arguments.slice(1).forEach((argument) => style(argument));
      else if (name === "setProperty" && isStyleOf(unwrap(callee.object)) && written(node.arguments[0]) !== undefined) property(node, written(node.arguments[0]), node.arguments[1], { css: true });
    } else if (node.type === "AssignmentExpression" && node.left.type === "MemberExpression" && isStyleOf(unwrap(node.left.object))) {
      const name = nameOf(node.left.property, node.left.computed);
      if (name === "cssText") for (const f of cssFindings(written(node.right) ?? "")) add(node, f.found, f.instead);
      else if (name !== undefined) property(node, name, node.right);
    }
  });
  return out.sort((a, b) => a.at - b.at).map(({ line, found, instead }) => ({ line, found, instead }));
}
