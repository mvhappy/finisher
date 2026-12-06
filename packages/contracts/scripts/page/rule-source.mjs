// A rule's functions, taken from their source (sp9 plan Task 5). An RPC's rule
// (src/rpc/<feature>.ts `RULES`) holds functions of the payload: an escalation, a device-only
// test. A function is not data, so the page gets the server's own text: the arrow as written, and
// with it every constant or function it reads, from its module or through a relative import, and
// what those read in turn. The page then compiles the same expressions against its wire types.
//
// A function that reads anything else (a package, a `let`, a name that is not exported) is refused:
// PAGE_RULE_NOT_CLOSED. Read with the repository's parser (scripts/i18n/source.mjs); nothing runs.
// Scoping is by name, not by block: a helper shadowed inside a function is still taken (harmless),
// and types are not followed (the generated file is type-checked, which finds a missing one).
import { posix } from "node:path";
import { nameOf, parseSource, unwrap, walk } from "../../../../scripts/i18n/source.mjs";

/** The rule members that are functions the page's `mayCall` calls. */
export const RULE_FUNCTIONS = ["escalate", "deviceOnly"];

const GLOBALS = new Set(["undefined", "NaN", "Infinity", "Object", "Array", "Set", "Map", "Number", "String", "Boolean", "Math", "JSON"]);
const VALUE_WRAPPERS = new Set(["TSAsExpression", "TSSatisfiesExpression", "TSNonNullExpression"]);
const isType = (node) => node.type.startsWith("TS") && !VALUE_WRAPPERS.has(node.type);
const isFunction = (node) => node.type === "ArrowFunctionExpression" || node.type === "FunctionExpression" || node.type === "FunctionDeclaration";

/** The names a pattern binds. */
function bindings(pattern, into) {
  if (pattern === null || pattern === undefined) return;
  if (pattern.type === "Identifier") into.add(pattern.name);
  else if (pattern.type === "ObjectPattern") for (const p of pattern.properties) bindings(p.type === "RestElement" ? p.argument : p.value, into);
  else if (pattern.type === "ArrayPattern") for (const e of pattern.elements) bindings(e, into);
  else if (pattern.type === "AssignmentPattern") bindings(pattern.left, into);
  else if (pattern.type === "RestElement") bindings(pattern.argument, into);
}

/** The names `node` reads that it does not bind itself and that are no global, in source order. */
function freeNames(node) {
  const bound = new Set();
  const read = new Set();
  walk(node, (at, above) => {
    if (isType(at) || above.some(isType)) return;
    if (isFunction(at)) {
      if (at.id) bound.add(at.id.name);
      for (const p of at.params) bindings(p, bound);
    } else if (at.type === "VariableDeclarator") bindings(at.id, bound);
    else if (at.type === "CatchClause") bindings(at.param, bound);
    else if (at.type === "Identifier") {
      const parent = above[above.length - 1];
      const isMember = (parent?.type === "MemberExpression" || parent?.type === "OptionalMemberExpression") && parent.property === at && !parent.computed;
      const isKey = (parent?.type === "ObjectProperty" || parent?.type === "ObjectMethod") && parent.key === at && !parent.computed && parent.shorthand !== true;
      if (!isMember && !isKey) read.add(at.name);
    }
  });
  return [...read].filter((name) => !bound.has(name) && !GLOBALS.has(name));
}

/** A module's text, its top-level constants and functions by name, and what it imports by local name. */
function moduleOf(read, path, cache) {
  if (cache.has(path)) return cache.get(path);
  const text = read(path);
  if (text === undefined) throw new Error(`PAGE_RULE_SOURCE_MISSING ${path}`);
  const top = new Map();
  const imports = new Map();
  for (const statement of parseSource(text, path).program.body) {
    if (statement.type === "ImportDeclaration" && statement.importKind !== "type") {
      for (const s of statement.specifiers) {
        if (s.type === "ImportSpecifier" && s.importKind !== "type") imports.set(s.local.name, { source: statement.source.value, imported: nameOf(s.imported) });
        else if (s.type !== "ImportSpecifier") imports.set(s.local.name, { source: statement.source.value, imported: undefined });
      }
      continue;
    }
    const exported = statement.type === "ExportNamedDeclaration" && statement.declaration !== null;
    const node = exported ? statement.declaration : statement;
    if (node.type === "FunctionDeclaration") top.set(node.id.name, { node, id: node.id, exported });
    else if (node.type === "VariableDeclaration" && node.kind === "const" && node.declarations.length === 1 && node.declarations[0].id.type === "Identifier") {
      top.set(node.declarations[0].id.name, { node, id: node.declarations[0].id, exported });
    }
  }
  const module = { path, text, top, imports };
  cache.set(path, module);
  return module;
}

/**
 * The rule functions of the feature modules `paths` (read through `read(path)`, paths relative to
 * one root): `rules`, tag to `{ escalate?, deviceOnly? }` as source text, for the rules that have
 * one; `helpers`, name to the declaration each function needs, a helper after what it reads.
 */
export function sliceRules(read, paths) {
  const cache = new Map();
  const rules = new Map();
  const helpers = new Map();
  const from = new Map();

  /** Takes the declaration `name` of `module` (emitted as `as`), and first what it reads. */
  const take = (module, name, as, site) => {
    const found = module.top.get(name);
    const { node, id } = found;
    for (const free of freeNames(node)) need(module, free, site);
    const text = module.text.slice(node.start, id.start) + as + module.text.slice(id.end, node.end);
    if (helpers.has(as) && helpers.get(as) !== text) throw new Error(`PAGE_RULE_HELPER_CLASH ${as} is one thing in ${from.get(as)} and another in ${module.path}`);
    if (!helpers.has(as)) {
      helpers.set(as, text);
      from.set(as, module.path);
    }
  };

  /** Resolves a name read in `module`: a declaration of its own, or one a relative import names. */
  const need = (module, name, site) => {
    if (module.top.has(name)) return take(module, name, name, site);
    const refuse = (why) => {
      throw new Error(`PAGE_RULE_NOT_CLOSED ${site} reads ${name}, ${why}`);
    };
    const imported = module.imports.get(name);
    if (imported === undefined) refuse("which is no constant or function of its module or of one it imports");
    if (!imported.source.startsWith(".")) refuse(`which comes from the package ${imported.source}`);
    const target = posix.normalize(posix.join(posix.dirname(module.path), imported.source));
    const other = moduleOf(read, target, cache);
    if (imported.imported === undefined || other.top.get(imported.imported)?.exported !== true) refuse(`which ${target} does not export as a constant or a function`);
    return take(other, imported.imported, name, site);
  };

  for (const path of paths) {
    const module = moduleOf(read, path, cache);
    const table = unwrap(module.top.get("RULES")?.node.declarations[0].init);
    if (table?.type !== "ObjectExpression") throw new Error(`PAGE_RULES_MISSING ${path} has no RULES object`);
    for (const entry of table.properties) {
      const tag = entry.type === "ObjectProperty" ? nameOf(entry.key, entry.computed) : undefined;
      const rule = unwrap(entry.value);
      if (tag === undefined || rule?.type !== "ObjectExpression") continue;
      const functions = {};
      for (const member of rule.properties) {
        const name = member.type === "ObjectProperty" || member.type === "ObjectMethod" ? nameOf(member.key, member.computed) : undefined;
        if (!RULE_FUNCTIONS.includes(name)) continue;
        const site = `${JSON.stringify(tag)}.${name} (${path})`;
        if (member.type !== "ObjectProperty" || member.value.type !== "ArrowFunctionExpression") throw new Error(`PAGE_RULE_NOT_INLINE ${site} is not an arrow function written in the rule`);
        for (const free of freeNames(member.value)) need(module, free, site);
        functions[name] = module.text.slice(member.value.start, member.value.end);
      }
      if (Object.keys(functions).length > 0) rules.set(tag, functions);
    }
  }
  return { rules, helpers };
}

/** The exported interfaces and type aliases `names` of a module, each with the doc comment above it, as written. */
export function sliceDeclarations(text, path, names) {
  const body = parseSource(text, path).program.body;
  return names.map((name) => {
    const statement = body.find((s) => s.type === "ExportNamedDeclaration" && (s.declaration?.type === "TSInterfaceDeclaration" || s.declaration?.type === "TSTypeAliasDeclaration") && s.declaration.id.name === name);
    if (statement === undefined) throw new Error(`PAGE_DECLARATION_MISSING ${path} exports no interface or type ${name}`);
    const doc = statement.leadingComments?.at(-1);
    const start = doc?.type === "CommentBlock" && doc.value.startsWith("*") ? doc.start : statement.start;
    return text.slice(start, statement.end);
  });
}
