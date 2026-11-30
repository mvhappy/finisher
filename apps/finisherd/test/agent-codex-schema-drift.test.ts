// The schema-based drift policy (#874, judge decisions of 2026-11-30): the user's Codex's own
// protocol schema (`app-server generate-json-schema --experimental`) against the vendored one.
// Identical runs quietly; only additive changes run with a notice naming them; any change to an
// approval or sandbox message, and any removal or incompatible change, is refused; no schema is
// refused. Every case here goes through an injected schema source.
import { execFileSync } from "node:child_process";
import { chmodSync, linkSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, truncateSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { diffCodexSchema, flattenDefinitions, reachingTypes, sensitiveTypes } from "../src/agent/codex/schema-diff.ts";
import { BUNDLE_CAP, codexSchemaVerdict, invalidateSchemaCache, readBundle, referenceSchema, SCHEMA_BUNDLE, schemaDir, schemaFor } from "../src/agent/codex/drift.ts";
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

  test("a neutral request carrying an approval through allOf, oneOf, anyOf or a nested $ref refuses (review of f8ae69812)", () => {
    const refTo = (n: string) => ({ $ref: `#/definitions/${n}` });
    const request = (method: string, params: unknown) => ({ title: `${method}Request`, type: "object", required: ["id", "method", "params"], properties: { id: { type: "integer" }, method: { enum: [method], type: "string" }, params } });
    // The reviewer's example: `item/confirm` whose params are allOf an approval's.
    for (const [name, params] of [
      ["allOf", { allOf: [refTo("CommandExecutionRequestApprovalParams")] }],
      ["oneOf", { oneOf: [{ type: "null" }, refTo("CommandExecutionRequestApprovalParams")] }],
      ["anyOf nested", { anyOf: [{ type: "object", properties: { inner: { allOf: [{ oneOf: [refTo("v2/SandboxMode")] }] } } }] }],
      ["through a neutral definition", refTo("ConfirmParams")],
    ] as const) {
      const b = SMALL();
      (b.definitions as Record<string, unknown>).ConfirmParams = { type: "object", properties: { what: { allOf: [refTo("ReviewDecision")] } } };
      (b.definitions.ServerRequest as { oneOf: unknown[] }).oneOf.push(request("item/confirm", params));
      const d = diffCodexSchema(SMALL(), b);
      expect(d.sensitive, name).toContain("ServerRequest");
      expect(d.added, name).not.toContain("ServerRequest[item/confirmRequest]");
      expect(codexSchemaVerdict(SMALL(), b, "0.168.0", PIN), name).toMatchObject({ problem: { code: "PROVIDER_VERSION", details: { reason: "approvalOrSandbox" } } });
    }
    // A variant whose method tag sits under allOf, untitled, is named by it.
    const tagged = SMALL();
    (tagged.definitions.ServerRequest as { oneOf: unknown[] }).oneOf.push({ allOf: [{ properties: { method: { const: "item/confirm" } } }, { properties: { params: refTo("CommandExecutionRequestApprovalParams") } }] });
    expect(diffCodexSchema(SMALL(), tagged).sensitive).toEqual(["ServerRequest"]);
    // A changed variant whose payload now reaches an approval type refuses too.
    const changed = SMALL();
    (changed.definitions.ServerRequest as { oneOf: { properties: Record<string, unknown> }[] }).oneOf[1]!.properties.params = { allOf: [refTo("DynamicToolCallParams"), refTo("CommandExecutionRequestApprovalParams")] };
    expect(diffCodexSchema(SMALL(), changed).sensitive).toEqual(["ServerRequest"]);
    // A neutral one carrying nothing of the kind stays additive.
    const neutral = SMALL();
    (neutral.definitions.ServerRequest as { oneOf: unknown[] }).oneOf.push(request("item/ping", { allOf: [refTo("DynamicToolCallParams")] }));
    expect(diffCodexSchema(SMALL(), neutral)).toEqual({ added: ["ServerRequest[item/pingRequest]"], sensitive: [], incompatible: [] });
    // In the vendored schema: the approval requests reach an approval type; a plain turn does not.
    const reach = reachingTypes(VENDORED);
    for (const n of ["ServerRequest", "CommandExecutionRequestApprovalParams", "v2/ThreadStartParams"]) expect(reach.has(n), n).toBe(true);
    expect(reach.has("v2/Turn")).toBe(false);
  });

  test("a new or changed patternProperties or dependentSchemas entry constrains: incompatible, never additive (review of 61e61238c)", () => {
    const withMap = (k: string, map: Record<string, unknown>) => {
      const b = SMALL();
      (b.definitions.DynamicToolCallParams as Record<string, unknown>)[k] = map;
      return b;
    };
    // An existing `{"x": true}` plus `"y": {"required": ["z"]}`: objects with y and no z are invalid now.
    for (const k of ["dependentSchemas", "patternProperties"]) {
      expect(diffCodexSchema(withMap(k, { x: true }), withMap(k, { x: true, y: { required: ["z"] } })), k).toEqual({ added: [], sensitive: [], incompatible: [`DynamicToolCallParams.y`] });
      expect(diffCodexSchema(withMap(k, { x: true, y: true }), withMap(k, { x: true })).incompatible, k).toEqual([`DynamicToolCallParams.y`]);
      // A changed entry, even by a new optional property inside it, is incompatible as a whole.
      expect(diffCodexSchema(withMap(k, { y: { properties: {} } }), withMap(k, { y: { properties: { z: { type: "string" } } } })), k).toEqual({ added: [], sensitive: [], incompatible: [`DynamicToolCallParams.y`] });
      // The keyword new to the node: incompatible too.
      expect(diffCodexSchema(SMALL(), withMap(k, { y: true })).incompatible, k).toEqual(["DynamicToolCallParams"]);
    }
    // dependentRequired, added, removed or changed: incompatible.
    expect(diffCodexSchema(withMap("dependentRequired", { x: ["a"] }), withMap("dependentRequired", { x: ["a"], y: ["z"] })).incompatible).toEqual(["DynamicToolCallParams"]);
    expect(diffCodexSchema(SMALL(), withMap("dependentRequired", { y: ["z"] })).incompatible).toEqual(["DynamicToolCallParams"]);
    // A new optional property, and a new named schema, stay additive.
    expect(diffCodexSchema(withMap("$defs", { a: true }), withMap("$defs", { a: true, b: { type: "string" } }))).toEqual({ added: ["DynamicToolCallParams.b"], sensitive: [], incompatible: [] });
  });

  test("a key named __proto__ in data or a map is compared like any other (review of 61e61238c)", () => {
    const constant = (v: unknown) => {
      const b = SMALL();
      (b.definitions.DynamicToolCallParams as { properties: Record<string, unknown> }).properties.mode = { const: v };
      return b;
    };
    // As JSON.parse makes it: an own property named __proto__.
    const proto = (n: number) => JSON.parse(`{"__proto__": ${n}}`) as unknown;
    expect(diffCodexSchema(constant(proto(1)), constant(proto(2))).incompatible).toEqual(["DynamicToolCallParams.mode"]);
    expect(diffCodexSchema(constant(proto(1)), constant(proto(1)))).toEqual({ added: [], sensitive: [], incompatible: [] });
    // A property named __proto__: removed, retyped and added are each seen.
    const prop = (json: string) => {
      const b = SMALL();
      (b.definitions.DynamicToolCallParams as { properties: unknown }).properties = JSON.parse(json) as unknown;
      return b;
    };
    expect(diffCodexSchema(prop(`{"tool": {"type": "string"}, "__proto__": {"type": "string"}}`), prop(`{"tool": {"type": "string"}}`)).incompatible).toEqual(["DynamicToolCallParams.__proto__"]);
    expect(diffCodexSchema(prop(`{"tool": {"type": "string"}, "__proto__": {"type": "string"}}`), prop(`{"tool": {"type": "string"}, "__proto__": {"type": "integer"}}`)).incompatible).toEqual(["DynamicToolCallParams.__proto__"]);
    expect(diffCodexSchema(prop(`{"tool": {"type": "string"}}`), prop(`{"tool": {"type": "string"}, "__proto__": {"type": "string"}}`)).added).toEqual(["DynamicToolCallParams.__proto__"]);
  });

  test("union members sharing a key are all compared: one hidden behind another's title is caught (review of ec8451e37)", () => {
    const refTo = (n: string) => ({ $ref: `#/definitions/${n}` });
    const twin = (params: unknown) => ({ title: "Item/tool/callRequest", type: "object", properties: { method: { enum: ["item/tool/call"], type: "string" }, params } });
    const withTwin = (params: unknown) => {
      const b = SMALL();
      (b.definitions.ServerRequest as { oneOf: unknown[] }).oneOf.push(twin(params));
      return b;
    };
    // A second member under the same title, its payload an approval's: refused.
    expect(diffCodexSchema(SMALL(), withTwin(refTo("CommandExecutionRequestApprovalParams"))).sensitive).toEqual(["ServerRequest"]);
    // Twins in both, the second changed to reach an approval type: refused, not hidden.
    expect(diffCodexSchema(withTwin(refTo("DynamicToolCallParams")), withTwin({ allOf: [refTo("ReviewDecision")] })).sensitive).toEqual(["ServerRequest"]);
    // A neutral twin added: incompatible (the members cannot be told apart), never additive.
    expect(diffCodexSchema(SMALL(), withTwin(refTo("DynamicToolCallParams")))).toEqual({ added: [], sensitive: [], incompatible: ["ServerRequest[Item/tool/callRequest]"] });
    // The same twins on both sides: no change.
    expect(diffCodexSchema(withTwin(refTo("DynamicToolCallParams")), withTwin(refTo("DynamicToolCallParams")))).toEqual({ added: [], sensitive: [], incompatible: [] });
  });

  test("annotation names are protocol inside properties, definitions and patternProperties (review of f8ae69812)", () => {
    // An optional property named `title` on an approval type: refused, not ignored.
    const titled = SMALL();
    (titled.definitions.CommandExecutionRequestApprovalParams as { properties: Record<string, unknown> }).properties.title = { type: ["string", "null"] };
    expect(diffCodexSchema(SMALL(), titled).sensitive).toEqual(["CommandExecutionRequestApprovalParams"]);
    // A property named `default` retyped: detected.
    const withDefault = (t: string) => {
      const b = SMALL();
      (b.definitions.DynamicToolCallParams as { properties: Record<string, unknown> }).properties.default = { type: t };
      return b;
    };
    expect(diffCodexSchema(withDefault("string"), withDefault("integer")).incompatible).toEqual(["DynamicToolCallParams.default"]);
    // `description`, `examples` in a patternProperties map and a nested definitions map are names too.
    const mapped = (k: string, t: string) => {
      const b = SMALL();
      (b.definitions.DynamicToolCallParams as Record<string, unknown>).patternProperties = { [k]: { type: t } };
      return b;
    };
    expect(diffCodexSchema(mapped("description", "string"), mapped("description", "integer")).incompatible).toEqual(["DynamicToolCallParams.description"]);
    expect(diffCodexSchema(mapped("examples", "string"), mapped("other", "string")).incompatible).toEqual(["DynamicToolCallParams.examples", "DynamicToolCallParams.other"]);
    // Only schema positions lose annotations: a `dependentRequired` key named `title` is data (review of ec8451e37).
    const dependent = (need: string[]) => {
      const b = SMALL();
      (b.definitions.DynamicToolCallParams as Record<string, unknown>).dependentRequired = { title: need, default: ["x"] };
      return b;
    };
    expect(diffCodexSchema(dependent(["a"]), dependent(["b"])).incompatible).toEqual(["DynamicToolCallParams"]);
    expect(diffCodexSchema(dependent(["a"]), dependent(["a"]))).toEqual({ added: [], sensitive: [], incompatible: [] });
    // `const` and `enum` values are data too, objects in them included.
    const constant = (v: unknown) => {
      const b = SMALL();
      (b.definitions.DynamicToolCallParams as { properties: Record<string, unknown> }).properties.mode = { const: v };
      return b;
    };
    expect(diffCodexSchema(constant({ title: "a" }), constant({ title: "b" })).incompatible).toEqual(["DynamicToolCallParams.mode"]);
    // As keywords of a schema they are still annotations.
    const annotated = SMALL();
    Object.assign(annotated.definitions.DynamicToolCallParams as object, { title: "Renamed", default: {}, examples: [1] });
    expect(diffCodexSchema(SMALL(), annotated)).toEqual({ added: [], sensitive: [], incompatible: [] });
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

describe("the schema reader (review of f8ae69812)", () => {
  let dir: string;
  beforeEach(() => {
    dir = realpathSync(mkdtempSync(join(tmpdir(), "codex-schema-read-")));
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));
  const made = () => schemaDir(dir);
  const bundle = JSON.stringify(SMALL());

  test("a regular bundle in the folder it made is read; the folder is new, private and its own", () => {
    const m = made();
    expect(statSync(m.dir).mode & 0o777).toBe(0o700);
    expect(made().dir).not.toBe(m.dir);
    writeFileSync(join(m.dir, SCHEMA_BUNDLE), bundle);
    expect(readBundle(m.dir, m)).toEqual(SMALL());
    expect(BUNDLE_CAP).toBeGreaterThanOrEqual(8 * 1024 * 1024);
  });

  test("a symlinked bundle is refused, never followed", () => {
    const m = made();
    const outside = join(dir, "outside.json");
    writeFileSync(outside, bundle);
    symlinkSync(outside, join(m.dir, SCHEMA_BUNDLE));
    expect(readBundle(m.dir, m)).toBeUndefined();
  });

  test("a folder swapped for a link, or for another folder, is refused", () => {
    const m = made();
    const other = join(dir, "other");
    mkdirSync(other);
    writeFileSync(join(other, SCHEMA_BUNDLE), bundle);
    rmSync(m.dir, { recursive: true });
    symlinkSync(other, m.dir);
    expect(readBundle(m.dir, m)).toBeUndefined();
    rmSync(m.dir);
    renameSync(other, m.dir);
    expect(readBundle(m.dir, m)).toBeUndefined();
  });

  test("a folder swapped between its check and the bundle's open is refused (review of ec8451e37)", () => {
    const m = made();
    writeFileSync(join(m.dir, SCHEMA_BUNDLE), bundle);
    const other = join(dir, "other");
    mkdirSync(other, { mode: 0o700 });
    writeFileSync(join(other, SCHEMA_BUNDLE), bundle);
    // The held folder moves away and another takes its name before the bundle is opened.
    const swap = { beforeOpen: () => (renameSync(m.dir, `${m.dir}.held`), renameSync(other, m.dir)) };
    expect(readBundle(m.dir, m, BUNDLE_CAP, swap)).toBeUndefined();
    // Unraced, the same folder reads.
    const n = made();
    writeFileSync(join(n.dir, SCHEMA_BUNDLE), bundle);
    expect(readBundle(n.dir, n, BUNDLE_CAP, { beforeOpen: () => undefined })).toEqual(SMALL());
  });

  test("a bundle linked in from elsewhere, or a folder that is not private, is refused", () => {
    const m = made();
    const outside = join(dir, "outside.json");
    writeFileSync(outside, bundle);
    linkSync(outside, join(m.dir, SCHEMA_BUNDLE));
    expect(readBundle(m.dir, m)).toBeUndefined();
    const n = made();
    writeFileSync(join(n.dir, SCHEMA_BUNDLE), bundle);
    chmodSync(n.dir, 0o755);
    expect(readBundle(n.dir, n)).toBeUndefined();
  });

  test("Windows (simulated): a valid bundle reads without the POSIX mode and owner checks; a swapped folder is still refused (review of 61e61238c)", () => {
    const win = { platform: "win32" as const };
    // libuv derives Windows mode bits from the read-only attribute: never 0700.
    const m = made();
    writeFileSync(join(m.dir, SCHEMA_BUNDLE), bundle);
    chmodSync(m.dir, 0o755);
    expect(readBundle(m.dir, m)).toBeUndefined();
    expect(readBundle(m.dir, m, BUNDLE_CAP, win)).toEqual(SMALL());
    // Still: the folder it made, a regular file, the cap, the path proven after the open.
    expect(readBundle(m.dir, { dev: m.dev, ino: m.ino + 1 }, BUNDLE_CAP, win)).toBeUndefined();
    expect(readBundle(m.dir, m, bundle.length - 1, win)).toBeUndefined();
    const other = join(dir, "other-win");
    mkdirSync(other);
    writeFileSync(join(other, SCHEMA_BUNDLE), bundle);
    expect(readBundle(m.dir, m, BUNDLE_CAP, { ...win, beforeOpen: () => (renameSync(m.dir, `${m.dir}.held`), renameSync(other, m.dir)) })).toBeUndefined();
    const n = made();
    mkdirSync(join(n.dir, SCHEMA_BUNDLE));
    expect(readBundle(n.dir, n, BUNDLE_CAP, win)).toBeUndefined();
  });

  test.skipIf(process.platform === "win32")("a FIFO is refused without blocking", { timeout: 3000 }, () => {
    const m = made();
    execFileSync("mkfifo", [join(m.dir, SCHEMA_BUNDLE)]);
    expect(readBundle(m.dir, m)).toBeUndefined();
  });

  test("an oversize bundle is refused, and so is the verdict (noSchema)", { timeout: 3000 }, () => {
    const m = made();
    const f = join(m.dir, SCHEMA_BUNDLE);
    writeFileSync(f, bundle);
    // Within a small cap it reads; one byte over, it is refused.
    expect(readBundle(m.dir, m, bundle.length)).toEqual(SMALL());
    expect(readBundle(m.dir, m, bundle.length - 1)).toBeUndefined();
    // The real cap, sparse.
    truncateSync(f, BUNDLE_CAP + 1);
    const got = readBundle(m.dir, m);
    expect(got).toBeUndefined();
    expect(codexSchemaVerdict(SMALL(), got, "0.168.0", PIN)).toMatchObject({ problem: { details: { reason: "noSchema" } } });
  });
});
