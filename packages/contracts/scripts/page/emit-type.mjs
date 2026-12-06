// The TypeScript type of what the wire carries for a schema, as text (sp9 plan Task 5).
//
// The wire is what the transport's codec writes, and that is `Schema.toCodecJson` of the schema
// (`RpcSerialization.layerNdjson`, apps/finisherd/src/transport.ts), not Effect's `Encoded` side.
// So the emitter reads the codec's own tree, the same function's, and follows each node's
// encoding to its end: a transformation, renamed keys, a class and a brand end in a plain tree,
// and where the codec gives a type a JSON form of its own (a bigint as digits, a date as text),
// that form is what is written. A check narrows no type: the page gets types, never validators.
//
// `undefined` is where the two sides part. The codec sends `null` for it, so what the page
// receives (an answer, a stream element, an error) says `null` wherever its schema admits
// `undefined`, also in an optional member, whose key may be absent as well. What the page sends
// (a payload, `sent`) keeps `undefined` where JSON leaves the key out and the server accepts it
// absent: an optional member and a record's value. Anywhere else a payload says `null` too.
// A payload's required member that takes anything (`Schema.Unknown`, `Schema.Any`) is written
// `{} | null`, anything but `undefined`: JSON would leave the key out and the server refuses it
// missing.
//
// A number is written `number`. The codec sends a number no check holds finite as
// `"NaN" | "Infinity" | "-Infinity"` when it is not; that is the server contract's to close (#1246).
//
// A value kept as stored (`kept`, src/kept.ts) is `Any` to the schema and the codec leaves it
// alone. It is typed by the schema its check holds, by that schema's own (type) side with no
// encoding followed, as JSON writes such a value: an undefined member left out (so a member that
// admits `undefined` is optional), an undefined list element `null`.
//
// A stored record (`stored("<Name>")`, src/generated/schemas.ts) says nothing of its shape either:
// Rust validated it, and it is typed as the model type of that name, which its check's JSON
// Schema carries as `x-stored`, also inside a kept value. It is written `T.<Name>`: the file that
// holds it imports `@finisher/core-types` as `T`, types only (`CORE_TYPES`). The name must be one
// the model exports (`modelTypes`). A schema that has a shape of its own and carries the marker (a
// stored key) is written by its shape.
//
// A struct that refuses other keys (`strictStruct`, src/strict.ts) is any value to the codec, read
// unchanged into the struct, so no codec rule runs inside it: the page sends the struct as JSON
// writes it. It is written by its own members, in a payload only; an `undefined` there that JSON
// cannot leave out has no text the server reads, and is refused.
//
// What has no JSON form, or no finite text, is refused by name and place and never approximated:
// PAGE_TYPE_UNSUPPORTED <what> at <where>. Two things that have a form are refused too: a member
// with a decoding default, whose encoded side says a `null` no value sent holds (the contract has
// none), and a redacted value, since a secret gets no page type by default.
// A default has no mark of its own in the tree (its link is a transformation like any other), so
// it is known by what it does: the member may be left out on the wire and is always there as
// decoded. An `Option` read from such a key (`OptionFromOptionalKey`, `OptionFromOptional`) does
// the same and is no default. It is known by its shape, and written by the key's own type: the
// decoded side declares itself an `Option`, and its one link ends at the key that may be left out,
// where no `Option` stands. A default on a member decoded as an `Option` has another shape (a
// second link, an `Option` at the key, or a required member between) and is refused as a default.
// So are two shapes the tree does not tell from one: an `Option` of an `Option` read from such a
// key, and such an `Option` encoded on by a link of its own.
import { Schema, SchemaTransformation } from "effect";
import { KEPT_TYPED } from "../../src/kept.ts";

const IDENTIFIER = /^[A-Za-z_$][\w$]*$/;

function refuse(what, where) {
  throw new Error(`PAGE_TYPE_UNSUPPORTED ${what} at ${where}`);
}

/** `text` with every line after its first moved two columns in. */
const nest = (text) => text.replaceAll("\n", "\n  ");

/** How the codec turns a number into JSON: the transformation of the link it hangs on a number no check holds finite. */
const NUMBER_TO_JSON = Schema.toCodecJson(Schema.Number).ast.encoding.at(-1).transformation;
/** The link that changes no value: what `strictStruct` reads any value through. */
const UNCHANGED = SchemaTransformation.passthrough();
/** How a redacted value's declaration names itself. */
const REDACTED = "effect/schema/Redacted";
/** How an `Option` declares itself: the decoded side of `OptionFromOptionalKey` and `OptionFromOptional`. */
const OPTION = "effect/schema/Option";
const isOption = (ast) => ast._tag === "Declaration" && ast.annotations?.representation?.id === OPTION;
/** Whether the member `ast` types is an `Option` read from a key that may be left out: one link, to that key, with no `Option` there. */
function isOptionFromOptional(ast) {
  if (!isOption(ast) || ast.encoding?.length !== 1) return false;
  const key = ast.encoding[0].to;
  return key.context?.isOptional === true && !isOption(key) && !(key._tag === "Union" && key.types.some(isOption));
}
/** Whether `ast` is the codec's "any JSON value", where it sends what it is given. */
const isJson = (ast) => ast._tag === "Declaration" && ast.annotations?.representation?.id === "effect/schema/Json";

/** The node the wire carries for `ast`: the end of its encoding. Under a kept value (`options.kept`), `ast` itself. */
function wire(ast, options) {
  let end = ast;
  if (!options.kept) while (end.encoding !== undefined) end = end.encoding.at(-1).to;
  return end;
}
/** Whether a kept value's `ast` admits `undefined`, which JSON writes as no member at all. */
const admitsUndefined = (ast) => ast._tag === "Undefined" || (ast._tag === "Union" && ast.types.some(admitsUndefined));
/** Whether the member or element `ast` types may be left out. */
const optional = (ast, options) => wire(ast, options).context?.isOptional === true || (options.kept && admitsUndefined(ast));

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
    options.found?.add("stored");
    return `T.${stored}`;
  }
  const members = ast.propertySignatures.map(({ name, type }) => {
    if (typeof name === "symbol") refuse("a member named by a symbol", where);
    const key = IDENTIFIER.test(String(name)) ? String(name) : JSON.stringify(String(name));
    const leftOut = optional(type, options);
    // Required as decoded and optional on the wire: an `Option` read from the key is none when it is missing, and anything else a default filled in.
    if (!options.kept && leftOut && type.context?.isOptional !== true && !isOptionFromOptional(type)) refuse("a member with a decoding default", `${where}.${String(name)}`);
    const required = options.sent && !options.kept && !leftOut;
    return `  readonly ${key}${leftOut ? "?" : ""}: ${nest(emit(type, `${where}.${String(name)}`, options, options.kept || (options.sent && leftOut), false, required))};`;
  });
  const parts = members.length > 0 ? [`{\n${members.join("\n")}\n}`] : [];
  for (const { parameter, type } of ast.indexSignatures) {
    if (parameter._tag !== "String") refuse(`an index signature keyed by ${parameter._tag}`, where);
    parts.push(`{\n  readonly [key: string]: ${nest(emit(type, `${where}{}`, options, options.kept || options.sent))};\n}`);
  }
  return parts.length === 0 ? "Record<string, never>" : parts.join(" & ");
}

function arrays(ast, where, options) {
  if (ast.rest.length > 1) refuse("a tuple with elements after its rest", where);
  const rest = ast.rest.length === 1 ? emit(ast.rest[0], `${where}[]`, options) : undefined;
  if (ast.elements.length === 0) return rest === undefined ? "readonly []" : `ReadonlyArray<${rest}>`;
  const elements = ast.elements.map((e, i) => `${emit(e, `${where}[${i}]`, options, false, true)}${optional(e, options) ? "?" : ""}`);
  if (rest !== undefined) elements.push(`...Array<${rest}>`);
  return `readonly [${elements.join(", ")}]`;
}

function union(ast, where, options, absent, tight, required) {
  const members = [...new Set(ast.types.map((t, i) => emit(t, `${where}|${i}`, options, absent, true, required)))];
  if (members.length === 0) return "never";
  if (members.length === 1) return members[0];
  const text = members.some((m) => m.includes("\n")) ? members.map((m) => `| ${nest(m)}`).join("\n") : members.join(" | ");
  return tight ? `(${text})` : text;
}

/**
 * The type of what the wire carries for `ast`. `absent`: an `undefined` here is a key JSON leaves
 * out (the member of a payload or of a kept value that may be missing), so it stays `undefined`;
 * anywhere else the wire has `null` for it. `tight`: the place binds tighter than `|` (a tuple's
 * element, a union's member), so a union there is written in parentheses, whatever node it is
 * reached through. `required`: a payload's member whose key must be there, so "anything" is
 * anything but `undefined`.
 */
function emit(ast, where, options, absent = false, tight = false, required = false) {
  const anything = required ? "{} | null" : "unknown";
  const link = options.kept ? undefined : ast.encoding?.at(-1);
  if (link !== undefined) {
    // The codec's own links, read on the node they hang on.
    if (ast._tag === "Undefined" && link.to._tag === "Null") return absent ? "undefined" : "null";
    if (ast._tag === "Number" && link.transformation === NUMBER_TO_JSON) return "number";
    if (ast._tag === "Unknown" && isJson(link.to)) return anything;
    if (ast._tag === "Declaration" && ast.annotations?.representation?.id === REDACTED) refuse("a redacted value (Redacted)", where);
    if (ast._tag === "Declaration" && isJson(link.to)) refuse("a declared type with no encoding", where);
    if (ast._tag === "ObjectKeyword") refuse("ObjectKeyword", where);
    // A struct read unchanged from any value: the wire carries the struct itself, with no codec rule inside.
    if (ast._tag === "Objects" && link.transformation === UNCHANGED && link.to._tag === "Any" && keptTyped(link.to) === undefined) {
      if (!options.sent) refuse("a struct that refuses other keys (strictStruct) in what the page receives", where);
      return objects(ast, where, { ...options, strict: true });
    }
    return emit(link.to, where, options, absent, tight, required);
  }
  // Under a kept value no encoding is followed, but a stored record is one by its encoding, and keeps its name.
  if (options.kept && ast.encoding !== undefined) {
    const end = wire(ast, { kept: false });
    if (end._tag === "Objects" && isAnyObject(end) && storedName(end) !== undefined) return objects(end, where, options);
  }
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
      if (options.strict && !absent) refuse("undefined where JSON cannot leave it out, in a struct that refuses other keys", where);
      return absent ? "undefined" : "null";
    case "Never":
      return "never";
    case "Unknown":
      return anything;
    case "Any": {
      const typed = keptTyped(ast);
      if (typed === undefined) return anything;
      options.found?.add("kept");
      return emit(typed.ast, where, { ...options, kept: true }, absent, tight);
    }
    case "Literal":
      if (typeof ast.literal === "bigint") refuse("a bigint literal", where);
      return JSON.stringify(ast.literal);
    case "Objects":
      return objects(ast, where, options);
    case "Arrays":
      return arrays(ast, where, options);
    case "Union":
      return union(ast, where, options, absent, tight, required);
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

/** `schema` as the transport's codec holds it. What the codec itself refuses is refused here by its word. */
function codecOf(schema, where) {
  try {
    return Schema.toCodecJson(schema);
  } catch (e) {
    return refuse(`a schema the JSON codec refuses (${e.message})`, where);
  }
}

/**
 * The TypeScript type of what the wire carries for `schema`: what the page receives, or with
 * `sent` what it sends. `where` names it in a refusal (`<tag> payload`); `modelTypes` are the
 * names `@finisher/core-types` exports, which a stored record may be typed by. `found`, a set,
 * gains `"kept"` and `"stored"` when the type holds a value kept as stored or a stored record:
 * the two places where the text is not Effect's own type of the schema.
 */
export function typeOf(schema, where = "the schema", { modelTypes = new Set(), sent = false, found } = {}) {
  return emit(codecOf(schema, where).ast, where, { modelTypes, sent, found, kept: false });
}
