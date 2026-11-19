// `check-sdk-surface.mjs` (arch D45, #311): landed entries of the SDK's recorded set are never
// rewritten, only followed by new ones.
import assert from "node:assert/strict";
import { test } from "node:test";
import { compare } from "./check-sdk-surface.mjs";

const e = (hostApi, names) => ({ hostApi, names });

test("a base without the file, an unchanged history and an appended entry pass", () => {
  assert.deepEqual(compare(undefined, { entries: [e("1.4.0", ["a"])] }), []);
  assert.deepEqual(compare({ entries: [e("1.4.0", ["a"])] }, { entries: [e("1.4.0", ["a"])] }), []);
  assert.deepEqual(compare({ entries: [e("1.4.0", ["a"])] }, { entries: [e("1.4.0", ["a"]), e("1.5.0", ["a", "b"])] }), []);
});

test("a landed entry rewritten (a name dropped at the same host API) or removed fails", () => {
  assert.equal(compare({ entries: [e("1.4.0", ["a", "b"])] }, { entries: [e("1.4.0", ["a"])] }).length, 1);
  assert.equal(compare({ entries: [e("1.4.0", ["a"]), e("1.5.0", ["a", "b"])] }, { entries: [e("1.4.0", ["a"])] }).length, 1);
});

test("a head that deletes a recorded file fails", () => {
  assert.equal(compare({ entries: [e("1.4.0", ["a"])] }, undefined).length, 1);
});
