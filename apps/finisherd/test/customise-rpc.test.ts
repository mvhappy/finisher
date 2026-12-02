// `customise.get`, `customise.names` and `customise.set` (8I Task 10; plugins-first-class §4.3,
// §4.6, §4.8). The handlers run over real layer files, a real `customise` chain in memory and the
// path worker's own read and write (`path-files.ts`, called in this thread); the installed packs'
// facts are given (their validation is fin-plugin-api's and Task 7's).

import { lstatSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { auditDetailsValid, type FinError, type Principal } from "@finisher/contracts";
import type { ProfileContribution, SettingContribution } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

// `settings-write.ts` reaches the native module through `config.ts`; nothing here calls into it.
vi.mock("@finisher/fin-node", () => ({}));

const { hostEnv } = await import("../src/agent/cli-kernel.ts");
const { readFileAsk, writeFileAsk } = await import("../src/agent/path-files.ts");
const { customise0001 } = await import("../src/control/migrations/customise/0001.ts");
const { customiseHandlers } = await import("../src/customise/handlers.ts");
const { LocalPacks } = await import("../src/customise/local-packs.ts");
const { layerFiles, serverCustomisePath } = await import("../src/customise/paths.ts");
const { PROJECT_CUSTOMISE_FILE, ProjectFiles } = await import("../src/customise/project-file.ts");
const { LayerSources } = await import("../src/customise/sources.ts");
const { CustomiseStore } = await import("../src/customise/store.ts");
const { LayerWriter } = await import("../src/customise/write.ts");
const { patchSection } = await import("../src/settings-write.ts");

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const Q = "01bbbbbbbbbbbbbbbbbbbbbbbb";

let sd: string;
let projects: string;
let db: DatabaseSync;
let trust: Map<string, { customiseHash?: string }>;
let rows: Array<{ kind: string; details: Record<string, unknown> }>;

beforeEach(() => {
  sd = mkdtempSync(join(tmpdir(), "fin-customise-rpc-"));
  projects = mkdtempSync(join(tmpdir(), "fin-customise-projects-"));
  for (const id of [P, Q]) mkdirSync(join(projects, id));
  db = new DatabaseSync(":memory:");
  customise0001.up(db);
  trust = new Map();
  rows = [];
});
afterEach(() => {
  db.close();
  rmSync(sd, { recursive: true, force: true });
  rmSync(projects, { recursive: true, force: true });
});

const writeJson = (path: string, value: unknown) => {
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, typeof value === "string" ? value : JSON.stringify(value));
};
const readJson = (path: string) => JSON.parse(readFileSync(path, "utf8")) as Record<string, unknown>;
const projectFile = (id: string) => join(projects, id, PROJECT_CUSTOMISE_FILE);

function setting(key: string, type: SettingContribution["type"], def: unknown, scope: SettingContribution["scope"], extra: Partial<SettingContribution> = {}): SettingContribution {
  return { key, type, default: def, title: `msg.${key}`, description: `msg.${key}.d`, scope, ...extra } as SettingContribution;
}
const profile = (name: string, values: Record<string, unknown> = {}): ProfileContribution => ({ name, title: `msg.${name}`, values }) as unknown as ProfileContribution;

const SETTINGS = [
  setting("opacity", "number", 0.5, ["server", "user"], { min: 0, max: 1, agentVisible: true }),
  setting("label", "string", "", ["server", "user", "project"], { maxLength: 8 }),
  setting("loud", "bool", false, ["user"]),
];

function harness(over: { packs?: boolean } = {}) {
  const store = new CustomiseStore({ db, tx: (f) => f() }, () => 1000);
  const local = new LocalPacks({ serverData: sd, validate: async () => ({ ok: false, errors: [] }), canonical: { style: (b) => b, template: (b) => b as never } });
  const dirOf = (id: string) => (id === P || id === Q ? join(projects, id) : undefined);
  const projectFiles = new ProjectFiles({ dirOf, trustOf: (id) => trust.get(id) });
  const sources = new LayerSources({
    files: layerFiles(sd, { settings: join(sd, "settings.json"), managed: join(sd, "managed-settings.json") }),
    store,
    packs: local,
    rows: () => (over.packs === false ? [] : [{ id: "@acme/brand", version: "1.0.0", dir: join(sd, "store", "brand"), kind: "content", enabled: true, state: "active", source: "registry" }]),
    factsOfRow: async () => ({ settings: SETTINGS, profiles: [profile("client", { "ui.theme": "@acme/brand:night" })], definitions: { captionStyle: ["bold", "thin"] }, titles: { captionStyle: { bold: "msg.bold" } } }),
    project: (id) => projectFiles.layer(id),
  });
  const env = hostEnv();
  const writer = new LayerWriter({
    serverData: sd,
    store,
    patchSection,
    dirOf,
    trust: { trustOf: (id) => trust.get(id), trustCustomise: (id, h) => void trust.set(id, { ...trust.get(id), customiseHash: h }) },
    files: { read: async (path, max) => readFileAsk({ path, regular: true, max }, env, 0), write: async (w) => writeFileAsk(w, env) },
  });
  const h = customiseHandlers({
    guard: (_tag, self) => self,
    sources,
    writer,
    principalOf: (o) => (o as { principal: Principal }).principal,
    audit: { append: (r) => void rows.push({ kind: r.kind, details: (r.details ?? {}) as Record<string, unknown> }) },
  });
  return { h, sources, projectFiles };
}

const person = { principal: { kind: "console", id: "c1", subject: "owner", scopes: [], projects: "*" } as unknown as Principal };
const agent = { principal: { kind: "agent", id: "01eeeeeeeeeeeeeeeeeeeeeeee", scopes: [], projects: [P] } as unknown as Principal };

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(Effect.flip(e));
type SetArgs = { layer: "server" | "user" | "local" | "project" | "folder"; key: string; value: unknown; projectId?: string };
const set = (h: ReturnType<typeof harness>["h"], a: SetArgs, who: object = person) => h["customise.set"](a, who);

describe("customise.get", () => {
  test("get_returns_provenance", async () => {
    writeJson(serverCustomisePath(sd), { values: { "defaults.captions.style": "@acme/brand:thin", "@acme/brand:opacity": 0.25 } });
    writeJson(join(sd, "settings.json"), { customise: { values: { "defaults.captions.style": "@acme/brand:bold" } } });
    const { h } = harness();
    const got = await run(h["customise.get"]({ keys: ["defaults.captions.style", "@acme/brand:opacity", "ui.theme"] }, person));
    const by = Object.fromEntries(got.values.map((v) => [v.key, v]));
    expect(by["defaults.captions.style"]).toEqual({
      key: "defaults.captions.style",
      valueJson: '"@acme/brand:bold"',
      layer: "user",
      // A kernel default of `null` (no default) is not a value it overrides.
      overrides: [{ layer: "server", valueJson: '"@acme/brand:thin"' }],
    });
    expect(by["@acme/brand:opacity"]).toEqual({ key: "@acme/brand:opacity", valueJson: "0.25", layer: "server", plugin: "@acme/brand", overrides: [{ layer: "plugin", valueJson: "0.5" }] });
    expect(by["ui.theme"]).toMatchObject({ valueJson: "null", layer: "kernel" });
    // A project's answer reads its layers too.
    await run(set(h, { layer: "local", projectId: P, key: "defaults.captions.style", value: "@acme/brand:thin" }));
    const p = await run(h["customise.get"]({ projectId: P, keys: ["defaults.captions.style"] }, person));
    expect(p.values[0]).toMatchObject({ layer: "local", valueJson: '"@acme/brand:thin"' });
    // What did not apply, for the person.
    writeJson(join(sd, "settings.json"), { customise: { values: { "no.such": 1 } } });
    expect((await run(h["customise.get"]({}, person))).ignored).toEqual([{ layer: "user", key: "no.such", reason: "unknownKey" }]);
  });

  test("get_agent_filtered", async () => {
    writeJson(join(sd, "settings.json"), { customise: { values: { "defaults.captions.style": "@acme/brand:bold", "ui.theme": "@acme/brand:night", "no.such": 1 } } });
    writeJson(join(sd, "managed-settings.json"), "{ not json");
    const { h } = harness();
    const got = await run(h["customise.get"]({ projectId: P }, agent));
    const keys = got.values.map((v) => v.key).sort();
    // Agent-visible kernel keys and plugin settings only: no theme, no profiles, no `loud`.
    expect(keys).toEqual(["@acme/brand:opacity", "defaults.captions.style", "defaults.export.template", "defaults.qa.profile"]);
    for (const v of got.values) expect(Object.keys(v).sort()).toEqual(["key", "layer", "valueJson"]);
    expect(got.values.find((v) => v.key === "defaults.captions.style")).toEqual({ key: "defaults.captions.style", valueJson: '"@acme/brand:bold"', layer: "user" });
    // No ignored entries and no layer problems for an agent (a person sees both).
    expect(got.ignored).toBeUndefined();
    expect(got.problems).toBeUndefined();
    expect((await run(h["customise.get"]({ projectId: P }, person))).problems?.map((x) => x.layer)).toEqual(["managed"]);
  });
});

describe("customise.names", () => {
  test("names_lists_definitions_and_short_names", async () => {
    writeJson(join(sd, "settings.json"), { customise: { names: { captionStyle: { big: "@acme/brand:bold" } } } });
    const { h } = harness();
    const got = await run(h["customise.names"]({ kind: "captionStyle" }, person));
    expect(got.definitions).toContainEqual({ id: "@acme/brand:bold", title: "msg.bold", layer: "plugin" });
    expect(got.shorts?.find((s) => s.name === "big")).toEqual({ name: "big", id: "@acme/brand:bold", nameStep: 1, layer: "user" });
    // A registry pack's bare name is reached only qualified: its candidates.
    expect(got.shorts?.find((s) => s.name === "thin")).toEqual({ name: "thin", candidates: ["@acme/brand:thin"] });
    const seen = await run(h["customise.names"]({ kind: "captionStyle", projectId: P }, agent));
    expect(seen.shorts).toBeUndefined();
    for (const d of seen.definitions) expect(d.layer).toBeUndefined();
    // A kind an agent cannot use in a command lists nothing.
    expect((await run(h["customise.names"]({ kind: "role", projectId: P }, agent))).definitions).toEqual([]);
  });
});

describe("customise.set", () => {
  test("set_unknown_key_refused", async () => {
    const { h } = harness();
    for (const key of ["no.such", "@acme/absent:opacity", "@acme/brand:missing", "names.nokind.x", "defaults.provider.teleport"]) {
      const e = await fail(set(h, { layer: "user", key, value: 1 }));
      expect([e.code, e.details], key).toEqual(["CUSTOMISE_KEY_UNKNOWN", { key }]);
    }
    expect(() => lstatSync(join(sd, "settings.json"))).toThrow();
  });

  test("set_locked_refused", async () => {
    writeJson(join(sd, "managed-settings.json"), { customise: { locks: { "defaults.captions.style": "@acme/brand:bold" } } });
    const { h } = harness();
    const e = await fail(set(h, { layer: "user", key: "defaults.captions.style", value: "@acme/brand:thin" }));
    expect([e.code, e.details]).toEqual(["CUSTOMISE_LOCKED", { key: "defaults.captions.style", by: "managed" }]);
    // Another key is not held.
    await run(set(h, { layer: "user", key: "ui.theme", value: "@acme/brand:night" }));
  });

  test("set_project_non_settable_refused", async () => {
    const { h } = harness();
    for (const [key, value] of [["ui.keymap", "@acme/brand:vim"], ["defaults.qa.profile", "@acme/brand:strict"], ["names.role.editor", "@acme/brand:ed"]] as const) {
      const e = await fail(set(h, { layer: "project", projectId: P, key, value }));
      expect([e.code, e.details], key).toEqual(["CUSTOMISE_NOT_PROJECT_SETTABLE", { key }]);
    }
    expect(() => lstatSync(projectFile(P))).toThrow();
    // The person's own layer for the project takes it (fc §4.3: a stricter QA profile is the person's, in `local`).
    await run(set(h, { layer: "local", projectId: P, key: "defaults.qa.profile", value: "@acme/brand:strict" }));
    // A layer for a project needs one.
    const e = await fail(set(h, { layer: "local", key: "ui.theme", value: null }));
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", { field: "projectId", reason: "required" }]);
  });

  test("set_folder_reserved", async () => {
    const { h } = harness();
    const e = await fail(set(h, { layer: "folder", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", { field: "layer", reason: "reserved" }]);
  });

  test("set_project_moves_trust_only_if_trusted", async () => {
    const { h, projectFiles, sources } = harness();
    writeJson(projectFile(P), { plugins: { recommend: ["@acme/looks"] }, values: { "ui.theme": "@acme/brand:night" } });
    writeJson(projectFile(Q), { values: { "ui.theme": "@acme/brand:night" } });
    const packs = (await sources.build(P)).snapshot.packs;
    trust.set(P, { customiseHash: projectFiles.state(P, packs).customiseHash! });
    const got = await run(set(h, { layer: "project", projectId: P, key: "defaults.captions.style", value: "@acme/brand:bold" }));
    // The file keeps what it had; the key is added.
    expect(readJson(projectFile(P))).toEqual({ plugins: { recommend: ["@acme/looks"] }, values: { "ui.theme": "@acme/brand:night", "defaults.captions.style": "@acme/brand:bold" } });
    const now = projectFiles.state(P, packs);
    expect(now.status).toBe("trusted");
    expect(got).toEqual({ layer: "project", key: "defaults.captions.style", projectId: P, customiseHash: now.customiseHash, trustMoved: true });
    // Untrusted: written, trust untouched.
    const q = await run(set(h, { layer: "project", projectId: Q, key: "ui.theme", value: null }));
    expect(q.trustMoved).toBe(false);
    expect(trust.get(Q)).toBeUndefined();
    expect(projectFiles.state(Q, packs).status).toBe("untrusted");
    // Trusted under another file (changed since): the trust stays on its hash.
    trust.set(Q, { customiseHash: `sha256:${"0".repeat(64)}` });
    expect((await run(set(h, { layer: "project", projectId: Q, key: "ui.theme", value: "@acme/brand:night" }))).trustMoved).toBe(false);
    expect(trust.get(Q)).toEqual({ customiseHash: `sha256:${"0".repeat(64)}` });
    // A file that does not parse is never overwritten.
    writeJson(projectFile(Q), "{ nope");
    const e = await fail(set(h, { layer: "project", projectId: Q, key: "ui.theme", value: null }));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "invalidCustomise"]);
    expect(readFileSync(projectFile(Q), "utf8")).toBe("{ nope");
  });

  test("set_plugin_key_type_checked", async () => {
    const { h } = harness();
    for (const [key, value, reason] of [
      ["@acme/brand:opacity", 2, "invalidValue"],
      ["@acme/brand:opacity", "0.5", "invalidValue"],
      ["@acme/brand:label", "far too long", "invalidValue"],
      ["@acme/brand:loud", 1, "invalidValue"],
      ["defaults.captions.style", "../up", "pathValue"],
      ["defaults.provider.matte", "bare", "invalidValue"],
    ] as const) {
      const e = await fail(set(h, { layer: "user", key, value }));
      expect([e.code, e.details], `${key} ${String(value)}`).toEqual(["INVALID_REQUEST", { field: "value", reason, key }]);
    }
    // A project-layer string that reads as a path is refused there, though it fits the type.
    const e = await fail(set(h, { layer: "project", projectId: P, key: "@acme/brand:label", value: "a/b" }));
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", { field: "value", reason: "pathValue", key: "@acme/brand:label" }]);
    await run(set(h, { layer: "user", key: "@acme/brand:opacity", value: 0.75 }));
    await run(set(h, { layer: "server", key: "defaults.provider.matte", value: "@acme/brand:matte" }));
    expect(readJson(join(sd, "settings.json"))).toEqual({ customise: { values: { "@acme/brand:opacity": 0.75 } } });
    expect(readJson(serverCustomisePath(sd))).toEqual({ values: { "defaults.provider.matte": "@acme/brand:matte" } });
    expect(statSync(serverCustomisePath(sd)).mode & 0o777).toBe(0o600);
    // `profiles.active` names profiles in reach; an alias, a ref of its kind.
    const p = await fail(set(h, { layer: "user", key: "profiles.active", value: ["@acme/brand:nope"] }));
    expect([p.code, p.details]).toEqual(["PROFILE_UNKNOWN", { id: "@acme/brand:nope" }]);
    await run(set(h, { layer: "user", key: "profiles.active", value: ["@acme/brand:client"] }));
    expect(readJson(join(sd, "settings.json")).customise).toEqual({ values: { "@acme/brand:opacity": 0.75 }, profiles: { active: ["@acme/brand:client"] } });
    const a = await fail(set(h, { layer: "user", key: "names.captionStyle.big", value: "big" }));
    expect([a.code, (a.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "invalidValue"]);
  });

  test("set_plugin_key_outside_scope_refused", async () => {
    const { h } = harness();
    for (const layer of ["project", "local"] as const) {
      const e = await fail(set(h, { layer, projectId: P, key: "@acme/brand:opacity", value: 0.1 }));
      expect([e.code, e.details], layer).toEqual(["CUSTOMISE_NOT_PROJECT_SETTABLE", { key: "@acme/brand:opacity" }]);
    }
    const e = await fail(set(h, { layer: "server", key: "@acme/brand:loud", value: true }));
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", { field: "layer", reason: "outsideScope", key: "@acme/brand:loud" }]);
    // `project` in its scope opens both project layers.
    await run(set(h, { layer: "local", projectId: P, key: "@acme/brand:label", value: "hi" }));
    await run(set(h, { layer: "project", projectId: P, key: "@acme/brand:label", value: "hi" }));
  });

  test("set_project_refuses_symlinked_file", async () => {
    const { h } = harness();
    const elsewhere = join(sd, "elsewhere.json");
    writeJson(elsewhere, { values: {} });
    symlinkSync(elsewhere, projectFile(P));
    const e = await fail(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "notRegular"]);
    expect(readJson(elsewhere)).toEqual({ values: {} });
    expect(lstatSync(projectFile(P)).isSymbolicLink()).toBe(true);
  });

  test("set_null_removes", async () => {
    const { h } = harness();
    await run(set(h, { layer: "server", key: "ui.theme", value: "@acme/brand:night" }));
    await run(set(h, { layer: "user", key: "ui.theme", value: "@acme/brand:night" }));
    await run(set(h, { layer: "local", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    await run(set(h, { layer: "user", key: "names.captionStyle.big", value: "@acme/brand:bold" }));
    expect(await run(set(h, { layer: "server", key: "ui.theme", value: null }))).toMatchObject({ removed: true });
    expect(await run(set(h, { layer: "user", key: "ui.theme", value: null }))).toMatchObject({ removed: true });
    expect(await run(set(h, { layer: "local", projectId: P, key: "ui.theme", value: null }))).toMatchObject({ removed: true });
    expect(db.prepare("SELECT COUNT(*) AS n FROM customise_local").get()).toEqual({ n: 0 });
    expect(await run(set(h, { layer: "user", key: "names.captionStyle.big", value: null }))).toMatchObject({ removed: true });
    expect(readJson(serverCustomisePath(sd))).toEqual({});
    expect(readJson(join(sd, "settings.json"))).toEqual({});
    const got = await run(h["customise.get"]({ projectId: P, keys: ["ui.theme"] }, person));
    expect(got.values[0]).toMatchObject({ layer: "kernel", valueJson: "null" });
    // Removing is allowed under a lock (it changes nothing that applies).
    writeJson(join(sd, "managed-settings.json"), { customise: { locks: { "ui.theme": "@acme/brand:night" } } });
    await run(set(h, { layer: "user", key: "ui.theme", value: null }));
  });

  test("set_by_agent_forbidden", async () => {
    const { h } = harness();
    const e = await fail(set(h, { layer: "local", projectId: P, key: "defaults.captions.style", value: "@acme/brand:bold" }, agent));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["SCOPE_DENIED", "humanOnly"]);
    const got = await run(h["customise.get"]({ projectId: P, keys: ["defaults.captions.style"] }, person));
    expect(got.values[0]?.layer).toBe("kernel");
    expect(rows).toEqual([]);
  });

  test("set_keeps_other_settings_keys", async () => {
    const before = { fonts: { autoFetch: true }, agents: { rules: [{ command: "render", effect: "allow" }] }, unknownKey: [1, 2], customise: { names: { captionStyle: { big: "@acme/brand:bold" } } } };
    writeJson(join(sd, "settings.json"), before);
    const { h } = harness();
    await run(set(h, { layer: "user", key: "defaults.captions.style", value: "@acme/brand:thin" }));
    expect(readJson(join(sd, "settings.json"))).toEqual({ ...before, customise: { names: { captionStyle: { big: "@acme/brand:bold" } }, values: { "defaults.captions.style": "@acme/brand:thin" } } });
    // A server file that does not parse is never overwritten.
    writeJson(serverCustomisePath(sd), "{ nope");
    const e = await fail(set(h, { layer: "server", key: "ui.theme", value: null }));
    expect(e.code).toBe("SETTINGS_INVALID");
    expect(readFileSync(serverCustomisePath(sd), "utf8")).toBe("{ nope");
  });

  test("set_audited_without_guarded_value", async () => {
    const { h } = harness();
    await run(set(h, { layer: "user", key: "ui.theme", value: "@acme/brand:night" }));
    await run(set(h, { layer: "user", key: "defaults.provider.matte", value: "@acme/brand:matte" }));
    await run(set(h, { layer: "user", key: "profiles.active", value: ["@acme/brand:client"] }));
    await run(set(h, { layer: "local", projectId: P, key: "@acme/brand:label", value: "secret" }));
    await run(set(h, { layer: "user", key: "@acme/brand:opacity", value: 0.5 }));
    await run(set(h, { layer: "user", key: "names.role.editor", value: "@acme/brand:ed" }));
    await run(set(h, { layer: "user", key: "ui.theme", value: null }));
    expect(rows.map((r) => r.details)).toEqual([
      { rpc: "customise.set", layer: "user", key: "ui.theme", value: "@acme/brand:night" },
      { rpc: "customise.set", layer: "user", key: "defaults.provider.matte" },
      { rpc: "customise.set", layer: "user", key: "profiles.active" },
      // A free string is never a row's value, guarded or not.
      { rpc: "customise.set", layer: "local", key: "@acme/brand:label", projectId: P },
      { rpc: "customise.set", layer: "user", key: "@acme/brand:opacity", value: 0.5 },
      { rpc: "customise.set", layer: "user", key: "names.role.editor" },
      { rpc: "customise.set", layer: "user", key: "ui.theme", removed: true },
    ]);
    for (const r of rows) {
      expect(r.kind).toBe("customise.set");
      expect(auditDetailsValid("customise.set", r.details), JSON.stringify(r.details)).toBe(true);
    }
  });
});
