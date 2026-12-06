import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { APPROVALS, conventions, exceptionsAdded, STORED_DEFS, STORED_KEYS } from "./output-conventions.mjs";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const MS = { type: "integer", format: "unix-ms" };
const S0 = { type: "string" };
const obj = (properties, required = Object.keys(properties)) => ({ type: "object", properties, required });
const run = (outputs, opts = {}) => conventions(outputs, { fin: true, ...opts });

test("a clean output passes", () => {
  const out = { "a.b": obj({ createdAt: MS, session: { type: "string" }, n: { type: "integer" } }) };
  assert.deepEqual(run(out), []);
});

test("a timestamp is integer milliseconds under a key ending in At", () => {
  const f = run({ "x.y": obj({ items: { type: "array", items: obj({ lastRefreshAt: { type: ["integer", "null"] } }) } }) });
  assert.equal(f.length, 1, f.join("\n"));
  assert.match(f[0], /^OUTPUT_TIMESTAMP: x\.y: items\[\]\.lastRefreshAt: /);
  assert.deepEqual(run({ "x.y": obj({ lastRefreshAt: { anyOf: [MS, { type: "null" }] } }) }), []);
  assert.deepEqual(run({ "x.y": obj({ at: MS }) }), []);
  // a bare `at` may be a timeline position
  assert.deepEqual(run({ "x.y": obj({ at: { type: "string" } }) }), []);
  assert.match(run({ "x.y": obj({ retryAtMs: MS }) })[0], /^OUTPUT_TIMESTAMP: x\.y: retryAtMs: /);
  assert.match(run({ "x.y": obj({ when: MS }) })[0], /^OUTPUT_TIMESTAMP: x\.y: when: /);
  assert.match(run({ "x.y": obj({ doneAt: { type: "string" } }) })[0], /^OUTPUT_TIMESTAMP: x\.y: doneAt: /);
  // outside fin's own outputs the unit marker is not required, a number is
  assert.deepEqual(conventions({ r: obj({ doneAt: { type: "integer" } }) }), []);
  assert.deepEqual(conventions({ r: obj({ doneAt: { type: "number" } }) }), []);
  assert.equal(conventions({ r: obj({ doneAt: { type: "string" } }) }).length, 1);
});

test("one warning shape: warnings are {code, message, details?, fix?}", () => {
  const W = obj({ code: { type: "string" }, message: { type: "string" }, details: {}, fix: { type: "string" } }, ["code", "message"]);
  assert.deepEqual(run({ a: obj({ warnings: { type: "array", items: W } }) }), []);
  // a list that may be null (schemars' `type: ["array", "null"]`)
  assert.deepEqual(run({ a: obj({ warnings: { type: ["array", "null"], items: W } }) }), []);
  const bad = run({ a: obj({ warnings: { type: "array", items: obj({ code: { type: "string" }, plugin: { type: "string" } }) } }) });
  assert.equal(bad.length, 1);
  assert.match(bad[0], /^OUTPUT_WARNING: a: warnings: /);
  assert.match(run({ a: obj({ warning: { type: "string" } }) })[0], /^OUTPUT_WARNING: a: warning: /);
});

test("every union of objects has a string literal tag", () => {
  const tagged = { oneOf: [obj({ kind: { const: "a", type: "string" }, x: { type: "integer" } }), obj({ kind: { enum: ["b"], type: "string" } })] };
  assert.deepEqual(run({ u: tagged }), []);
  const bool = { anyOf: [obj({ ok: { const: true } }), obj({ ok: { const: false } })] };
  assert.match(run({ u: bool })[0], /^OUTPUT_UNION_TAG: u: \(root\): /);
  const viaDefs = { $defs: { A: obj({ n: { type: "integer" } }), B: obj({ m: { type: "integer" } }) }, type: "object", properties: { r: { anyOf: [{ $ref: "#/$defs/A" }, { $ref: "#/$defs/B" }] } } };
  assert.match(run({ u: viaDefs })[0], /^OUTPUT_UNION_TAG: u: r: /);
  // a nullable value is not a union
  assert.deepEqual(run({ u: obj({ r: { anyOf: [obj({ n: { type: "integer" } }), { type: "null" }] } }) }), []);
});

test("a branch may be tagged by a set of literals, and one may take any other string (D39)", () => {
  const set = { anyOf: [obj({ type: { type: "string", enum: ["state", "progress"] } }), obj({ type: { const: "item", type: "string" }, item: { type: "string" } })] };
  assert.deepEqual(run({ u: set }), []);
  const other = { anyOf: [obj({ type: { const: "a", type: "string" } }), obj({ type: { const: "b", type: "string" } }), obj({ type: { type: "string" } })] };
  assert.deepEqual(run({ u: other }), []);
  // two branches sharing a literal, or two open branches, tag nothing
  const shared = { anyOf: [obj({ type: { enum: ["a", "b"], type: "string" } }), obj({ type: { const: "b", type: "string" } })] };
  assert.match(run({ u: shared })[0], /^OUTPUT_UNION_TAG: u: \(root\): /);
  const twoOpen = { anyOf: [obj({ type: { const: "a", type: "string" } }), obj({ type: { type: "string" } }), obj({ type: { type: "string" }, x: { type: "integer" } })] };
  assert.match(run({ u: twoOpen })[0], /^OUTPUT_UNION_TAG: u: \(root\): /);
});

test("one type per key across outputs, map keys aside", () => {
  const f = run({ a: obj({ job: { type: "string" } }), b: obj({ job: obj({ id: { type: "string" } }) }) });
  assert.equal(f.length, 1);
  assert.match(f[0], /^OUTPUT_KEY_TYPE: job is object in b \(job\); string in a \(job\)/);
  assert.match(run({ a: obj({ n: { anyOf: [{ type: "integer" }, { type: "array", items: S0 }] } }) })[0], /^OUTPUT_KEY_TYPE: n is /);
  assert.deepEqual(run({ a: obj({ m: { type: "object", additionalProperties: { type: "integer" } } }), b: obj({ x: { type: "string" } }) }), []);
  assert.deepEqual(run({ a: obj({ job: { type: "string" } }), b: obj({ job: { type: "integer" } }) }, { exceptions: [{ rule: "OUTPUT_KEY_TYPE", key: "job", at: ["a"] }] }).length, 2, "a key's types are not an exception");
});

test("an untyped value under a key typed elsewhere is a finding", () => {
  const f = run({ a: obj({ job: {} }), b: obj({ job: { type: "string" } }) });
  assert.equal(f.length, 2, f.join("\n"));
  assert.match(f[0], /^OUTPUT_UNTYPED: a: job: /);
  assert.match(f[1], /^OUTPUT_KEY_TYPE: job is untyped in a \(job\); string in b \(job\) elsewhere/);
  // null only says nothing either way
  assert.deepEqual(run({ a: obj({ v: { type: "null" } }), b: obj({ v: { type: "string" } }) }), []);
  // a union with an untyped branch hides a type as well
  const hidden = run({ a: obj({ job: { anyOf: [{ type: "string" }, {}] } }) });
  assert.match(hidden.join("\n"), /^OUTPUT_KEY_TYPE: job is untyped in a \(job\); string in a \(job\) elsewhere/m);
});

test("an untyped value is a finding wherever it stands, an open key in its own object aside", () => {
  // {} and true, typed nowhere else, in fin's outputs and the RPCs' alike
  const f = run({ a: obj({ v: {} }), "rpc:b": obj({ w: true }) }, { openObjects: false });
  assert.deepEqual(f.map((x) => x.replace(/: a value.*/, "")), ["OUTPUT_UNTYPED: a: v", "OUTPUT_UNTYPED: rpc:b: w"]);
  // allOf of untyped, a nullable or optional untyped value, an annotation alone
  assert.match(run({ a: obj({ v: { allOf: [{}] } }) })[0], /^OUTPUT_UNTYPED: a: v: /);
  assert.match(run({ a: obj({ v: { anyOf: [{}, { type: "null" }] } }) })[0], /^OUTPUT_UNTYPED: a: v: /);
  assert.match(run({ a: obj({ v: { default: null, description: "x" } }) })[0], /^OUTPUT_UNTYPED: a: v: /);
  // an error's details and a job's result, in their own objects
  assert.deepEqual(run({ a: obj({ code: { type: "string" }, message: { type: "string" }, details: {} }), b: obj({ kind: { type: "string" }, state: { type: "string" }, result: true }) }), []);
  // the same keys elsewhere are not open
  const elsewhere = run({ a: obj({ details: {}, result: true }) });
  assert.deepEqual(elsewhere.map((x) => x.replace(/: a value.*/, "")), ["OUTPUT_UNTYPED: a: details", "OUTPUT_UNTYPED: a: result"]);
  // an exception holds where it says
  assert.deepEqual(run({ a: obj({ v: {} }) }, { exceptions: [{ rule: "OUTPUT_UNTYPED", key: "v", at: ["a v"] }] }), []);
});

test("untyped list elements and map values are findings, open keys and tolerant records aside (#740)", () => {
  const S = { type: "string" };
  const f = run({ a: obj({ changes: { type: "array", items: {} }, byId: { type: "object", additionalProperties: { type: "object" } }, pair: { type: "array", prefixItems: [S, true] } }) });
  assert.deepEqual(f.map((x) => x.replace(/: an element.*/, "")), ["OUTPUT_UNTYPED: a: changes[]", "OUTPUT_OPEN_OBJECT: a: byId{}", "OUTPUT_UNTYPED: a: pair[]"]);
  // under a genuinely open key, in a record that admits other keys, or where `elements` is off
  assert.deepEqual(run({ a: obj({ kind: S, state: S, result: { type: "array", items: {} } }) }), []);
  assert.deepEqual(run({ a: { ...obj({ n: S }), additionalProperties: true }, b: { ...obj({ n: S }), additionalProperties: {} } }), []);
  assert.deepEqual(run({ a: obj({ changes: { type: "array", items: {} } }) }, { elements: false }), []);
});

test("an empty properties or untyped items without a type says nothing (#740)", () => {
  for (const v of [{ properties: {} }, { items: {} }, { items: true, description: "x" }]) {
    assert.match(run({ a: obj({ v }) })[0], /^OUTPUT_UNTYPED: a: v: /, JSON.stringify(v));
  }
  // with a type, or with members, they say what they are
  assert.deepEqual(run({ a: obj({ v: { type: "object", properties: {} }, w: { properties: { n: S0 } } }) }, { openObjects: false }), []);
});

test("{not: …} with no type is untyped", () => {
  const f = run({ a: obj({ job: { not: { type: "null" } } }), b: obj({ job: { type: "string" } }) });
  assert.equal(f.length, 2, f.join("\n"));
  assert.match(f[0], /^OUTPUT_UNTYPED: a: job: /);
  assert.match(f[1], /^OUTPUT_KEY_TYPE: job is untyped in a \(job\)/);
  // with a type it is that type
  assert.deepEqual(run({ a: obj({ job: { type: "string", not: { const: "" } } }), b: obj({ job: { type: "string" } }) }), []);
});

test("an open object only under a genuinely open key", () => {
  const open = { type: "object", additionalProperties: true };
  const f = run({ a: obj({ actor: open, nested: obj({ plan: { type: "object" } }) }) });
  assert.equal(f.length, 2, f.join("\n"));
  assert.match(f[0], /^OUTPUT_OPEN_OBJECT: a: actor: /);
  assert.match(f[1], /^OUTPUT_OPEN_OBJECT: a: nested\.plan: /);
  // a nullable or optional one too
  assert.equal(run({ a: obj({ actor: { anyOf: [open, { type: "null" }] } }) }).length, 1);
  // the open keys in their own objects, a typed map and a typed object pass
  const S = { type: "string" };
  assert.deepEqual(run({ a: obj({ code: S, message: S, details: open }), b: obj({ kind: S, state: S, params: open, result: { type: "object" } }), c: obj({ kind: S, status: S, subject: open }) }), []);
  assert.deepEqual(run({ a: obj({ reason: S, opIndex: S, txId: S, details: open }), b: obj({ name: S, ok: { type: "boolean" }, details: open }), c: obj({ code: S, outcome: S, details: open }) }), []);
  // `details` beside a `code` or a `reason` alone is not open (#740)
  assert.equal(run({ a: obj({ code: S, details: open }), b: obj({ reason: S, details: open }) }).length, 2);
  // an open key outside its own object is not open
  const outside = run({ a: obj({ details: open, nested: obj({ kind: S, subject: open }) }) });
  assert.equal(outside.length, 2, outside.join("\n"));
  assert.match(outside[0], /^OUTPUT_OPEN_OBJECT: a: details: /);
  assert.match(outside[1], /^OUTPUT_OPEN_OBJECT: a: nested\.subject: /);
  assert.deepEqual(run({ a: obj({ byKind: { type: "object", additionalProperties: { type: "integer" } } }) }), []);
  // a list's element and a map's value are judged only where `elements` says
  const lists = { a: obj({ tracks: { type: "array", items: open }, fonts: { type: "object", additionalProperties: open } }) };
  assert.deepEqual(run(lists, { elements: false }), []);
  assert.deepEqual(
    run(lists).map((x) => x.replace(/: an element.*/, "")),
    ["OUTPUT_OPEN_OBJECT: a: tracks[]", "OUTPUT_OPEN_OBJECT: a: fonts{}"],
  );
  // only the outputs `openObjects` names are judged
  assert.deepEqual(run({ a: obj({ actor: open }) }, { openObjects: false }), []);
  assert.equal(run({ "rpc:x": obj({ actor: open }), a: obj({ other: open }) }, { openObjects: (id) => id.startsWith("rpc:") }).length, 1);
});

test("allOf of an object, untyped pattern maps and a typeless map of untyped values are open objects", () => {
  for (const v of [
    { allOf: [{ type: "object" }] },
    { allOf: [{ type: "object" }, { description: "x" }] },
    { type: "object", patternProperties: { "^x": {} } },
    { additionalProperties: {} },
    { additionalProperties: true },
  ]) {
    const f = run({ a: obj({ actor: v }) });
    assert.equal(f.length, 1, `${JSON.stringify(v)}: ${f.join("\n")}`);
    assert.match(f[0], /^OUTPUT_OPEN_OBJECT: a: actor: /);
  }
  // typed members, values or patterns name their shape
  for (const v of [
    { allOf: [{ type: "object" }, obj({ n: { type: "integer" } })] },
    { type: "object", patternProperties: { "^x": { type: "integer" } } },
    { additionalProperties: { type: "string" } },
    { type: "object", additionalProperties: false },
  ]) {
    assert.deepEqual(run({ a: obj({ actor: v }) }), [], JSON.stringify(v));
  }
});

test("tuples and pattern maps are walked", () => {
  const tuple = { type: "array", prefixItems: [obj({ sessionId: { type: "string" } })] };
  assert.match(run({ t: obj({ pair: tuple }) })[0], /^OUTPUT_SESSION_KEY: t: pair\[\]\.sessionId: /);
  const listed = { type: "array", items: [{ type: "string" }, obj({ child: { type: "string" } })] };
  assert.match(run({ t: obj({ pair: listed }) })[0], /^OUTPUT_SESSION_KEY: t: pair\[\]\.child: /);
  const pattern = { type: "object", patternProperties: { "^x": obj({ warning: { type: "string" } }) } };
  assert.match(run({ t: obj({ m: pattern }) })[0], /^OUTPUT_WARNING: t: m\{\}\.warning: /);
});

test("session ids go under session", () => {
  for (const k of ["child", "sessionId", "childSessionId", "childId"]) {
    assert.match(run({ a: obj({ [k]: { type: "string" } }) })[0], new RegExp(`^OUTPUT_SESSION_KEY: a: ${k}: `));
  }
});

test("an exception holds only for the outputs (or places) it names", () => {
  const out = { a: obj({ sessionId: { type: "string" } }), b: obj({ sessionId: { type: "string" } }) };
  const onA = [{ rule: "OUTPUT_SESSION_KEY", key: "sessionId", at: ["a sessionId"] }];
  const f = run(out, { exceptions: onA });
  assert.equal(f.length, 1, f.join("\n"));
  assert.match(f[0], /^OUTPUT_SESSION_KEY: b: sessionId: /);
  assert.deepEqual(run(out, { exceptions: [{ rule: "OUTPUT_SESSION_KEY", key: "sessionId", at: ["a sessionId", "b sessionId"] }] }), []);
  assert.equal(run(out, { exceptions: [{ rule: "OUTPUT_SESSION_KEY", key: "sessionId", at: ["a other", "b sessionId"] }] }).length, 2);
  // a whole output is no place: pinned by path only (#740)
  const whole = run(out, { exceptions: [{ rule: "OUTPUT_SESSION_KEY", key: "sessionId", at: ["a", "b sessionId"] }] });
  assert.deepEqual(whole.map((x) => x.replace(/: a session.*| names a whole.*/, "")), ["OUTPUT_SESSION_KEY: a: sessionId", "OUTPUT_EXCEPTION_SCOPE: OUTPUT_SESSION_KEY sessionId at a"]);
  // an output this run does not check is not judged stale, unless the run holds every output
  assert.deepEqual(run({ c: obj({ x: { type: "string" } }) }, { exceptions: onA }), []);
  assert.deepEqual(run({ c: obj({ x: { type: "string" } }) }, { exceptions: onA, complete: true }).filter((x) => !x.startsWith("OUTPUT_STORED_STALE")), [
    "OUTPUT_EXCEPTION_STALE: OUTPUT_SESSION_KEY sessionId at a sessionId names no output there is; remove it from the allow-list",
  ]);
});

test("an exception names its rule, key and outputs; the list only shrinks", () => {
  const before = JSON.stringify([{ rule: "OUTPUT_SESSION_KEY", key: "child", at: ["a"] }]);
  const after = JSON.stringify([{ rule: "OUTPUT_SESSION_KEY", key: "child", at: ["a", "b"] }, { rule: "OUTPUT_KEY_TYPE", key: "b", at: ["c"] }]);
  assert.deepEqual(exceptionsAdded(before, after), ["OUTPUT_SESSION_KEY child at b", "OUTPUT_KEY_TYPE b at c"]);
  assert.deepEqual(exceptionsAdded(undefined, after), []);
  // pinning a whole output's exception to its places is no addition (#740)
  const pinned = JSON.stringify([{ rule: "OUTPUT_SESSION_KEY", key: "child", at: ["a x.child", "a y[].child", "b child"] }]);
  assert.deepEqual(exceptionsAdded(before, pinned), ["OUTPUT_SESSION_KEY child at b child"]);
});

test("an exception that matches no finding is stale; one without outputs fails", () => {
  const clean = { a: obj({ session: { type: "string" } }) };
  const stale = run(clean, { exceptions: [{ rule: "OUTPUT_SESSION_KEY", key: "child", at: ["a child"] }] });
  assert.deepEqual(stale, ["OUTPUT_EXCEPTION_STALE: OUTPUT_SESSION_KEY child at a child matches no finding; remove it from the allow-list"]);
  const unscoped = run({ a: obj({ child: { type: "string" } }) }, { exceptions: [{ rule: "OUTPUT_SESSION_KEY", key: "child" }] });
  assert.ok(unscoped.some((f) => f.startsWith("OUTPUT_EXCEPTION_SCOPE: OUTPUT_SESSION_KEY child names no output")), unscoped.join("\n"));
  // an unscoped entry allows nothing
  assert.ok(unscoped.some((f) => f.startsWith("OUTPUT_SESSION_KEY: a: child: ")), unscoped.join("\n"));
});

test("a stored type is typed by its reference; its members stay outside the rules (#740)", () => {
  const Change = obj({ op: { type: "integer" }, at: { type: "string" }, sessionId: { type: "string" } });
  const ref = (name, more = {}) => ({ $ref: `#/$defs/${name}`, "x-stored": true, ...more });
  const doc = (properties, defs = { Change }) => ({ $defs: defs, ...obj(properties) });
  // its members (`op` a number, `at` a string, `sessionId`) are not judged, nor folded into the key map
  const clean = { a: doc({ changes: { type: "array", items: ref("Change") } }), b: obj({ op: { type: "string" } }) };
  assert.deepEqual(run(clean), []);
  // on a nullable's branch, on the list, on a map's values
  assert.deepEqual(run({ a: doc({ c: { anyOf: [ref("Change"), { type: "null" }] } }) }), []);
  assert.deepEqual(run({ a: doc({ c: { type: "array", "x-stored": true, items: { $ref: "#/$defs/Change" } } }) }), []);
  assert.deepEqual(run({ a: doc({ c: { type: "object", additionalProperties: ref("Change") } }) }), []);
  // without the marker the members are judged as any other
  const plain = { a: doc({ changes: { type: "array", items: { $ref: "#/$defs/Change" } } }), b: obj({ op: { type: "string" } }) };
  assert.ok(run(plain).some((f) => f.startsWith("OUTPUT_KEY_TYPE: op is ")), run(plain).join("\n"));
  // a definition not listed, an inline schema, a missing definition: OUTPUT_STORED_REF
  const Other = obj({ n: { type: "integer" } });
  assert.match(run({ a: doc({ o: ref("Other") }, { Other }) })[0], /^OUTPUT_STORED_REF: a: o: x-stored marks only a reference to a stored definition .*not Other$/);
  assert.match(run({ a: doc({ o: { type: "object", properties: { n: S0 }, "x-stored": true } }) })[0], /^OUTPUT_STORED_REF: a: o: .*not an inline schema$/);
  assert.match(run({ a: doc({ o: ref("Probe") }) })[0], /^OUTPUT_STORED_REF: a: o: Probe names no definition/);
  // one branch beside the stored one is no stored reference either
  assert.match(run({ a: doc({ o: { anyOf: [ref("Change"), S0] } }) })[0], /^OUTPUT_STORED_REF: a: o: /);
  // the model contract's definitions serve a reference the output's own $defs lack
  assert.deepEqual(run({ a: doc({ p: ref("Probe") }, {}) }, { models: { Probe: obj({ kind: S0 }) } }), []);
  // still typed: an untyped value or definition under the marker is OUTPUT_UNTYPED
  assert.match(run({ a: doc({ o: { "x-stored": true } }) })[0], /^OUTPUT_UNTYPED: a: o: a stored value that says nothing/);
  assert.match(run({ a: doc({ o: ref("Change") }, { Change: {} }) })[0], /^OUTPUT_UNTYPED: a: o: the stored definition Change says nothing/);
  assert.match(run({ a: doc({ o: ref("Change") }, { Change: { type: "object" } }) })[0], /^OUTPUT_UNTYPED: a: o: the stored definition Change/);
  // the marker on an inline union's member, or on a definition, not on a reference
  assert.ok(run({ a: { $defs: {}, ...obj({ o: { anyOf: [{ ...obj({ k: { const: "x", type: "string" } }), "x-stored": true }, obj({ k: { const: "y", type: "string" } })] } }) } }).some((f) => f.startsWith("OUTPUT_STORED_REF: a: o: ")));
  const onDef = run({ a: { $defs: { D: { ...obj({ n: S0 }), "x-stored": true } }, ...obj({ o: { $ref: "#/$defs/D" } }) } });
  assert.deepEqual(onDef.map((f) => f.slice(0, 40)), ["OUTPUT_STORED_REF: a: o: x-stored marks "]);
  // the contracts' form: the marker names the definition (in the model contract)
  const named = (name) => ({ type: "object", allOf: [{ "x-stored": name }] });
  assert.deepEqual(run({ a: obj({ r: named("Probe"), l: { type: "array", items: named("Probe") } }) }, { models: { Probe: obj({ kind: S0 }) } }), []);
  assert.match(run({ a: obj({ r: named("Other") }) }, { models: { Other: obj({ kind: S0 }) } })[0], /^OUTPUT_STORED_REF: a: r: .*not Other$/);
  assert.match(run({ a: obj({ r: named("Probe") }) })[0], /^OUTPUT_STORED_REF: a: r: Probe names no definition/);
  // a whole answer may be stored
  assert.deepEqual(run({ a: { $defs: { Change }, ...ref("Change") } }), []);
  // a run of every output names a listed definition no output references
  const stale = run(clean, { complete: true }).filter((x) => !x.includes("is a stored key"));
  assert.deepEqual(stale, [...STORED_DEFS.keys()].filter((n) => n !== "Change").map((n) => `OUTPUT_STORED_STALE: ${n} is a stored definition no output references; remove it from STORED_DEFS`));
});

test("the stored definitions are named, explained and in the model contract (#740)", () => {
  const models = JSON.parse(readFileSync(join(ROOT, "packages/core-types/schema/fin-core.schema.json"), "utf8")).$defs;
  assert.deepEqual([...STORED_DEFS.keys()], [...STORED_DEFS.keys()].sort());
  for (const [name, why] of STORED_DEFS) {
    assert.ok(name in models, `${name} is no definition of the model contract`);
    assert.ok(why.length > 10, name);
  }
});

test("a list without items says nothing of its elements (#740)", () => {
  assert.match(run({ a: obj({ xs: { type: "array" } }) })[0], /^OUTPUT_UNTYPED: a: xs\[\]: /);
  assert.deepEqual(run({ a: obj({ xs: { type: "array" } }) }, { elements: false }), []);
  assert.deepEqual(run({ a: obj({ xs: { type: "array", prefixItems: [S0] } }) }), []);
});

test("a skipped layer's details are its code's own (#771)", () => {
  const S = { type: "string" };
  const skip = (more) => obj({ skipped: { type: "array", items: obj({ code: S, item: S, drawn: { type: "boolean" }, details: { type: "object" }, ...more }) } });
  assert.deepEqual(run({ a: skip({}) }), []);
  assert.match(run({ a: obj({ skipped: { type: "array", items: obj({ code: S, item: S, details: { type: "object" } }) } }) })[0], /^OUTPUT_OPEN_OBJECT: a: skipped\[\]\.details: /);
});

test("a stored key keeps its stored name, typed and marked (#771)", () => {
  const marked = (name, schema) => ({ ...schema, allOf: [{ "x-stored": name }] });
  const W = "stream:agent.watch";
  const node = (payload) => ({ [W]: obj({ nodeInfo: obj({ payload: obj(payload) }) }) });
  const outputs = { a: obj({ more: { type: "boolean" }, child: S0 }), ...node({ more: marked("NodeMore", { type: "integer" }), child: marked("NodeSubagentChild", S0) }) };
  const f = run(outputs);
  // `a`'s own `child` is still a finding; the stored ones are neither a second type nor `child`
  assert.deepEqual(f, ["OUTPUT_SESSION_KEY: a: child: a session id's key is `session` (another session's `<role>Session`)"]);
  // the value says its type
  assert.match(run(node({ more: marked("NodeMore", {}) }))[0], /^OUTPUT_UNTYPED: stream:agent\.watch: nodeInfo\.payload\.more: the stored key NodeMore says nothing of its type/);
  // a name neither list holds
  assert.match(run(node({ more: marked("NodeLess", { type: "integer" }) }))[0], /^OUTPUT_STORED_REF: /);
  // every one is marked somewhere in a run of every output
  const stale = (outs) => run(outs, { complete: true }).filter((x) => x.startsWith("OUTPUT_STORED_STALE") && /stored key/.test(x));
  assert.equal(stale({ b: obj({}) }).length, STORED_KEYS.size);
  for (const [name, { key, at }] of STORED_KEYS) {
    assert.ok(at.length > 0 && at.every((a) => a.endsWith(key)), name);
  }
});

test("a stored key's marker holds only at its own key and places (#740 review S1)", () => {
  const marked = (name, schema) => ({ ...schema, allOf: [{ "x-stored": name }] });
  // NodeMore misused: on another output's `more`, hiding a count beside workspace.gc's boolean
  const misuse = run({ "workspace.gc": obj({ more: { type: "boolean" } }), "rpc:x": obj({ more: marked("NodeMore", { type: "integer" }) }) });
  assert.ok(misuse.some((x) => x.startsWith("OUTPUT_STORED_REF: rpc:x: more: the stored key NodeMore is `more` at stream:agent.watch nodeInfo.payload.more only")), misuse.join("\n"));
  // at its own place, but under another key
  const W = "stream:agent.watch";
  const elsewhere = run({ [W]: obj({ nodeInfo: obj({ payload: obj({ count: marked("NodeMore", { type: "integer" }) }) }) }) });
  assert.match(elsewhere[0], /^OUTPUT_STORED_REF: stream:agent\.watch: nodeInfo\.payload\.count: the stored key NodeMore/);
});

test("a stored definition's marker hides no inline schema (#740 review S1)", () => {
  const models = { Op: obj({ op: S0 }) };
  // the inline Op probe: members beside the marker would escape every rule
  const inline = { type: "object", properties: { sessionId: S0, hidden: {} }, allOf: [{ "x-stored": "Op" }] };
  assert.match(run({ a: obj({ op: inline }) }, { models })[0], /^OUTPUT_STORED_REF: a: op: x-stored names Op beside a schema of its own/);
  assert.match(run({ a: obj({ op: { "x-stored": "Op", type: "string" } }) }, { models })[0], /^OUTPUT_STORED_REF: a: op: x-stored names Op beside/);
  assert.match(run({ a: obj({ op: { type: "string", allOf: [{ "x-stored": "Op" }] } }) }, { models })[0], /^OUTPUT_STORED_REF: a: op: x-stored names Op beside/);
  // the generated form and the bare marker stay clean
  assert.deepEqual(run({ a: obj({ op: { type: "object", allOf: [{ "x-stored": "Op" }] }, ops: { type: "array", items: { "x-stored": "Op" } } }) }, { models }), []);
});

test("a whole answer that says nothing of its type is a finding (#740 review B2)", () => {
  const f = conventions({ a: {}, b: { type: "object" } });
  assert.deepEqual(f, [
    "OUTPUT_UNTYPED: a: (root): an answer that says nothing of its type ({}, `Unknown`); type it",
    "OUTPUT_OPEN_OBJECT: b: (root): an answer that names none of its keys; type it",
  ]);
  assert.match(conventions({ c: { not: { type: "null" } } })[0], /^OUTPUT_UNTYPED: c: \(root\): /);
  assert.match(conventions({ d: { anyOf: [obj({ n: S0 }), {}] } }).find((x) => x.includes("(root)")), /^OUTPUT_UNTYPED: d: \(root\): /);
  // a root list's elements too
  assert.match(conventions({ e: { type: "array", items: {} } })[0], /^OUTPUT_UNTYPED: e: \(root\)\[\]: /);
  assert.match(conventions({ e: { type: "array", items: { type: "object" } } })[0], /^OUTPUT_OPEN_OBJECT: e: \(root\)\[\]: /);
  // pinned in the allow-list by "<id> (root)", key "(root)"
  const exceptions = [{ rule: "OUTPUT_UNTYPED", key: "(root)", at: ["a (root)"] }];
  assert.deepEqual(conventions({ a: {} }, { exceptions }), []);
  assert.deepEqual(exceptionsAdded("[]", JSON.stringify(exceptions)), ["OUTPUT_UNTYPED (root) at a (root)"]);
  // a coordinator's approval lets the list grow once (#740 review B2), with a reason
  assert.ok(APPROVALS.has("#740"));
  const grant = new Map([["#740", { why: "test", places: ["OUTPUT_UNTYPED (root) at a (root)"] }]]);
  const approved = [{ ...exceptions[0], approved: "#740", reason: "no generated type, see plan 2026-11-23-arch-fin-commands.md Task 3" }];
  assert.deepEqual(exceptionsAdded("[]", JSON.stringify(approved), grant), []);
  assert.match(exceptionsAdded("[]", JSON.stringify([{ ...approved[0], approved: "#1" }]), grant)[0], /approved: #1 is no approval/);
  assert.match(exceptionsAdded("[]", JSON.stringify([{ ...approved[0], reason: "" }]), grant)[0], /needs a reason/);
  // the committed approval's places are the ones it was given for: every allow-list entry naming it is no addition
  const allow = JSON.parse(readFileSync(join(ROOT, "scripts/output-conventions-allow.json"), "utf8"));
  const given = allow.filter((e) => e.approved === "#740");
  const placesOf = (e) => e.at.map((at) => `${e.rule} ${e.key} at ${at}`);
  // each place the approval lists has its entry, and no entry is beyond them
  assert.deepEqual(given.flatMap(placesOf).sort(), [...APPROVALS.get("#740").places].sort());
  // the ruling of 2026-12-05 (#919): the surface writes answer `plugin.command.run`'s very result, pinned with it
  for (const place of ["OUTPUT_UNTYPED (root) at rpc:plugin.ui.act (root)", "OUTPUT_UNTYPED (root) at rpc:plugin.ui.confirm (root)"]) {
    const [entry, ...more] = given.filter((e) => placesOf(e).includes(place));
    assert.equal(more.length, 0, place);
    assert.match(entry?.reason ?? "", /#919/, place);
  }
  assert.ok(given.some((e) => placesOf(e).includes("OUTPUT_UNTYPED (root) at rpc:plugin.command.run (root)")));
  assert.equal(given.length, 13);
  assert.deepEqual(exceptionsAdded("[]", JSON.stringify(given)), []);
});

test("an approval allows only its own places, with a reason that cites an issue or a plan (#740 recheck B1)", () => {
  // the reviewer's probes, against an empty base
  const device = { rule: "OUTPUT_KEY_TYPE", key: "device", at: ["rpc:media.frames result.gpu.device"], reason: "a number here, per the owner's call (#771)", approved: "#740" };
  assert.deepEqual(exceptionsAdded("[]", JSON.stringify([device])), ["OUTPUT_KEY_TYPE device at rpc:media.frames result.gpu.device (approved: #740 does not list this place)"]);
  const junk = { rule: "OUTPUT_UNTYPED", key: "(root)", at: ["rpc:media.frames (root)"], reason: "abcdefghijklmnopqrstuvwxy", approved: "#740" };
  assert.deepEqual(exceptionsAdded("[]", JSON.stringify([junk])), ["OUTPUT_UNTYPED (root) at rpc:media.frames (root) (approved: #740 needs a reason of 20+ characters citing an issue or a plan)"]);
  // a listed place under the same approval but another rule, key or output is refused too
  for (const other of [{ rule: "OUTPUT_UNION_TAG" }, { key: "x" }, { at: ["rpc:media.other (root)"] }]) {
    const e = { ...junk, reason: "the answer is a union (#740 B2)", ...other };
    assert.equal(exceptionsAdded("[]", JSON.stringify([e])).length, 1, JSON.stringify(other));
  }
  // a plan citation and an issue citation each pass; a short or uncited reason does not
  assert.deepEqual(exceptionsAdded("[]", JSON.stringify([{ ...junk, reason: "typed, it breaks one type per key (plan 2026-11-23-arch-fin-commands.md)" }])), []);
  assert.deepEqual(exceptionsAdded("[]", JSON.stringify([{ ...junk, reason: "the owner's call as #771's was, 2026-11-25" }])), []);
  assert.equal(exceptionsAdded("[]", JSON.stringify([{ ...junk, reason: "short #1" }])).length, 1);
  // open objects off: a root `{type: object}` is not judged, an untyped root still is
  assert.deepEqual(conventions({ b: { type: "object" } }, { openObjects: false }), []);
  assert.equal(conventions({ a: {} }, { openObjects: false }).length, 1);
});

test("the committed fin outputs keep the conventions", () => {
  const outputs = JSON.parse(readFileSync(join(ROOT, "packages/contracts/fin-outputs.json"), "utf8")).outputs;
  const exceptions = JSON.parse(readFileSync(join(ROOT, "scripts/output-conventions-allow.json"), "utf8"));
  const models = JSON.parse(readFileSync(join(ROOT, "packages/core-types/schema/fin-core.schema.json"), "utf8")).$defs;
  const f = conventions(outputs, { fin: true, exceptions, models });
  assert.deepEqual(f, [], f.join("\n"));
});
