// `canonicalSha256` (8J Task 5, Decision 7): the binding answers what the crate answers (the hex
// `fin_plugin_api::canonical::tests` pins for the same value) and refuses what is not I-JSON.
import { createHash } from "node:crypto";
import { expect, test } from "vitest";

import { canonicalSha256, type FinNodeError } from "../index.js";

test("canonical_sha256_binding_matches_rust", () => {
  const pinned = "654427f8ddece654ee0bf1dba626b0dfc326497be50eaef4e31006bdc495703e";
  expect(canonicalSha256('{"b": [1.0, "x"], "a": true}')).toBe(pinned);
  expect(createHash("sha256").update('{"a":true,"b":[1,"x"]}').digest("hex")).toBe(pinned);
  // Key order by UTF-16 code units and ECMAScript number forms, as RFC 8785 writes them.
  expect(canonicalSha256('{"n": [1E30, 4.50, -0]}')).toBe(createHash("sha256").update('{"n":[1e+30,4.5,0]}').digest("hex"));
  for (const bad of ["{", '{"a":1,"a":2}']) {
    let err: FinNodeError | undefined;
    try {
      canonicalSha256(bad);
    } catch (e) {
      err = e as FinNodeError;
    }
    expect(err?.code).toBe("INVALID_REQUEST");
  }
});
