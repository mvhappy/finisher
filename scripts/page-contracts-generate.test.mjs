// packages/contracts/scripts/generate-page.mjs, rule by rule on small fixtures: the wire type of
// each schema construct the generator emits, each one it refuses, and how a rule's functions are
// taken from their source. The real output is held by the drift gate, not here.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { answerTypes, errorDetailsFile, keptAnswersFile, sharedError } from "../packages/contracts/scripts/generate-page.mjs";
import { typeOf } from "../packages/contracts/scripts/page/emit-type.mjs";
import { sliceDeclarations, sliceRules } from "../packages/contracts/scripts/page/rule-source.mjs";
import { stored } from "../packages/contracts/src/generated/schemas.ts";
import { EmptyObject, kept, KEPT_TYPED } from "../packages/contracts/src/kept.ts";
import { strictStruct } from "../packages/contracts/src/strict.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
// effect is the contracts' dependency, not the root's: the same module the generator loads.
const contracts = createRequire(join(ROOT, "packages/contracts/package.json"));
const { Effect, Option, Schema, SchemaTransformation } = contracts("effect");
const { RpcSchema } = contracts("effect/rpc");

const S = Schema;
const lines = (...l) => l.join("\n");
const refused = (schema, what) => assert.throws(() => typeOf(schema, "fixture.rpc payload"), { message: `PAGE_TYPE_UNSUPPORTED ${what}` });

// --- the wire type of each construct

test("scalars, null and literals", () => {
  assert.equal(typeOf(S.String), "string");
  assert.equal(typeOf(S.Number), "number");
  assert.equal(typeOf(S.Boolean), "boolean");
  assert.equal(typeOf(S.Null), "null");
  assert.equal(typeOf(S.Literal("a")), '"a"');
  assert.equal(typeOf(S.Literals(["a", 2, true])), '"a" | 2 | true');
});

test("unknown and any are unknown: the wire holds any JSON there", () => {
  assert.equal(typeOf(S.Unknown), "unknown");
  assert.equal(typeOf(S.Any), "unknown");
});

test("a check narrows no type: the page gets types, not validators", () => {
  assert.equal(typeOf(S.String.check(S.isMinLength(1), S.isPattern(/^a/))), "string");
  assert.equal(typeOf(S.Number.check(S.isInt())), "number");
});

test("a struct: each member read-only, a name that is no identifier quoted", () => {
  assert.equal(typeOf(S.Struct({ id: S.String, "x-stored": S.Number })), lines("{", "  readonly id: string;", '  readonly "x-stored": number;', "}"));
});

test("an optional key is `?`; where it may also hold undefined, what the page receives says null", () => {
  assert.equal(typeOf(S.Struct({ a: S.optionalKey(S.String), b: S.optional(S.Number) })), lines("{", "  readonly a?: string;", "  readonly b?: number | null;", "}"));
  assert.equal(typeOf(S.Struct({ a: S.NullishOr(S.String), l: S.Array(S.UndefinedOr(S.String)) })), lines("{", "  readonly a: string | null;", "  readonly l: ReadonlyArray<string | null>;", "}"));
});

test("what the page sends keeps undefined where JSON leaves the key out: an optional member, a record's value", () => {
  const sent = { sent: true };
  assert.equal(typeOf(S.Struct({ a: S.optionalKey(S.String), b: S.optional(S.Number) }), "x", sent), lines("{", "  readonly a?: string;", "  readonly b?: number | undefined;", "}"));
  assert.equal(typeOf(S.Record(S.String, S.UndefinedOr(S.Number)), "x", sent), lines("{", "  readonly [key: string]: number | undefined;", "}"));
  // Under the optional member, a list's element and a required member are null again.
  assert.equal(typeOf(S.Struct({ o: S.optional(S.Struct({ r: S.UndefinedOr(S.String), l: S.Array(S.UndefinedOr(S.String)) })) }), "x", sent), lines("{", "  readonly o?: | {", "      readonly r: string | null;", "      readonly l: ReadonlyArray<string | null>;", "    }", "  | undefined;", "}"));
});

test("a payload's required member that takes anything is anything but undefined, which JSON would leave out; elsewhere it stays unknown", () => {
  const schema = S.Struct({ v: S.Unknown, a: S.Any, o: S.optionalKey(S.Unknown), l: S.Array(S.Unknown), r: S.Record(S.String, S.Unknown), u: S.Union([S.String, S.Unknown]) });
  const sent = lines("{", "  readonly v: {} | null;", "  readonly a: {} | null;", "  readonly o?: unknown;", "  readonly l: ReadonlyArray<unknown>;", "  readonly r: {", "    readonly [key: string]: unknown;", "  };", "  readonly u: string | {} | null;", "}");
  assert.equal(typeOf(schema, "fixture.rpc payload", { sent: true }), sent);
  assert.equal(typeOf(S.Struct({ v: S.Unknown })), lines("{", "  readonly v: unknown;", "}"));
  assert.equal(typeOf(strictStruct({ v: S.Unknown }), "fixture.rpc payload", { sent: true }), lines("{", "  readonly v: {} | null;", "}"));
});

test("a struct that refuses other keys (strictStruct) is sent as its struct, alone and as a union's member", () => {
  const sent = { sent: true };
  assert.equal(typeOf(strictStruct({ a: S.String, b: S.optional(S.Number) }), "x", sent), lines("{", "  readonly a: string;", "  readonly b?: number | undefined;", "}"));
  assert.equal(typeOf(S.Union([strictStruct({ a: S.String }), strictStruct({ b: S.String })]), "x", sent), lines("| {", "    readonly a: string;", "  }", "| {", "    readonly b: string;", "  }"));
});

test("a number is `number` whether or not a check holds it finite (#1246)", () => {
  assert.equal(typeOf(S.Struct({ a: S.Number, b: S.Finite, c: S.optionalKey(S.Number.check(S.isGreaterThan(0))) })), lines("{", "  readonly a: number;", "  readonly b: number;", "  readonly c?: number;", "}"));
});

test("a struct with no members is an empty object", () => {
  assert.equal(typeOf(S.Struct({})), "Record<string, never>");
});

test("a nested struct is indented under its member", () => {
  assert.equal(typeOf(S.Struct({ at: S.Struct({ rev: S.Number }) })), lines("{", "  readonly at: {", "    readonly rev: number;", "  };", "}"));
});

test("an array, and an array of structs", () => {
  assert.equal(typeOf(S.Array(S.String)), "ReadonlyArray<string>");
  assert.equal(typeOf(S.mutable(S.Array(S.String))), "ReadonlyArray<string>");
  assert.equal(typeOf(S.Array(S.Struct({ id: S.String }))), lines("ReadonlyArray<{", "  readonly id: string;", "}>"));
});

test("a tuple, with an optional element and with a rest", () => {
  assert.equal(typeOf(S.Tuple([S.String, S.optionalKey(S.Number)])), "readonly [string, number?]");
  assert.equal(typeOf(S.TupleWithRest(S.Tuple([S.String]), [S.Number])), "readonly [string, ...Array<number>]");
});

test("a union in a tuple's element is in parentheses, also when a kept value holds it", () => {
  assert.equal(typeOf(S.Tuple([S.Union([S.String, S.Number]), S.optionalKey(S.Union([S.String, S.Boolean]))])), "readonly [(string | number), (string | boolean)?]");
  assert.equal(typeOf(S.Tuple([S.optionalKey(kept(S.Union([S.String, S.Number])))])), "readonly [(string | number)?]");
});

test("a tuple of nothing is the empty tuple, not a list of never", () => {
  assert.equal(typeOf(S.Tuple([])), "readonly []");
  assert.equal(typeOf(S.Struct({ none: S.Tuple([]) })), lines("{", "  readonly none: readonly [];", "}"));
});

test("a record is an index signature; a record of literal keys is a struct", () => {
  assert.equal(typeOf(S.Record(S.String, S.Number)), lines("{", "  readonly [key: string]: number;", "}"));
  assert.equal(typeOf(S.Record(S.Literals(["a", "b"]), S.Number)), lines("{", "  readonly a: number;", "  readonly b: number;", "}"));
});

test("a struct with a rest is its members and the index signature, intersected", () => {
  const schema = S.StructWithRest(S.Struct({ type: S.String }), [S.Record(S.String, S.Unknown)]);
  assert.equal(typeOf(schema), lines("{", "  readonly type: string;", "} & {", "  readonly [key: string]: unknown;", "}"));
});

test("a union: on one line when its members are, else one member a line; a member is written once", () => {
  assert.equal(typeOf(S.NullOr(S.String)), "string | null");
  assert.equal(typeOf(S.Union([S.String, S.String.check(S.isMinLength(1))])), "string");
  assert.equal(
    typeOf(S.Union([S.Struct({ type: S.Literal("a") }), S.Struct({ type: S.Literal("b") })])),
    lines("| {", '    readonly type: "a";', "  }", "| {", '    readonly type: "b";', "  }"),
  );
  assert.equal(typeOf(S.Array(S.Union([S.String, S.Number]))), "ReadonlyArray<string | number>");
});

test("renamed keys are emitted by their wire name", () => {
  const schema = S.Struct({ session: S.String, run: S.optionalKey(S.Number) }).pipe(S.encodeKeys({ session: "sessionInfo" }));
  assert.equal(typeOf(schema), lines("{", "  readonly sessionInfo: string;", "  readonly run?: number;", "}"));
});

test("a transformation is emitted as its encoded side, at any depth", () => {
  const wire = S.Array(S.String).pipe(S.decodeTo(S.Union([S.Literal("all"), S.Array(S.String)]), SchemaTransformation.transform({ decode: (l) => l, encode: (v) => (v === "all" ? ["*"] : v) })));
  assert.equal(typeOf(wire), "ReadonlyArray<string>");
  assert.equal(typeOf(S.Struct({ n: S.NumberFromString, kinds: wire })), lines("{", "  readonly n: string;", "  readonly kinds: ReadonlyArray<string>;", "}"));
});

test("a declared type with an encoding is its encoded side", () => {
  const declared = S.Struct({ a: S.String }).pipe(S.decodeTo(S.declare((u) => typeof u === "object"), SchemaTransformation.passthrough({ strict: false })));
  assert.equal(typeOf(declared), lines("{", "  readonly a: string;", "}"));
});

test("a class is its fields, and a brand is the type it brands", () => {
  class Point extends S.Class("Point")({ x: S.Number }) {}
  assert.equal(typeOf(Point), lines("{", "  readonly x: number;", "}"));
  assert.equal(typeOf(S.String.pipe(S.brand("Id"))), "string");
});

test("a value kept as stored is typed by the schema it is checked against, also under a key and in a list", () => {
  const typed = S.Struct({ a: S.Number, b: S.optionalKey(S.String) });
  const body = ["{", "  readonly a: number;", "  readonly b?: string;", "}"];
  assert.equal(typeOf(kept(typed)), lines(...body));
  assert.equal(typeOf(S.Struct({ k: S.optionalKey(kept(typed)) })), lines("{", "  readonly k?: {", "    readonly a: number;", "    readonly b?: string;", "  };", "}"));
  assert.equal(typeOf(S.Array(kept(S.String))), "ReadonlyArray<string>");
  assert.equal(typeOf(EmptyObject), "Record<string, never>");
});

test("a kept value is typed as JSON writes it: a member that admits undefined may be missing, an undefined list element is null", () => {
  const typed = S.Struct({ a: S.optional(S.String), u: S.UndefinedOr(S.Number), l: S.Array(S.UndefinedOr(S.String)) });
  assert.equal(typeOf(kept(typed)), lines("{", "  readonly a?: string | undefined;", "  readonly u?: number | undefined;", "  readonly l: ReadonlyArray<string | null>;", "}"));
});

test("a kept value is typed as it is stored: the checked schema's own side, not its encoded one", () => {
  const renamed = S.Struct({ at: S.Number }).pipe(S.encodeKeys({ at: "seenAt" }));
  assert.equal(typeOf(kept(renamed)), lines("{", "  readonly at: number;", "}"));
  assert.equal(typeOf(kept(S.toEncoded(renamed))), lines("{", "  readonly seenAt: number;", "}"));
});

test("a stored record is the model type its check names; a plain record, and a shaped schema with the marker, are written by shape", () => {
  const model = { modelTypes: new Set(["CommittedTx"]) };
  assert.equal(typeOf(stored("CommittedTx"), "x", model), "T.CommittedTx");
  assert.equal(typeOf(S.Struct({ records: S.Array(stored("CommittedTx")) }), "x", model), lines("{", "  readonly records: ReadonlyArray<T.CommittedTx>;", "}"));
  const plain = S.Record(S.String, S.Unknown).pipe(S.decodeTo(S.Unknown, SchemaTransformation.passthrough({ strict: false })));
  assert.equal(typeOf(plain, "x", model), lines("{", "  readonly [key: string]: unknown;", "}"));
  const marked = S.Struct({ args: S.Array(S.String) }).check(S.makeFilter(() => true, { toJsonSchema: () => ({ "x-stored": "CommittedTx" }) }));
  assert.equal(typeOf(marked, "x", model), lines("{", "  readonly args: ReadonlyArray<string>;", "}"));
});

test("a stored record inside a kept value is the model type too, and one that names no model type is refused there", () => {
  const model = { modelTypes: new Set(["Op", "UiContributions"]) };
  const typed = S.Struct({ ops: S.Array(stored("Op")), ui: S.optionalKey(stored("UiContributions")), other: S.Unknown });
  assert.equal(typeOf(kept(typed), "x", model), lines("{", "  readonly ops: ReadonlyArray<T.Op>;", "  readonly ui?: T.UiContributions;", "  readonly other: unknown;", "}"));
  refused(S.Struct({ v: kept(S.Struct({ r: stored("NotInTheModel") })) }), "a stored record named NotInTheModel, which is no model type at fixture.rpc payload.v.r");
});

// --- what is refused, by name and place

test("a type the codec gives a JSON form is written by that form", () => {
  assert.equal(typeOf(S.Struct({ at: S.Array(S.Date), n: S.BigInt, bytes: S.Uint8Array })), lines("{", "  readonly at: ReadonlyArray<string>;", "  readonly n: string;", "  readonly bytes: string;", "}"));
  assert.equal(typeOf(S.Union([S.Boolean, S.Symbol])), "string | boolean");
  assert.equal(typeOf(S.Void), "null");
});

test("a type with no wire form is refused where it stands", () => {
  refused(S.Struct({ at: S.Array(S.declare((u) => u instanceof URL)) }), "a declared type with no encoding at fixture.rpc payload.at[]");
  refused(S.Struct({ v: S.Json }), "a declared type with no encoding at fixture.rpc payload.v");
});

test("an enum, the object keyword and a member named by a symbol are refused", () => {
  refused(S.Struct({ e: S.Enum({ A: "a" }) }), "Enum at fixture.rpc payload.e");
  refused(S.Struct({ o: S.ObjectKeyword }), "ObjectKeyword at fixture.rpc payload.o");
  // The codec itself refuses a symbol for a name, and its word is passed on.
  refused(S.Struct({ [Symbol.for("k")]: S.String }), "a schema the JSON codec refuses (Objects property names must be strings) at fixture.rpc payload");
});

test("a bigint literal and a unique symbol are the text the codec sends, and refused in a kept value, which JSON would write itself", () => {
  assert.equal(typeOf(S.Struct({ one: S.Literal(1n), mark: S.UniqueSymbol(Symbol.for("a")) })), lines("{", '  readonly one: "1";', '  readonly mark: "Symbol(a)";', "}"));
  refused(S.Struct({ v: kept(S.Struct({ one: S.Literal(1n) })) }), "a bigint literal at fixture.rpc payload.v.one");
  refused(S.Struct({ v: kept(S.Struct({ mark: S.UniqueSymbol(Symbol.for("a")) })) }), "UniqueSymbol at fixture.rpc payload.v.mark");
  // `kept` refuses a symbol-named member itself; a check that carries the annotation by hand reaches the emitter's own refusal.
  const byHand = S.Any.check(S.makeFilter(() => true, { [KEPT_TYPED]: S.Struct({ [Symbol.for("k")]: S.String }) }));
  refused(S.Struct({ v: byHand }), "a member named by a symbol at fixture.rpc payload.v");
});

test("a struct that refuses other keys is refused in what the page receives: the codec's null is not written inside it", () => {
  refused(S.Struct({ v: strictStruct({ a: S.optional(S.String) }) }), "a struct that refuses other keys (strictStruct) in what the page receives at fixture.rpc payload.v");
});

test("inside a struct that refuses other keys, an undefined that JSON cannot leave out is refused: the server reads no null there", () => {
  const where = "undefined where JSON cannot leave it out, in a struct that refuses other keys at x";
  assert.throws(() => typeOf(strictStruct({ a: S.UndefinedOr(S.String) }), "x", { sent: true }), { message: `PAGE_TYPE_UNSUPPORTED ${where}.a|1` });
  assert.throws(() => typeOf(strictStruct({ l: S.Array(S.UndefinedOr(S.String)) }), "x", { sent: true }), { message: `PAGE_TYPE_UNSUPPORTED ${where}.l[]|1` });
});

test("a member with a decoding default is refused: its type would say a null no value sent holds", () => {
  const schema = S.Struct({ a: S.String.pipe(S.withDecodingDefault(Effect.succeed("d"))) });
  refused(schema, "a member with a decoding default at fixture.rpc payload.a");
  assert.throws(() => typeOf(schema, "fixture.rpc payload", { sent: true }), { message: "PAGE_TYPE_UNSUPPORTED a member with a decoding default at fixture.rpc payload.a" });
});

// A default on a member decoded as an Option is a default still, whichever of its links holds it.
const none = Effect.succeed(Option.none());
const noneEncoded = Effect.succeed({ _tag: "None" });
const orDefault = SchemaTransformation.transform({ decode: Option.some, encode: Option.getOrElse(() => "d") });
const OPTION_DEFAULTS = [
  ["withDecodingDefault", S.Option(S.String).pipe(S.withDecodingDefault(noneEncoded))],
  ["withDecodingDefaultKey", S.Option(S.String).pipe(S.withDecodingDefaultKey(noneEncoded))],
  ["withDecodingDefaultType", S.Option(S.String).pipe(S.withDecodingDefaultType(none))],
  ["withDecodingDefaultTypeKey", S.Option(S.String).pipe(S.withDecodingDefaultTypeKey(none))],
  ["a default of null under an Option read from null", S.OptionFromNullOr(S.String).pipe(S.withDecodingDefault(Effect.succeed(null)))],
  ["a default on top of OptionFromOptionalKey", S.OptionFromOptionalKey(S.String).pipe(S.withDecodingDefaultTypeKey(Effect.succeed(Option.some("d"))))],
  ["an Option made from a member with a default", S.String.pipe(S.withDecodingDefault(Effect.succeed("d")), S.decodeTo(S.Option(S.String), orDefault))],
  ["OptionFromOptionalKey encoded on to a key with a default", S.OptionFromOptionalKey(S.Number).pipe(S.encodeTo(S.Number.pipe(S.withDecodingDefaultKey(Effect.succeed(7)))))],
];
for (const [name, member] of OPTION_DEFAULTS) {
  test(`a decoding default on a member decoded as an Option is refused, not taken for an Option read from a missing key: ${name}`, () => {
    const schema = S.Struct({ a: member });
    refused(schema, "a member with a decoding default at fixture.rpc payload.a");
    assert.throws(() => typeOf(schema, "fixture.rpc payload", { sent: true }), { message: "PAGE_TYPE_UNSUPPORTED a member with a decoding default at fixture.rpc payload.a" });
  });
}

test("an Option read from a key that may be missing is no decoding default: it is written by the key's own type, as the wire carries it", () => {
  const sent = { sent: true };
  const key = S.Struct({ a: S.OptionFromOptionalKey(S.String) });
  assert.equal(typeOf(key), lines("{", "  readonly a?: string;", "}"));
  assert.equal(typeOf(key, "x", sent), lines("{", "  readonly a?: string;", "}"));
  const member = S.Struct({ a: S.OptionFromOptional(S.String) });
  assert.equal(typeOf(member), lines("{", "  readonly a?: string | null;", "}"));
  assert.equal(typeOf(member, "x", sent), lines("{", "  readonly a?: string | undefined;", "}"));
});

test("a redacted value is refused: a secret gets no page type", () => {
  refused(S.Struct({ token: S.Redacted(S.String) }), "a redacted value (Redacted) at fixture.rpc payload.token");
});

test("a recursive schema is refused, not followed for ever", () => {
  const Tree = S.Struct({ name: S.String, kids: S.Array(S.suspend(() => Tree)) });
  refused(Tree, "a recursive schema (suspend) at fixture.rpc payload.kids[]");
});

test("a template literal, a tuple with elements after its rest and a record of patterned keys are refused", () => {
  refused(S.TemplateLiteral(["a", S.String]), "TemplateLiteral at fixture.rpc payload");
  refused(S.TupleWithRest(S.Tuple([S.String]), [S.Number, S.Boolean]), "a tuple with elements after its rest at fixture.rpc payload");
  refused(S.Record(S.TemplateLiteral(["a", S.String]), S.Number), "an index signature keyed by TemplateLiteral at fixture.rpc payload");
});

test("a stored record named for no model type is refused: its type would resolve to nothing", () => {
  refused(S.Struct({ record: stored("NotInTheModel") }), "a stored record named NotInTheModel, which is no model type at fixture.rpc payload.record");
});

test("a kept value whose stored side has no wire form is refused too", () => {
  refused(S.Struct({ v: kept(S.Struct({ at: S.Date })) }), "a declared type with no encoding at fixture.rpc payload.v.at");
});

// --- the error an RPC fails with

class Failed extends S.TaggedError()("Failed", { code: S.String, details: S.Unknown, fix: S.optional(S.String) }) {}

test("the error the RPCs fail with is written once, as the page receives it", () => {
  const file = errorDetailsFile({ codes: [], schemas: {}, error: Failed });
  assert.ok(file.includes(lines("export type WireError = {", '  readonly _tag: "Failed";', "  readonly code: string;", "  readonly details: unknown;", "  readonly fix?: string | null;", "};")), file);
});

test("the RPCs' one error is the schema each that can fail names; one that names another is refused by its tag", () => {
  class Other extends S.TaggedError()("Other", { code: S.String }) {}
  const rpc = (tag, errorSchema) => ({ _tag: tag, errorSchema });
  assert.equal(sharedError([rpc("a.never", S.Never), rpc("a.get", Failed), rpc("a.set", Failed)]), Failed);
  assert.throws(() => sharedError([rpc("a.get", Failed), rpc("a.odd", Other)]), { message: 'PAGE_ERROR_NOT_SHARED "a.odd" fails with another error than the RPCs before it: the page has one error type' });
});

// --- which answers the compile-time check cannot compare both ways

test("the answers that hold a kept value or a stored record are listed by tag, a stream's by its element, and no other is", () => {
  const rpc = (tag, successSchema) => ({ _tag: tag, successSchema });
  const typed = answerTypes([rpc("a.plain", S.Struct({ id: S.optional(S.String) })), rpc("a.kept", S.Struct({ node: kept(S.Struct({ a: S.Number })) })), rpc("a.stored", S.Array(stored("Op"))), rpc("a.empty", EmptyObject), rpc("a.watch", RpcSchema.Stream(S.Struct({ tx: stored("Op") }), S.Never))], { modelTypes: new Set(["Op"]) });
  assert.deepEqual(typed.map(({ tag, type }) => [tag, type]).slice(0, 1), [["a.plain", lines("{", "  readonly id?: string | null;", "}")]]);
  const file = keptAnswersFile(typed);
  assert.ok(file.endsWith(lines("export type KeptAnswerTag =", '  | "a.kept"', '  | "a.stored"', '  | "a.empty"', '  | "a.watch";', "")), file);
  assert.ok(keptAnswersFile(typed.slice(0, 1)).endsWith("export type KeptAnswerTag = never;\n"));
});

// --- a rule's functions, from their source

const RULE_TYPES = 'import type { RulesFor } from "./rule.ts";\n';
const read = (files) => (path) => files[path];
const rulesOf = (files) => sliceRules(read(files), ["rpc/a.ts"]);

test("a rule's escalation and device-only test are taken as written; what the page's mayCall does not read is left", () => {
  const { rules, helpers } = rulesOf({
    "rpc/a.ts": `${RULE_TYPES}export const RULES: RulesFor<typeof RPCS> = {
  "a.plain": { scopes: ["project.read"] },
  "a.start": { scopes: ["agent.run"], only: "people", escalate: (p) => (p.mode === "plan" ? ["project.read"] : (["project.read", "project.write"] as const)), unconfirmedIf: (p) => (p.dry ? "readOnly" : undefined) },
  "a.consent": { scopes: ["x"], deviceOnly: (p) => p.purpose === "training" && p.value === "on", allProjects: () => true },
};\n`,
  });
  assert.deepEqual(Object.fromEntries(rules), {
    "a.start": { escalate: '(p) => (p.mode === "plan" ? ["project.read"] : (["project.read", "project.write"] as const))' },
    "a.consent": { deviceOnly: '(p) => p.purpose === "training" && p.value === "on"' },
  });
  assert.deepEqual([...helpers], []);
});

test("a name a rule's function reads is taken with it: from its module, through an import, and what that reads in turn", () => {
  const { rules, helpers } = rulesOf({
    "rpc/a.ts": `import { isDry } from "../tx.ts";
import { FIELDS as ADMIN } from "../library.ts";
const control = (facts: RuleFacts): ReadonlyArray<Scope> => (facts.job === OTHER ? ["jobs.control"] : ["jobs.submit"]);
const OTHER = "other";
export const RULES = {
  "a.cancel": { scopes: ["jobs.read"], escalate: (_, facts) => control(facts) },
  "a.pause": { scopes: ["jobs.read"], escalate: (p, facts) => (p.all === true ? ["jobs.control"] : control(facts)) },
  "a.commit": { scopes: ["project.read"], escalate: (p) => (isDry(p) ? [] : ["project.write"]) },
  "a.set": { scopes: ["library.read"], escalate: (p) => (ADMIN.some((f) => p[f] !== undefined) ? ["library.admin"] : []) },
};\n`,
    "tx.ts": 'import { Schema } from "effect";\nexport const OTHER = Schema.String;\n/** Whether it is a dry run. */\nexport function isDry(payload: unknown): boolean {\n  return typeof payload === "object" && payload !== null && (payload as { dryRun?: unknown }).dryRun === true;\n}\n',
    "library.ts": 'export const FIELDS = ["hydrate", "aliases"] as const;\n',
  });
  assert.deepEqual([...rules.keys()], ["a.cancel", "a.pause", "a.commit", "a.set"]);
  // A helper comes after what it reads, so the generated file declares before it uses.
  assert.deepEqual([...helpers], [
    ["OTHER", 'const OTHER = "other";'],
    ["control", 'const control = (facts: RuleFacts): ReadonlyArray<Scope> => (facts.job === OTHER ? ["jobs.control"] : ["jobs.submit"]);'],
    ["isDry", 'function isDry(payload: unknown): boolean {\n  return typeof payload === "object" && payload !== null && (payload as { dryRun?: unknown }).dryRun === true;\n}'],
    ["ADMIN", 'const ADMIN = ["hydrate", "aliases"] as const;'],
  ]);
});

test("a function that reads what cannot come with it is refused, naming the RPC and the name", () => {
  const bad = (body, imports = "") => () => rulesOf({ "rpc/a.ts": `${imports}export const RULES = {\n  "a.x": { scopes: [], escalate: ${body} },\n};\n`, "other.ts": "const hidden = 1;\nexport let changing = 2;\n" });
  assert.throws(bad("(p) => (limit(p) ? [] : [])"), { message: 'PAGE_RULE_NOT_CLOSED "a.x".escalate (rpc/a.ts) reads limit, which is no constant or function of its module or of one it imports' });
  assert.throws(bad("(p) => (Schema.is(X)(p) ? [] : [])", 'import { Schema } from "effect";\n'), { message: 'PAGE_RULE_NOT_CLOSED "a.x".escalate (rpc/a.ts) reads Schema, which comes from the package effect' });
  assert.throws(bad("(p) => (hidden ? [] : [])", 'import { hidden } from "../other.ts";\n'), { message: 'PAGE_RULE_NOT_CLOSED "a.x".escalate (rpc/a.ts) reads hidden, which other.ts does not export as a constant or a function' });
  assert.throws(bad("(p) => (changing ? [] : [])", 'import { changing } from "../other.ts";\n'), { message: 'PAGE_RULE_NOT_CLOSED "a.x".escalate (rpc/a.ts) reads changing, which other.ts does not export as a constant or a function' });
});

test("a rule function that is not written in place is refused: its source cannot be taken", () => {
  const files = { "rpc/a.ts": 'const up = (p) => [];\nexport const RULES = {\n  "a.x": { scopes: [], escalate: up },\n};\n' };
  assert.throws(() => rulesOf(files), { message: 'PAGE_RULE_NOT_INLINE "a.x".escalate (rpc/a.ts) is not an arrow function written in the rule' });
});

test("two modules' helpers of one name must be the same text", () => {
  const module = (value) => `const N = ${value};\nexport const RULES = {\n  "${value}.x": { scopes: [], escalate: (p) => (p.n === N ? [] : []) },\n};\n`;
  assert.deepEqual([...sliceRules(read({ "rpc/a.ts": module(1), "rpc/b.ts": module(1) }), ["rpc/a.ts", "rpc/b.ts"]).helpers.keys()], ["N"]);
  assert.throws(() => sliceRules(read({ "rpc/a.ts": module(1), "rpc/b.ts": module(2) }), ["rpc/a.ts", "rpc/b.ts"]), { message: "PAGE_RULE_HELPER_CLASH N is one thing in rpc/a.ts and another in rpc/b.ts" });
});

test("a declaration is taken with its comment, and a missing one is named", () => {
  const text = "import type { Rpc } from \"effect/rpc\";\n/** A field. */\nexport interface BranchField {\n  readonly field: string;\n}\n\nexport interface Other {}\n";
  assert.deepEqual(sliceDeclarations(text, "rule.ts", ["BranchField"]), ["/** A field. */\nexport interface BranchField {\n  readonly field: string;\n}"]);
  assert.throws(() => sliceDeclarations(text, "rule.ts", ["Gone"]), { message: "PAGE_DECLARATION_MISSING rule.ts exports no interface or type Gone" });
});
