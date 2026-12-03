// The customise RPCs' schemas and rules (8I Task 10; plugins-first-class §4.8).
import { Schema } from "effect";
import { describe, expect, it } from "vitest";
import { defaultScopes } from "./auth.ts";
import { CUSTOMISE_GET_KEYS_MAX, CustomiseGetPayload, CustomiseNamesPayload, CustomiseSetPayload, CustomiseSetSuccess } from "./customise.ts";
import { FinRpcs } from "./rpc.ts";
import { needsConfirmation, requiredScopes, ruleOf, WRITE_RPCS } from "./scope-checks.ts";
import { HUMAN_ONLY } from "./scopes.ts";

const ok = (s: Schema.Top, v: unknown) => Schema.decodeUnknownExit(s as Schema.Codec<unknown>)(v)._tag === "Success";

describe("customise rules", () => {
  it("reads are project.read; the server-wide answer needs server.read too", () => {
    for (const tag of ["customise.get", "customise.names"] as const) {
      expect(requiredScopes(tag, { projectId: "p", kind: "captionStyle" }), tag).toEqual(["project.read"]);
      expect(requiredScopes(tag, { kind: "captionStyle" }), tag).toEqual(["project.read", "server.read"]);
      expect(needsConfirmation(tag, { kind: "captionStyle" }), tag).toBe(false);
      // Reach only: a closed project is read from what is indexed, never reopened (no `project.write`).
      expect(ruleOf(tag).resolve, tag).toEqual(["projectReach"]);
      expect(requiredScopes(tag, { projectId: "p", kind: "captionStyle" }), tag).not.toContain("project.write");
    }
  });

  it("set is human-only, confirmed, and writes nothing through the store's guard", () => {
    expect(requiredScopes("customise.set", { layer: "user", key: "ui.theme", value: null })).toEqual(["settings.admin"]);
    expect(HUMAN_ONLY.has("settings.admin")).toBe(true);
    expect(needsConfirmation("customise.set", { layer: "user", key: "ui.theme", value: null })).toBe(true);
    for (const kind of ["agent", "mcp", "local"] as const) expect(defaultScopes(kind), kind).not.toContain("settings.admin");
    for (const tag of ["customise.get", "customise.names", "customise.set"] as const) expect(WRITE_RPCS.has(tag), tag).toBe(false);
    const rpc = FinRpcs.requests.get("customise.set") as unknown as { payloadSchema: { fields?: Record<string, unknown> } };
    expect(Object.keys(rpc.payloadSchema.fields ?? {})).toContain("challenge");
  });
});

describe("customise payloads", () => {
  it("get bounds its keys", () => {
    expect(ok(CustomiseGetPayload, {})).toBe(true);
    expect(ok(CustomiseGetPayload, { projectId: "p", keys: ["ui.theme"] })).toBe(true);
    expect(ok(CustomiseGetPayload, { keys: Array.from({ length: CUSTOMISE_GET_KEYS_MAX + 1 }, (_, i) => `k.k${i}`) })).toBe(false);
    expect(ok(CustomiseGetPayload, { keys: [""] })).toBe(false);
  });

  it("names takes an alias kind", () => {
    expect(ok(CustomiseNamesPayload, { kind: "captionStyle" })).toBe(true);
    expect(ok(CustomiseNamesPayload, { kind: "role", projectId: "p" })).toBe(true);
    expect(ok(CustomiseNamesPayload, { kind: "nope" })).toBe(false);
  });

  it("set takes the writable layers and folder (answered reserved), never managed", () => {
    for (const layer of ["server", "user", "local", "project", "folder"]) expect(ok(CustomiseSetPayload, { layer, key: "ui.theme", value: "@a/b:c" }), layer).toBe(true);
    for (const layer of ["managed", "kernel", "plugin", "bundled"]) expect(ok(CustomiseSetPayload, { layer, key: "ui.theme", value: null }), layer).toBe(false);
    expect(ok(CustomiseSetPayload, { layer: "user", key: "ui.theme", value: null })).toBe(true);
    expect(ok(CustomiseSetSuccess, { layer: "project", key: "ui.theme", projectId: "p", customiseHash: "sha256:00", trustMoved: true })).toBe(true);
  });
});
