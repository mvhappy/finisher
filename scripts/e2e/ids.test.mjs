import { test } from "node:test";
import assert from "node:assert/strict";
import { addedIds, tagOf, tagged, taggedIds, untag, withTag } from "./ids.mjs";

const out = { bindings: { $asset: "a1_kaqv" }, diff: { changes: [{ change: "added", id: "a1_kaqv", kind: "asset" }, { change: "modified", id: "tl1", kind: "timeline" }] } };

test("tagOf finds the one tag of a write and refuses none or two", () => {
  assert.deepEqual(taggedIds(out), ["a1_kaqv", "a1_kaqv"]);
  assert.equal(tagOf(out), "kaqv");
  assert.throws(() => tagOf({ id: "t1" }), /one device tag/);
  assert.throws(() => tagOf("a1_kaqv c2_7kq3"), /one device tag/);
});

test("tagged names ids with a tag and leaves tagged ones alone", () => {
  assert.equal(tagged("7kq3")("c3"), "c3_7kq3");
  assert.equal(withTag("br1_kaqv", "7kq3"), "br1_kaqv");
});

test("untag normalises ids and default branch names, never genesis ids or other words", () => {
  assert.equal(untag("c3_7kq3 on t1 of tl1, try-1_7kq3, ulid 01m7t41n_x, x_7kq3"), "c3_<tag> on t1 of tl1, try-1_<tag>, ulid 01m7t41n_x, x_7kq3");
  assert.deepEqual(untag({ ids: ["a1_kaqv"] }), { ids: ["a1_<tag>"] });
});

test("addedIds lists the ids a diff added", () => {
  assert.deepEqual(addedIds(out), ["a1_kaqv"]);
  assert.deepEqual(addedIds(out, "clip"), []);
});
