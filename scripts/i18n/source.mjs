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
