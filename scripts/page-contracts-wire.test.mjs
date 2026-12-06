// The page's types against the wire itself (sp9 plan Task 5). The server's transport encodes with
// `RpcSerialization.layerNdjson` (apps/finisherd/src/transport.ts), whose codec is not Effect's
// `Encoded` side: it sends `null` where a value is `undefined`. So each row here puts a value
// through that codec (`RpcSerialization.ndjson.codecFor`), takes the JSON line that comes out, and
// asks the compiler whether the type the generator writes for the schema admits it. A payload goes
// the other way: the line the page's value stringifies to is decoded by the same codec.
// The emitter's text rules are scripts/page-contracts-generate.test.mjs.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { typeOf } from "../packages/contracts/scripts/page/emit-type.mjs";
import { FinError } from "../packages/contracts/src/errors.ts";
import { stored } from "../packages/contracts/src/generated/schemas.ts";
import { kept } from "../packages/contracts/src/kept.ts";
import { strictStruct } from "../packages/contracts/src/strict.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
// effect is the contracts' dependency, not the root's: the same module the generator and the server load.
const contracts = createRequire(join(ROOT, "packages/contracts/package.json"));
const { Exit, Option, Schema: S } = contracts("effect");
const { Rpc, RpcSerialization } = contracts("effect/rpc");

/** The transport's codec for `schema`. */
const codec = (schema) => RpcSerialization.ndjson.codecFor(schema);
/** What the server puts on the line for `value`: encoded by the codec, then written as JSON. */
const sent = (schema, value) => JSON.stringify(S.encodeUnknownSync(codec(schema))(value));
/** What the server reads from the line the page writes for `value`. */
const read = (schema, value) => S.decodeUnknownSync(codec(schema))(JSON.parse(JSON.stringify(value)));
/** A value as TypeScript source, `undefined` written out (JSON has no word for it). */
const source = (value) => (value === undefined ? "undefined" : Array.isArray(value) ? `[${value.map(source).join(", ")}]` : typeof value === "object" && value !== null ? `{ ${Object.entries(value).map(([k, v]) => `${JSON.stringify(k)}: ${source(v)}`).join(", ")} }` : JSON.stringify(value));

/** A row with its type: the generator's, or the refusal it stopped with, which fails the row and no other. */
function typed(row, where, options) {
  if (row.type !== undefined) return row;
  try {
    return { ...row, type: typeOf(row.schema, where, options) };
  } catch (e) {
    return { ...row, type: "never", refusal: e.message };
  }
}

const MODEL = "declare namespace T { type Op = { readonly type: string } }\n";
const model = { modelTypes: new Set(["Op"]) };

/** The compiler's errors for `const row: <type> = <value>`, by row: one run of the repository's tsc over a file a row. */
function compile(rows) {
  const dir = mkdtempSync(join(tmpdir(), "page-wire-"));
  try {
    const files = rows.map(({ type, value }, i) => {
      writeFileSync(join(dir, `row${i}.ts`), `${MODEL}export const row: ${type} = ${value};\n`);
      return join(dir, `row${i}.ts`);
    });
    const run = spawnSync(join(ROOT, "node_modules/.bin/tsc"), ["--noEmit", "--strict", "--exactOptionalPropertyTypes", "--pretty", "false", "--ignoreConfig", ...files], { encoding: "utf8" });
    assert.equal(run.error, undefined);
    const errors = rows.map(() => []);
    for (const [, i, message] of `${run.stdout}${run.stderr}`.matchAll(/row(\d+)\.ts\(\d+,\d+\): error (TS\d+: .*)/g)) errors[Number(i)].push(message);
    assert.equal(run.status === 0, errors.every((e) => e.length === 0), run.stdout);
    return errors;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

// --- what the server sends: an answer, a stream element, an error

class Point extends S.Class("Point")({ x: S.Number.check(S.isInt()), y: S.optional(S.String) }) {}
const failing = Rpc.make("fixture.fail", { error: FinError, success: S.Struct({ ok: S.optional(S.Boolean) }) });
/** The error of a failure as the transport writes it: the RPC's exit through the codec, `cause[0].error`. */
const failure = (error) => JSON.stringify(JSON.parse(sent(Rpc.exitSchema(failing), Exit.fail(error))).cause[0].error);

const RECEIVED = [
  { name: "the error an RPC fails with, `fix` and `class` set to undefined", type: typeOf(FinError, "the RPCs' error"), line: failure(new FinError({ code: "INTERNAL", message: "m", details: {}, fix: undefined, class: undefined })), carries: '"fix":null,"class":null' },
  { name: "the error an RPC fails with, `fix` and `class` left out", type: typeOf(FinError, "the RPCs' error"), line: failure(new FinError({ code: "INTERNAL", message: "m", details: { a: 1 } })), carries: '"details":{"a":1}}' },
  { name: "an optional member set to undefined", schema: S.Struct({ a: S.optional(S.String) }), value: { a: undefined }, carries: '{"a":null}' },
  { name: "an optional member left out", schema: S.Struct({ a: S.optional(S.String) }), value: {}, carries: "{}" },
  { name: "a required member that may be undefined", schema: S.Struct({ a: S.UndefinedOr(S.String) }), value: { a: undefined }, carries: '{"a":null}' },
  { name: "a member that may be null or undefined", schema: S.Struct({ a: S.NullishOr(S.String) }), value: { a: undefined }, carries: '{"a":null}' },
  { name: "an optional member that may be null", schema: S.Struct({ a: S.optional(S.NullOr(S.String)) }), value: { a: undefined }, carries: '{"a":null}' },
  { name: "a union with undefined in it", schema: S.Union([S.String, S.Undefined, S.Number.check(S.isInt())]), value: undefined, carries: "null" },
  { name: "an optional tuple element set to undefined", schema: S.Tuple([S.String, S.optional(S.Number.check(S.isInt()))]), value: ["a", undefined], carries: '["a",null]' },
  { name: "a tuple of nothing", schema: S.Struct({ none: S.Tuple([]) }), value: { none: [] }, carries: '{"none":[]}' },
  { name: "a list element that is undefined", schema: S.Array(S.UndefinedOr(S.String)), value: [undefined, "x"], carries: '[null,"x"]' },
  { name: "a record value that is undefined", schema: S.Record(S.String, S.UndefinedOr(S.String)), value: { k: undefined, j: "x" }, carries: '{"k":null,"j":"x"}' },
  { name: "a class with an optional field set to undefined", schema: Point, value: new Point({ x: 1, y: undefined }), carries: '{"x":1,"y":null}' },
  { name: "a renamed optional key set to undefined", schema: S.Struct({ at: S.optional(S.String) }).pipe(S.encodeKeys({ at: "seenAt" })), value: { at: undefined }, carries: '{"seenAt":null}' },
  // An Option read from a key that may be missing: none is the key left out, some is the value itself.
  { name: "an Option from an optional key that is none", schema: S.Struct({ a: S.OptionFromOptionalKey(S.String) }), value: { a: Option.none() }, carries: "{}" },
  { name: "an Option from an optional key that is some", schema: S.Struct({ a: S.OptionFromOptionalKey(S.String) }), value: { a: Option.some("x") }, carries: '{"a":"x"}' },
  { name: "an Option from an optional member that is none", schema: S.Struct({ a: S.OptionFromOptional(S.String) }), value: { a: Option.none() }, carries: "{}" },
  { name: "an Option from an optional member that is some", schema: S.Struct({ a: S.OptionFromOptional(S.String) }), value: { a: Option.some("x") }, carries: '{"a":"x"}' },
  { name: "an answer of nothing (void)", schema: S.Void, value: undefined, carries: "null" },
  { name: "a bigint", schema: S.Struct({ n: S.BigInt }), value: { n: 12n }, carries: '{"n":"12"}' },
  { name: "a bigint literal and a unique symbol", schema: S.Struct({ one: S.Literal(1n), mark: S.UniqueSymbol(Symbol.for("a")) }), value: { one: 1n, mark: Symbol.for("a") }, carries: '{"one":"1","mark":"Symbol(a)"}' },
  { name: "a date", schema: S.Struct({ at: S.Date }), value: { at: new Date(0) }, carries: '{"at":"1970-01-01T00:00:00.000Z"}' },
  { name: "any JSON (unknown)", schema: S.Struct({ v: S.Unknown }), value: { v: { a: [1, null] } }, carries: '{"v":{"a":[1,null]}}' },
  { name: "a stored record", schema: S.Struct({ r: stored("Op") }), value: { r: { type: "x" } }, carries: '{"r":{"type":"x"}}' },
  // A kept value passes the codec untouched and JSON writes it: an undefined member is left out, an undefined list element is null.
  { name: "a kept value with an undefined member and an undefined list element", schema: kept(S.Struct({ a: S.optional(S.String), u: S.UndefinedOr(S.Number), l: S.Array(S.UndefinedOr(S.String)), r: S.Record(S.String, S.UndefinedOr(S.Boolean)) })), value: { a: undefined, u: undefined, l: [undefined, "x"], r: { k: undefined } }, carries: '{"l":[null,"x"],"r":{}}' },
  { name: "a stored record inside a kept value", schema: kept(S.Struct({ ops: S.Array(stored("Op")) })), value: { ops: [{ type: "x" }] }, carries: '{"ops":[{"type":"x"}]}' },
].map((row) => ({ ...typed(row, "fixture.rpc success", model), line: row.line ?? sent(row.schema, row.value) }));

const admitted = compile(RECEIVED.map(({ type, line }) => ({ type, value: line })));
for (const [i, row] of RECEIVED.entries()) {
  test(`the type admits what the codec sends: ${row.name}`, () => {
    assert.equal(row.refusal, undefined);
    assert.ok(row.line.includes(row.carries), `the line is ${row.line}`);
    assert.deepEqual(admitted[i], [], `${row.type} = ${row.line}`);
  });
}

test("the type of what the page sends does not admit the line the codec sends for the same schema: an optional member's null", () => {
  const schema = S.Struct({ a: S.optional(S.String) });
  const [errors] = compile([{ type: typeOf(schema, "fixture.rpc payload", { sent: true }), value: sent(schema, { a: undefined }) }]);
  assert.deepEqual(errors, ["TS2322: Type 'null' is not assignable to type 'string | undefined'."]);
});

// --- what the page sends: a payload

const SENT = [
  // JSON leaves an undefined member out, and the server accepts the key absent.
  { name: "an optional member the page sets to undefined", schema: S.Struct({ a: S.optional(S.String), b: S.String }), value: { a: undefined, b: "x" }, line: '{"b":"x"}', read: { b: "x" } },
  { name: "a record value the page sets to undefined", schema: S.Record(S.String, S.UndefinedOr(S.String)), value: { k: undefined, j: "x" }, line: '{"j":"x"}', read: { j: "x" } },
  // Where JSON cannot leave it out, the page sends null and the server reads undefined.
  { name: "a required member that may be undefined is sent as null", schema: S.Struct({ a: S.UndefinedOr(S.String) }), value: { a: null }, line: '{"a":null}', read: { a: undefined } },
  { name: "a list element that may be undefined is sent as null", schema: S.Array(S.UndefinedOr(S.String)), value: [null, "x"], line: '[null,"x"]', read: [undefined, "x"] },
  // A struct that refuses other keys reads any value unchanged: no codec rule runs inside it, and JSON leaves the undefined member out.
  { name: "a strict struct's optional member the page sets to undefined", schema: strictStruct({ a: S.optional(S.String), b: S.String }), value: { a: undefined, b: "x" }, line: '{"b":"x"}', read: { b: "x" } },
  { name: "a required member that takes anything is sent as any JSON, null too", schema: S.Struct({ a: S.Unknown, b: S.Unknown }), value: { a: null, b: { c: [1] } }, line: '{"a":null,"b":{"c":[1]}}', read: { a: null, b: { c: [1] } } },
  { name: "an Option from an optional key is sent as the value itself", schema: S.Struct({ a: S.OptionFromOptionalKey(S.String) }), value: { a: "x" }, line: '{"a":"x"}', read: { a: Option.some("x") } },
  { name: "an Option from an optional member the page sets to undefined is none", schema: S.Struct({ a: S.OptionFromOptional(S.String) }), value: { a: undefined }, line: "{}", read: { a: Option.none() } },
  { name: "a bigint is sent as its digits", schema: S.Struct({ n: S.BigInt }), value: { n: "12" }, line: '{"n":"12"}', read: { n: 12n } },
].map((row) => typed(row, "fixture.rpc payload", { sent: true }));

const written = compile(SENT.map(({ type, value }) => ({ type, value: source(value) })));
for (const [i, row] of SENT.entries()) {
  test(`the server reads what the payload type lets the page send: ${row.name}`, () => {
    assert.equal(row.refusal, undefined);
    assert.deepEqual(written[i], [], `${row.type} = ${source(row.value)}`);
    assert.equal(JSON.stringify(row.value), row.line);
    assert.deepEqual(read(row.schema, row.value), row.read);
  });
}

test("a payload's required member is not typed as undefined: the server refuses the key JSON leaves out", () => {
  const schema = S.Struct({ a: S.UndefinedOr(S.String) });
  assert.equal(typeOf(schema, "fixture.rpc payload", { sent: true }), "{\n  readonly a: string | null;\n}");
  assert.throws(() => read(schema, { a: undefined }), /Missing key/);
});

test("a payload's required member that takes anything is not typed as undefined either: the server refuses the key JSON leaves out", () => {
  const schema = S.Struct({ a: S.Unknown });
  const [errors] = compile([{ type: typeOf(schema, "fixture.rpc payload", { sent: true }), value: "{ a: undefined }" }]);
  assert.deepEqual(errors, ["TS2322: Type 'undefined' is not assignable to type '{} | null'."]);
  assert.throws(() => read(schema, { a: undefined }), /Missing key/);
});
