// The Codex protocol drift gate (sub-project 7E plan Task 3, Decision 2; spec §4.6, §16.2):
// - regenerating `apps/finisherd/src/agent/codex/generated/protocol.ts` from the pinned schema
//   gives the committed file (CODEX_PROTOCOL_DRIFT);
// - `ALLOWED_METHODS` in `codex/rpc.ts` is exactly the generator's `CLIENT_METHODS`, and
//   `PROBE_METHODS` exactly its `PROBE_METHODS` (Task 9S: the probe's alone), each a method of the
//   pinned schema's `ClientRequest` union (CODEX_PROTOCOL_METHODS);
// - the drift classifier detection uses on the user's Codex (`agent/codex/schema-diff.ts`, #874)
//   finds the pinned experimental schema's approval and sandbox types (`SENSITIVE_TYPES`), so a
//   pin bump that renames one is reviewed before a change to it could pass as additive; and it
//   refuses a neutral-named variant (`finisher/neutral-probe`) carrying, through `allOf`, the
//   payload of each request, notification or response variant of the pin that reaches one, and
//   finds every `…Approval` server request among those (review of f8ae69812;
//   CODEX_PROTOCOL_SENSITIVE).
// Needs no network and runs no Codex.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { CLIENT_METHODS, OUT, PROBE_METHODS, generate, readPinVersion } from "./gen-codex-protocol.mjs";
import { report, rootArg } from "./walk.mjs";
import { diffCodexSchema, reachingTypes, sensitiveTypes } from "../apps/finisherd/src/agent/codex/schema-diff.ts";

export const RPC = "apps/finisherd/src/agent/codex/rpc.ts";

/** Approval and sandbox types the classifier must find in the pinned schema (CODEX_PROTOCOL_SENSITIVE). */
export const SENSITIVE_TYPES = [
  "CommandExecutionRequestApprovalParams", "CommandExecutionRequestApprovalResponse", "FileChangeRequestApprovalParams",
  "FileChangeRequestApprovalResponse", "PermissionsRequestApprovalParams", "ReviewDecision",
  "v2/AskForApproval", "v2/ApprovalsReviewer", "v2/SandboxMode", "v2/SandboxPolicy",
];

/** Every `$ref` target under `v` (below `#/definitions/` or `#/$defs/`), through every keyword. */
export function refsIn(v, out = new Set()) {
  if (Array.isArray(v)) for (const x of v) refsIn(x, out);
  else if (v !== null && typeof v === "object") {
    for (const [k, x] of Object.entries(v)) {
      if (k === "$ref" && typeof x === "string") out.add(x.replace(/^#\/(?:definitions|\$defs)\//, ""));
      else refsIn(x, out);
    }
  }
  return out;
}

/** Every schema of property `name` in member `m`, read through `allOf`, `oneOf` and `anyOf` at any depth (review of 8f5231eb5). */
export function findProps(m, name, depth = 0, out = []) {
  if (m === null || typeof m !== "object" || depth > 16) return out;
  if (m.properties?.[name] !== undefined) out.push(m.properties[name]);
  for (const k of ["allOf", "oneOf", "anyOf"]) for (const x of Array.isArray(m[k]) ? m[k] : []) findProps(x, name, depth + 1, out);
  return out;
}

/** Member `m`'s method (its `method` property's `enum[0]` or `const`, however composed), else undefined. */
export const methodOf = (m) => findProps(m, "method").map((t) => t?.enum?.[0] ?? t?.const).find((x) => typeof x === "string");

/** The methods of `bundle`'s `ClientRequest` union. */
export const clientMethods = (bundle) => new Set((bundle.definitions?.ClientRequest?.oneOf ?? bundle.definitions?.ClientRequest?.anyOf ?? []).map(methodOf).filter((x) => x !== undefined));

/** The protocol's variant unions: each member a request, notification or response. */
export const VARIANT_UNIONS = ["ServerRequest", "ServerNotification", "ClientRequest", "ClientNotification"];

/**
 * CODEX_PROTOCOL_SENSITIVE's self-check of the classifier on the pinned `bundle` (module docs):
 * each variant whose params reach an approval or sandbox type, offered again under a neutral
 * method through `allOf`, must be refused; every server request named an approval must reach one.
 */
export function neutralVariantFindings(bundle, diff = diffCodexSchema) {
  const out = [];
  const reach = reachingTypes(bundle);
  for (const union of VARIANT_UNIONS) {
    const members = bundle.definitions?.[union]?.oneOf ?? bundle.definitions?.[union]?.anyOf ?? [];
    for (const m of members) {
      // Its method and params, also when the member itself is composed (review of 61e61238c).
      const method = methodOf(m) ?? m?.title ?? "?";
      // The payload: every params schema however composed ($ref, allOf, oneOf, anyOf, nested), else
      // the member (reviews of ec8451e37, 8f5231eb5).
      const params = findProps(m, "params");
      const payload = params.length === 0 ? m : params.length === 1 ? params[0] : { allOf: params };
      const hits = [...refsIn(payload)].filter((r) => reach.has(r));
      const ref = hits.join(", ");
      const reaches = hits.length > 0;
      if (union === "ServerRequest" && /approval/i.test(method) && !reaches) out.push(`CODEX_PROTOCOL_SENSITIVE ${union} ${method} is an approval request whose params the drift classifier does not see reach an approval type`);
      if (!reaches) continue;
      const cand = structuredClone(bundle);
      const list = cand.definitions[union].oneOf ?? cand.definitions[union].anyOf;
      list.push({ title: "FinisherNeutralProbe", type: "object", required: ["method", "params"], properties: { method: { enum: ["finisher/neutral-probe"], type: "string" }, params: { allOf: [payload] } } });
      if (diff(bundle, cand).sensitive.length === 0) out.push(`CODEX_PROTOCOL_SENSITIVE the drift classifier lets a neutral ${union} variant carrying ${method}'s params (${ref}) pass as additive`);
    }
  }
  return out;
}

/** The string literals of `export const <name> … = new Set…([ … ])` in `text`, or null. */
export function methodSet(text, name) {
  const m = new RegExp(`export const ${name}\\b[^=]*=\\s*new Set(?:<[^>]*>)?\\(\\[([^\\]]*)\\]\\)`).exec(text);
  if (!m) return null;
  return [...m[1].matchAll(/"([^"]*)"/g)].map((x) => x[1]);
}

/** The string literals of `ALLOWED_METHODS` in `text`, or null. */
export const allowedMethods = (text) => methodSet(text, "ALLOWED_METHODS");

/** Every `ClientRequest` method of the pinned schema (stable and experimental bundles). */
export function schemaMethods(root) {
  const version = readPinVersion(root);
  const out = new Set();
  for (const dir of ["schema", "schema-experimental"]) {
    const b = JSON.parse(readFileSync(join(root, "vendor/codex", version, dir, "codex_app_server_protocol.schemas.json"), "utf8"));
    for (const m of clientMethods(b)) out.add(m);
  }
  return out;
}

export function findings(root) {
  const out = [];
  try {
    const bundle = JSON.parse(readFileSync(join(root, "vendor/codex", readPinVersion(root), "schema-experimental", "codex_app_server_protocol.schemas.json"), "utf8"));
    const found = sensitiveTypes(bundle);
    for (const t of SENSITIVE_TYPES) if (!found.has(t)) out.push(`CODEX_PROTOCOL_SENSITIVE the drift classifier does not find ${t} in the pinned schema as an approval or sandbox type; review schema-diff.ts's SENSITIVE before this pin`);
    out.push(...neutralVariantFindings(bundle));
  } catch (e) {
    out.push(`CODEX_PROTOCOL_SENSITIVE the pinned experimental schema cannot be read: ${e.message}`);
  }
  let fresh;
  try {
    fresh = generate(root);
  } catch (e) {
    return [`CODEX_PROTOCOL_DRIFT the generator failed: ${e.message}`];
  }
  const committed = existsSync(join(root, OUT)) ? readFileSync(join(root, OUT), "utf8") : null;
  if (committed !== fresh) out.push(`CODEX_PROTOCOL_DRIFT ${OUT} differs from a regeneration; run \`node scripts/gen-codex-protocol.mjs\``);
  const text = existsSync(join(root, RPC)) ? readFileSync(join(root, RPC), "utf8") : "";
  const allowed = allowedMethods(text);
  if (allowed === null) return [...out, `CODEX_PROTOCOL_METHODS ${RPC} has no ALLOWED_METHODS list`];
  const schema = schemaMethods(root);
  for (const m of allowed) if (!schema.has(m)) out.push(`CODEX_PROTOCOL_METHODS ALLOWED_METHODS names ${m}, which the pinned schema does not have`);
  const want = [...CLIENT_METHODS].sort();
  const got = [...new Set(allowed)].sort();
  if (got.length !== allowed.length) out.push("CODEX_PROTOCOL_METHODS ALLOWED_METHODS repeats a method");
  if (JSON.stringify(got) !== JSON.stringify(want))
    out.push(`CODEX_PROTOCOL_METHODS ALLOWED_METHODS (${got.join(", ")}) is not the generator's CLIENT_METHODS (${want.join(", ")})`);
  const probe = methodSet(text, "PROBE_METHODS");
  if (probe === null) return [...out, `CODEX_PROTOCOL_METHODS ${RPC} has no PROBE_METHODS list`];
  for (const m of probe) if (!schema.has(m)) out.push(`CODEX_PROTOCOL_METHODS PROBE_METHODS names ${m}, which the pinned schema does not have`);
  for (const m of probe) if (allowed.includes(m)) out.push(`CODEX_PROTOCOL_METHODS ${m} is in both ALLOWED_METHODS and PROBE_METHODS`);
  if (JSON.stringify([...new Set(probe)].sort()) !== JSON.stringify([...PROBE_METHODS].sort()) || new Set(probe).size !== probe.length)
    out.push(`CODEX_PROTOCOL_METHODS PROBE_METHODS (${probe.join(", ")}) is not the generator's PROBE_METHODS (${PROBE_METHODS.join(", ")})`);
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(findings(rootArg()));
