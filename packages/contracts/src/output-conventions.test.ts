// The output conventions (#571; scope decided 2026-11-25; agent spec §11.2) over every output a
// client reads: every RPC's result (`rpc:<method>`), every stream's element
// (`stream:<method>`) and every output `fin` declares (`packages/contracts/fin-outputs.json`,
// by command id), checked together so a key has one type across all three. The rules are
// `scripts/output-conventions.mjs`', less the exceptions in
// `scripts/output-conventions-allow.json`. `fin`'s outputs alone are also checked by
// `scripts/output-conventions.test.mjs` and the registry gate. A stored type's reference
// (`x-stored`, #740) resolves in the model contract.
import { readFileSync } from "node:fs";
import { Schema } from "effect";
import * as RpcSchema from "effect/rpc/RpcSchema";
import { expect, test } from "vitest";
import { conventions } from "../../../scripts/output-conventions.mjs";
import { ModelsListSuccess } from "./analysis-models.ts";
import { CommittedTxSchema } from "./generated/schemas.ts";
import { LibraryFileSchema, LibraryStageRowSchema } from "./library.ts";
import { PresenceStateView } from "./presence.ts";
import { MediaTemplatesSuccess } from "./render.ts";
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
  // A stored type's reference resolves in the model contract (#740): the contracts' `stored`
  // names its definition, which the RPC results' documents do not hold.
  const models = read("../../core-types/schema/fin-core.schema.json").$defs as Record<string, unknown>;
  // Open objects, list elements and map values are judged everywhere (#740). Every output is
  // here, so an exception naming an output that no longer exists is stale, as is a stored
  // definition no output references.
  const findings = conventions({ ...fin, ...rpc }, { fin: (id) => !isRpc(id), exceptions, models, complete: true });
  expect(findings).toEqual([]);
});

/** The bytes `s` sends for `v`: typing changes none (#740), key order included. */
const bytes = (s: Schema.Top, v: unknown) => JSON.stringify(Schema.encodeUnknownSync(s as Schema.Codec<unknown>)(v));

test("a typed RPC value keeps every key it carries, in its order (#740: typing changes no byte)", () => {
  // The stored boundary (`stored`): any object, kept whole, its JSON Schema the marker.
  const rec = { rev: 3, tx: { id: "t" }, newer: { kept: [1, 2] } };
  expect(bytes(CommittedTxSchema, rec)).toBe(JSON.stringify(rec));
  expect(JSON.stringify(Schema.decodeUnknownSync(CommittedTxSchema)(rec))).toBe(JSON.stringify(rec));
  const probe = { kind: "media", fingerprint: "fp2:x", size: 1, later: true };
  expect(bytes(Schema.Struct({ probe: LibraryFileSchema.fields.probe }), { probe })).toBe(JSON.stringify({ probe }));
  expect(Schema.toJsonSchemaDocument(CommittedTxSchema).schema).toEqual({ type: "object", allOf: [{ "x-stored": "CommittedTx" }] });
  // A refusal (`CoreError`) in its writer's order (not the schema's), with keys its schema does not name.
  const template = { name: "t", title: "T", templateVersion: 1, videoCodec: "h264", audioCodec: "aac", supported: false, unsupported: { message: "m", code: "X", class: "usage", details: {}, extra: 1 } };
  expect(bytes(MediaTemplatesSuccess, { templates: [template] })).toBe(JSON.stringify({ templates: [template] }));
  // A drag's ops, a job's grants, a model row, a review's conflicts: stored, kept whole.
  const op = { op: "item.move", item: "c1", by: "1", future: { x: 1 } };
  const state = Schema.encodeUnknownSync(PresenceStateView)({ drag: { branch: "main", ops: [op] } });
  expect(JSON.stringify(state.drag?.ops)).toBe(JSON.stringify([op]));
  const models = { models: [{ id: "m", newer: 1, alpha: 0 }] };
  expect(bytes(ModelsListSuccess, models)).toBe(JSON.stringify(models));
  // A stage row as the catalogue selects it (`queries.ts`: stage, version, state, code, jobId, attempts, updatedAt).
  const row = { stage: "probe", version: "3", state: "done", code: null, jobId: null, attempts: 1, updatedAt: 5 };
  expect(bytes(LibraryStageRowSchema, row)).toBe(JSON.stringify(row));
});
