// The output conventions (#571; agent spec §11.2) over the RPC results `fin` relays: the
// success schema of every RPC a registry row names (`packages/contracts/registry.json`), as
// JSON Schema, keeps `scripts/output-conventions.mjs`' rules, less the exceptions in
// `scripts/output-conventions-allow.json`. `fin`'s own outputs are checked by
// `scripts/output-conventions.test.mjs` and the registry gate.
import { readFileSync } from "node:fs";
import { Schema } from "effect";
import { expect, test } from "vitest";
import { conventions } from "../../../scripts/output-conventions.mjs";
import { FinRpcs } from "./rpc.ts";

type Row = { id: string; rpcs?: { method: string }[] };
const read = (rel: string) => JSON.parse(readFileSync(new URL(rel, import.meta.url), "utf8"));
const rows: Row[] = read("../registry.json").commands;
const exceptions = read("../../../scripts/output-conventions-allow.json");

/** `{<method>: JSON Schema}` of every relayed RPC's success. */
function relayed(): Record<string, unknown> {
  const methods = new Set(rows.flatMap((r) => (r.rpcs ?? []).map((x) => x.method)));
  const out: Record<string, unknown> = {};
  for (const [tag, rpc] of FinRpcs.requests) {
    if (!methods.has(tag)) continue;
    const doc = Schema.toJsonSchemaDocument((rpc as unknown as { successSchema: Schema.Top }).successSchema);
    out[`rpc:${tag}`] = { ...(doc.schema as object), $defs: doc.definitions ?? {} };
  }
  return out;
}

test("the RPC results fin relays keep the output conventions", () => {
  const schemas = relayed();
  expect(Object.keys(schemas).length).toBeGreaterThan(50);
  const findings = conventions(schemas, { exceptions });
  expect(findings).toEqual([]);
});
