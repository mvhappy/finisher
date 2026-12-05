// `customise.get`, `customise.names` and `customise.set` (8I Task 10; plugins-first-class §4.3,
// §4.6, §4.8). The handlers run over real layer files, a real `customise` chain in memory and the
// path worker's own read and write (`path-files.ts`, called in this thread); the installed packs'
// facts are given (their validation is fin-plugin-api's and Task 7's).

import { createHash } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { auditDetailsValid, type FinError, inlineValueBytes, type Principal, ruleOf, SCOPES } from "@finisher/contracts";
import type { ProfileContribution, SettingContribution } from "@finisher/core-types";
import { Effect, Fiber } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { PolicyRule } from "../src/chain/policy.ts";
import type { Audit, AuditInput } from "../src/control/audit.ts";
import type { ControlStore } from "../src/control/db.ts";

// `settings-write.ts` reaches the native module through `config.ts`; nothing here calls into it.
// `kindNames` is read when `diagnostics.ts` loads (the prompt reader and `remember` reach it).
vi.mock("@finisher/fin-node", () => ({ kindNames: () => [] }));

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
const { DeviceStore } = await import("../src/auth/devices.ts");
const { authorize } = await import("../src/chain/authorize.ts");
const { chainOf } = await import("../src/chain/chain.ts");
const { resolve } = await import("../src/chain/resolve.ts");
const { openControlStore } = await import("../src/control/db.ts");
const { rpcHandlers } = await import("../src/customise/rpc.ts");
const { finError } = await import("../src/errors.ts");
const { chainHarness } = await import("./support/chain-harness.ts");

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const Q = "01bbbbbbbbbbbbbbbbbbbbbbbb";

let sd: string;
let projects: string;
let db: DatabaseSync;
let trust: Map<string, { customiseHash?: string }>;
let rows: Array<{ kind: string; outcome?: string; details: Record<string, unknown> }>;

beforeEach(() => {
  sd = mkdtempSync(join(tmpdir(), "fin-customise-rpc-"));
  projects = mkdtempSync(join(tmpdir(), "fin-customise-projects-"));
  // Each project's folder names it (`finisher.project.json`), as a project's folder does.
  for (const id of [P, Q]) writeJson(join(projects, id, "finisher.project.json"), { id, name: id });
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

/** A pack installed but switched off: its settings are still its own to edit or remove. */
const OFF_ROW = { id: "@acme/off", version: "1.0.0", dir: join("store", "off"), kind: "content", enabled: false, state: "active", source: "registry" } as const;

function harness(over: { packs?: boolean; beforeWrite?: () => void; gate?: () => Promise<void>; index?: (id: string) => string | undefined; late?: "landed" | "lost" | "other" | "first"; around?: <T>(p: string, f: () => T) => T; prompts?: (projectId?: string, dir?: string) => { settings: string[]; project: string[]; bundle: string[] } } = {}) {
  const store = new CustomiseStore({ db, tx: (f) => f() }, () => 1000);
  const local = new LocalPacks({ serverData: sd, validate: async () => ({ ok: false, errors: [] }), canonical: { style: (b) => b, template: (b) => b as never } });
  // The project index (`over.index` changes it under a call).
  const dirOf = (id: string) => (over.index !== undefined ? over.index(id) : id === P || id === Q ? join(projects, id) : undefined);
  const projectFiles = new ProjectFiles({ dirOf, trustOf: (id) => trust.get(id) });
  const sources = new LayerSources({
    files: layerFiles(sd, { settings: join(sd, "settings.json"), managed: join(sd, "managed-settings.json") }),
    store,
    packs: local,
    rows: () => (over.packs === false ? [] : [{ id: "@acme/brand", version: "1.0.0", dir: join(sd, "store", "brand"), kind: "content", enabled: true, state: "active", source: "registry" }, { ...OFF_ROW, dir: join(sd, OFF_ROW.dir) }]),
    factsOfRow: async (r) => ({ settings: r.id === OFF_ROW.id ? [setting("level", "int", 1, ["user"], { min: 0, max: 9 })] : SETTINGS, profiles: [profile("client", { "ui.theme": "@acme/brand:night" })], definitions: { captionStyle: ["bold", "thin"] }, titles: { captionStyle: { bold: "msg.bold" } } }),
    project: (id, dir) => projectFiles.layer(id, dir),
    ...(over.prompts === undefined ? {} : { prompts: over.prompts }),
  });
  const env = over.around === undefined ? hostEnv() : { ...hostEnv(), around: over.around };
  let lateDone = false;
  const writer = new LayerWriter({
    serverData: sd,
    store,
    patchSection,
    trust: {
      trustOf: (id) => trust.get(id),
      // A compare-and-set, as `RuleStore.moveCustomiseTrust` is.
      moveCustomiseTrust: (id, from, to) => {
        if (trust.get(id)?.customiseHash !== from) return false;
        trust.set(id, { ...trust.get(id), customiseHash: to });
        return true;
      },
    },
    files: {
      read: async (path, max) => readFileAsk({ path, regular: true, max }, env, 0),
      write: async (w) => {
        over.beforeWrite?.();
        await over.gate?.();
        // A reply past the worker's deadline (`LATE`): after the write landed, or with nothing written.
        if (over.late === "lost") return "late";
        // Only the first write answers late (nothing written); the ones after it run as usual.
        if (over.late === "first" && !lateDone) {
          lateDone = true;
          return "late";
        }
        // Someone else writes the very same bytes; this job never ran.
        if (over.late === "other") {
          writeFileSync(w.path, w.bytes ?? new Uint8Array());
          return "late";
        }
        const wrote = writeFileAsk(w, env);
        return over.late === "landed" ? "late" : wrote;
      },
    },
  });
  const h = customiseHandlers({
    guard: (_tag, self) => self,
    sources,
    writer,
    principalOf: (o) => (o as { principal: Principal }).principal,
    // The chain's question (`principal.ts` `personPresent`): a person's key from a person's process.
    presentOf: (o) => (o as { present?: boolean }).present === true,
    // The folder the chain captured at resolution (`RuleFacts.projectDirs`); these direct calls stand
    // for a chain that captured the index's folder (the chained tests use the real one).
    authorizedDir: (o, id) => (o as { facts?: { projectDirs?: Record<string, string> } }).facts?.projectDirs?.[id] ?? dirOf(id),
    audit: { append: (r) => void rows.push({ kind: r.kind, outcome: r.outcome, details: (r.details ?? {}) as Record<string, unknown> }) },
  });
  return { h, sources, projectFiles, writer };
}

const person = { principal: { kind: "console", id: "c1", subject: "owner", human: true, scopes: [], projects: "*" } as unknown as Principal, present: true };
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
    if (process.platform !== "win32") expect(statSync(serverCustomisePath(sd)).mode & 0o777).toBe(0o600);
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

// The T10 review's findings (Codex, 2026-12-02), one test each.
describe("customise RPCs: review fixes", () => {
  test("a_subject_without_a_person_present_gets_the_agent_view", async () => {
    writeJson(join(sd, "settings.json"), { customise: { values: { "ui.theme": "@acme/brand:night" } } });
    const { h } = harness();
    // `fin` on `local.key` carries the owner's subject but is no person; a person's key from an agent's process is not present.
    const local = { principal: { kind: "local", id: "local", subject: "owner", human: false, scopes: [], projects: "*" } as unknown as Principal, present: false };
    const fromAgent = { principal: { ...person.principal }, present: false };
    for (const who of [local, fromAgent]) {
      const got = await run(h["customise.get"]({ projectId: P }, who));
      expect(got.values.map((v) => v.key)).not.toContain("ui.theme");
      for (const v of got.values) expect(Object.keys(v).sort()).toEqual(["key", "layer", "valueJson"]);
      expect((await run(h["customise.names"]({ kind: "role", projectId: P }, who))).definitions).toEqual([]);
      const e = await fail(set(h, { layer: "user", key: "ui.theme", value: null }, who));
      expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["SCOPE_DENIED", "humanOnly"]);
    }
  });

  test("interleaved_project_sets_both_land", async () => {
    const { h } = harness();
    writeJson(projectFile(P), { values: {} });
    await Promise.all([
      run(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" })),
      run(set(h, { layer: "project", projectId: P, key: "defaults.captions.style", value: "@acme/brand:bold" })),
      run(set(h, { layer: "local", projectId: P, key: "ui.theme", value: "@acme/brand:night" })),
      run(set(h, { layer: "local", projectId: P, key: "ui.layout", value: "@acme/brand:wide" })),
    ]);
    expect(readJson(projectFile(P))).toEqual({ values: { "ui.theme": "@acme/brand:night", "defaults.captions.style": "@acme/brand:bold" } });
  });

  test("trust_moves_only_from_the_hash_it_had", async () => {
    let newer: string | undefined;
    const { h, sources, projectFiles } = harness({ beforeWrite: () => newer !== undefined && trust.set(P, { customiseHash: newer }) });
    writeJson(projectFile(P), { values: {} });
    trust.set(P, { customiseHash: projectFiles.state(P, (await sources.build(P)).snapshot.packs).customiseHash! });
    // A person's trust decision lands while the write is in flight: the write never overwrites it.
    newer = `sha256:${"9".repeat(64)}`;
    const got = await run(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    expect(got.trustMoved).toBe(false);
    expect(trust.get(P)).toEqual({ customiseHash: newer });
  });

  test("rule_store_moves_customise_trust_by_compare_and_set", async () => {
    const { AGENT_MIGRATIONS } = await import("../src/control/migrations/agent/index.ts");
    const { RuleStore } = await import("../src/agent/rule-store.ts");
    const adb = new DatabaseSync(":memory:");
    for (const m of AGENT_MIGRATIONS) m.up(adb);
    const rs = new RuleStore(adb);
    const [a, b, c] = ["1", "2", "3"].map((x) => `sha256:${x.repeat(64)}`) as [string, string, string];
    rs.trust(P, "none", "person:me", 1);
    rs.trustCustomise(P, a);
    expect(rs.moveCustomiseTrust(P, b, c)).toBe(false);
    expect(rs.trustOf(P)?.customiseHash).toBe(a);
    expect(rs.moveCustomiseTrust(P, a, b)).toBe(true);
    expect(rs.trustOf(P)?.customiseHash).toBe(b);
    expect(rs.moveCustomiseTrust(Q, a, b)).toBe(false);
    adb.close();
  });

  test("write_compares_without_following_a_link", async () => {
    const path = join(projects, P, "f.json");
    const decoy = join(sd, "decoy.json");
    writeFileSync(path, "{}");
    writeFileSync(decoy, "{}");
    let calls = 0;
    const base = hostEnv();
    // After the first call on the path (its `lstat`), a link to a file of the same bytes takes its place.
    const env = {
      ...base,
      around: <T>(_p: string, f: () => T): T => {
        const r = f();
        if (++calls === 1) {
          rmSync(path);
          symlinkSync(decoy, path);
        }
        return r;
      },
    };
    const before = `sha256:${createHash("sha256").update("{}").digest("hex")}`;
    expect(writeFileAsk({ path, bytes: Buffer.from('{"a":1}'), mode: 0o644, before }, env)).toEqual({ error: "not a regular file" });
    expect(readFileSync(decoy, "utf8")).toBe("{}");
    // Exercise the Windows fallback (`O_NOFOLLOW === 0`) on every platform.
    rmSync(path);
    writeFileSync(path, "{}");
    calls = 0;
    expect(writeFileAsk({ path, bytes: Buffer.from('{"a":1}'), mode: 0o644, before }, env, 0)).toEqual({ error: "not a regular file" });
    expect(readFileSync(decoy, "utf8")).toBe("{}");
  });

  test("a_write_past_the_readers_cap_is_refused_before_anything_changes", async () => {
    const { h } = harness();
    // A project file just under the reader's 256 KiB cap: a valid set would push it past.
    const pad = "x".repeat(256 * 1024 - 60);
    writeJson(projectFile(P), { pad, values: {} });
    const before = readFileSync(projectFile(P), "utf8");
    const e = await fail(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "fileFull"]);
    expect(readFileSync(projectFile(P), "utf8")).toBe(before);
    writeJson(serverCustomisePath(sd), { pad, values: {} });
    expect((await fail(set(h, { layer: "server", key: "ui.theme", value: "@acme/brand:night" }))).details).toMatchObject({ reason: "fileFull" });
    writeJson(join(sd, "settings.json"), { pad });
    expect((await fail(set(h, { layer: "user", key: "ui.theme", value: "@acme/brand:night" }))).details).toMatchObject({ reason: "fileFull" });
    expect(readJson(join(sd, "settings.json"))).toEqual({ pad });
  });

  test("a_value_get_could_not_return_is_refused", async () => {
    const { h } = harness();
    const model = "m".repeat(70_000);
    const e = await fail(set(h, { layer: "user", key: "defaults.provider.generate:image", value: { provider: "@acme/brand:gen", model } }));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "tooLarge"]);
    // One written by hand is ignored at its layer and listed for the person; the next layer answers, never a broken answer.
    writeJson(join(sd, "settings.json"), { customise: { values: { "defaults.provider.generate:image": { provider: "@acme/brand:gen", model } } } });
    const got = await run(h["customise.get"]({ keys: ["defaults.provider.generate:image"] }, person));
    expect(got.values).toEqual([{ key: "defaults.provider.generate:image", valueJson: "null", layer: "kernel", overrides: [] }]);
    expect(got.ignored).toContainEqual({ layer: "user", key: "defaults.provider.generate:image", reason: "tooLarge" });
  });

  test("read_only_project_rpcs_never_reopen", async () => {
    const { ruleOf } = await import("@finisher/contracts");
    const { resolve } = await import("../src/chain/resolve.ts");
    const deps = { isOpen: () => false, dirOf: () => undefined, indexedDirOf: () => join(projects, P), resolveBranch: () => Effect.succeed("b"), branches: () => Effect.succeed([]) };
    for (const tag of ["customise.get", "customise.names"] as const) {
      const r = await Effect.runPromise(resolve(ruleOf(tag), { projectId: P, kind: "captionStyle" }, deps));
      expect(r.facts.reopens, tag).toBeUndefined();
      expect(r.projects, tag).toEqual([P]);
    }
  });

  test("a_disabled_plugins_settings_can_be_set_and_removed", async () => {
    const { h } = harness();
    await run(set(h, { layer: "user", key: "@acme/off:level", value: 3 }));
    expect(await run(set(h, { layer: "user", key: "@acme/off:level", value: null }))).toMatchObject({ removed: true });
    expect((await fail(set(h, { layer: "user", key: "@acme/off:level", value: 10 }))).details).toMatchObject({ reason: "invalidValue" });
    // Only a plugin that is not installed is unknown.
    expect((await fail(set(h, { layer: "user", key: "@acme/gone:level", value: null }))).code).toBe("CUSTOMISE_KEY_UNKNOWN");
  });

  test("an_alias_write_keeps_its_audit_details", async () => {
    const { h } = harness();
    await run(set(h, { layer: "user", key: "names.formatTemplate.9x16", value: "@acme/brand:tall" }));
    expect(rows.at(-1)?.details).toEqual({ rpc: "customise.set", layer: "user", key: "names.formatTemplate.9x16", value: "@acme/brand:tall" });
    expect(auditDetailsValid("customise.set", rows.at(-1)?.details)).toBe(true);
  });

  test("an_edit_changes_only_its_field", async () => {
    const { h } = harness();
    writeJson(join(sd, "settings.json"), { customise: { profiles: { active: ["@acme/brand:client"], note: "kept" }, futureKey: null, values: { "ui.theme": "@acme/brand:night" } } });
    await run(set(h, { layer: "user", key: "profiles.active", value: null }));
    expect(readJson(join(sd, "settings.json"))).toEqual({ customise: { profiles: { note: "kept" }, futureKey: null, values: { "ui.theme": "@acme/brand:night" } } });
    await run(set(h, { layer: "user", key: "ui.theme", value: null }));
    expect(readJson(join(sd, "settings.json"))).toEqual({ customise: { profiles: { note: "kept" }, futureKey: null } });
  });

  test("profiles_active_is_a_user_or_local_choice", async () => {
    const { h, sources } = harness();
    const e = await fail(set(h, { layer: "server", key: "profiles.active", value: ["@acme/brand:client"] }));
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", { field: "layer", reason: "outsideScope", key: "profiles.active" }]);
    // A server file's list switches nothing on, and the resolver says why.
    writeJson(serverCustomisePath(sd), { profiles: { active: ["@acme/brand:client"] } });
    expect((await sources.build()).snapshot.activeProfiles).toEqual([]);
    const got = await run(h["customise.get"]({ keys: ["profiles.active"] }, person));
    expect(got.values[0]).toMatchObject({ layer: "kernel" });
    expect(got.ignored).toContainEqual({ layer: "server", key: "profiles.active", reason: "notInScope" });
  });
});

// The T10 re-review's findings (Codex, 2026-12-02), one test each.
describe("customise RPCs: re-review fixes", () => {
  test("a_device_reads_a_closed_project_only_inside_its_allowed_roots", async () => {
    const { ruleOf } = await import("@finisher/contracts");
    const { resolve } = await import("../src/chain/resolve.ts");
    const { authorize } = await import("../src/chain/authorize.ts");
    const inside = join(projects, P);
    const outside = mkdtempSync(join(tmpdir(), "fin-customise-outside-"));
    const device = { kind: "device", id: "d1", subject: "owner", human: true, scopes: ["project.read", "server.read"], projects: "*", branches: "*" } as unknown as Principal;
    const deps = (dir: string) => ({ isOpen: () => false, dirOf: () => undefined, indexedDirOf: () => dir, resolveBranch: () => Effect.succeed("b"), branches: () => Effect.succeed([]), allowedRoots: () => Effect.succeed([projects]) });
    try {
      for (const tag of ["customise.get", "customise.names"] as const) {
        const payload = { projectId: P, kind: "captionStyle" };
        const ok = await Effect.runPromise(Effect.flatMap(resolve(ruleOf(tag), payload, deps(inside)), (r) => authorize(tag, device, payload, r, deps(inside))).pipe(Effect.as("ok"), Effect.catch((e: FinError) => Effect.succeed(e.code))));
        expect(ok, tag).toBe("ok");
        const out = await Effect.runPromise(Effect.flatMap(resolve(ruleOf(tag), payload, deps(outside)), (r) => authorize(tag, device, payload, r, deps(outside))).pipe(Effect.as("ok"), Effect.catch((e: FinError) => Effect.succeed(e.code))));
        expect(out, tag).toBe("PATH_NOT_ALLOWED");
      }
    } finally {
      rmSync(outside, { recursive: true, force: true });
    }
  });

  test("a_stale_index_entry_never_sends_a_write_into_another_project", async () => {
    const { h } = harness();
    // P moved away; Q now sits in P's recorded folder.
    rmSync(join(projects, P), { recursive: true });
    mkdirSync(join(projects, P));
    writeJson(join(projects, P, "finisher.project.json"), { id: Q, name: "B" });
    writeJson(projectFile(P), { values: { "ui.theme": "@acme/brand:night" } });
    const before = readFileSync(projectFile(P), "utf8");
    trust.set(P, { customiseHash: `sha256:${"1".repeat(64)}` });
    trust.set(Q, { customiseHash: `sha256:${"2".repeat(64)}` });
    const e = await fail(set(h, { layer: "project", projectId: P, key: "ui.theme", value: null }));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "anotherProject"]);
    expect(readFileSync(projectFile(P), "utf8")).toBe(before);
    expect([trust.get(P), trust.get(Q)]).toEqual([{ customiseHash: `sha256:${"1".repeat(64)}` }, { customiseHash: `sha256:${"2".repeat(64)}` }]);
    expect(rows).toEqual([]);
  });

  test("a_hand_edit_after_the_comparison_is_never_lost", async () => {
    const path = join(projects, P, "f.json");
    writeFileSync(path, "{}");
    const before = `sha256:${createHash("sha256").update("{}").digest("hex")}`;
    let calls = 0;
    // The calls on the path: its lstat, the comparison, the staging; then a person saves the file.
    const env = {
      ...hostEnv(),
      around: <T>(p: string, f: () => T): T => {
        const r = f();
        if (p === path && ++calls === 3) writeFileSync(path, '{"hand":1}');
        return r;
      },
    };
    expect(writeFileAsk({ path, bytes: Buffer.from('{"a":1}'), mode: 0o644, before }, env)).toEqual({ changed: true });
    expect(readFileSync(path, "utf8")).toBe('{"hand":1}');
    // A removal is checked the same way.
    calls = 0;
    const now = `sha256:${createHash("sha256").update('{"hand":1}').digest("hex")}`;
    const envRm = { ...env, around: <T>(p: string, f: () => T): T => { const r = f(); if (p === path && ++calls === 2) writeFileSync(path, '{"hand":2}'); return r; } };
    expect(writeFileAsk({ path, bytes: null, mode: 0o644, before: now }, envRm)).toEqual({ changed: true });
    expect(readFileSync(path, "utf8")).toBe('{"hand":2}');
    expect(readdirSync(join(projects, P)).filter((n) => n.endsWith(".tmp"))).toEqual([]);
  });

  test("a_write_queued_when_its_caller_leaves_never_starts", async () => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let gated = true;
    // A latch the write opens: it reached its write (it started), and waits there.
    let entered = false;
    const { h, writer } = harness({ gate: () => (gated ? ((gated = false), (entered = true), gate) : Promise.resolve()) });
    writeJson(projectFile(P), { values: {} });
    const first = Effect.runPromise(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    await expect.poll(() => entered).toBe(true);
    const second = Effect.runFork(set(h, { layer: "project", projectId: P, key: "ui.layout", value: "@acme/brand:wide" }));
    await expect.poll(() => writer.queued("project", P)).toBe(2);
    await Effect.runPromise(Fiber.interrupt(second));
    release();
    await first;
    await Effect.runPromise(set(h, { layer: "project", projectId: P, key: "defaults.captions.style", value: "@acme/brand:bold" }));
    expect(readJson(projectFile(P))).toEqual({ values: { "ui.theme": "@acme/brand:night", "defaults.captions.style": "@acme/brand:bold" } });
    expect(rows.map((r) => r.details.key)).toEqual(["ui.theme", "defaults.captions.style"]);
  });

  test("a_started_write_completes_and_is_audited_when_its_caller_leaves", async () => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let gated = true;
    // A latch the write opens: it reached its write (it started), and waits there.
    let entered = false;
    const { h, writer } = harness({ gate: () => (gated ? ((gated = false), (entered = true), gate) : Promise.resolve()) });
    writeJson(projectFile(P), { values: {} });
    const started = Effect.runFork(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    await expect.poll(() => entered).toBe(true);
    expect(writer.queued("project", P)).toBe(1);
    await Effect.runPromise(Fiber.interrupt(started));
    release();
    // The target's queue drains: the next write waits for the started one.
    await Effect.runPromise(set(h, { layer: "project", projectId: P, key: "ui.layout", value: "@acme/brand:wide" }));
    expect(readJson(projectFile(P))).toEqual({ values: { "ui.theme": "@acme/brand:night", "ui.layout": "@acme/brand:wide" } });
    expect(rows.map((r) => r.details.key)).toEqual(["ui.theme", "ui.layout"]);
  });

  test("a_full_queue_is_refused", async () => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    const { h, writer } = harness({ gate: () => gate });
    writeJson(projectFile(P), { values: {} });
    const queued = Array.from({ length: 16 }, () => Effect.runPromise(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" })));
    await expect.poll(() => writer.queued("project", P)).toBe(16);
    const e = await fail(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "busy"]);
    release();
    await Promise.all(queued);
  });

  test("a_local_edit_keeps_the_rows_other_fields", async () => {
    const { h } = harness();
    db.prepare("INSERT INTO customise_local (projectId, doc, updatedBy, updatedAt) VALUES (?, ?, ?, ?)").run(P, JSON.stringify({ futureKey: null, profiles: { active: [], note: "kept" }, values: {} }), "person:me", 1);
    await run(set(h, { layer: "local", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    const row = db.prepare("SELECT doc FROM customise_local WHERE projectId = ?").get(P) as { doc: string };
    expect(JSON.parse(row.doc)).toEqual({ futureKey: null, profiles: { active: [], note: "kept" }, values: { "ui.theme": "@acme/brand:night" } });
  });

  test("an_oversized_value_is_ignored_at_its_own_layer", async () => {
    const big = { provider: "@acme/brand:gen", model: "m".repeat(70_000) };
    writeJson(serverCustomisePath(sd), { values: { "defaults.provider.generate:image": big } });
    writeJson(join(sd, "settings.json"), { customise: { values: { "defaults.provider.generate:image": { provider: "@acme/brand:gen", model: "small" } } } });
    const { h } = harness();
    const got = await run(h["customise.get"]({ keys: ["defaults.provider.generate:image"] }, person));
    expect(got.values).toEqual([{ key: "defaults.provider.generate:image", valueJson: JSON.stringify({ provider: "@acme/brand:gen", model: "small" }), layer: "user", overrides: [] }]);
    expect(got.ignored).toContainEqual({ layer: "server", key: "defaults.provider.generate:image", reason: "tooLarge" });
  });

  test("the_wired_handlers_ask_the_chain_origin", async () => {
    const { rpcHandlers } = await import("../src/customise/rpc.ts");
    const { sources, writer } = harness();
    writeJson(join(sd, "settings.json"), { customise: { values: { "ui.theme": "@acme/brand:night" } } });
    const handlers = rpcHandlers({
      customise: { sources, writer },
      guard: (_t: string, e: unknown) => e,
      principalOf: (o: object) => (o as { principal: Principal }).principal,
      audit: { append: (r: { kind: string; details?: unknown }) => void rows.push({ kind: r.kind, details: (r.details ?? {}) as Record<string, unknown> }) },
    } as never);
    const consolePrincipal = person.principal;
    const call = (origin: unknown) => Effect.runPromise(handlers["customise.get"]({ keys: ["ui.theme"] }, { guard: {}, principal: consolePrincipal, origin: () => origin }) as Effect.Effect<{ values: Array<{ key: string }> }, FinError>);
    // A person's console key from an agent's process: the agent view (`ui.theme` is not agent-visible).
    expect((await call({ session: "01eeeeeeeeeeeeeeeeeeeeeeee" })).values).toEqual([]);
    expect((await call(undefined)).values.map((v) => v.key)).toEqual(["ui.theme"]);
    const e = await Effect.runPromise(Effect.flip(handlers["customise.set"]({ layer: "user", key: "ui.theme", value: null }, { guard: {}, principal: consolePrincipal, origin: () => ({ session: "x" }) }) as Effect.Effect<unknown, FinError>));
    expect(e.code).toBe("SCOPE_DENIED");
  });

  test("creating_the_file_from_a_trusted_none_moves_the_trust", async () => {
    const { h, projectFiles, sources } = harness();
    trust.set(P, { customiseHash: "none" });
    const got = await run(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    const now = projectFiles.state(P, (await sources.build(P)).snapshot.packs);
    expect(got).toMatchObject({ trustMoved: true, customiseHash: now.customiseHash });
    expect(now.status).toBe("trusted");
    expect(trust.get(P)).toEqual({ customiseHash: now.customiseHash });
  });
});

// The T10 third review's findings (Codex, 2026-12-02), one test each (3 was rejected: no file
// system offers compare-and-swap on a path; the comment in `path-files.ts` states the window).
describe("customise RPCs: third-review fixes", () => {
  const P_A = () => join(projects, P);

  test("a_device_read_uses_the_folder_it_was_authorized_for", async () => {
    const { ruleOf } = await import("@finisher/contracts");
    const { resolve } = await import("../src/chain/resolve.ts");
    const { rpcHandlers } = await import("../src/customise/rpc.ts");
    const { customiseHashOf } = await import("../src/customise/project-file.ts");
    // Folder A (authorized) holds P's file; folder B is where the index points once the call waits.
    const b = mkdtempSync(join(tmpdir(), "fin-customise-b-"));
    try {
      writeJson(join(b, "finisher.project.json"), { id: P });
      writeJson(join(b, PROJECT_CUSTOMISE_FILE), { values: { "ui.theme": "@acme/brand:b" } });
      writeJson(projectFile(P), { values: { "ui.theme": "@acme/brand:a" } });
      trust.set(P, { customiseHash: customiseHashOf(readFileSync(projectFile(P))) });
      let index = P_A();
      const { sources, writer } = harness({ index: (id) => (id === P ? index : undefined) });
      const deps = { isOpen: () => false, dirOf: () => undefined, indexedDirOf: () => index, resolveBranch: () => Effect.succeed("b"), branches: () => Effect.succeed([]) };
      const r = await Effect.runPromise(resolve(ruleOf("customise.get"), { projectId: P }, deps));
      // The index changes while the handler waits.
      index = b;
      const handlers = rpcHandlers({ customise: { sources, writer }, guard: (_t: string, e: unknown) => e, principalOf: (o: object) => (o as { principal: Principal }).principal, audit: { append: () => {} } } as never);
      const got = await Effect.runPromise(handlers["customise.get"]({ projectId: P, keys: ["ui.theme"] }, { guard: {}, principal: person.principal, origin: () => undefined, facts: r.facts }) as Effect.Effect<{ values: Array<{ valueJson: string; layer: string }> }, FinError>);
      expect(got.values[0]).toMatchObject({ layer: "project", valueJson: '"@acme/brand:a"' });
    } finally {
      rmSync(b, { recursive: true, force: true });
    }
  });

  test("a_folder_swapped_before_the_write_job_is_refused_in_it", async () => {
    // Q takes P's folder after the customise file was read, before the write job runs.
    const { h } = harness({ beforeWrite: () => writeJson(join(projects, P, "finisher.project.json"), { id: Q }) });
    writeJson(projectFile(P), { values: {} });
    const e = await fail(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "anotherProject"]);
    expect(readJson(projectFile(P))).toEqual({ values: {} });
    expect(rows).toEqual([]);
  });

  test("removing_local_profiles_active_lets_the_next_layer_apply", async () => {
    const { h } = harness();
    writeJson(join(sd, "settings.json"), { customise: { profiles: { active: ["@acme/brand:client"] } } });
    db.prepare("INSERT INTO customise_local (projectId, doc, updatedBy, updatedAt) VALUES (?, ?, ?, ?)").run(P, JSON.stringify({ profiles: { active: [], note: "kept" } }), "person:me", 1);
    // An explicit empty list is a real choice: none on, from `local`.
    const empty = await run(h["customise.get"]({ projectId: P, keys: ["profiles.active"] }, person));
    expect(empty.values[0]).toMatchObject({ layer: "local", valueJson: "[]" });
    await run(set(h, { layer: "local", projectId: P, key: "profiles.active", value: null }));
    const row = db.prepare("SELECT doc FROM customise_local WHERE projectId = ?").get(P) as { doc: string };
    expect(JSON.parse(row.doc)).toEqual({ profiles: { note: "kept" } });
    // No `active` is "not set": the user's list applies.
    const got = await run(h["customise.get"]({ projectId: P, keys: ["profiles.active"] }, person));
    expect(got.values[0]).toMatchObject({ layer: "user", valueJson: '["@acme/brand:client"]' });
  });

  test("an_oversized_profiles_list_switches_nothing_on", async () => {
    const big = Array.from({ length: 4000 }, (_, i) => `@acme/brand:p${i}`);
    writeJson(join(sd, "settings.json"), { customise: { profiles: { active: ["@acme/brand:client"] } } });
    const { h, sources } = harness();
    db.prepare("INSERT INTO customise_local (projectId, doc, updatedBy, updatedAt) VALUES (?, ?, ?, ?)").run(P, JSON.stringify({ profiles: { active: big } }), "person:me", 1);
    expect((await sources.build(P)).snapshot.activeProfiles.map((a) => [a.id, a.layer])).toEqual([["@acme/brand:client", "user"]]);
    const got = await run(h["customise.get"]({ projectId: P, keys: ["profiles.active"] }, person));
    expect(got.values[0]).toMatchObject({ layer: "user" });
    // A `managed` lock of that size locks at the default: nothing on, and both say so.
    writeJson(join(sd, "managed-settings.json"), { customise: { locks: { "profiles.active": big } } });
    expect((await sources.build(P)).snapshot.activeProfiles).toEqual([]);
    const locked = await run(h["customise.get"]({ projectId: P, keys: ["profiles.active"] }, person));
    expect(locked.values[0]).toMatchObject({ layer: "managed", valueJson: "[]", locked: true });
  });

  test("a_deep_invalid_lock_locks_at_the_default_and_the_read_stands", async () => {
    // As deep as the reader's 256 KiB cap lets a file be (V8's JSON is iterative: this does not throw today; the order is pinned).
    const n = 120_000;
    writeFileSync(join(sd, "managed-settings.json"), `{"customise":{"locks":{"ui.theme":${"[".repeat(n)}${"]".repeat(n)}}}}`);
    const { h } = harness();
    const got = await run(h["customise.get"]({ keys: ["ui.theme"] }, person));
    expect(got.values[0]).toMatchObject({ layer: "managed", valueJson: "null", locked: true });
    expect(got.ignored).toContainEqual({ layer: "managed", key: "ui.theme", reason: "invalidValue" });
  });

  test("aborted_waiters_free_their_queue_slots", async () => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let gated = true;
    let entered = false;
    const { h, writer } = harness({ gate: () => (gated ? ((gated = false), (entered = true), gate) : Promise.resolve()) });
    writeJson(projectFile(P), { values: {} });
    const held = Effect.runPromise(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    await expect.poll(() => entered).toBe(true);
    const waiters = Array.from({ length: 15 }, () => Effect.runFork(set(h, { layer: "project", projectId: P, key: "ui.layout", value: "@acme/brand:wide" })));
    await expect.poll(() => writer.queued("project", P)).toBe(16);
    for (const w of waiters) await Effect.runPromise(Fiber.interrupt(w));
    expect(writer.queued("project", P)).toBe(1);
    const live = Effect.runPromise(set(h, { layer: "project", projectId: P, key: "defaults.captions.style", value: "@acme/brand:bold" }));
    release();
    await held;
    await live;
    expect(readJson(projectFile(P))).toEqual({ values: { "ui.theme": "@acme/brand:night", "defaults.captions.style": "@acme/brand:bold" } });
  });

  test("an_io_failure_in_the_last_check_is_an_error_not_a_conflict", async () => {
    const path = join(projects, P, "f.json");
    writeFileSync(path, "{}");
    const before = `sha256:${createHash("sha256").update("{}").digest("hex")}`;
    let calls = 0;
    // The calls on the path: its lstat, the comparison, the staging; the last check then fails.
    const env = {
      ...hostEnv(),
      around: <T>(p: string, f: () => T): T => {
        if (p === path && ++calls === 4) throw Object.assign(new Error("permission denied"), { code: "EACCES" });
        return f();
      },
    };
    expect(writeFileAsk({ path, bytes: Buffer.from('{"a":1}'), mode: 0o644, before }, env)).toEqual({ error: "EACCES" });
    expect(readFileSync(path, "utf8")).toBe("{}");
  });
});

// The T10 fourth review's findings (Codex, 2026-12-02), one test each.
describe("customise RPCs: fourth-review fixes", () => {
  const OUT = () => mkdtempSync(join(tmpdir(), "fin-customise-out-"));
  const device = { kind: "device", id: "d1", subject: "owner", human: true, scopes: ["project.read", "server.read", "settings.admin"], projects: "*", branches: "*" } as unknown as Principal;

  /** A chained call: real resolution and authorization over `index`, then the wired handler with the chain's facts. */
  async function chained(tag: "customise.get" | "customise.names" | "customise.set", payload: Record<string, unknown>, index: () => string | undefined, h: ReturnType<typeof harness>) {
    const { ruleOf } = await import("@finisher/contracts");
    const { resolve } = await import("../src/chain/resolve.ts");
    const { authorize } = await import("../src/chain/authorize.ts");
    const { rpcHandlers } = await import("../src/customise/rpc.ts");
    const deps = { isOpen: () => false, dirOf: () => undefined, indexedDirOf: () => index(), resolveBranch: () => Effect.succeed("b"), branches: () => Effect.succeed([]), allowedRoots: () => Effect.succeed([projects]) };
    const r = await Effect.runPromise(resolve(ruleOf(tag), payload, deps));
    await Effect.runPromise(authorize(tag, device, payload, r, deps));
    const handlers = rpcHandlers({ customise: { sources: h.sources, writer: h.writer }, guard: (_t: string, e: unknown) => e, principalOf: (o: object) => (o as { principal: Principal }).principal, audit: { append: (x: { kind: string; outcome: string; details?: unknown }) => void rows.push({ kind: x.kind, outcome: x.outcome, details: (x.details ?? {}) as Record<string, unknown> }) } } as never);
    return (handlers[tag] as (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>)(payload, { guard: {}, principal: device, origin: () => undefined, facts: r.facts });
  }

  test("a_set_writes_the_folder_it_was_authorized_for", async () => {
    const b = OUT();
    try {
      writeJson(join(b, "finisher.project.json"), { id: P });
      writeJson(join(b, PROJECT_CUSTOMISE_FILE), { values: {} });
      writeJson(projectFile(P), { values: {} });
      let index = join(projects, P);
      const h = harness({ index: (id) => (id === P ? index : undefined) });
      // The folder the snapshot is built from, as the handler passes it.
      const built: Array<string | undefined> = [];
      const build = h.sources.build.bind(h.sources);
      h.sources.build = (id, at = {}) => (built.push(at.dir), build(id, at));
      // The index moves to B (outside the device's roots, naming the same project) once authorized.
      const call = await chained("customise.set", { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }, () => index, h);
      index = b;
      await Effect.runPromise(call);
      expect(built).toEqual([realpathSync(join(projects, P))]);
      expect(readJson(projectFile(P))).toEqual({ values: { "ui.theme": "@acme/brand:night" } });
      expect(readJson(join(b, PROJECT_CUSTOMISE_FILE))).toEqual({ values: {} });
    } finally {
      rmSync(b, { recursive: true, force: true });
    }
  });

  test("a_queued_set_writes_the_folder_it_was_authorized_for", async () => {
    const b = OUT();
    try {
      writeJson(join(b, "finisher.project.json"), { id: P });
      writeJson(join(b, PROJECT_CUSTOMISE_FILE), { values: {} });
      writeJson(projectFile(P), { values: {} });
      let index = join(projects, P);
      let release!: () => void;
      const gate = new Promise<void>((r) => (release = r));
      let gated = true;
      let entered = false;
      const h = harness({ index: (id) => (id === P ? index : undefined), gate: () => (gated ? ((gated = false), (entered = true), gate) : Promise.resolve()) });
      const first = Effect.runPromise(await chained("customise.set", { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }, () => index, h));
      await expect.poll(() => entered).toBe(true);
      const second = Effect.runPromise(await chained("customise.set", { layer: "project", projectId: P, key: "ui.layout", value: "@acme/brand:wide" }, () => index, h));
      await expect.poll(() => h.writer.queued("project", P)).toBe(2);
      // The index moves while the second write is queued.
      index = b;
      release();
      await first;
      await second;
      expect(readJson(projectFile(P))).toEqual({ values: { "ui.theme": "@acme/brand:night", "ui.layout": "@acme/brand:wide" } });
      expect(readJson(join(b, PROJECT_CUSTOMISE_FILE))).toEqual({ values: {} });
    } finally {
      rmSync(b, { recursive: true, force: true });
    }
  });

  test("a_read_with_no_captured_folder_reads_no_project", async () => {
    const { customiseHashOf } = await import("../src/customise/project-file.ts");
    const b = OUT();
    try {
      // B (outside the device's roots) names P, with a trusted file and a prompt.
      writeJson(join(b, "finisher.project.json"), { id: P });
      writeJson(join(b, PROJECT_CUSTOMISE_FILE), { values: { "ui.theme": "@acme/brand:b" } });
      trust.set(P, { customiseHash: customiseHashOf(readFileSync(join(b, PROJECT_CUSTOMISE_FILE))) });
      let index: string | undefined;
      // The prompt reader as wired (`SavedPrompts.list(projectId, dir)`, which falls back to the
      // index without a folder): a stand-in that reads the index the same way, recording its asks.
      // (`saved-prompts.ts` itself loads the native module through its imports: Linux runs it.)
      const asked: Array<[string | undefined, string | undefined]> = [];
      const prompts = (id?: string, dir?: string) => {
        asked.push([id, dir]);
        const at = dir ?? (id === undefined ? undefined : index);
        return { settings: [], project: at === undefined ? [] : ["outside"], bundle: [] };
      };
      const h = harness({ index: (id) => (id === P ? index : undefined), prompts });
      // No index entry at resolution; one outside the roots appears before the handler reads.
      const get = await chained("customise.get", { projectId: P, keys: ["ui.theme"] }, () => index, h);
      const names = await chained("customise.names", { projectId: P, kind: "prompt" }, () => index, h);
      index = b;
      expect(((await Effect.runPromise(get)) as { values: Array<{ layer: string }> }).values[0]?.layer).toBe("kernel");
      const listed = (await Effect.runPromise(names)) as { definitions: Array<{ id: string }> };
      expect(listed.definitions.map((d) => d.id)).not.toContain("outside");
      // The reader was never asked for the project.
      expect(asked.every(([id]) => id === undefined)).toBe(true);
    } finally {
      rmSync(b, { recursive: true, force: true });
    }
  });

  for (const late of ["landed", "lost", "other"] as const) {
    test(`a_late_reply_is_never_a_success: ${late}`, async () => {
      const { h, projectFiles, sources } = harness({ late });
      writeJson(projectFile(P), { values: {} });
      const trusted = projectFiles.state(P, (await sources.build(P, { dir: join(projects, P) })).snapshot.packs).customiseHash!;
      trust.set(P, { customiseHash: trusted });
      const e = await fail(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
      expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "late"]);
      // Never moved; audited as an unknown outcome, so a write that landed is never unaudited.
      expect(trust.get(P)).toEqual({ customiseHash: trusted });
      expect(rows.map((r) => [r.kind, r.outcome, r.details.key])).toEqual([["customise.set", "unknown", "ui.theme"]]);
    });
  }

  test("a_queued_write_goes_to_the_canonical_folder_that_was_checked", async () => {
    // P's folder is reached through a link; a second copy of P sits elsewhere inside the roots.
    const realA = join(projects, "real-a");
    const realB = join(projects, "real-b");
    for (const d of [realA, realB]) {
      writeJson(join(d, "finisher.project.json"), { id: P });
      writeJson(join(d, PROJECT_CUSTOMISE_FILE), { values: {} });
    }
    const link = join(projects, "link");
    symlinkSync(realA, link);
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let gated = true;
    let entered = false;
    const h = harness({ index: (id) => (id === P ? link : undefined), gate: () => (gated ? ((gated = false), (entered = true), gate) : Promise.resolve()) });
    const first = Effect.runPromise(await chained("customise.set", { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }, () => link, h));
    await expect.poll(() => entered).toBe(true);
    const second = Effect.runPromise(await chained("customise.set", { layer: "project", projectId: P, key: "ui.layout", value: "@acme/brand:wide" }, () => link, h));
    await expect.poll(() => h.writer.queued("project", P)).toBe(2);
    // The link now leads to the other copy while both writes wait.
    rmSync(link);
    symlinkSync(realB, link);
    release();
    await first;
    await second;
    expect(readJson(join(realA, PROJECT_CUSTOMISE_FILE))).toEqual({ values: { "ui.theme": "@acme/brand:night", "ui.layout": "@acme/brand:wide" } });
    expect(readJson(join(realB, PROJECT_CUSTOMISE_FILE))).toEqual({ values: {} });
  });

  test("writes_queued_behind_a_late_one_run_in_order", async () => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let gated = true;
    let entered = false;
    const { h, writer } = harness({ late: "first", gate: () => (gated ? ((gated = false), (entered = true), gate) : Promise.resolve()) });
    writeJson(projectFile(P), { values: {} });
    const late = Effect.runPromise(Effect.flip(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:first" })));
    await expect.poll(() => entered).toBe(true);
    const a = Effect.runPromise(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:a" }));
    await expect.poll(() => writer.queued("project", P)).toBe(2);
    const b = Effect.runPromise(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:b" }));
    await expect.poll(() => writer.queued("project", P)).toBe(3);
    release();
    expect((await late).details).toMatchObject({ reason: "late" });
    await a;
    await b;
    // First in, first out: `a` then `b`, so `b` is the file's value.
    expect(rows.map((r) => [r.outcome, r.details.value])).toEqual([
      ["unknown", "@acme/brand:first"],
      ["ok", "@acme/brand:a"],
      ["ok", "@acme/brand:b"],
    ]);
    expect(readJson(projectFile(P))).toEqual({ values: { "ui.theme": "@acme/brand:b" } });
  });

  test("aborted_waiters_leave_the_queue", async () => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let gated = true;
    let entered = false;
    const { h, writer } = harness({ gate: () => (gated ? ((gated = false), (entered = true), gate) : Promise.resolve()) });
    writeJson(projectFile(P), { values: {} });
    const held = Effect.runPromise(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    await expect.poll(() => entered).toBe(true);
    for (let i = 0; i < 10; i++) {
      const w = Effect.runFork(set(h, { layer: "project", projectId: P, key: "ui.layout", value: "@acme/brand:wide" }));
      await expect.poll(() => writer.waiting("project", P)).toBe(1);
      await Effect.runPromise(Fiber.interrupt(w));
      expect(writer.waiting("project", P)).toBe(0);
    }
    // A signal aborted before the call takes no slot at all.
    const ac = new AbortController();
    ac.abort();
    await expect(writer.write({ layer: "project", target: { where: "values", key: "ui.theme" }, value: null, guarded: false, auditable: false }, P, [], "person:me", { signal: ac.signal, dir: join(projects, P) })).rejects.toMatchObject({ details: { reason: "cancelled" } });
    expect(writer.waiting("project", P)).toBe(0);
    release();
    await held;
  }, 30_000);

  test("profiles_active_null_is_not_set", async () => {
    writeJson(join(sd, "settings.json"), { customise: { profiles: { active: ["@acme/brand:client"] } } });
    db.prepare("INSERT INTO customise_local (projectId, doc, updatedBy, updatedAt) VALUES (?, ?, ?, ?)").run(P, JSON.stringify({ profiles: { active: null }, values: { "ui.theme": "@acme/brand:night" } }), "person:me", 1);
    const { h } = harness();
    const got = await run(h["customise.get"]({ projectId: P, keys: ["profiles.active", "ui.theme"] }, person));
    const by = Object.fromEntries(got.values.map((v) => [v.key, v]));
    expect(by["profiles.active"]).toMatchObject({ layer: "user" });
    expect(by["ui.theme"]).toMatchObject({ layer: "local", valueJson: '"@acme/brand:night"' });
    expect(got.problems).toBeUndefined();
    // Writes to that document still go through.
    await run(set(h, { layer: "local", projectId: P, key: "ui.layout", value: "@acme/brand:wide" }));
  });

  test("set_checks_the_shape_before_the_size", async () => {
    const { h } = harness();
    const e = await fail(set(h, { layer: "user", key: "@acme/brand:loud", value: "x".repeat(70_000) }));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "invalidValue"]);
  });

  test("a_folder_swapped_during_staging_is_refused_by_the_last_check", async () => {
    let calls = 0;
    const path = projectFile(P);
    // The calls on the customise file: its lstat, the comparison, the staging; Q takes the folder then.
    const { h } = harness({
      around: (p, f) => {
        const r = f();
        if (p === path && ++calls === 3) writeJson(join(projects, P, "finisher.project.json"), { id: Q });
        return r;
      },
    });
    writeJson(path, { values: {} });
    const e = await fail(set(h, { layer: "project", projectId: P, key: "ui.theme", value: "@acme/brand:night" }));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "anotherProject"]);
    expect(readJson(path)).toEqual({ values: {} });
  });

  test("remember_maps_a_failed_last_check_to_unreadable_and_takes_the_record_back", async () => {
    const { AGENT_MIGRATIONS } = await import("../src/control/migrations/agent/index.ts");
    const { RuleStore } = await import("../src/agent/rule-store.ts");
    const { remember } = await import("../src/agent/remember.ts");
    const { scopesOf } = await import("../src/agent/approvals.ts");
    const { REMEMBERED_FILE } = await import("../src/agent/remembered-file.ts");
    const adb = new DatabaseSync(":memory:");
    for (const m of AGENT_MIGRATIONS) m.up(adb);
    const rs = new RuleStore(adb);
    const dir = join(projects, P);
    const path = join(dir, REMEMBERED_FILE);
    writeFileSync(path, JSON.stringify({ version: 1, rules: [] }));
    let calls = 0;
    // The calls on the file: its lstat, the comparison, the staging; the last check then fails.
    const env = { ...hostEnv(), around: <T>(p: string, f: () => T): T => { if (p === path && ++calls === 4) throw Object.assign(new Error("denied"), { code: "EACCES" }); return f(); } };
    const paths = { run: async (job: { writeFile?: Parameters<typeof writeFileAsk>[0] }) => ({ wrote: writeFileAsk(job.writeFile!, env) }) };
    const command = "render";
    expect(scopesOf({ subject: { command }, sessionId: "S1" })).toContain("project");
    const a = { id: "01aaaaaaaaaaaaaaaaaaaaaaab", sessionId: "S1", kind: "provider", status: "open", subject: { command }, argsHash: "h", requestedAt: 0, expiresAt: 1 } as never;
    const looked = { file: readFileAsk({ path, regular: true, max: 256 * 1024 }, hostEnv(), 0) };
    const r = remember({ ruleStore: rs, sessions: { get: () => ({ id: "S1", projectId: P }) as never }, dirOf: () => dir, audit: { append: () => {} } as never, clock: { now: () => 1 } as never, paths: paths as never }, a, "allow", "project", person.principal, looked);
    await expect(r.write?.()).rejects.toMatchObject({ code: "INVALID_REQUEST", details: { field: "remember", reason: "unreadable" } });
    expect(rs.fileOfRecord(P, r.rule.id)).toBeUndefined();
    adb.close();
  });

  test("write_refuses_non_regular_entry_swapped_after_lstat_or_before_rename", () => {
    const path = join(projects, P, "nonreg.json");
    writeFileSync(path, "{}");
    const before = `sha256:${createHash("sha256").update("{}").digest("hex")}`;
    // Swapped to a directory right after lstatSync: hits seenAt's !st.isFile() branch.
    let calls = 0;
    const envDirFirst = {
      ...hostEnv(),
      around: <T>(p: string, f: () => T): T => {
        const r = f();
        if (p === path && ++calls === 1) {
          rmSync(path);
          mkdirSync(path);
        }
        return r;
      },
    };
    expect(writeFileAsk({ path, bytes: Buffer.from('{"a":1}'), mode: 0o644, before }, envDirFirst)).toEqual({ error: "not a regular file" });
    rmSync(path, { recursive: true });
    // Swapped to a directory right after staging: hits recheck's seenAt !st.isFile() branch -> changed.
    writeFileSync(path, "{}");
    calls = 0;
    const envDirRecheck = {
      ...hostEnv(),
      around: <T>(p: string, f: () => T): T => {
        const r = f();
        if (p === path && ++calls === 3) {
          rmSync(path);
          mkdirSync(path);
        }
        return r;
      },
    };
    expect(writeFileAsk({ path, bytes: Buffer.from('{"a":1}'), mode: 0o644, before }, envDirRecheck)).toEqual({ changed: true });
    expect(readdirSync(join(projects, P)).filter((n) => n.endsWith(".tmp"))).toEqual([]);
    rmSync(path, { recursive: true });
    // Swapped to a symlink right after staging: hits recheck's seenAt O_NOFOLLOW ELOOP -> changed.
    const decoy = join(sd, "nonreg-decoy.json");
    writeFileSync(decoy, "{}");
    writeFileSync(path, "{}");
    calls = 0;
    const envLinkRecheck = {
      ...hostEnv(),
      around: <T>(p: string, f: () => T): T => {
        const r = f();
        if (p === path && ++calls === 3) {
          rmSync(path);
          symlinkSync(decoy, path);
        }
        return r;
      },
    };
    expect(writeFileAsk({ path, bytes: Buffer.from('{"a":1}'), mode: 0o644, before }, envLinkRecheck)).toEqual({ changed: true });
    expect(readFileSync(decoy, "utf8")).toBe("{}");
    expect(readdirSync(join(projects, P)).filter((n) => n.endsWith(".tmp"))).toEqual([]);
  });
});

// Personal keys (sub-project 9 Task 46, plan decision P6): a person's own device writes the keys
// the kernel table marks personal without `settings.admin`, and nobody else gains anything. Each
// call goes through the whole chain (`withChain`: resolution, authorization, the policy stage, the
// denial audit) to the handler as the server wires it (`customise/rpc.ts`), over real layer files.
describe("customise.set: personal keys", () => {
  /** Every scope there is but the one the rule waives. */
  const NO_ADMIN = SCOPES.filter((s) => s !== "settings.admin");
  const as = (kind: string, over: Record<string, unknown> = {}) => ({ kind, id: "x1", human: false, scopes: NO_ADMIN, projects: "*", branches: "*", ...over }) as unknown as Principal;
  const SESSION = { session: "01eeeeeeeeeeeeeeeeeeeeeeee" };
  const ARRANGEMENTS = { Edit: { zones: { left: [{ tabs: ["@finisher/ui-defaults:media", "@acme/brand:looks"], active: 0, size: 0.3 }] } } };
  const MAX = 32 * 1024;
  /** A document of exactly `bytes` bytes as the cap counts them: JSON indented by two spaces. */
  const sized = (bytes: number, fill = "x") => ({ pad: fill.repeat((bytes - JSON.stringify({ pad: "" }, null, 2).length) / Buffer.byteLength(fill)) });
  const settings = () => join(sd, "settings.json");
  const userValues = () => (readJson(settings()).customise as { values?: Record<string, unknown> } | undefined)?.values;

  let control: ControlStore;
  /** A paired device as the server mints it (`DeviceStore.principalOf`: the principal a proved device's connection carries). */
  let paired: Principal;
  beforeEach(() => {
    control = openControlStore(sd, { serverId: "sid-1", checkpoint: false });
    paired = new DeviceStore(control, { append() {} } as unknown as Audit).principalOf({ id: "01dddddddddddddddddddddddd" });
  });
  afterEach(() => control.close());
  /** The minted device with its scopes narrowed: no device lacks `settings.admin` today, so the test makes one. */
  const device = (over: Partial<Principal> = {}): Principal => ({ ...paired, scopes: NO_ADMIN, ...over });

  /** That device as a row that names no person would make it: no subject. */
  const nobodys = (): Principal => {
    const { subject: _subject, ...rest } = device();
    return rest;
  };

  /** The project index the chain resolves against: both projects are indexed, neither is open. */
  const chainProjects = () => ({ isOpen: () => false, dirOf: () => undefined, indexedDirOf: (id: string) => (id === P || id === Q ? join(projects, id) : undefined), resolveBranch: () => Effect.succeed("b"), branches: () => Effect.succeed([]), allowedRoots: () => Effect.succeed([projects]) });

  /** The chain in front of the wired handler; client 1 is `who`. `origin`: its peer process is an agent session's. */
  function chained(who: Principal, over: { origin?: { session: string }; policies?: ReadonlyArray<PolicyRule> } = {}) {
    const h = harness();
    const c = chainHarness({ 1: who }, { projects: chainProjects(), ...(over.policies === undefined ? {} : { policies: over.policies }) }, ({ audit }) =>
      rpcHandlers({ customise: { sources: h.sources, writer: h.writer }, guard: (_t: string, e: unknown) => e, principalOf: (o: object) => chainOf(o)!.principal, audit } as never),
    );
    if (over.origin !== undefined) {
      const origin = over.origin;
      c.connections.get(1)!.peer = { pid: 4242 };
      c.connections.useLineage({ match: () => ({ ...origin, pid: 4242, start: null }) as never, lives: () => true });
    }
    const exit = (payload: SetArgs) => c.call(1, "customise.set", payload);
    return {
      h,
      audited: c.audited,
      /** The answer of a call that went through. */
      set: async (payload: SetArgs) => Effect.runPromise(await exit(payload)),
      /** The refusal of a call that did not. */
      refused: async (payload: SetArgs) => Effect.runPromise(Effect.flip(await exit(payload))),
    };
  }
  const kinds = (c: { audited: ReadonlyArray<AuditInput> }) => c.audited.map((a) => a.kind);

  test("personal_key_is_written_by_a_persons_device_without_settings_admin", async () => {
    const c = chained(device());
    expect(await c.set({ layer: "user", key: "ui.arrangements", value: ARRANGEMENTS })).toEqual({ layer: "user", key: "ui.arrangements" });
    expect(userValues()).toEqual({ "ui.arrangements": ARRANGEMENTS });
  });

  describe("personal_key_is_never_project_settable_and_never_written_by_an_agent_or_plugin", () => {
    test.each([
      ["an agent session", () => as("agent", { projects: [P] }), undefined, "HUMAN_ONLY"],
      ["an MCP client", () => as("mcp", { projects: [P] }), undefined, "HUMAN_ONLY"],
      ["a plugin", () => as("plugin"), undefined, "HUMAN_ONLY"],
      ["the local CLI, which an agent can run", () => as("local", { subject: "owner" }), undefined, "HUMAN_ONLY"],
      ["a device's key used from an agent's process", () => device(), SESSION, "HUMAN_ONLY"],
      ["a console, which is no device", () => as("console", { human: true, subject: "owner" }), undefined, "SCOPE_DENIED"],
      ["a device that is no person's", () => nobodys(), undefined, "SCOPE_DENIED"],
    ] as const)("%s is refused, whatever else it holds", async (_name, who, origin, code) => {
      const c = chained(who(), origin === undefined ? {} : { origin });
      const e = await c.refused({ layer: "user", key: "ui.locale", value: "de" });
      expect(e.code).toBe(code);
      expect(existsSync(settings())).toBe(false);
      expect(kinds(c)).toEqual(["auth.denied"]);
    });

    test("no project layer takes one, from a person with settings.admin either", async () => {
      const { h } = harness();
      const project = await fail(set(h, { layer: "project", projectId: P, key: "ui.locale", value: "de" }));
      expect(project.code).toBe("CUSTOMISE_NOT_PROJECT_SETTABLE");
      for (const layer of ["local", "server"] as const) {
        const e = await fail(set(h, { layer, ...(layer === "local" ? { projectId: P } : {}), key: "ui.locale", value: "de" }));
        expect([e.code, e.details], layer).toEqual(["INVALID_REQUEST", { field: "layer", reason: "outsideScope", key: "ui.locale" }]);
      }
      expect(existsSync(projectFile(P))).toBe(false);
      expect(existsSync(serverCustomisePath(sd))).toBe(false);
      expect(rows).toEqual([]);
    });
  });

  test("non_personal_keys_keep_settings_admin", async () => {
    const c = chained(device());
    const e = await c.refused({ layer: "user", key: "ui.theme", value: "@acme/brand:night" });
    expect([e.code, (e.details as { scopes?: string[] }).scopes]).toEqual(["SCOPE_DENIED", ["settings.admin"]]);
    expect(existsSync(settings())).toBe(false);
    expect(kinds(c)).toEqual(["auth.denied"]);
  });

  test("a_personal_key_outside_the_user_layer_keeps_settings_admin", async () => {
    const c = chained(device());
    for (const layer of ["server", "local", "project"] as const) {
      const e = await c.refused({ layer, ...(layer === "server" ? {} : { projectId: P }), key: "ui.locale", value: "de" });
      expect([e.code, (e.details as { scopes?: string[] }).scopes], layer).toEqual(["SCOPE_DENIED", ["settings.admin"]]);
    }
  });

  test("a_waived_call_still_meets_the_policy_stage", async () => {
    const asked: string[] = [];
    const policy: PolicyRule = (input) => {
      asked.push(`${input.tag} ${input.principal.kind}:${input.principal.id}`);
      return Effect.succeed({ deny: finError("RULE_DENIED", "a rule of this server forbids it", { rule: "test" }) });
    };
    const c = chained(device(), { policies: [policy] });
    const e = await c.refused({ layer: "user", key: "ui.locale", value: "de" });
    expect(e.code).toBe("RULE_DENIED");
    expect(asked).toEqual([`customise.set device:${paired.id}`]);
    expect(existsSync(settings())).toBe(false);
    // The chain's own denial row, as for any other refused call: who, the rule that refused, never the payload.
    expect(c.audited).toEqual([{ kind: "auth.denied", principal: { kind: "device", id: paired.id }, outcome: "denied", code: "RULE_DENIED", details: { rpc: "customise.set", transport: "socket", rule: "commandRules" } }]);
  });

  test("a_waived_call_still_meets_reach", async () => {
    // The waiver takes `settings.admin` off the list and nothing else: a project the device does not reach is still refused.
    const payload = { layer: "user", projectId: P, key: "ui.locale", value: "de" } as const;
    const c = chained(device({ projects: [Q] }));
    const e = await c.refused(payload);
    expect(e.code).toBe("PROJECT_NOT_FOUND");
    expect(c.audited.map((a) => [a.kind, (a.details as { rule?: string }).rule])).toEqual([["auth.denied", "reach"]]);
    // In reach, the same call gets as far as the handler, which refuses a project named for the `user` layer.
    const inReach = await chained(device({ projects: [P] })).refused(payload);
    expect([inReach.code, inReach.details]).toEqual(["INVALID_REQUEST", { field: "projectId", reason: "notForLayer" }]);
    expect(existsSync(settings())).toBe(false);
  });

  test("the_waiver_needs_an_origin_that_says_a_person_is_there", async () => {
    // The chain always passes the connection's origin. A caller of `authorize` that passes none
    // has not said a person is there, so the waiver does not apply and the scope is asked.
    const payload = { layer: "user", key: "ui.locale", value: "de" };
    const deps = chainProjects();
    const resolved = await run(resolve(ruleOf("customise.set"), payload, deps));
    const e = await fail(authorize("customise.set", device(), payload, resolved, deps));
    expect([e.code, (e.details as { scopes?: string[] }).scopes]).toEqual(["SCOPE_DENIED", ["settings.admin"]]);
  });

  test("oversize_value_is_refused_with_its_code", async () => {
    const c = chained(device());
    const e = await c.refused({ layer: "user", key: "ui.arrangements", value: sized(MAX + 1) });
    expect([e.code, e.details]).toEqual(["CUSTOMISE_VALUE_TOO_LARGE", { key: "ui.arrangements", max: MAX, size: MAX + 1 }]);
    expect(existsSync(settings())).toBe(false);
    expect(c.audited).toEqual([]);
  });

  test("the_cap_counts_bytes_not_characters", async () => {
    // Half the cap in characters, two bytes each.
    const value = { pad: "é".repeat(MAX / 2) };
    const text = JSON.stringify(value, null, 2);
    expect(text.length).toBeLessThan(MAX);
    const e = await chained(device()).refused({ layer: "user", key: "ui.arrangements", value });
    expect([e.code, (e.details as { size?: number }).size]).toEqual(["CUSTOMISE_VALUE_TOO_LARGE", Buffer.byteLength(text)]);
  });

  test("the_cap_counts_the_value_as_the_file_holds_it", async () => {
    // Under the cap as compact JSON, over it once indented: what it would take of the shared file.
    const value = { list: Array.from({ length: 6000 }, () => 1) };
    expect(Buffer.byteLength(JSON.stringify(value))).toBeLessThan(MAX);
    const e = await chained(device()).refused({ layer: "user", key: "ui.arrangements", value });
    expect([e.code, e.details]).toEqual(["CUSTOMISE_VALUE_TOO_LARGE", { key: "ui.arrangements", max: MAX, size: Buffer.byteLength(JSON.stringify(value, null, 2)) }]);
    expect(existsSync(settings())).toBe(false);
    // What a client measures before it sends is what the server counted: one function (`@finisher/contracts`).
    expect(inlineValueBytes(value)).toBe((e.details as { size: number }).size);
  });

  test("personal_key_holds_an_inline_value_within_the_size_cap", async () => {
    const c = chained(device());
    const value = sized(MAX);
    await c.set({ layer: "user", key: "ui.arrangements", value });
    expect(userValues()).toEqual({ "ui.arrangements": value });
    // It reads back whole, as it was sent: the server keeps the document and reads nothing into it.
    const got = await run(c.h.h["customise.get"]({ keys: ["ui.arrangements"] }, person));
    expect(got.values).toEqual([{ key: "ui.arrangements", valueJson: JSON.stringify(value), layer: "user", overrides: [] }]);
  });

  test("locale_is_a_well_formed_tag_or_unset", async () => {
    const c = chained(device());
    await c.set({ layer: "user", key: "ui.locale", value: "pt-BR" });
    expect(userValues()).toEqual({ "ui.locale": "pt-BR" });
    const e = await c.refused({ layer: "user", key: "ui.locale", value: "Portuguese (Brazil)" });
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", { field: "value", reason: "invalidValue", key: "ui.locale" }]);
    // Unset: the client follows the system.
    expect(await c.set({ layer: "user", key: "ui.locale", value: null })).toEqual({ layer: "user", key: "ui.locale", removed: true });
    expect(userValues() ?? {}).toEqual({});
  });

  test("locale_is_at_most_64_bytes", async () => {
    const c = chained(device());
    // 64 bytes, well formed: stored. Its bound is the tag's own length, not its JSON's.
    const longest = `en-x-${"aaaaaaaa-".repeat(6)}aaaaa`;
    expect(longest).toHaveLength(64);
    await c.set({ layer: "user", key: "ui.locale", value: longest });
    expect(userValues()).toEqual({ "ui.locale": longest });
    // One more, as well formed: refused as no language tag, and the stored one stays.
    const e = await c.refused({ layer: "user", key: "ui.locale", value: `${longest}a` });
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", { field: "value", reason: "invalidValue", key: "ui.locale" }]);
    expect(userValues()).toEqual({ "ui.locale": longest });
    // The security review's request: a well-formed tag of 36 KiB (3999 variants, each once).
    const huge = `en-${Array.from({ length: 3999 }, (_, i) => `abcde${String(i).padStart(3, "0")}`).join("-")}`;
    expect((await c.refused({ layer: "user", key: "ui.locale", value: huge })).details).toEqual({ field: "value", reason: "invalidValue", key: "ui.locale" });
  });

  test("a_personal_write_is_audited_with_who_and_which_key_and_never_the_value", async () => {
    const c = chained(device());
    await c.set({ layer: "user", key: "ui.locale", value: "pt-BR" });
    expect(c.audited).toEqual([{ kind: "customise.set", principal: { kind: "device", id: paired.id }, outcome: "ok", details: { rpc: "customise.set", layer: "user", key: "ui.locale" } }]);
  });

  test("a_personal_value_reads_back_to_a_person_and_never_to_an_agent", async () => {
    const c = chained(device());
    await c.set({ layer: "user", key: "ui.locale", value: "pt-BR" });
    const mine = await run(c.h.h["customise.get"]({ keys: ["ui.locale"] }, person));
    expect(mine.values).toEqual([{ key: "ui.locale", valueJson: '"pt-BR"', layer: "user", overrides: [] }]);
    expect((await run(c.h.h["customise.get"]({ projectId: P, keys: ["ui.locale"] }, agent))).values).toEqual([]);
  });
});
