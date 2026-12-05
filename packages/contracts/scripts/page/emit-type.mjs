// The TypeScript type of a schema's wire side, as text (sp9 plan Task 5): what the page sends and
// receives is JSON, so a payload or an answer is typed by its schema's encoded side. A
// transformation, renamed keys, a class and a brand all end in a plain encoded tree, and that tree
// is what is written: the emitter reads the schema's own tree and follows each node's encoding to
// its end (`wire`). A check narrows no type: the page gets types, never validators.
//
// One exception to "encoded": a value kept as stored (`kept`, src/kept.ts) is `Any` to the schema
// and is typed by the schema its check holds, by that schema's own (type) side, for the value
// passes through untouched and is checked against that side. Under it no encoding is followed.
//
// A stored record (`stored("<Name>")`, src/generated/schemas.ts) says nothing of its shape either:
// Rust validated it, and it is typed as the model type of that name, which its check's JSON
// Schema carries as `x-stored`. It is written `T.<Name>`: the file that holds it imports
// `@finisher/core-types` as `T`, types only (`CORE_TYPES`). The name must be one the model
// exports (`modelTypes`). A schema that has a shape of its own and carries the marker (a stored
// key) is written by its shape.
//
// What has no JSON form, or no finite text, is refused by name and place and never approximated:
// PAGE_TYPE_UNSUPPORTED <what> at <where>.
import { KEPT_TYPED } from "../../src/kept.ts";

const IDENTIFIER = /^[A-Za-z_$][\w$]*$/;

function refuse(what, where) {
  throw new Error(`PAGE_TYPE_UNSUPPORTED ${what} at ${where}`);
}

/** `text` with every line after its first moved two columns in. */
const nest = (text) => text.replaceAll("\n", "\n  ");
/** A union inside another type's position that binds tighter: in parentheses. */
const grouped = (ast, text) => (ast._tag === "Union" && text.includes("|") ? `(${text})` : text);

/** The node the wire carries for `ast`: the end of its encoding. Under a kept value (`options.kept`), `ast` itself. */
function wire(ast, options) {
  let end = ast;
  if (!options.kept) while (end.encoding !== undefined) end = end.encoding.at(-1).to;
  return end;
}
/** Whether the member or element `ast` types may be left out. */
const optional = (ast, options) => wire(ast, options).context?.isOptional === true;

/** The schema a kept value is checked against, when `ast` is one. */
function keptTyped(ast) {
  for (const check of ast.checks ?? []) {
    const typed = check.annotations?.[KEPT_TYPED];
    if (typed !== undefined) return typed;
  }
  return undefined;
}

/** The name a stored record's check gives, when `ast` carries one. */
function storedName(ast) {
  for (const check of ast.checks ?? []) {
    const name = check.annotations?.toJsonSchema?.({})?.["x-stored"];
    if (typeof name === "string") return name;
  }
  return undefined;
}

/** Whether `ast` is any object: no member of its own, every key holding anything. */
const isAnyObject = (ast) => ast.propertySignatures.length === 0 && ast.indexSignatures.length === 1 && ast.indexSignatures[0].parameter._tag === "String" && ast.indexSignatures[0].type._tag === "Unknown";

function objects(ast, where, options) {
  const stored = isAnyObject(ast) ? storedName(ast) : undefined;
  if (stored !== undefined) {
    if (!options.modelTypes.has(stored)) refuse(`a stored record named ${stored}, which is no model type`, where);
    return `T.${stored}`;
  }
  const members = ast.propertySignatures.map(({ name, type }) => {
    if (typeof name === "symbol") refuse("a member named by a symbol", where);
    const key = IDENTIFIER.test(String(name)) ? String(name) : JSON.stringify(String(name));
    return `  readonly ${key}${optional(type, options) ? "?" : ""}: ${nest(emit(type, `${where}.${String(name)}`, options))};`;
  });
  const parts = members.length > 0 ? [`{\n${members.join("\n")}\n}`] : [];
  for (const { parameter, type } of ast.indexSignatures) {
    if (parameter._tag !== "String") refuse(`an index signature keyed by ${parameter._tag}`, where);
    parts.push(`{\n  readonly [key: string]: ${nest(emit(type, `${where}{}`, options))};\n}`);
  }
  return parts.length === 0 ? "Record<string, never>" : parts.join(" & ");
}

function arrays(ast, where, options) {
  if (ast.rest.length > 1) refuse("a tuple with elements after its rest", where);
  const rest = ast.rest.length === 1 ? emit(ast.rest[0], `${where}[]`, options) : undefined;
  if (ast.elements.length === 0) return `ReadonlyArray<${rest ?? "never"}>`;
  const elements = ast.elements.map((e, i) => `${grouped(wire(e, options), emit(e, `${where}[${i}]`, options))}${optional(e, options) ? "?" : ""}`);
  if (rest !== undefined) elements.push(`...Array<${rest}>`);
  return `readonly [${elements.join(", ")}]`;
}

function union(ast, where, options) {
  const members = [...new Set(ast.types.map((t, i) => grouped(wire(t, options), emit(t, `${where}|${i}`, options))))];
  if (members.length === 0) return "never";
  if (members.length === 1) return members[0];
  return members.some((m) => m.includes("\n")) ? members.map((m) => `| ${nest(m)}`).join("\n") : members.join(" | ");
}

/** The type of what the wire carries for `ast`. */
function emit(ast, where, options) {
  const end = wire(ast, options);
  if (end !== ast) return emit(end, where, options);
  switch (ast._tag) {
    case "String":
      return "string";
    case "Number":
      return "number";
    case "Boolean":
      return "boolean";
    case "Null":
      return "null";
    case "Undefined":
      return "undefined";
    case "Never":
      return "never";
    case "Unknown":
      return "unknown";
    case "Any": {
      const typed = keptTyped(ast);
      return typed === undefined ? "unknown" : emit(typed.ast, where, { ...options, kept: true });
    }
    case "Literal":
      if (typeof ast.literal === "bigint") refuse("a bigint literal", where);
      return JSON.stringify(ast.literal);
    case "Objects":
      return objects(ast, where, options);
    case "Arrays":
      return arrays(ast, where, options);
    case "Union":
      return union(ast, where, options);
    case "Declaration":
      return refuse("a declared type with no encoding", where);
    case "Suspend":
      return refuse("a recursive schema (suspend)", where);
    default:
      return refuse(ast._tag, where);
  }
}

/** The import a file needs when one of its types names a stored record. */
export const CORE_TYPES = 'import type * as T from "@finisher/core-types";\n';

/**
 * The TypeScript type of `schema`'s wire side. `where` names it in a refusal (`<tag> payload`);
 * `modelTypes` are the names `@finisher/core-types` exports, which a stored record may be typed by.
 */
export function typeOf(schema, where = "the schema", { modelTypes = new Set() } = {}) {
  return emit(schema.ast, where, { modelTypes, kept: false });
}
