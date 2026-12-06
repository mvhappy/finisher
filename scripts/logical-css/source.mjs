// check-logical-css.mjs, a source file: the classes in its strings and the styles it writes.
//
// Every string is read as classes. A style is read in these places and no other:
// - the object of a `style` attribute, also through a condition, and `style={name}` followed to
//   a `const` of the same file;
// - in any of these places, an object among the arguments of a call, written there or named from
//   a `const` of the same file (`merge(base, { left: 0 })`, `toStyle(box)`): the function's result
//   is the style, so what the file gives it by a side's name is read as one, and its finding
//   names that call;
// - an object annotated with, or that `satisfies`, `CSSProperties`;
// - what follows the first argument of `Object.assign(<x>.style, ...)`;
// - the first argument of `<x>.style.setProperty`, with its value;
// - an assignment to `<x>.style.<property>`, and the text assigned to `<x>.style.cssText`.
// A value is read when it is written as a string or a template: a side (`textAlign: "left"`), a
// four-value shorthand that names its sides, a transition of a physical property. An object that is none of these
// is not a style: a box's own `left` and `right`, a constant for canvas drawing
// (`{ paddingLeft: 12 }`), what is destructured from a computed style.
// A name is followed as the language reads it: to the `const` of the nearest scope over the use
// that declares the name. A parameter, a destructured prop or a `let` of that name there is not
// the file's constant, and another function's own constant is not in reach.
//
// The escape, for a position that is physical by nature (pixels of the viewport or of a video
// frame): in an object written directly as an argument of `physicalStyle(...)` a position's own
// names are not refused: `left` and `right` (`top` and `bottom` never are), the `inset` shorthand
// and a transition of those. Everything else there is layout and is refused as anywhere: a side
// of margin, padding or border, their four-value shorthands and their transitions, and a side
// written as a value (`textAlign: "left"`, a `float`). The call is that helper when it is made by the bare
// name `physicalStyle` in a file that imports that name as a value (not as a type), not renamed,
// from `@finisher/ui` or from the helper's own file, and not under a function's own constant or
// parameter of that name. An object built elsewhere and given to it by name is read, so the
// escape stands where the sides are written.
import { posix } from "node:path";
import { nameOf, parseSource, scopeOf, scopesDeclaring, unwrap, walk as visit } from "../i18n/source.mjs";
import { isPosition, logicalProperty, logicalShorthand, logicalTransition, logicalValue } from "./properties.mjs";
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

const PHYSICAL = "physicalStyle";
/** Where `physicalStyle` is imported from: the design system, or its own file there. */
const PHYSICAL_PACKAGE = "@finisher/ui";
const PHYSICAL_FILE = "packages/ui/src/lib/physicalStyle.ts";

const isCall = (node) => node?.type === "CallExpression" || node?.type === "OptionalCallExpression";
/** Whether a call is made by the bare name `physicalStyle`: not `styles.physicalStyle(...)`, not `myPhysicalStyle(...)`. */
const isPhysicalCall = (node) => unwrap(node.callee).type === "Identifier" && unwrap(node.callee).name === PHYSICAL;

/** Whether an import declaration of the file at `path` brings in the helper, as a value, under its own name. */
const importsPhysical = (node, path) =>
  node.importKind !== "type" &&
  (node.source.value === PHYSICAL_PACKAGE || posix.join(posix.dirname(path), node.source.value) === PHYSICAL_FILE) &&
  node.specifiers.some((s) => s.type === "ImportSpecifier" && s.importKind !== "type" && nameOf(s.imported) === PHYSICAL && s.local.name === PHYSICAL);

/** A property at the helper's call: a position's own name is not physical there, any other is as anywhere. */
const logicalPlaced = (name) => (isPosition(name) ? null : logicalProperty(name));

/** Whether `node` is `<x>.style`. */
const isStyleOf = (node) => (node?.type === "MemberExpression" || node?.type === "OptionalMemberExpression") && nameOf(node.property, node.computed) === "style";

/**
 * The findings of a source file, `{ line, found, instead }`, in the order they are written; with
 * `reached`, `{ call, line }`, when the object is a style only because that call is given it by
 * name. Throws on a file that does not parse.
 */
export function sourceFindings(text, path) {
  const out = [];
  const add = (node, found, instead, offset = 0, down = 0, reached = undefined) => out.push({ at: node.start + offset, line: node.loc.start.line + down, found, instead, ...(reached === undefined ? {} : { reached }) });
  const ast = parseSource(text, path);

  /** The file's constants by name, each with the scope it is declared in and the nodes over its value. */
  const constants = new Map();
  /** The objects written at a call by the bare name `physicalStyle` that no function's own name hides, and whether the file imports the helper. */
  const physical = [];
  let imported = false;
  const hidden = [...scopesDeclaring(ast, PHYSICAL)].filter((scope) => scope.type !== "Program");
  visit(ast, (node, above) => {
    if (node.type === "VariableDeclarator" && node.id.type === "Identifier" && node.init !== null && above.at(-1).kind === "const") constants.set(node.id.name, [...(constants.get(node.id.name) ?? []), { init: node.init, scope: scopeOf(above, "const"), over: [...above, node] }]);
    else if (node.type === "ImportDeclaration") imported ||= importsPhysical(node, path);
    else if (isCall(node) && isPhysicalCall(node) && !hidden.some((scope) => above.includes(scope))) physical.push(...node.arguments.map(unwrap).filter((a) => a?.type === "ObjectExpression"));
  });

  const declaring = new Map();
  /** The constants `name` is where it is used under `over`: those of the nearest scope there that declares the name, if it declares it so. */
  const constantsAt = (name, over) => {
    if (!constants.has(name)) return [];
    if (!declaring.has(name)) declaring.set(name, scopesDeclaring(ast, name));
    const scope = over.findLast((node) => declaring.get(name).has(node));
    return constants.get(name).filter((constant) => constant.scope === scope);
  };
  /** A call as a finding names it: `toStyle(...)`, with its line. */
  const named = (call) => {
    const callee = text.slice(unwrap(call.callee).start, unwrap(call.callee).end);
    return { call: /^[\w$.?]+$/.test(callee) ? `${callee}(...)` : "a call", line: call.loc.start.line };
  };

  /** What a value is written as: its text, with the source of a template's expressions in their places; undefined when it is not written. */
  const written = (value) => {
    const at = unwrap(value);
    if (at?.type === "StringLiteral") return at.value;
    if (at?.type !== "TemplateLiteral") return undefined;
    return at.quasis.map((q, i) => (q.value.cooked ?? q.value.raw) + (i < at.expressions.length ? `\${${text.slice(at.expressions[i].start, at.expressions[i].end).replace(/\s+/g, "")}}` : "")).join("");
  };

  /**
   * A style property by its name, and by its value where the value is a side. `name` is camel case as an object writes it, or `css`: CSS's own,
   * as `setProperty` takes it. `placed`: at the helper's call, where a position's own names pass. `reached`: the call that makes the object a style.
   */
  const property = (node, name, value, { css: asCss = false, placed = false, reached } = {}) => {
    const css = asCss ? name : kebab(name);
    const same = (logical) => (asCss ? logical : camel(logical));
    const given = written(value);
    const found = `${name}: "${given}"`;
    const put = (what, instead) => add(node, what, instead, 0, 0, reached);
    const logicalOf = placed ? logicalPlaced : logicalProperty;
    const side = logicalValue(css, given);
    if (side !== null) put(found, `${name}: "${side}"`);
    const logical = logicalOf(css);
    if (logical !== null) put(name, same(logical));
    const moved = logicalTransition(css, given, logicalOf);
    if (moved !== null) put(found, `${name}: "${moved}"`);
    const pairs = placed && isPosition(css) ? null : logicalShorthand(css, given);
    if (pairs !== null) put(found, pairs.map(([p, v]) => `${same(p)}: "${v}"`).join(", "));
  };

  /** The objects written at a call to the helper, and those already read, which are not read again. */
  const placed = new Set(imported ? physical : []);
  const read = new Set();
  /**
   * Reads the style a value is: an object, either side of a condition, or the constant its name is there. `over`: the nodes over the value, by
   * which a name is resolved. `call`: the call the value is an argument of. `reached`: the call that was given, by name, the constant being read.
   */
  const style = (value, over, { followed = new Set(), call, reached } = {}) => {
    const at = unwrap(value);
    if (at === null || at === undefined) return;
    const same = { followed, call, reached };
    if (at.type === "JSXExpressionContainer") style(at.expression, over, same);
    else if (at.type === "ConditionalExpression") [at.consequent, at.alternate].forEach((side) => style(side, over, same));
    else if (at.type === "LogicalExpression") [at.left, at.right].forEach((side) => style(side, over, same));
    else if (at.type === "Identifier" && !followed.has(at.name)) for (const constant of constantsAt(at.name, over)) style(constant.init, constant.over, { followed: new Set([...followed, at.name]), reached: call === undefined ? reached : named(call) });
    // A call: what it is given, written there or under a name of the file.
    else if (isCall(at)) for (const argument of at.arguments) style(argument, over, { followed, call: at, reached });
    else if (at.type === "ObjectExpression" && !read.has(at)) {
      read.add(at);
      for (const p of at.properties) {
        const name = p.type === "ObjectProperty" ? nameOf(p.key, p.computed) : undefined;
        if (name !== undefined) property(p, name, p.value, { placed: placed.has(at), reached });
      }
    }
  };
  // The helper's argument is a style by its place, wherever the call stands.
  for (const object of placed) style(object, []);

  visit(ast, (node, above) => {
    const over = [...above, node];
    if (node.type === "StringLiteral") for (const u of utilitiesIn(node.value)) add(node, u.found, u.instead, u.at + 1);
    else if (node.type === "TemplateElement") for (const u of utilitiesIn(node.value.raw)) add(node, u.found, u.instead, u.at, u.down);
    else if (node.type === "JSXAttribute" && nameOf(node.name) === "style") style(node.value, over);
    else if (node.type === "VariableDeclarator" && isStyleType(node.id.typeAnnotation)) style(node.init, over);
    else if (node.type === "TSSatisfiesExpression" && isStyleType(node.typeAnnotation)) style(node.expression, over);
    else if (isCall(node)) {
      const callee = unwrap(node.callee);
      const name = callee.type === "MemberExpression" || callee.type === "OptionalMemberExpression" ? nameOf(callee.property, callee.computed) : undefined;
      if (name === "assign" && unwrap(callee.object).type === "Identifier" && unwrap(callee.object).name === "Object" && isStyleOf(unwrap(node.arguments[0]))) node.arguments.slice(1).forEach((argument) => style(argument, over));
      else if (name === "setProperty" && isStyleOf(unwrap(callee.object)) && written(node.arguments[0]) !== undefined) property(node, written(node.arguments[0]), node.arguments[1], { css: true });
    } else if (node.type === "AssignmentExpression" && node.left.type === "MemberExpression" && isStyleOf(unwrap(node.left.object))) {
      const name = nameOf(node.left.property, node.left.computed);
      if (name === "cssText") for (const f of cssFindings(written(node.right) ?? "")) add(node, f.found, f.instead);
      else if (name !== undefined) property(node, name, node.right);
    }
  });
  return out.sort((a, b) => a.at - b.at).map(({ at: _at, ...finding }) => finding);
}
