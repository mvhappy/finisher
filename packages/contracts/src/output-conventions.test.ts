// The output conventions (#571; scope decided 2026-11-25; agent spec §11.2) over every output a
// client reads: every RPC's result (`rpc:<method>`), every stream's element
// (`stream:<method>`) and every output `fin` declares (`packages/contracts/fin-outputs.json`,
// by command id), checked together so a key has one type across all three. The rules are
// `scripts/output-conventions.mjs`', less the exceptions in
// `scripts/output-conventions-allow.json`. `fin`'s outputs alone are also checked by
// `scripts/output-conventions.test.mjs` and the registry gate.
import { readFileSync } from "node:fs";
import { Schema } from "effect";
import * as RpcSchema from "effect/rpc/RpcSchema";
import { expect, test } from "vitest";
import { conventions } from "../../../scripts/output-conventions.mjs";
import { FinRpcs } from "./rpc.ts";

const read = (rel: string) => JSON.parse(readFileSync(new URL(rel, import.meta.url), "utf8"));
const exceptions = read("../../../scripts/output-conventions-allow.json");

/** `{rpc:<method> | stream:<method>: JSON Schema}` of every RPC's result or stream element. */
function rpcOutputs(): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [tag, rpc] of FinRpcs.requests) {
    const success = (rpc as unknown as { successSchema: Schema.Top }).successSchema;
    const stream = RpcSchema.isStreamSchema(success);
    const element = stream ? (success as unknown as { success: Schema.Top }).success : success;
    const doc = Schema.toJsonSchemaDocument(element);
    out[`${stream ? "stream" : "rpc"}:${tag}`] = { ...(doc.schema as object), $defs: doc.definitions ?? {} };
  }
  return out;
}

test("every RPC result, stream element and fin output keeps the output conventions", () => {
  const rpc = rpcOutputs();
  expect(Object.keys(rpc).length).toBeGreaterThan(150);
  expect(Object.keys(rpc).filter((k) => k.startsWith("stream:")).length).toBeGreaterThanOrEqual(10);
  const fin = read("../fin-outputs.json").outputs as Record<string, unknown>;
  const isRpc = (id: string) => /^(rpc|stream):/.test(id);
  // An open object only under a genuinely open key: judged in the RPC results and stream elements
  // (fin's `registry_output::Object` values, and list elements and map values everywhere, stay
  // outside until typed, #740, agent spec §11.2).
  // Every output is here, so an exception naming an output that no longer exists is stale.
  const findings = conventions({ ...fin, ...rpc }, { fin: (id) => !isRpc(id), exceptions, openObjects: isRpc, elements: false, complete: true });
  expect(findings).toEqual([]);
});
