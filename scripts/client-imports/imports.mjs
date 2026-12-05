// Every module a source file names, read from its tree (scripts/i18n/source.mjs' parser): what
// check-client-imports.mjs judges and what the page entry's import graph follows (graph.mjs).
import { calleeName, nameOf, textOf, unwrap, walk } from "../i18n/source.mjs";

/** What loads a module through a call: `require`, and a test double's real module. */
const LOADERS = new Set(["require", "importActual", "importMock", "importOriginal"]);

/** The fixed start of a module named by an expression: a template's first text, or the left end of a `+`; "" when there is none. */
function fixedStart(node) {
  const at = unwrap(node);
  if (at?.type === "TemplateLiteral") return at.quasis[0].value.cooked ?? "";
  if (at?.type === "BinaryExpression" && at.operator === "+") return textOf(unwrap(at.left)) ?? fixedStart(at.left);
  return "";
}

/** Whether `node` is `import.meta.<name>`. */
function isImportMeta(node, name) {
  const at = unwrap(node);
  return (at?.type === "MemberExpression" || at?.type === "OptionalMemberExpression") && at.object.type === "MetaProperty" && at.object.meta.name === "import" && nameOf(at.property, at.computed) === name;
}

/** Every fixed text in a module named by an expression: its string literals and its templates' texts. */
function fixedParts(node) {
  const parts = [];
  walk(node, (at) => {
    if (at.type === "StringLiteral") parts.push(at.value);
    else if (at.type === "TemplateElement") parts.push(at.value.cooked ?? at.value.raw);
  });
  return parts;
}

/**
 * A module named by a call's first argument: its name, or when it is an expression its fixed
 * `start` and whether it `climbs`: a fixed text after the start holds `..`, so a name that
 * starts inside a folder need not end there.
 */
function named(arg) {
  const source = textOf(unwrap(arg));
  if (source !== undefined) return { source };
  const start = fixedStart(arg);
  const parts = fixedParts(arg);
  const later = parts.toSpliced(parts.indexOf(start), parts.includes(start) ? 1 : 0);
  return { start, climbs: later.some((part) => part.includes("..")) };
}

/** Whether `node` is a call of `createRequire`, which answers a `require` of its own. */
const makesRequire = (node) => {
  const at = unwrap(node);
  return (at?.type === "CallExpression" || at?.type === "OptionalCallExpression") && calleeName(at) === "createRequire";
};

/** The names `ast` gives a `createRequire(…)` anywhere in the file, by declaration or by assignment. Scoping is by name, not by block. */
function requireNames(ast) {
  const names = new Set();
  walk(ast, (node) => {
    if (node.type === "VariableDeclarator" && node.id.type === "Identifier" && makesRequire(node.init)) names.add(node.id.name);
    else if (node.type === "AssignmentExpression" && node.left.type === "Identifier" && makesRequire(node.right)) names.add(node.left.name);
  });
  return names;
}

/**
 * The modules `ast` names, in source order: `{ source, line, form, erased }`, or
 * `{ start, climbs, … }` for one named by an expression. `erased` is true for what TypeScript
 * removes whole under `verbatimModuleSyntax`: an `import type` or `export type` statement and an
 * `import("x")` type.
 * `import { type X } from "x"` is not erased: the statement stays and loads `x`.
 * A `require` made by `createRequire(…)` is a `require`: called at once, or through a name the
 * file gives it (one imported from another file is not followed).
 * Two forms are a bundler's, not the language's, and load a file all the same:
 * `import.meta.glob(<pattern or patterns>)` (each pattern is a `source`, its wildcards kept; one
 * that begins with `!` only excludes and is not listed) and `new URL(<path>, import.meta.url)`
 * (a worker, a worklet or an asset the bundler emits).
 */
export function importsOf(ast) {
  const out = [];
  const requires = requireNames(ast);
  const isRequire = (callee) => makesRequire(callee) || (unwrap(callee)?.type === "Identifier" && requires.has(unwrap(callee).name));
  const add = (node, form, erased, what) => out.push({ ...what, line: node.loc.start.line, form, erased });
  walk(ast, (node) => {
    if (node.type === "ImportDeclaration") {
      const erased = node.importKind === "type";
      add(node, erased ? "import type" : "import", erased, { source: node.source.value });
    } else if ((node.type === "ExportNamedDeclaration" || node.type === "ExportAllDeclaration") && node.source) {
      const erased = node.exportKind === "type";
      add(node, erased ? "export type from" : "export from", erased, { source: node.source.value });
    } else if (node.type === "TSImportType") {
      // The parser's major versions hold the name under `argument` or `source`, bare or as a literal type.
      const name = node.argument ?? node.source;
      add(node, "import type", true, { source: (name.literal ?? name).value });
    } else if (node.type === "TSImportEqualsDeclaration" && node.moduleReference.type === "TSExternalModuleReference") {
      add(node, "require", node.importKind === "type", { source: node.moduleReference.expression.value });
    } else if (node.type === "ImportExpression") {
      add(node, "import()", false, named(node.source));
    } else if (node.type === "CallExpression" || node.type === "OptionalCallExpression") {
      if (node.callee.type === "Import") add(node, "import()", false, named(node.arguments[0]));
      else if (isImportMeta(node.callee, "glob") && node.arguments.length > 0) {
        const patterns = unwrap(node.arguments[0]);
        for (const pattern of patterns.type === "ArrayExpression" ? patterns.elements : [patterns]) {
          const what = named(pattern);
          if (what.source?.startsWith("!") !== true) add(node, "import.meta.glob", false, what);
        }
      }
      else if (LOADERS.has(calleeName(node)) && node.arguments.length > 0) add(node, calleeName(node), false, named(node.arguments[0]));
      else if (isRequire(node.callee) && node.arguments.length > 0) add(node, "require", false, named(node.arguments[0]));
    } else if (node.type === "NewExpression" && calleeName(node) === "URL" && node.arguments.length === 2 && isImportMeta(node.arguments[1], "url")) {
      add(node, "new URL", false, named(node.arguments[0]));
    }
  });
  return out;
}
