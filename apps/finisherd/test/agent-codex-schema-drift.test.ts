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
  type Defs = Record<string, Record<string, unknown>>;
  const defs = (b: Bundle) => b.definitions as Defs;
  const v2 = (b: Bundle) => b.definitions.v2 as Defs;
  const props = (o: Record<string, unknown>) => o.properties as Record<string, unknown>;
  const refTo = (n: string) => ({ $ref: `#/definitions/${n}` });
  const NONE = { added: [], sensitive: [], incompatible: [] };

  test("identical: no change, the vendored schema against itself included", () => {
    expect(diffCodexSchema(SMALL(), SMALL())).toEqual(NONE);
    expect(diffCodexSchema(VENDORED, clone(VENDORED))).toEqual(NONE);
  });

  // The allowlist (review of 8f5231eb5): one test per kind of change allowed.
  test("allowed: a new definition, and a new $defs or definitions entry inside one", () => {
    const b = SMALL();
    v2(b).GoalStatus = { enum: ["open"], type: "string" };
    defs(b).Plain = { type: "object", properties: { x: { type: "string" } } };
    expect(diffCodexSchema(SMALL(), b)).toEqual({ added: ["Plain", "v2/GoalStatus"], sensitive: [], incompatible: [] });
    for (const k of ["$defs", "definitions"]) {
      const before = SMALL();
      defs(before).DynamicToolCallParams![k] = { a: { type: "string" } };
      const after = clone(before);
      (defs(after).DynamicToolCallParams![k] as Record<string, unknown>).b = { type: "integer" };
      expect(diffCodexSchema(before, after), k).toEqual({ added: [`DynamicToolCallParams.${k}.b`], sensitive: [], incompatible: [] });
      // A changed one is not.
      (defs(after).DynamicToolCallParams![k] as Record<string, unknown>).a = { type: "integer" };
      expect(diffCodexSchema(before, after).incompatible, k).toEqual([`DynamicToolCallParams.${k}.a.type`]);
    }
  });

  test("allowed: a new member of a method union, with a method no member had", () => {
    const b = SMALL();
    (defs(b).ServerRequest!.oneOf as unknown[]).push({ title: "Item/ping", type: "object", properties: { method: { enum: ["item/ping"], type: "string" }, params: refTo("DynamicToolCallParams") } });
    expect(diffCodexSchema(SMALL(), b)).toEqual({ added: ["ServerRequest[item/ping]"], sensitive: [], incompatible: [] });
    // A method tag under allOf names it too.
    const composed = SMALL();
    (defs(composed).ServerRequest!.oneOf as unknown[]).push({ allOf: [{ properties: { method: { const: "item/ping" } } }, { properties: { params: refTo("DynamicToolCallParams") } }] });
    expect(diffCodexSchema(SMALL(), composed).added).toEqual(["ServerRequest[item/ping]"]);
    // One with no method, or a second member of an existing method, is not.
    const untagged = SMALL();
    (defs(untagged).ServerRequest!.oneOf as unknown[]).push({ type: "object" });
    expect(diffCodexSchema(SMALL(), untagged)).toEqual({ added: [], sensitive: [], incompatible: ["ServerRequest[member]"] });
    // A union that is not a method union (a variant of a payload) allows no new member.
    const payload = SMALL();
    props(v2(payload).ThreadStartParams!).model = { oneOf: [{ type: "string" }, { type: "null" }] };
    const wider = clone(payload);
    (props(v2(wider).ThreadStartParams!).model as { oneOf: unknown[] }).oneOf.push({ type: "integer" });
    expect(diffCodexSchema(payload, wider).incompatible).toEqual(["v2/ThreadStartParams.properties.model.oneOf"]);
  });

  test("allowed: description, title and examples changed where a schema sits", () => {
    const b = SMALL();
    Object.assign(props(defs(b).DynamicToolCallParams!).tool as object, { description: "Reworded.", title: "Tool", examples: ["x"] });
    Object.assign(defs(b).DynamicToolCallParams!, { title: "Renamed", description: "New." });
    (defs(b).ServerRequest!.oneOf as { title: string }[])[1]!.title = "Renamed";
    expect(diffCodexSchema(SMALL(), b)).toEqual(NONE);
    // `default` is not an annotation here: it is incompatible.
    const d = SMALL();
    Object.assign(props(defs(d).DynamicToolCallParams!).tool as object, { default: "x" });
    expect(diffCodexSchema(SMALL(), d).incompatible).toEqual(["DynamicToolCallParams.properties.tool.default"]);
  });

  test("everything else is incompatible (review of 8f5231eb5 and the earlier ones)", () => {
    const withTool = (extra: Record<string, unknown>) => (b: Bundle) => Object.assign(defs(b).DynamicToolCallParams!, extra);
    const cases: [string, (b: Bundle) => unknown, string][] = [
      // The reviewer's four cases of 8f5231eb5.
      ["required without a property", (b) => (defs(b).DynamicToolCallParams!.required as string[]).push("ghost"), "DynamicToolCallParams.required"],
      ["const: null added", (b) => Object.assign(props(v2(b).Turn!).id as object, { const: null }), "v2/Turn.properties.id.const"],
      ["an optional typed property on an open object", (b) => (props(defs(b).DynamicToolCallParams!).namespace = { type: "string" }), "DynamicToolCallParams.properties.namespace"],
      ["an integer branch in oneOf [number, string]", (b) => (props(v2(b).Turn!).id as { oneOf: unknown[] }).oneOf.push({ type: "integer" }), "v2/Turn.properties.id.oneOf"],
      // Earlier ones.
      ["a removed method", (b) => (defs(b).ServerRequest!.oneOf as unknown[]).pop(), "ServerRequest[item/tool/call]"],
      ["a removed property", (b) => delete props(defs(b).DynamicToolCallParams!).tool, "DynamicToolCallParams.properties.tool"],
      ["a removed enum value", (b) => (v2(b).ReasoningEffort!.enum = ["low"]), "v2/ReasoningEffort.enum"],
      ["a new enum value", (b) => (v2(b).ReasoningEffort!.enum as string[]).push("xhigh"), "v2/ReasoningEffort.enum"],
      ["a removed type", (b) => delete v2(b).Turn, "v2/Turn"],
      ["nullable now", (b) => (props(v2(b).Turn!).id = { oneOf: [{ type: "number" }, { type: "string" }, { type: "null" }] }), "v2/Turn.properties.id.oneOf"],
      ["a new required property", (b) => {
        props(v2(b).Turn!).status = { type: "string" };
        (v2(b).Turn!.required as string[]).push("status");
      }, "v2/Turn."],
      ["a new patternProperties entry", withTool({ patternProperties: { y: { required: ["z"] } } }), "DynamicToolCallParams.patternProperties"],
      ["a new dependentSchemas entry", withTool({ dependentSchemas: { y: { required: ["z"] } } }), "DynamicToolCallParams.dependentSchemas"],
      ["dependentRequired added", withTool({ dependentRequired: { y: ["z"] } }), "DynamicToolCallParams.dependentRequired"],
      ["a property named title", (b) => (props(defs(b).DynamicToolCallParams!).title = { type: "string" }), "DynamicToolCallParams.properties.title"],
      ["a $ref retargeted", (b) => (props((defs(b).ServerRequest!.oneOf as Record<string, unknown>[])[1]!).params = refTo("v2/Turn")), "ServerRequest[item/tool/call].properties.params.$ref"],
    ];
    // Turn's id is `oneOf [number, string]` in this table's base.
    const base = () => {
      const b = SMALL();
      props(v2(b).Turn!).id = { oneOf: [{ type: "number" }, { type: "string" }] };
      return b;
    };
    for (const [name, change, path] of cases) {
      const b = base();
      change(b);
      const d = diffCodexSchema(base(), b);
      expect(d.added, name).toEqual([]);
      expect(d.sensitive, name).toEqual([]);
      expect(d.incompatible.length, name).toBeGreaterThan(0);
      expect(d.incompatible.every((p) => p.startsWith(path)), `${name}: ${d.incompatible.join(", ")}`).toBe(true);
    }
  });

  test("approval_changed: any change to an approval message refuses, an added optional field or enum member included", () => {
    for (const [name, change] of [
      ["new optional field", (b: Bundle) => (props(defs(b).CommandExecutionRequestApprovalParams!).cwd = { type: ["string", "null"] })],
      ["new decision", (b: Bundle) => (defs(b).ReviewDecision!.enum as string[]).push("approved_for_session")],
      ["field retyped", (b: Bundle) => (props(defs(b).CommandExecutionRequestApprovalParams!).command = { type: "array", items: { type: "string" } })],
      ["a description reworded", (b: Bundle) => Object.assign(defs(b).CommandExecutionRequestApprovalParams!, { description: "x" })],
      ["new approval request", (b: Bundle) => (defs(b).ServerRequest!.oneOf as unknown[]).push({ type: "object", properties: { method: { enum: ["item/network/requestApproval"], type: "string" } } })],
    ] as const) {
      const b = SMALL();
      change(b);
      if (name === "a description reworded") expect(diffCodexSchema(SMALL(), b), name).toEqual(NONE);
      else expect(diffCodexSchema(SMALL(), b).sensitive.length, name).toBeGreaterThan(0);
    }
    const b = SMALL();
    (defs(b).ReviewDecision!.enum as string[]).push("abort");
    expect(diffCodexSchema(SMALL(), b).sensitive).toEqual(["ReviewDecision"]);
  });

  test("sandbox_changed: a sandbox type or a sandbox field of another message refuses", () => {
    const mode = SMALL();
    (v2(mode).SandboxMode!.enum as string[]).push("danger-full-access");
    expect(diffCodexSchema(SMALL(), mode)).toMatchObject({ sensitive: ["v2/SandboxMode"], added: [] });
    const field = SMALL();
    props(v2(field).ThreadStartParams!).sandbox = { type: ["string", "null"] };
    expect(diffCodexSchema(SMALL(), field).sensitive).toEqual(["v2/ThreadStartParams"]);
    // The vendored schema's own approval and sandbox types are found (the classifier is not empty).
    const names = sensitiveTypes(VENDORED);
    for (const n of ["CommandExecutionRequestApprovalParams", "FileChangeRequestApprovalParams", "ReviewDecision", "v2/SandboxMode", "v2/SandboxPolicy", "v2/AskForApproval"]) expect(names.has(n), n).toBe(true);
    expect(names.has("v2/Turn")).toBe(false);
  });

  test("a neutral request carrying an approval through allOf, oneOf, anyOf or a nested $ref refuses (review of f8ae69812)", () => {
    const request = (method: string, params: unknown) => ({ title: `${method}Request`, type: "object", required: ["id", "method", "params"], properties: { id: { type: "integer" }, method: { enum: [method], type: "string" }, params } });
    // The reviewer's example: `item/confirm` whose params are allOf an approval's.
    for (const [name, params] of [
      ["allOf", { allOf: [refTo("CommandExecutionRequestApprovalParams")] }],
      ["oneOf", { oneOf: [{ type: "null" }, refTo("CommandExecutionRequestApprovalParams")] }],
      ["anyOf nested", { anyOf: [{ type: "object", properties: { inner: { allOf: [{ oneOf: [refTo("v2/SandboxMode")] }] } } }] }],
      ["through a neutral definition", refTo("ConfirmParams")],
    ] as const) {
      const b = SMALL();
      defs(b).ConfirmParams = { type: "object", properties: { what: { allOf: [refTo("ReviewDecision")] } } };
      (defs(b).ServerRequest!.oneOf as unknown[]).push(request("item/confirm", params));
      const d = diffCodexSchema(SMALL(), b);
      expect(d.sensitive, name).toContain("ServerRequest");
      expect(d.added, name).not.toContain("ServerRequest[item/confirm]");
      expect(codexSchemaVerdict(SMALL(), b, "0.168.0", PIN), name).toMatchObject({ problem: { code: "PROVIDER_VERSION", details: { reason: "approvalOrSandbox" } } });
    }
    // A changed variant whose payload now reaches an approval type refuses too.
    const changed = SMALL();
    props((defs(changed).ServerRequest!.oneOf as Record<string, unknown>[])[1]!).params = { allOf: [refTo("DynamicToolCallParams"), refTo("CommandExecutionRequestApprovalParams")] };
    expect(diffCodexSchema(SMALL(), changed).sensitive).toEqual(["ServerRequest"]);
    // In the vendored schema: the approval requests reach an approval type; a plain turn does not.
    const reach = reachingTypes(VENDORED);
    for (const n of ["ServerRequest", "CommandExecutionRequestApprovalParams", "v2/ThreadStartParams"]) expect(reach.has(n), n).toBe(true);
    expect(reach.has("v2/Turn")).toBe(false);
  });

  test("a key named __proto__ in data or a map is compared like any other (review of 61e61238c)", () => {
    const constant = (v: unknown) => {
      const b = SMALL();
      props(defs(b).DynamicToolCallParams!).mode = { const: v };
      return b;
    };
    // As JSON.parse makes it: an own property named __proto__.
    const proto = (n: number) => JSON.parse(`{"__proto__": ${n}}`) as unknown;
    expect(diffCodexSchema(constant(proto(1)), constant(proto(2))).incompatible).toEqual(["DynamicToolCallParams.properties.mode.const.__proto__"]);
    expect(diffCodexSchema(constant(proto(1)), constant(proto(1)))).toEqual(NONE);
    const prop = (json: string) => {
      const b = SMALL();
      defs(b).DynamicToolCallParams!.properties = JSON.parse(json) as unknown;
      return b;
    };
    const one = `{"tool": {"type": "string"}, "__proto__": {"type": "string"}}`;
    expect(diffCodexSchema(prop(one), prop(`{"tool": {"type": "string"}}`)).incompatible).toEqual(["DynamicToolCallParams.properties.__proto__"]);
    expect(diffCodexSchema(prop(one), prop(`{"tool": {"type": "string"}, "__proto__": {"type": "integer"}}`)).incompatible).toEqual(["DynamicToolCallParams.properties.__proto__.type"]);
    expect(diffCodexSchema(prop(`{"tool": {"type": "string"}}`), prop(one)).incompatible).toEqual(["DynamicToolCallParams.properties.__proto__"]);
  });

  test("union members sharing a method are all compared: one hidden behind another is caught (review of ec8451e37)", () => {
    const twin = (params: unknown) => ({ title: "Item/tool/callRequest", type: "object", properties: { method: { enum: ["item/tool/call"], type: "string" }, params } });
    const withTwin = (params: unknown) => {
      const b = SMALL();
      (defs(b).ServerRequest!.oneOf as unknown[]).push(twin(params));
      return b;
    };
    expect(diffCodexSchema(SMALL(), withTwin(refTo("CommandExecutionRequestApprovalParams"))).sensitive).toEqual(["ServerRequest"]);
    expect(diffCodexSchema(withTwin(refTo("DynamicToolCallParams")), withTwin({ allOf: [refTo("ReviewDecision")] })).sensitive).toEqual(["ServerRequest"]);
    expect(diffCodexSchema(SMALL(), withTwin(refTo("DynamicToolCallParams")))).toEqual({ added: [], sensitive: [], incompatible: ["ServerRequest[item/tool/call]"] });
    expect(diffCodexSchema(withTwin(refTo("DynamicToolCallParams")), withTwin(refTo("DynamicToolCallParams")))).toEqual(NONE);
  });

  test("annotation names are protocol inside maps, and annotation values inside data (review of f8ae69812)", () => {
    const titled = SMALL();
    props(defs(titled).CommandExecutionRequestApprovalParams!).title = { type: ["string", "null"] };
    expect(diffCodexSchema(SMALL(), titled).sensitive).toEqual(["CommandExecutionRequestApprovalParams"]);
    const dependent = (need: string[]) => {
      const b = SMALL();
      defs(b).DynamicToolCallParams!.dependentRequired = { title: need };
      return b;
    };
    expect(diffCodexSchema(dependent(["a"]), dependent(["b"])).incompatible).toEqual(["DynamicToolCallParams.dependentRequired.title"]);
    const constant = (v: unknown) => {
      const b = SMALL();
      props(defs(b).DynamicToolCallParams!).mode = { const: v };
      return b;
    };
    expect(diffCodexSchema(constant({ title: "a" }), constant({ title: "b" })).incompatible).toEqual(["DynamicToolCallParams.properties.mode.const.title"]);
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
    (b.definitions.v2 as Record<string, unknown>).GoalStatus = { enum: ["open"], type: "string" };
    expect(verdict(b)).toEqual({ added: ["v2/GoalStatus"] });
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
  // Every read names its OS (review of 8f5231eb5): this host's, or a simulated Windows.
  const HOST = { platform: process.platform };
  const POSIX_HOST = process.platform !== "win32";
  const bundle = JSON.stringify(SMALL());

  test("a regular bundle in the folder it made is read; the folder is new, private and its own", () => {
    const m = made();
    // Windows has no POSIX mode (libuv mirrors the read-only attribute): private by its ACL there.
    if (POSIX_HOST) expect(statSync(m.dir).mode & 0o777).toBe(0o700);
    expect(made().dir).not.toBe(m.dir);
    writeFileSync(join(m.dir, SCHEMA_BUNDLE), bundle);
    expect(readBundle(m.dir, m, BUNDLE_CAP, HOST)).toEqual(SMALL());
    expect(BUNDLE_CAP).toBeGreaterThanOrEqual(8 * 1024 * 1024);
  });

  test("a symlinked bundle is refused, never followed", () => {
    const m = made();
    const outside = join(dir, "outside.json");
    writeFileSync(outside, bundle);
    symlinkSync(outside, join(m.dir, SCHEMA_BUNDLE));
    expect(readBundle(m.dir, m, BUNDLE_CAP, HOST)).toBeUndefined();
  });

  test("a folder swapped for a link, or for another folder, is refused", () => {
    const m = made();
    const other = join(dir, "other");
    mkdirSync(other);
    writeFileSync(join(other, SCHEMA_BUNDLE), bundle);
    rmSync(m.dir, { recursive: true });
    symlinkSync(other, m.dir);
    expect(readBundle(m.dir, m, BUNDLE_CAP, HOST)).toBeUndefined();
    rmSync(m.dir);
    renameSync(other, m.dir);
    expect(readBundle(m.dir, m, BUNDLE_CAP, HOST)).toBeUndefined();
  });

  test("a folder swapped between its check and the bundle's open is refused (review of ec8451e37)", () => {
    const m = made();
    writeFileSync(join(m.dir, SCHEMA_BUNDLE), bundle);
    const other = join(dir, "other");
    mkdirSync(other, { mode: 0o700 });
    writeFileSync(join(other, SCHEMA_BUNDLE), bundle);
    // The held folder moves away and another takes its name before the bundle is opened.
    const swap = { beforeOpen: () => (renameSync(m.dir, `${m.dir}.held`), renameSync(other, m.dir)) };
    expect(readBundle(m.dir, m, BUNDLE_CAP, { ...HOST, ...swap })).toBeUndefined();
    // Unraced, the same folder reads.
    const n = made();
    writeFileSync(join(n.dir, SCHEMA_BUNDLE), bundle);
    expect(readBundle(n.dir, n, BUNDLE_CAP, { ...HOST, beforeOpen: () => undefined })).toEqual(SMALL());
  });

  test("a bundle hard-linked in from elsewhere is refused on every OS (review of 8f5231eb5)", () => {
    const m = made();
    const outside = join(dir, "outside.json");
    writeFileSync(outside, bundle);
    linkSync(outside, join(m.dir, SCHEMA_BUNDLE));
    expect(statSync(join(m.dir, SCHEMA_BUNDLE)).nlink).toBe(2);
    expect(readBundle(m.dir, m, BUNDLE_CAP, HOST)).toBeUndefined();
    expect(readBundle(m.dir, m, BUNDLE_CAP, { platform: "win32" })).toBeUndefined();
    // Its other name gone, the same file reads.
    rmSync(outside);
    expect(readBundle(m.dir, m, BUNDLE_CAP, HOST)).toEqual(SMALL());
  });

  test.skipIf(!POSIX_HOST)("POSIX: a folder that is not private is refused", () => {
    const n = made();
    writeFileSync(join(n.dir, SCHEMA_BUNDLE), bundle);
    chmodSync(n.dir, 0o755);
    expect(readBundle(n.dir, n, BUNDLE_CAP, HOST)).toBeUndefined();
  });

  test("Windows (simulated): a valid bundle reads without the POSIX mode and owner checks; a swapped folder is still refused (review of 61e61238c)", () => {
    const win = { platform: "win32" as const };
    // libuv derives Windows mode bits from the read-only attribute: never 0700.
    const m = made();
    writeFileSync(join(m.dir, SCHEMA_BUNDLE), bundle);
    chmodSync(m.dir, 0o755);
    if (POSIX_HOST) expect(readBundle(m.dir, m, BUNDLE_CAP, HOST)).toBeUndefined();
    expect(readBundle(m.dir, m, BUNDLE_CAP, win)).toEqual(SMALL());
    // Still: the folder it made, a regular file, the cap, the path proven after the open.
    expect(readBundle(m.dir, { dev: m.dev, ino: m.ino + 1n }, BUNDLE_CAP, win)).toBeUndefined();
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
    expect(readBundle(m.dir, m, BUNDLE_CAP, HOST)).toBeUndefined();
  });

  test("an oversize bundle is refused, and so is the verdict (noSchema)", { timeout: 3000 }, () => {
    const m = made();
    const f = join(m.dir, SCHEMA_BUNDLE);
    writeFileSync(f, bundle);
    // Within a small cap it reads; one byte over, it is refused.
    expect(readBundle(m.dir, m, bundle.length, HOST)).toEqual(SMALL());
    expect(readBundle(m.dir, m, bundle.length - 1, HOST)).toBeUndefined();
    // The real cap, sparse.
    truncateSync(f, BUNDLE_CAP + 1);
    const got = readBundle(m.dir, m, BUNDLE_CAP, HOST);
    expect(got).toBeUndefined();
    expect(codexSchemaVerdict(SMALL(), got, "0.168.0", PIN)).toMatchObject({ problem: { details: { reason: "noSchema" } } });
  });
});
