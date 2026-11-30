// The schema-based drift policy (#874, judge decisions of 2026-11-30): the user's Codex's own
// protocol schema (`app-server generate-json-schema --experimental`) against the vendored one.
// Identical runs quietly; only additive changes run with a notice naming them; any change to an
// approval or sandbox message, and any removal or incompatible change, is refused; no schema is
// refused. Every case here goes through an injected schema source.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import { diffCodexSchema, flattenDefinitions, sensitiveTypes } from "../src/agent/codex/schema-diff.ts";
import { codexSchemaVerdict, referenceSchema, schemaFor, invalidateSchemaCache } from "../src/agent/codex/drift.ts";
import { pinnedCodexVersion } from "../src/agent/codex/pin.ts";

const PIN = pinnedCodexVersion();
const REPO = fileURLToPath(new URL("../../../", import.meta.url));
const VENDORED = JSON.parse(readFileSync(join(REPO, "vendor/codex", PIN, "schema-experimental/codex_app_server_protocol.schemas.json"), "utf8")) as Bundle;

type Bundle = { definitions: Record<string, unknown> };
const clone = (b: Bundle): Bundle => structuredClone(b);

/** A small bundle shaped like Codex's: a v1 layer, a `v2` namespace, unions, enums and objects. */
const SMALL = (): Bundle => ({
  definitions: {
    ServerRequest: {
      oneOf: [
        { title: "Item/commandExecution/requestApprovalRequest", type: "object", required: ["id", "method", "params"], properties: { id: { type: "integer" }, method: { enum: ["item/commandExecution/requestApproval"], type: "string" }, params: { $ref: "#/definitions/CommandExecutionRequestApprovalParams" } } },
        { title: "Item/tool/callRequest", type: "object", required: ["id", "method", "params"], properties: { id: { type: "integer" }, method: { enum: ["item/tool/call"], type: "string" }, params: { $ref: "#/definitions/DynamicToolCallParams" } } },
      ],
    },
    CommandExecutionRequestApprovalParams: { type: "object", required: ["command"], properties: { command: { type: "string" }, reason: { type: ["string", "null"] }, decision: { $ref: "#/definitions/ReviewDecision" } } },
    ReviewDecision: { enum: ["approved", "denied"], type: "string" },
    DynamicToolCallParams: { type: "object", required: ["tool"], properties: { tool: { type: "string", description: "The tool." } } },
    v2: {
      ThreadStartParams: { type: "object", properties: { model: { type: ["string", "null"] }, sandbox: { anyOf: [{ $ref: "#/definitions/v2/SandboxMode" }, { type: "null" }] } } },
      SandboxMode: { enum: ["read-only", "workspace-write"], type: "string" },
      ReasoningEffort: { enum: ["low", "high"], type: "string" },
      Turn: { type: "object", required: ["id"], properties: { id: { type: "string" } } },
    },
  },
});

describe("diffCodexSchema (the shared schema-diff module)", () => {
  test("identical: no change, the vendored schema against itself included", () => {
    expect(diffCodexSchema(SMALL(), SMALL())).toEqual({ added: [], sensitive: [], incompatible: [] });
    expect(diffCodexSchema(VENDORED, clone(VENDORED))).toEqual({ added: [], sensitive: [], incompatible: [] });
    // Annotations are not protocol: a reworded description is no change.
    const b = SMALL();
    (b.definitions.DynamicToolCallParams as { properties: { tool: { description: string } } }).properties.tool.description = "Reworded.";
    expect(diffCodexSchema(SMALL(), b)).toEqual({ added: [], sensitive: [], incompatible: [] });
  });

  test("additive: a new method, a new optional field, a new enum value outside approval and sandbox types", () => {
    const b = SMALL();
    (b.definitions.ServerRequest as { oneOf: unknown[] }).oneOf.push({ title: "Item/tool/requestUserInputRequest", type: "object", properties: { method: { enum: ["item/tool/requestUserInput"], type: "string" } } });
    (b.definitions.DynamicToolCallParams as { properties: Record<string, unknown> }).properties.namespace = { type: ["string", "null"] };
    (b.definitions.v2 as Record<string, { enum: string[] }>).ReasoningEffort!.enum.push("xhigh");
    (b.definitions.v2 as Record<string, unknown>).GoalStatus = { enum: ["open"], type: "string" };
    const d = diffCodexSchema(SMALL(), b);
    expect(d.sensitive).toEqual([]);
    expect(d.incompatible).toEqual([]);
    expect(d.added).toEqual(["DynamicToolCallParams.namespace", "ServerRequest[Item/tool/requestUserInputRequest]", "v2/GoalStatus", "v2/ReasoningEffort: xhigh"]);
  });

  test("approval_changed: any change to an approval message refuses, an added optional field or enum member included", () => {
    for (const [name, change] of [
      ["new optional field", (b: Bundle) => ((b.definitions.CommandExecutionRequestApprovalParams as { properties: Record<string, unknown> }).properties.cwd = { type: ["string", "null"] })],
      ["new decision", (b: Bundle) => (b.definitions.ReviewDecision as { enum: string[] }).enum.push("approved_for_session")],
      ["field retyped", (b: Bundle) => ((b.definitions.CommandExecutionRequestApprovalParams as { properties: Record<string, unknown> }).properties.command = { type: "array", items: { type: "string" } })],
      ["new approval request", (b: Bundle) => (b.definitions.ServerRequest as { oneOf: unknown[] }).oneOf.push({ title: "Item/network/requestApprovalRequest", type: "object", properties: { method: { enum: ["item/network/requestApproval"], type: "string" } } })],
    ] as const) {
      const b = SMALL();
      change(b);
      const d = diffCodexSchema(SMALL(), b);
      expect(d.sensitive.length, name).toBeGreaterThan(0);
    }
    const b = SMALL();
    (b.definitions.ReviewDecision as { enum: string[] }).enum.push("abort");
    expect(diffCodexSchema(SMALL(), b).sensitive).toEqual(["ReviewDecision"]);
  });

  test("sandbox_changed: a sandbox type or a sandbox field of another message refuses", () => {
    const mode = SMALL();
    (mode.definitions.v2 as Record<string, { enum: string[] }>).SandboxMode!.enum.push("danger-full-access");
    expect(diffCodexSchema(SMALL(), mode)).toMatchObject({ sensitive: ["v2/SandboxMode"], added: [] });
    const field = SMALL();
    (field.definitions.v2 as Record<string, { properties: Record<string, unknown> }>).ThreadStartParams!.properties.sandbox = { type: ["string", "null"] };
    expect(diffCodexSchema(SMALL(), field).sensitive).toEqual(["v2/ThreadStartParams"]);
    // The vendored schema's own approval and sandbox types are found (the classifier is not empty).
    const names = sensitiveTypes(VENDORED);
    for (const n of ["CommandExecutionRequestApprovalParams", "FileChangeRequestApprovalParams", "ReviewDecision", "v2/SandboxMode", "v2/SandboxPolicy", "v2/AskForApproval"]) expect(names.has(n), n).toBe(true);
    expect(names.has("v2/Turn")).toBe(false);
  });

  test("removed: a removed method, field, enum value or type, a new required field and a narrowed type refuse", () => {
    for (const [name, change, want] of [
      ["method", (b: Bundle) => (b.definitions.ServerRequest as { oneOf: unknown[] }).oneOf.pop(), "ServerRequest[Item/tool/callRequest]"],
      ["field", (b: Bundle) => delete (b.definitions.DynamicToolCallParams as { properties: Record<string, unknown> }).properties.tool, "DynamicToolCallParams.tool"],
      ["enum value", (b: Bundle) => ((b.definitions.v2 as Record<string, { enum: string[] }>).ReasoningEffort!.enum = ["low"]), "v2/ReasoningEffort: high"],
      ["type", (b: Bundle) => delete (b.definitions.v2 as Record<string, unknown>).Turn, "v2/Turn"],
      ["new required field", (b: Bundle) => {
        const t = (b.definitions.v2 as Record<string, { properties: Record<string, unknown>; required: string[] }>).Turn!;
        t.properties.status = { type: "string" };
        t.required.push("status");
      }, "v2/Turn.status"],
      ["nullable now", (b: Bundle) => ((b.definitions.v2 as Record<string, { properties: Record<string, unknown> }>).Turn!.properties.id = { type: ["string", "null"] }), "v2/Turn.id"],
    ] as const) {
      const b = SMALL();
      change(b);
      const d = diffCodexSchema(SMALL(), b);
      expect(d.sensitive, name).toEqual([]);
      expect(d.incompatible, name).toEqual([want]);
    }
  });

  test("the bundle's v2 namespace is flattened by its ref path", () => {
    expect([...flattenDefinitions(SMALL()).keys()]).toEqual(["ServerRequest", "CommandExecutionRequestApprovalParams", "ReviewDecision", "DynamicToolCallParams", "v2/ThreadStartParams", "v2/SandboxMode", "v2/ReasoningEffort", "v2/Turn"]);
  });
});

describe("the verdict at detection (identical, additive, approval, sandbox, removed, no schema)", () => {
  const verdict = (candidate: unknown) => codexSchemaVerdict(SMALL(), candidate, "0.168.0", PIN);
  const refused = (v: ReturnType<typeof verdict>): FinError => {
    if (!("problem" in v)) throw new Error(`expected a refusal, got ${JSON.stringify(v)}`);
    return v.problem;
  };

  test("identical runs quietly, whatever the version says", () => {
    expect(verdict(SMALL())).toEqual({ added: [] });
    expect(codexSchemaVerdict(SMALL(), SMALL(), "0.100.0", PIN)).toEqual({ added: [] });
  });

  test("additive runs, naming what was added", () => {
    const b = SMALL();
    (b.definitions.v2 as Record<string, { enum: string[] }>).ReasoningEffort!.enum.push("xhigh");
    expect(verdict(b)).toEqual({ added: ["v2/ReasoningEffort: xhigh"] });
  });

  test("approval_changed and sandbox_changed are refused PROVIDER_VERSION naming the changed types", () => {
    const a = SMALL();
    (a.definitions.ReviewDecision as { enum: string[] }).enum.push("abort");
    const s = SMALL();
    (s.definitions.v2 as Record<string, { enum: string[] }>).SandboxMode!.enum.push("danger-full-access");
    for (const [b, type] of [[a, "ReviewDecision"], [s, "v2/SandboxMode"]] as const) {
      const e = refused(verdict(b));
      expect(e).toMatchObject({ code: "PROVIDER_VERSION", details: { harness: "codex", version: "0.168.0", pinned: PIN, reason: "approvalOrSandbox", changed: [type] } });
      expect(e.message).toContain(type);
      expect(e.message).toContain("0.168.0");
    }
  });

  test("removed is refused PROVIDER_VERSION {reason: incompatible} naming what changed", () => {
    const b = SMALL();
    delete (b.definitions.v2 as Record<string, unknown>).Turn;
    const e = refused(verdict(b));
    expect(e).toMatchObject({ code: "PROVIDER_VERSION", details: { reason: "incompatible", changed: ["v2/Turn"] } });
    expect(e.message).toContain("v2/Turn");
  });

  test("no schema (the CLI cannot write one, or wrote no bundle) is refused with the reason", () => {
    for (const none of [undefined, "not json", { title: "no definitions" }]) {
      const e = refused(verdict(none));
      expect(e).toMatchObject({ code: "PROVIDER_VERSION", details: { harness: "codex", version: "0.168.0", pinned: PIN, reason: "noSchema" } });
      expect(e.message).toMatch(/protocol schema/);
    }
  });

  test("the reference is the vendored experimental bundle, and a source's answer is kept per binary identity", async () => {
    expect(referenceSchema(PIN)).toEqual(VENDORED);
    invalidateSchemaCache();
    let runs = 0;
    const source = async () => {
      runs++;
      return SMALL();
    };
    await schemaFor("id-a", source);
    await schemaFor("id-a", source);
    expect(runs).toBe(1);
    await schemaFor("id-b", source);
    expect(runs).toBe(2);
    // Unreadable identity: asked every time.
    await schemaFor(undefined, source);
    await schemaFor(undefined, source);
    expect(runs).toBe(4);
    invalidateSchemaCache();
    await schemaFor("id-a", source);
    expect(runs).toBe(5);
  });
});
