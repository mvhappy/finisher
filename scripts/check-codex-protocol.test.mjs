import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { RPC, allowedMethods, clientMethods, findings, neutralVariantFindings } from "./check-codex-protocol.mjs";
import { OUT, readPinVersion } from "./gen-codex-protocol.mjs";

const ROOT = fileURLToPath(new URL("..", import.meta.url));

/** A copy of what the gate reads, with `edit(path, text)` applied to one file. */
function copyRoot(edit) {
  const tmp = mkdtempSync(join(tmpdir(), "fin-codex-protocol-"));
  const version = readPinVersion(ROOT);
  for (const p of ["vendor/codex/pin.json", `vendor/codex/${version}/schema`, `vendor/codex/${version}/schema-experimental`, OUT, RPC]) {
    mkdirSync(dirname(join(tmp, p)), { recursive: true });
    cpSync(join(ROOT, p), join(tmp, p), { recursive: true });
  }
  if (edit) {
    const [p, f] = edit;
    writeFileSync(join(tmp, p), f(readFileSync(join(tmp, p), "utf8")));
  }
  return tmp;
}

test("the committed protocol is current and the allow-list matches", () => {
  assert.deepEqual(findings(ROOT), []);
});

test("allowedMethods reads the set literal", () => {
  assert.deepEqual(allowedMethods('export const ALLOWED_METHODS: ReadonlySet<X> = new Set<X>([\n  "a/b",\n  "c",\n]);'), ["a/b", "c"]);
  assert.equal(allowedMethods("const x = 1;"), null);
});

test("a widened allow-list fails", () => {
  const tmp = copyRoot([RPC, (t) => t.replace('"initialize",', '"initialize",\n  "account/login/start",')]);
  try {
    const f = findings(tmp);
    assert.ok(f.some((x) => x.startsWith("CODEX_PROTOCOL_METHODS") && x.includes("account/login/start")), f.join("\n"));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("a widened probe list fails, and so does a probe method in the session list", () => {
  // Task 9S: `command/exec` is the probe's alone; `PROBE_METHODS` is exactly the generator's.
  for (const [edit, want] of [
    [(t) => t.replace('new Set<P.ClientMethod>(["command/exec"])', 'new Set<P.ClientMethod>(["command/exec", "command/exec/write"])'), "PROBE_METHODS (command/exec, command/exec/write)"],
    [(t) => t.replace('"initialize",', '"initialize",\n  "command/exec",'), "command/exec is in both"],
    [(t) => t.replace('export const PROBE_METHODS', 'export const PROBE_METHOD_LIST'), "has no PROBE_METHODS list"],
  ]) {
    const tmp = copyRoot([RPC, edit]);
    try {
      const f = findings(tmp);
      assert.ok(f.some((x) => x.startsWith("CODEX_PROTOCOL_METHODS") && x.includes(want)), f.join("\n"));
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
  }
});

test("an edited generated file fails", () => {
  const tmp = copyRoot([OUT, (t) => t.replace('openEnum(["completed", "interrupted", "failed", "inProgress"])', 'Schema.Literals(["completed", "interrupted", "failed", "inProgress"])')]);
  try {
    assert.ok(findings(tmp).some((x) => x.startsWith("CODEX_PROTOCOL_DRIFT")));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("a method the schema lacks fails", () => {
  const tmp = copyRoot([RPC, (t) => t.replace('"initialize",', '"initialize",\n  "thread/rollback",')]);
  try {
    assert.ok(findings(tmp).some((x) => x.includes("thread/rollback, which the pinned schema does not have")));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("a schema keyword the generator does not understand fails the generation", () => {
  const version = readPinVersion(ROOT);
  const bundle = `vendor/codex/${version}/schema/codex_app_server_protocol.schemas.json`;
  for (const [what, add] of [
    ["pattern", { pattern: "^[a-z]+$" }],
    ["maximum", { maximum: 3 }],
    ["const", { const: "high" }],
    ["format", { format: "uri" }],
  ]) {
    const tmp = copyRoot([
      bundle,
      (t) => {
        const j = JSON.parse(t);
        const defs = j.definitions.v2?.ReasoningEffort ? j.definitions.v2 : j.definitions;
        Object.assign(defs.ReasoningEffort, add);
        return JSON.stringify(j);
      },
    ]);
    try {
      const f = findings(tmp);
      assert.ok(f.some((x) => x.startsWith("CODEX_PROTOCOL_DRIFT") && x.includes("not understood")), `${what}: ${f.join("\n")}`);
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
  }
});

test("the drift classifier finds the pinned schema's approval and sandbox types (#874), else the gate fails", () => {
  const version = readPinVersion(ROOT);
  const bundle = `vendor/codex/${version}/schema-experimental/codex_app_server_protocol.schemas.json`;
  // A pin whose sandbox type is renamed: detection would no longer refuse a change to it.
  const tmp = copyRoot([bundle, (t) => t.replaceAll('"SandboxPolicy"', '"RunPolicy"').replaceAll("/SandboxPolicy\"", "/RunPolicy\"")]);
  try {
    const f = findings(tmp);
    assert.ok(f.some((x) => x.startsWith("CODEX_PROTOCOL_SENSITIVE") && x.includes("v2/SandboxPolicy")), f.join("\n"));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("the classifier self-check: a neutral variant carrying an approval payload must be refused (review of f8ae69812)", () => {
  const bundle = JSON.parse(readFileSync(join(ROOT, "vendor/codex", readPinVersion(ROOT), "schema-experimental", "codex_app_server_protocol.schemas.json"), "utf8"));
  assert.deepEqual(neutralVariantFindings(bundle), []);
  // A classifier that reads names alone lets the neutral variants through.
  const blind = neutralVariantFindings(bundle, () => ({ added: ["x"], sensitive: [], incompatible: [] }));
  assert.ok(blind.some((x) => x.startsWith("CODEX_PROTOCOL_SENSITIVE") && x.includes("item/commandExecution/requestApproval")), blind.join("\n"));
});

test("the self-check resolves composed payloads: allOf, oneOf, anyOf and nested refs (review of ec8451e37)", () => {
  const ref = (n) => ({ $ref: `#/definitions/${n}` });
  const request = (method, params) => ({ title: `${method}Request`, type: "object", properties: { method: { enum: [method], type: "string" }, params } });
  const bundle = {
    definitions: {
      ServerRequest: {
        oneOf: [
          request("item/viaAllOf", { allOf: [ref("CommandExecutionRequestApprovalParams")] }),
          request("item/viaOneOf", { oneOf: [{ type: "null" }, ref("CommandExecutionRequestApprovalParams")] }),
          request("item/nested", { anyOf: [{ type: "object", properties: { x: { allOf: [ref("SandboxMode")] } } }] }),
          request("item/plain", ref("Plain")),
        ],
      },
      CommandExecutionRequestApprovalParams: { type: "object", properties: { command: { type: "string" } } },
      SandboxMode: { enum: ["read-only"], type: "string" },
      Plain: { type: "object", properties: { x: { type: "string" } } },
    },
  };
  assert.deepEqual(neutralVariantFindings(bundle), []);
  const blind = neutralVariantFindings(bundle, () => ({ added: ["x"], sensitive: [], incompatible: [] }));
  for (const m of ["item/viaAllOf", "item/viaOneOf", "item/nested"]) assert.ok(blind.some((x) => x.includes(`carrying ${m}'s params`)), `${m}: ${blind.join("\n")}`);
  assert.ok(!blind.some((x) => x.includes("item/plain")), blind.join("\n"));
});

test("the self-check reads a method and params declared inside a composed member (review of 61e61238c)", () => {
  const ref = (n) => ({ $ref: `#/definitions/${n}` });
  const composed = (method, params) => ({ allOf: [{ properties: { method: { enum: [method], type: "string" } } }, { oneOf: [{ properties: { params } }] }] });
  const bundle = {
    definitions: {
      ServerRequest: { oneOf: [composed("item/composed", ref("CommandExecutionRequestApprovalParams")), composed("item/other/requestApproval", ref("Plain"))] },
      CommandExecutionRequestApprovalParams: { type: "object", properties: { command: { type: "string" } } },
      Plain: { type: "object", properties: { x: { type: "string" } } },
    },
  };
  const real = neutralVariantFindings(bundle);
  // An approval request (by its composed method) whose params reach no approval type is named.
  assert.ok(real.some((x) => x.includes("item/other/requestApproval is an approval request")), real.join("\n"));
  assert.ok(!real.some((x) => x.includes("item/composed")), real.join("\n"));
  const blind = neutralVariantFindings(bundle, () => ({ added: ["x"], sensitive: [], incompatible: [] }));
  assert.ok(blind.some((x) => x.includes("carrying item/composed's params")), blind.join("\n"));
});

test("the method inventory reads a ClientRequest method declared inside allOf (review of 8f5231eb5)", () => {
  const bundle = {
    definitions: {
      ClientRequest: {
        oneOf: [
          { type: "object", properties: { method: { enum: ["initialize"], type: "string" } } },
          { allOf: [{ properties: { id: { type: "integer" } } }, { properties: { method: { const: "thread/start" } } }] },
        ],
      },
    },
  };
  assert.deepEqual([...clientMethods(bundle)].sort(), ["initialize", "thread/start"]);
});

test("the self-check reads every params schema of a composed member: a plain one first, an approval $ref later (review of 8f5231eb5)", () => {
  const ref = (n) => ({ $ref: `#/definitions/${n}` });
  const member = { allOf: [{ properties: { method: { enum: ["item/split"], type: "string" }, params: ref("Plain") } }, { properties: { params: ref("CommandExecutionRequestApprovalParams") } }] };
  const bundle = {
    definitions: {
      ServerRequest: { oneOf: [member] },
      CommandExecutionRequestApprovalParams: { type: "object", properties: { command: { type: "string" } } },
      Plain: { type: "object", properties: { x: { type: "string" } } },
    },
  };
  assert.deepEqual(neutralVariantFindings(bundle), []);
  const blind = neutralVariantFindings(bundle, () => ({ added: ["x"], sensitive: [], incompatible: [] }));
  assert.ok(blind.some((x) => x.includes("carrying item/split's params") && x.includes("CommandExecutionRequestApprovalParams")), blind.join("\n"));
});
