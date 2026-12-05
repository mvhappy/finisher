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
