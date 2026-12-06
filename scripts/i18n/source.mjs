// What the source scanners share (sp9 plan P1): the parser, a walk over its tree, and which files
// are product source. JSX needs a real parser and TypeScript 7 offers none in-process, so the
// language and layout gates (check-i18n.mjs, check-logical-css.mjs) read source with @babel/parser,
// a dev-only dependency. Nothing here builds or runs the code it reads.
import { parse } from "@babel/parser";

/** The files a scanner parses. */
export const SOURCE = /\.(ts|tsx|mts|cts|js|jsx|mjs|cjs)$/;
const TEST = /(\.(test|spec)\.|(^|\/)(tests?|e2e)\/|\.d\.[mc]?ts$)/;

/** Whether `path` is a test, a spec, an end-to-end run or a declaration file: not what a person is shown. */
export const isTestFile = (path) => TEST.test(path);

/**
 * The tree of a source file. JSX is read only where the extension says so: in a `.ts` file `<T>x`
 * is a type assertion. Throws the parser's SyntaxError (`loc.line`) on a file that does not parse.
 */
export function parseSource(text, path) {
  const plugins = [];
  if (/\.[mc]?tsx?$/.test(path)) plugins.push("typescript");
  if (/\.[jt]sx$/.test(path)) plugins.push("jsx");
  return parse(text, { sourceType: "module", plugins });
}

/** What a scanner says after a file that does not parse. */
export const UNPARSED = "fix the syntax; if the repository now uses syntax the scanner does not read (a decorator, `import defer`), add its plugin to parseSource in scripts/i18n/source.mjs.";

const SKIP = new Set(["loc", "start", "end", "range", "extra", "comments", "leadingComments", "trailingComments", "innerComments", "tokens", "errors"]);

/** Calls `visit(node, above)` for every node under `node`, parents first; `above` is the nodes over it, outermost first. */
export function walk(node, visit, above = []) {
  if (node === null || typeof node !== "object") return;
  if (Array.isArray(node)) {
    for (const child of node) walk(child, visit, above);
    return;
  }
  if (typeof node.type !== "string") return;
  visit(node, above);
  above.push(node);
  for (const key in node) if (!SKIP.has(key)) walk(node[key], visit, above);
  above.pop();
}

const FUNCTION = /^(Function(Declaration|Expression)|ArrowFunctionExpression|ObjectMethod|Class(Private)?Method)$/;
const BLOCK = /^(Program|BlockStatement|StaticBlock|For(In|Of)?Statement|SwitchStatement|CatchClause)$/;

/** The names a binding pattern declares: an identifier, or what a destructuring takes out. */
function declared(pattern) {
  if (pattern === null || pattern === undefined) return [];
  if (pattern.type === "Identifier") return [pattern.name];
  if (pattern.type === "ObjectPattern") return pattern.properties.flatMap((p) => declared(p.type === "RestElement" ? p.argument : p.value));
  if (pattern.type === "ArrayPattern") return pattern.elements.flatMap(declared);
  if (pattern.type === "AssignmentPattern") return declared(pattern.left);
  if (pattern.type === "RestElement") return declared(pattern.argument);
  return pattern.type === "TSParameterProperty" ? declared(pattern.parameter) : [];
}

/**
 * The scope a declaration made under `above` belongs to: the nearest function or the program, or,
 * for all but a `var` (`kind`), the nearest block.
 */
export const scopeOf = (above, kind) => above.findLast((n) => FUNCTION.test(n.type) || n.type === "Program" || (kind !== "var" && BLOCK.test(n.type)));

/**
 * The scopes of a file that declare `name` as a value: the program for an import (not one of a
 * type) or a declaration of the file, a function for its parameter or its own constant, a block.
 * A bare `name(...)` under one of them calls that declaration, not the global of that name.
 */
export function scopesDeclaring(ast, name) {
  const scopes = new Set();
  walk(ast, (node, above) => {
    const inside = (kind) => scopeOf(above, kind);
    if (node.type === "ImportDeclaration") {
      if (node.importKind !== "type" && node.specifiers.some((s) => s.importKind !== "type" && s.local.name === name)) scopes.add(inside());
    } else if (node.type === "VariableDeclarator") {
      if (declared(node.id).includes(name)) scopes.add(inside(above.at(-1).kind));
    } else if (node.type === "CatchClause") {
      if (declared(node.param).includes(name)) scopes.add(node);
    } else if (node.type === "ClassDeclaration") {
      if (node.id?.name === name) scopes.add(inside());
    } else if (FUNCTION.test(node.type)) {
      if (node.params.flatMap(declared).includes(name) || (node.type === "FunctionExpression" && node.id?.name === name)) scopes.add(node);
      if (node.type === "FunctionDeclaration" && node.id?.name === name) scopes.add(inside());
    }
  });
  return scopes;
}

/** The name of a property key, a JSX attribute or a member's property; undefined when it is computed. */
export function nameOf(key, computed = false) {
  if (key === null || key === undefined) return undefined;
  if (key.type === "JSXIdentifier") return key.name;
  if (key.type === "JSXNamespacedName") return `${key.namespace.name}:${key.name.name}`;
  if (key.type === "StringLiteral") return key.value;
  if (key.type === "Identifier" && !computed) return key.name;
  return undefined;
}

/** `node` without the wrappers that change no value: parentheses and TypeScript's `as`, `satisfies` and `!`. */
export function unwrap(node) {
  let at = node;
  while (at !== null && at !== undefined && (at.type === "ParenthesizedExpression" || at.type === "TSAsExpression" || at.type === "TSSatisfiesExpression" || at.type === "TSNonNullExpression")) at = at.expression;
  return at;
}

/** The text of a string literal or of a template without expressions; undefined for anything else. */
export function textOf(node) {
  if (node?.type === "StringLiteral") return node.value;
  if (node?.type === "TemplateLiteral" && node.expressions.length === 0) return node.quasis[0].value.cooked ?? node.quasis[0].value.raw;
  return undefined;
}

/** What a call or a `new` calls by its last name (`t`, `i18n.t`, `dialog?.showErrorBox`); undefined for anything else. */
export function calleeName(node) {
  if (node.type !== "CallExpression" && node.type !== "OptionalCallExpression" && node.type !== "NewExpression") return undefined;
  const callee = unwrap(node.callee);
  if (callee.type === "Identifier") return callee.name;
  if (callee.type === "MemberExpression" || callee.type === "OptionalMemberExpression") return nameOf(callee.property, callee.computed);
  return undefined;
}

/** How a first-party message is asked for, and a plugin's. */
const MESSAGE_CALLS = new Set(["t", "tPlugin"]);
/** What a string's method gives back that is still the message. */
const STILL_TEXT = new Set(["toUpperCase", "toLowerCase", "toLocaleUpperCase", "toLocaleLowerCase", "trim", "trimStart", "trimEnd", "normalize"]);

const OTHER_LITERAL = new Set(["NumericLiteral", "BigIntLiteral", "BooleanLiteral", "NullLiteral", "RegExpLiteral"]);

/** Whether `node` is a literal that is no string: a number (also under a sign), a boolean, `null`, a pattern. */
function isOtherLiteral(node) {
  const at = unwrap(node);
  if (at?.type === "UnaryExpression" && (at.operator === "-" || at.operator === "+")) return isOtherLiteral(at.argument);
  return OTHER_LITERAL.has(at?.type);
}

/**
 * Whether `node`'s value is a message: a call that asks for one, a choice that may yield one, or
 * one whose case or white space is changed. A call to `t` asks for a message whether its key is
 * written or held in a variable (`t(key)`); only a first argument that is a literal of another
 * kind makes it something else: `t(0.5)` is arithmetic.
 */
export function yieldsMessage(node) {
  const at = unwrap(node);
  if (at === null || at === undefined) return false;
  if (at.type === "ConditionalExpression") return yieldsMessage(at.consequent) || yieldsMessage(at.alternate);
  if (at.type === "LogicalExpression") return yieldsMessage(at.left) || yieldsMessage(at.right);
  if (at.type !== "CallExpression" && at.type !== "OptionalCallExpression") return false;
  const name = calleeName(at);
  if (MESSAGE_CALLS.has(name)) return !isOtherLiteral(at.arguments[0]);
  return STILL_TEXT.has(name) && yieldsMessage(unwrap(at.callee).object);
}
