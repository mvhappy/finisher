// The customise RPCs' schemas and rules (8I Task 10; plugins-first-class §4.8).
import { Schema } from "effect";
import { describe, expect, it } from "vitest";
import { defaultScopes } from "./auth.ts";
import { CUSTOMISE_GET_KEYS_MAX, CustomiseGetPayload, CustomiseNamesPayload, CustomiseSetPayload, CustomiseSetSuccess, inlineValueBytes } from "./customise.ts";
import { FinRpcs } from "./rpc.ts";
import { mayCall, needsConfirmation, requiredScopes, ruleOf, WRITE_RPCS } from "./scope-checks.ts";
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

// Personal keys (sub-project 9 Task 46, plan decision P6).
describe("customise.set: the personal payload", () => {
  const personal = (p: Record<string, unknown>) => ruleOf("customise.set").personal?.(p as never) === true;

  it("is a key the kernel table marks personal, at the user layer, and nothing else", () => {
    expect(personal({ layer: "user", key: "ui.arrangements", value: {} })).toBe(true);
    expect(personal({ layer: "user", key: "ui.locale", value: null })).toBe(true);
    for (const layer of ["server", "local", "project", "folder"]) expect(personal({ layer, projectId: "p", key: "ui.locale", value: "de" }), layer).toBe(false);
    for (const key of ["ui.theme", "ui.keymap", "profiles.active", "defaults.provider.matte", "ui.locale.x", "ui.localeX", "@acme/brand:ui.locale", "names.theme.locale", "__proto__", "toString"]) {
      expect(personal({ layer: "user", key, value: null }), key).toBe(false);
    }
  });

  it("names the same scopes as every other set: the rule waives them, the payload asks for no fewer", () => {
    expect(requiredScopes("customise.set", { layer: "user", key: "ui.locale", value: "de" })).toEqual(["settings.admin"]);
  });

  it("mayCall says a person's device may send it without settings.admin, and no one else", () => {
    const scopes = ["project.read", "server.read"] as const;
    const device = { kind: "device", human: true, subject: "owner", scopes } as const;
    const payload = { layer: "user", key: "ui.locale", value: "de" };
    expect(mayCall(device, "customise.set", payload)).toBe(true);
    expect(mayCall(device, "customise.set", { ...payload, key: "ui.theme" })).toBe(false);
    expect(mayCall(device, "customise.set", { ...payload, layer: "server" })).toBe(false);
    expect(mayCall({ kind: "device", human: true, scopes }, "customise.set", payload)).toBe(false);
    expect(mayCall({ kind: "console", human: true, subject: "owner", scopes }, "customise.set", payload)).toBe(false);
    for (const kind of ["agent", "mcp", "plugin", "local"] as const) expect(mayCall({ kind, human: false, scopes: defaultScopes("console") }, "customise.set", payload), kind).toBe(false);
  });

  it("mayCall waives nothing for a device's principal that carries a subject and is not a person's", () => {
    // The one predicate (`isPersonsOwnDevice`) asks `human` as well as the subject.
    const notHuman = { kind: "device", human: false, subject: "owner", scopes: defaultScopes("console").filter((x) => x !== "settings.admin") } as const;
    expect(mayCall(notHuman, "customise.set", { layer: "user", key: "ui.locale", value: "de" })).toBe(false);
  });
});

// The one measure of an inline value's size: the server's check and a client's pre-check both call it.
describe("inlineValueBytes", () => {
  it("counts the value as JSON indented by two spaces, not as compact JSON", () => {
    const value = { list: [1, 2] };
    expect(JSON.stringify(value)).toHaveLength(14);
    // {⏎  "list": [⏎    1,⏎    2⏎  ]⏎}
    expect(inlineValueBytes(value)).toBe(32);
  });

  it("counts UTF-8 bytes, not characters", () => {
    // Three characters of one, two and four bytes, between the quotes.
    expect(inlineValueBytes("a\u00e9\u{1F600}")).toBe(2 + 1 + 2 + 4);
  });

  it("puts a value that is not JSON over every cap", () => {
    const loop: Record<string, unknown> = {};
    loop.self = loop;
    expect(inlineValueBytes(loop)).toBe(Number.MAX_SAFE_INTEGER);
    expect(inlineValueBytes({ n: 1n })).toBe(Number.MAX_SAFE_INTEGER);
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
