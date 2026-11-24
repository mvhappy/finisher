import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { conventions, exceptionsAdded } from "./output-conventions.mjs";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const MS = { type: "integer", format: "unix-ms" };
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

test("one type per key across outputs, map keys aside", () => {
  const f = run({ a: obj({ job: { type: "string" } }), b: obj({ job: obj({ id: { type: "string" } }) }) });
  assert.equal(f.length, 1);
  assert.match(f[0], /^OUTPUT_KEY_TYPE: job is object in b \(job\); string in a \(job\)/);
  assert.match(run({ a: obj({ n: { anyOf: [{ type: "integer" }, { type: "array" }] } }) })[0], /^OUTPUT_KEY_TYPE: n is /);
  assert.deepEqual(run({ a: obj({ m: { type: "object", additionalProperties: { type: "integer" } } }), b: obj({ x: { type: "string" } }) }), []);
  // an untyped value has no type to disagree with
  assert.deepEqual(run({ a: obj({ job: {} }), b: obj({ job: { type: "string" } }) }), []);
  assert.deepEqual(run({ a: obj({ job: { type: "string" } }), b: obj({ job: { type: "integer" } }) }, { exceptions: [{ rule: "OUTPUT_KEY_TYPE", key: "job" }] }), []);
});

test("session ids go under session", () => {
  for (const k of ["child", "sessionId", "childSessionId", "childId"]) {
    assert.match(run({ a: obj({ [k]: { type: "string" } }) })[0], new RegExp(`^OUTPUT_SESSION_KEY: a: ${k}: `));
  }
});

test("an exception may hold for fin's outputs or the RPC results only", () => {
  const out = { a: obj({ sessionId: { type: "string" } }) };
  const rpc = [{ rule: "OUTPUT_SESSION_KEY", key: "sessionId", scope: "rpc" }];
  assert.equal(run(out, { exceptions: rpc }).length, 1);
  assert.deepEqual(conventions(out, { exceptions: rpc }), []);
  assert.deepEqual(exceptionsAdded("[]", JSON.stringify(rpc)), ["OUTPUT_SESSION_KEY sessionId (rpc)"]);
});

test("an exception names its rule and key; the list only shrinks", () => {
  const f = run({ a: obj({ child: { type: "string" } }) }, { exceptions: [{ rule: "OUTPUT_SESSION_KEY", key: "child" }] });
  assert.deepEqual(f, []);
  const before = JSON.stringify([{ rule: "OUTPUT_KEY_TYPE", key: "a" }]);
  const after = JSON.stringify([{ rule: "OUTPUT_KEY_TYPE", key: "a" }, { rule: "OUTPUT_KEY_TYPE", key: "b" }]);
  assert.deepEqual(exceptionsAdded(before, after), ["OUTPUT_KEY_TYPE b"]);
  assert.deepEqual(exceptionsAdded(undefined, after), []);
});

test("the committed fin outputs keep the conventions", () => {
  const outputs = JSON.parse(readFileSync(join(ROOT, "packages/contracts/fin-outputs.json"), "utf8")).outputs;
  const exceptions = JSON.parse(readFileSync(join(ROOT, "scripts/output-conventions-allow.json"), "utf8"));
  const f = conventions(outputs, { fin: true, exceptions });
  assert.deepEqual(f, [], f.join("\n"));
});
