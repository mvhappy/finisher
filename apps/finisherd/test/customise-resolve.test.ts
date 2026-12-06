// The pure value resolver (8I Task 5; plugins-first-class §4.2, §4.3, §4.7, §4.8).

import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import type { CustomiseDoc, ProfileContribution, SettingContribution } from "@finisher/core-types";
import { describe, expect, test } from "vitest";
import { KERNEL_VALUES, resolveValues } from "../src/customise/resolve.ts";
import type { Overridden, Snapshot, SnapshotPack } from "../src/customise/types.ts";

/** A person's and an agent's read of project `p1` (the project layer applies only when a project is named). */
const person = { audience: "person", projectId: "p1" } as const;
const agent = { audience: "agent", projectId: "p1" } as const;

const TEMPLATE = "defaults.export.template";
const STYLE = "defaults.captions.style";
const QA = "defaults.qa.profile";

function snapshot(over: Partial<Snapshot> = {}): Snapshot {
  return { kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [], ...over };
}

const doc = (values: Record<string, unknown>, active?: string[]): CustomiseDoc =>
  active === undefined ? { values } : { values, profiles: { active } };

function profile(name: string, values: Record<string, unknown>): ProfileContribution {
  return { name, title: `msg.${name}`, values };
}

function setting(key: string, value: unknown, scope: SettingContribution["scope"], extra: Partial<SettingContribution> = {}): SettingContribution {
  return { key, type: "bool", default: value, title: `msg.${key}`, description: `msg.${key}.d`, scope, ...extra } as SettingContribution;
}

function pack(id: string, settings: SettingContribution[] = [], profiles: ProfileContribution[] = [], home: SnapshotPack["home"] = "plugin"): SnapshotPack {
  return { id, home, settings, profiles };
}

/** A person's own pack (`@local/user` or `@local/server`) with these profiles. */
function own(layer: "user" | "server", profiles: ProfileContribution[]): SnapshotPack {
  return { id: `@local/${layer}`, home: layer, person: true, settings: [], profiles };
}

const on = (id: string, layer: "user" | "local" = "user", current = true) => ({ id, layer, sha256: "0".repeat(64), current });

describe("resolveValues", () => {
  test("empty_snapshot_is_kernel_defaults", () => {
    const r = resolveValues(snapshot(), person);
    for (const row of KERNEL_KEYS.filter((k) => k.param === undefined)) {
      expect(r.values[row.name], row.name).toEqual({ value: row.default, layer: "kernel", overrides: [] });
    }
    expect(Object.keys(r.values).some((k) => k.includes("<"))).toBe(false);
    expect(r.ignored).toEqual([]);
  });

  test("local_beats_project_beats_user_beats_server", () => {
    const s = snapshot({
      server: doc({ [TEMPLATE]: "@aa/bb:server", [STYLE]: "@aa/bb:s-server" }),
      user: doc({ [TEMPLATE]: "@aa/bb:user", [STYLE]: "@aa/bb:s-user" }),
      project: { trusted: { values: { [TEMPLATE]: "@aa/bb:project" } } },
      local: doc({ [TEMPLATE]: "@aa/bb:local" }),
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:local", layer: "local" });
    expect(r.values[STYLE]).toMatchObject({ value: "@aa/bb:s-user", layer: "user" });
    const { local: _l, ...noLocalSnap } = s;
    const noLocal = resolveValues(noLocalSnap, person);
    expect(noLocal.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:project", layer: "project" });
    const untrusted = resolveValues({ ...noLocalSnap, project: { trusted: null } }, person);
    expect(untrusted.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:user", layer: "user" });
  });

  test("folder_layer_never_read", () => {
    const s = snapshot({ user: doc({ [TEMPLATE]: "@aa/bb:user" }), folder: doc({ [TEMPLATE]: "@aa/bb:folder", [STYLE]: "@aa/bb:folder" }) });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:user", layer: "user", overrides: [] });
    expect(r.values[STYLE]).toMatchObject({ value: null, layer: "kernel" });
    expect(r.ignored).toEqual([]);
  });

  test("explicit_value_beats_same_layer_profile", () => {
    const s = snapshot({
      packs: [own("user", [profile("mine", { [TEMPLATE]: "@aa/bb:profile", [STYLE]: "@aa/bb:s-profile" })])],
      user: doc({ [TEMPLATE]: "@aa/bb:explicit" }),
      activeProfiles: [on("@local/user:mine")],
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toEqual({
      value: "@aa/bb:explicit",
      layer: "user",
      overrides: [{ layer: "user", value: "@aa/bb:profile" }],
    });
    expect(r.values[STYLE]).toMatchObject({ value: "@aa/bb:s-profile", layer: "user", profile: "@local/user:mine" });
  });

  test("later_profile_entry_wins", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("one", { [TEMPLATE]: "@aa/bb:one", [STYLE]: "@aa/bb:s-one" }), profile("two", { [TEMPLATE]: "@aa/bb:two" })])],
      activeProfiles: [on("@acme/brand:one"), on("@acme/brand:two", "local")],
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:two", layer: "plugin", profile: "@acme/brand:two" });
    expect(r.values[TEMPLATE]?.overrides).toEqual([{ layer: "plugin", value: "@aa/bb:one" }]);
    expect(r.values[STYLE]).toMatchObject({ value: "@aa/bb:s-one", profile: "@acme/brand:one" });
    const swapped = resolveValues({ ...s, activeProfiles: [on("@acme/brand:two"), on("@acme/brand:one")] }, person);
    expect(swapped.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:one", profile: "@acme/brand:one" });
  });

  test("stronger_layer_beats_any_profile", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("loud", { [TEMPLATE]: "@aa/bb:pack" })]), own("server", [profile("house", { [TEMPLATE]: "@aa/bb:house" })])],
      user: doc({ [TEMPLATE]: "@aa/bb:user" }),
      activeProfiles: [on("@acme/brand:loud"), on("@local/server:house")],
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:user", layer: "user" });
    expect(r.values[TEMPLATE]?.overrides).toEqual([
      { layer: "server", value: "@aa/bb:house" },
      { layer: "plugin", value: "@aa/bb:pack" },
    ]);
    // Without the user's value the server's own profile (`@local/server`) beats the pack's.
    const r2 = resolveValues({ ...s, user: {} }, person);
    expect(r2.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:house", layer: "server", profile: "@local/server:house" });
  });

  test("project_profile_applies_project_settable_only", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("client-x", { [TEMPLATE]: "@aa/bb:x", [QA]: "@aa/bb:lax", "ui.theme": "@aa/bb:dark" })])],
      user: doc({ "ui.theme": "@aa/bb:light" }),
      project: { trusted: { profile: "@acme/brand:client-x", values: { [STYLE]: "@aa/bb:s-project" } } },
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:x", layer: "project", profile: "@acme/brand:client-x" });
    expect(r.values["ui.theme"]).toMatchObject({ value: "@aa/bb:dark", layer: "project", profile: "@acme/brand:client-x" });
    expect(r.values[QA]).toMatchObject({ value: null, layer: "kernel" });
    expect(r.values[STYLE]).toMatchObject({ value: "@aa/bb:s-project", layer: "project" });
    expect(r.ignored).toContainEqual({ layer: "project", key: QA, profile: "@acme/brand:client-x", reason: "notProjectSettable" });
    // The project file itself is held to the same rule.
    const own = resolveValues(snapshot({ project: { trusted: { values: { [QA]: "@aa/bb:lax" } } } }), person);
    expect(own.values[QA]).toMatchObject({ layer: "kernel" });
    expect(own.ignored).toEqual([{ layer: "project", key: QA, reason: "notProjectSettable" }]);
  });

  test("changed_pin_profile_does_not_apply", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("one", { [TEMPLATE]: "@aa/bb:one" })])],
      activeProfiles: [on("@acme/brand:one", "user", false), on("@acme/none:gone")],
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: null, layer: "kernel" });
    expect(r.ignored).toEqual([
      { layer: "user", profile: "@acme/brand:one", reason: "profileChanged" },
      { layer: "user", profile: "@acme/none:gone", reason: "profileUnknown" },
    ]);
  });

  test("managed_lock_wins_and_marks_locked", () => {
    const s = snapshot({
      user: doc({ [QA]: "@aa/bb:mine" }),
      local: doc({ [QA]: "@aa/bb:here" }),
      managed: { values: { [QA]: "@corp/qa:strict" } },
    });
    const r = resolveValues(s, person);
    expect(r.values[QA]).toEqual({
      value: "@corp/qa:strict",
      layer: "managed",
      locked: true,
      overrides: [
        { layer: "local", value: "@aa/bb:here" },
        { layer: "user", value: "@aa/bb:mine" },
      ],
    });
  });

  test("plugin_setting_project_scope_opt_in", () => {
    const s = snapshot({
      packs: [
        pack("@finisher/speech", [setting("fast", false, ["server", "user"])], [], "bundled"),
        pack("@acme/tools", [setting("loud", false, ["user", "project"]), setting("quiet", true, ["server", "user"])], [profile("p", { "@acme/tools:loud": true })]),
      ],
      server: doc({ "@acme/tools:loud": true, "@acme/tools:quiet": false }),
      user: doc({ "@acme/tools:loud": false, "@finisher/speech:fast": true }),
      project: { trusted: { values: { "@acme/tools:loud": true, "@acme/tools:quiet": true } } },
      local: doc({ "@acme/tools:quiet": false, "@acme/nope:x": 1 }),
      activeProfiles: [on("@acme/tools:p")],
    });
    const r = resolveValues(s, person);
    expect(r.values["@acme/tools:loud"]).toEqual({
      value: true,
      layer: "project",
      plugin: "@acme/tools",
      overrides: [
        { layer: "user", value: false },
        { layer: "plugin", value: false },
      ],
    });
    expect(r.values["@acme/tools:quiet"]).toMatchObject({ value: false, layer: "server", plugin: "@acme/tools" });
    expect(r.values["@finisher/speech:fast"]).toMatchObject({ value: true, layer: "user", plugin: "@finisher/speech" });
    expect(r.values["@finisher/speech:fast"]?.overrides).toEqual([{ layer: "bundled", value: false }]);
    expect(r.ignored).toEqual(
      expect.arrayContaining([
        { layer: "server", key: "@acme/tools:loud", reason: "notInScope" },
        { layer: "project", key: "@acme/tools:quiet", reason: "notInScope" },
        { layer: "local", key: "@acme/tools:quiet", reason: "notInScope" },
        { layer: "local", key: "@acme/nope:x", reason: "unknownKey" },
        { layer: "plugin", key: "@acme/tools:loud", profile: "@acme/tools:p", reason: "pluginKeyFromProfile" },
      ]),
    );
    expect(r.ignored).toHaveLength(5);
  });

  test("agent_view_filters_keys_and_provenance", () => {
    const s = snapshot({
      packs: [pack("@acme/tools", [setting("loud", false, ["user"], { agentVisible: true }), setting("secret", 1, ["user"])])],
      user: doc({ [TEMPLATE]: "@aa/bb:user", "ui.theme": "@aa/bb:dark", "@acme/tools:loud": true }),
      managed: { values: { [STYLE]: "@corp/ss:house" } },
    });
    const r = resolveValues(s, agent);
    const visible = KERNEL_KEYS.filter((k) => k.agentVisible && k.param === undefined).map((k) => k.name);
    expect(Object.keys(r.values).sort()).toEqual([...visible, "@acme/tools:loud"].sort());
    expect(r.values[TEMPLATE]).toEqual({ value: "@aa/bb:user", layer: "user" });
    expect(r.values[STYLE]).toEqual({ value: "@corp/ss:house", layer: "managed" });
    expect(r.values["@acme/tools:loud"]).toEqual({ value: true, layer: "user" });
    expect(r.ignored).toEqual([]);
    // Asking for a hidden key by name returns nothing for it.
    expect(resolveValues(s, { ...agent, keys: ["ui.theme", "@acme/tools:secret"] }).values).toEqual({});
  });

  test("overrides_listed_in_order", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("p", { [STYLE]: "@aa/bb:pack" })])],
      server: doc({ [STYLE]: "@aa/bb:server" }),
      user: doc({ [STYLE]: "@aa/bb:user" }),
      project: { trusted: { values: { [STYLE]: "@aa/bb:project" } } },
      local: doc({ [STYLE]: "@aa/bb:local" }),
      activeProfiles: [on("@acme/brand:p")],
    });
    const r = resolveValues(s, { ...person, keys: [STYLE, "defaults.provider.transcribe:en"] });
    expect(r.values[STYLE]?.overrides?.map((o) => o.layer)).toEqual(["project", "user", "server", "plugin"]);
    expect(r.values["defaults.provider.transcribe:en"]).toEqual({ value: null, layer: "kernel", overrides: [] });
    expect(Object.keys(r.values)).toEqual([STYLE, "defaults.provider.transcribe:en"]);
  });

  test("no_customisation_is_a_map_read", () => {
    const a = resolveValues(snapshot(), person);
    const b = resolveValues(snapshot(), person);
    expect(a.values).toBe(KERNEL_VALUES(KERNEL_KEYS, true));
    expect(b.values).toBe(a.values);
    expect(resolveValues(snapshot(), agent).values).toBe(KERNEL_VALUES(KERNEL_KEYS, false));
    // A capability key set somewhere leaves the fast path.
    const set = resolveValues(snapshot({ user: doc({ "defaults.provider.transcribe:en": "@acme/asr:fast" }) }), person);
    expect(set.values).not.toBe(a.values);
    expect(set.values["defaults.provider.transcribe:en"]).toMatchObject({ layer: "user" });
  });

  test("managed_only_keys_are_listed_and_unknown_ones_ignored", () => {
    const s = snapshot({ managed: { values: { "defaults.provider.matte": "@corp/matte:m", "no.such": 1 } } });
    const r = resolveValues(s, person);
    expect(r.values["defaults.provider.matte"]).toEqual({ value: "@corp/matte:m", layer: "managed", locked: true, overrides: [] });
    expect(r.ignored).toEqual([{ layer: "managed", key: "no.such", reason: "unknownKey" }]);
  });

  test("profiles_active_is_read_from_the_layer_documents", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("one", { [TEMPLATE]: "@aa/bb:one" })])],
      user: doc({}, ["@acme/brand:one"]),
      local: doc({}, []),
      activeProfiles: [on("@acme/brand:one")],
    });
    const r = resolveValues(s, person);
    expect(r.values["profiles.active"]).toEqual({ value: [], layer: "local", overrides: [{ layer: "user", value: ["@acme/brand:one"] }, { layer: "kernel", value: [] }] });
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:one", profile: "@acme/brand:one" });
    // Set alone, an empty list is still the user's choice, not the kernel's.
    const empty = resolveValues(snapshot({ user: doc({}, []) }), person);
    expect(empty.values["profiles.active"]).toMatchObject({ layer: "user" });
  });

  test("callers_cannot_change_the_kernel_defaults", () => {
    const fast = resolveValues(snapshot(), person).values["profiles.active"];
    expect(() => (fast?.value as unknown[]).push("@x/y:z")).toThrow();
    expect(() => (fast?.overrides as Overridden[]).push({ layer: "user", value: 1 })).toThrow();
    const slow = resolveValues(snapshot({ user: doc({ [TEMPLATE]: "@aa/bb:u" }) }), person).values["profiles.active"];
    expect(() => (slow?.value as unknown[]).push("@x/y:z")).toThrow();
    expect(KERNEL_KEYS.find((k) => k.name === "profiles.active")?.default).toEqual([]);
  });

  test("named_keys_on_an_uncustomised_snapshot_are_map_reads", () => {
    const map = KERNEL_VALUES(KERNEL_KEYS, true);
    const r = resolveValues(snapshot(), { ...person, keys: [TEMPLATE, "defaults.provider.transcribe:de", "no.such"] });
    expect(r.values[TEMPLATE]).toBe(map[TEMPLATE]);
    expect(r.values["defaults.provider.transcribe:de"]).toEqual({ value: null, layer: "kernel", overrides: [] });
    expect(Object.keys(r.values)).toEqual([TEMPLATE, "defaults.provider.transcribe:de"]);
    expect(Object.keys(resolveValues(snapshot(), { ...agent, keys: ["ui.theme", STYLE] }).values)).toEqual([STYLE]);
  });

  test("no_profile_sets_a_plugin_setting", () => {
    const s = snapshot({
      packs: [pack("@acme/tools", [setting("loud", false, ["user"])]), own("user", [profile("mine", { "@acme/tools:loud": true })])],
      activeProfiles: [on("@local/user:mine")],
    });
    const r = resolveValues(s, person);
    expect(r.values["@acme/tools:loud"]).toMatchObject({ value: false, layer: "plugin" });
    expect(r.ignored).toEqual([{ layer: "user", key: "@acme/tools:loud", profile: "@local/user:mine", reason: "pluginKeyFromProfile" }]);
  });
});

describe("values checked against what they are (Task 8 review)", () => {
  const typed = (key: string, extra: Partial<SettingContribution>, scope: SettingContribution["scope"] = ["user", "project"]): SettingContribution =>
    ({ key, default: extra.default, title: `msg.${key}`, description: `msg.${key}.d`, scope, ...extra }) as SettingContribution;
  const tools = pack("@acme/tools", [
    typed("label", { type: "string", maxLength: 8, default: "x" }),
    typed("count", { type: "int", min: 0, max: 5, default: 1 }),
    typed("gain", { type: "number", min: -1, max: 1, default: 0 }),
    typed("loud", { type: "bool", default: false }),
    typed("mode", { type: "enum", values: ["a", "A/B"], default: "a" }),
  ]);
  const deep = (n: number): unknown => {
    let v: unknown = "x";
    for (let i = 0; i < n; i++) v = [v];
    return v;
  };

  test("plugin_setting_value_checked_against_declaration: type, min, max, maxLength, values, at every layer", () => {
    const bad = { "@acme/tools:label": "x".repeat(70 * 1024), "@acme/tools:count": 9, "@acme/tools:gain": "loud", "@acme/tools:loud": "yes", "@acme/tools:mode": "c" };
    const r = resolveValues(snapshot({ packs: [tools], user: doc(bad), project: { trusted: { values: { "@acme/tools:count": 2.5, "@acme/tools:label": "123456789" } } } }), person);
    expect(r.values["@acme/tools:label"]).toMatchObject({ value: "x", layer: "plugin" });
    expect(r.values["@acme/tools:count"]).toMatchObject({ value: 1, layer: "plugin" });
    expect(r.values["@acme/tools:gain"]).toMatchObject({ value: 0, layer: "plugin" });
    expect(r.values["@acme/tools:loud"]).toMatchObject({ value: false, layer: "plugin" });
    expect(r.values["@acme/tools:mode"]).toMatchObject({ value: "a", layer: "plugin" });
    for (const key of Object.keys(bad)) expect(r.ignored).toContainEqual({ layer: "user", key, reason: "invalidValue" });
    expect(r.ignored).toContainEqual({ layer: "project", key: "@acme/tools:count", reason: "invalidValue" });
    expect(r.ignored).toContainEqual({ layer: "project", key: "@acme/tools:label", reason: "invalidValue" });
    // Values that fit apply; maxLength counts characters, not UTF-16 units.
    const good = { "@acme/tools:label": "😀😀😀😀😀😀😀😀", "@acme/tools:count": 5, "@acme/tools:gain": -0.5, "@acme/tools:loud": true, "@acme/tools:mode": "a" };
    const ok = resolveValues(snapshot({ packs: [tools], user: doc(good) }), person);
    for (const [key, value] of Object.entries(good)) expect(ok.values[key]).toMatchObject({ value, layer: "user" });
    expect(ok.ignored).toEqual([]);
  });

  test("project_path_check_both_ways: a qualified id only where a ref is expected; a declared enum value is no path", () => {
    const r = resolveValues(
      snapshot({
        packs: [pack("@acme/tools", [typed("label", { type: "string", maxLength: 64, default: "x" }), typed("mode", { type: "enum", values: ["a", "A/B"], default: "a" })])],
        project: { trusted: { values: { [STYLE]: "@assets/theme.json", [TEMPLATE]: "@acme/brand:client-x", "@acme/tools:label": "@assets/theme.json", "@acme/tools:mode": "A/B" } } },
      }),
      person,
    );
    expect(r.values[STYLE]).toMatchObject({ layer: "kernel" });
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@acme/brand:client-x", layer: "project" });
    expect(r.values["@acme/tools:label"]).toMatchObject({ value: "x", layer: "plugin" });
    expect(r.values["@acme/tools:mode"]).toMatchObject({ value: "A/B", layer: "project" });
    expect(r.ignored).toEqual(
      expect.arrayContaining([
        { layer: "project", key: STYLE, reason: "invalidValue" },
        { layer: "project", key: "@acme/tools:label", reason: "pathValue" },
      ]),
    );
    expect(r.ignored).not.toContainEqual(expect.objectContaining({ key: "@acme/tools:mode" }));
    expect(r.ignored).not.toContainEqual(expect.objectContaining({ key: TEMPLATE }));
  });

  test("deep_value_never_throws: a value nested past any shape is ignored", () => {
    const s = snapshot({ packs: [tools], user: doc({ "@acme/tools:label": deep(12_000) }), project: { trusted: { values: { [STYLE]: deep(12_000), "@acme/tools:mode": deep(12_000) } } } });
    const r = resolveValues(s, person);
    expect(r.values[STYLE]).toMatchObject({ layer: "kernel" });
    expect(r.ignored).toEqual(
      expect.arrayContaining([
        { layer: "project", key: STYLE, reason: "invalidValue" },
        { layer: "project", key: "@acme/tools:mode", reason: "invalidValue" },
        { layer: "user", key: "@acme/tools:label", reason: "invalidValue" },
      ]),
    );
  });
});

describe("values as fin-plugin-api reads them (Task 8 re-review)", () => {
  const typed = (key: string, extra: Partial<SettingContribution>, scope: SettingContribution["scope"] = ["user", "project"]): SettingContribution =>
    ({ key, default: extra.default, title: `msg.${key}`, description: `msg.${key}.d`, scope, ...extra }) as SettingContribution;

  test("managed_invalid_lock_still_locks: the default answers, nothing below overrides, the lock is listed", () => {
    const tools = pack("@acme/tools", [typed("count", { type: "int", min: 0, max: 5, default: 1 })]);
    const r = resolveValues(
      snapshot({ packs: [tools], managed: { values: { "@acme/tools:count": 9, [STYLE]: "theme.json" } }, user: doc({ "@acme/tools:count": 3, [STYLE]: "@acme/brand:bold" }) }),
      person,
    );
    expect(r.values["@acme/tools:count"]).toMatchObject({ value: 1, layer: "managed", locked: true });
    expect(r.values[STYLE]).toMatchObject({ value: null, layer: "managed", locked: true });
    expect(r.ignored).toEqual(
      expect.arrayContaining([
        { layer: "managed", key: "@acme/tools:count", reason: "invalidValue" },
        { layer: "managed", key: STYLE, reason: "invalidValue" },
      ]),
    );
    // A valid lock is the value, as before.
    const ok = resolveValues(snapshot({ packs: [tools], managed: { values: { "@acme/tools:count": 4 } } }), person);
    expect(ok.values["@acme/tools:count"]).toMatchObject({ value: 4, layer: "managed", locked: true });
    expect(ok.ignored).toEqual([]);
  });

  test("project_malformed_ref_ignored: a bare non-name, an empty string or a malformed id never beats a valid layer", () => {
    for (const bad of ["theme.json", "", "@a/b:x", "@con/looks:dark"]) {
      const r = resolveValues(snapshot({ user: doc({ "ui.theme": "@acme/brand:dark" }), project: { trusted: { values: { "ui.theme": bad } } } }), person);
      expect(r.values["ui.theme"], bad).toMatchObject({ value: "@acme/brand:dark", layer: "user" });
      expect(r.ignored, bad).toContainEqual({ layer: "project", key: "ui.theme", reason: "invalidValue" });
    }
  });

  test("person_layer_values_checked_too: an invalid kernel value at user is ignored", () => {
    const r = resolveValues(snapshot({ server: doc({ "ui.theme": "@acme/brand:dark" }), user: doc({ "ui.theme": "theme.json" }, ["@acme/brand:a", "@acme/brand:a"]) }), person);
    expect(r.values["ui.theme"]).toMatchObject({ value: "@acme/brand:dark", layer: "server" });
    expect(r.ignored).toEqual(
      expect.arrayContaining([
        { layer: "user", key: "ui.theme", reason: "invalidValue" },
        { layer: "user", key: "profiles.active", reason: "invalidValue" },
      ]),
    );
  });

  test("setting_bounds: safe-integer limits, min, number range, lone surrogates", () => {
    const tools = pack("@acme/tools", [
      typed("big", { type: "int", default: 0 }),
      typed("count", { type: "int", min: 2, max: 5, default: 3 }),
      typed("gain", { type: "number", min: -1, max: 1, default: 0 }),
      typed("label", { type: "string", maxLength: 4, default: "x" }),
    ]);
    const at = (values: Record<string, unknown>) => resolveValues(snapshot({ packs: [tools], user: doc(values) }), person);
    for (const v of [Number.MAX_SAFE_INTEGER, Number.MIN_SAFE_INTEGER]) expect(at({ "@acme/tools:big": v }).values["@acme/tools:big"]).toMatchObject({ value: v, layer: "user" });
    for (const v of [Number.MAX_SAFE_INTEGER + 1, Number.MIN_SAFE_INTEGER - 1]) expect(at({ "@acme/tools:big": v }).values["@acme/tools:big"]).toMatchObject({ value: 0, layer: "plugin" });
    expect(at({ "@acme/tools:count": 1 }).values["@acme/tools:count"]).toMatchObject({ value: 3, layer: "plugin" });
    expect(at({ "@acme/tools:count": 2 }).values["@acme/tools:count"]).toMatchObject({ value: 2, layer: "user" });
    expect(at({ "@acme/tools:gain": 1.5 }).values["@acme/tools:gain"]).toMatchObject({ value: 0, layer: "plugin" });
    expect(at({ "@acme/tools:gain": -1 }).values["@acme/tools:gain"]).toMatchObject({ value: -1, layer: "user" });
    for (const lone of ["\ud800", "a\udc00", "\udfff\ud800"]) {
      expect(at({ "@acme/tools:label": lone }).ignored, JSON.stringify(lone)).toContainEqual({ layer: "user", key: "@acme/tools:label", reason: "invalidValue" });
    }
    expect(at({ "@acme/tools:label": "😀ab" }).values["@acme/tools:label"]).toMatchObject({ value: "😀ab", layer: "user" });
  });
});

describe("provider defaults are contribution ids (Task 8 decision)", () => {
  test("provider_value_checked_at_every_layer: a plugin id is no provider; an invalid lock locks at the default", () => {
    const r = resolveValues(
      snapshot({
        server: doc({ "defaults.provider.transcribe:en": "@acme/asr:fast" }),
        user: doc({ "defaults.provider.transcribe:en": "@acme/asr", "defaults.provider.generate:image": { provider: "@acme/gen:p", model: "" } }),
        managed: { values: { "defaults.provider.matte": "@corp/matte" } },
        local: doc({ "defaults.provider.matte": "@acme/matte:fast" }),
      }),
      person,
    );
    expect(r.values["defaults.provider.transcribe:en"]).toMatchObject({ value: "@acme/asr:fast", layer: "server" });
    // Set nowhere validly: listed only when asked for, at the kernel.
    expect(r.values["defaults.provider.generate:image"]).toBeUndefined();
    expect(resolveValues(snapshot({ user: doc({ "defaults.provider.generate:image": { provider: "@acme/gen:p", model: "" } }) }), { ...person, keys: ["defaults.provider.generate:image"] }).values["defaults.provider.generate:image"]).toMatchObject({ value: null, layer: "kernel" });
    expect(r.values["defaults.provider.matte"]).toMatchObject({ value: null, layer: "managed", locked: true });
    expect(r.ignored).toEqual(
      expect.arrayContaining([
        { layer: "user", key: "defaults.provider.transcribe:en", reason: "invalidValue" },
        { layer: "user", key: "defaults.provider.generate:image", reason: "invalidValue" },
        { layer: "managed", key: "defaults.provider.matte", reason: "invalidValue" },
      ]),
    );
  });
});

describe("third review (Task 8)", () => {
  test("bare_provider_name_refused: a provider default is a qualified contribution id, at every layer and for locks", () => {
    const r = resolveValues(
      snapshot({
        server: doc({ "defaults.provider.matte": "@acme/matte:fast" }),
        user: doc({ "defaults.provider.matte": "fast", "defaults.provider.generate:image": { provider: "fast", model: "m" } }),
        managed: { values: { "defaults.provider.transcribe:en": "fast" } },
      }),
      { ...person, keys: ["defaults.provider.matte", "defaults.provider.generate:image", "defaults.provider.transcribe:en"] },
    );
    expect(r.values["defaults.provider.matte"]).toMatchObject({ value: "@acme/matte:fast", layer: "server" });
    expect(r.values["defaults.provider.generate:image"]).toMatchObject({ value: null, layer: "kernel" });
    expect(r.values["defaults.provider.transcribe:en"]).toMatchObject({ value: null, layer: "managed", locked: true });
    expect(r.ignored).toEqual(
      expect.arrayContaining([
        { layer: "user", key: "defaults.provider.matte", reason: "invalidValue" },
        { layer: "user", key: "defaults.provider.generate:image", reason: "invalidValue" },
        { layer: "managed", key: "defaults.provider.transcribe:en", reason: "invalidValue" },
      ]),
    );
  });

  test("model_lone_surrogate_refused: as Rust refuses it when it decodes", () => {
    const lock = { provider: "@acme/gen:p", model: "\ud800" };
    const r = resolveValues(snapshot({ managed: { values: { "defaults.provider.generate:image": lock } }, user: doc({ "defaults.provider.generate:video": lock }) }), {
      ...person,
      keys: ["defaults.provider.generate:image", "defaults.provider.generate:video"],
    });
    expect(r.values["defaults.provider.generate:image"]).toMatchObject({ value: null, layer: "managed", locked: true });
    expect(r.values["defaults.provider.generate:video"]).toMatchObject({ value: null, layer: "kernel" });
    expect(r.ignored).toEqual(
      expect.arrayContaining([
        { layer: "managed", key: "defaults.provider.generate:image", reason: "invalidValue" },
        { layer: "user", key: "defaults.provider.generate:video", reason: "invalidValue" },
      ]),
    );
  });

  test("profiles_active_only_under_profiles: an entry under values is ignored misplacedKey in every layer", () => {
    const local = { profiles: { active: ["@acme/brand:a"] }, values: { "profiles.active": ["@acme/brand:b"], "ui.theme": "@acme/brand:dark" } };
    const r = resolveValues(snapshot({ local, user: doc({ "profiles.active": ["@acme/brand:c"] }), server: doc({ "profiles.active": [] }) }), person);
    expect(r.values["profiles.active"]).toMatchObject({ value: ["@acme/brand:a"], layer: "local" });
    expect(r.values["ui.theme"]).toMatchObject({ value: "@acme/brand:dark", layer: "local" });
    for (const layer of ["local", "user", "server"]) expect(r.ignored).toContainEqual({ layer, key: "profiles.active", reason: "misplacedKey" });
  });

  test("a_server_wide_read_never_sees_the_project_layer", () => {
    const s = snapshot({
      user: doc({ [TEMPLATE]: "@aa/bb:user" }),
      project: { trusted: { values: { [TEMPLATE]: "@aa/bb:project" }, profile: "@acme/brand:p" } },
      packs: [pack("@acme/brand", [], [profile("p", { [STYLE]: "@aa/bb:named" })])],
    });
    const wide = resolveValues(s, { audience: "person" });
    expect(wide.values[TEMPLATE]).toMatchObject({ value: "@aa/bb:user", layer: "user" });
    expect(wide.values[STYLE]).toMatchObject({ layer: "kernel" });
    expect(resolveValues(s, person).values[TEMPLATE]).toMatchObject({ value: "@aa/bb:project", layer: "project" });
  });
});

// Personal keys (sub-project 9 Task 46, plan decision P6): a person's own interface values apply
// from the `user` layer's own values and from nowhere else.
describe("resolveValues: personal keys", () => {
  const LOCALE = "ui.locale";
  const unset = { value: null, layer: "kernel", overrides: [] };

  test("a_personal_value_applies_from_the_user_layer", () => {
    const r = resolveValues(snapshot({ user: doc({ [LOCALE]: "pt-BR" }) }), person);
    expect(r.values[LOCALE]).toEqual({ value: "pt-BR", layer: "user", overrides: [] });
    expect(r.ignored).toEqual([]);
  });

  test.each([
    ["the server layer", { server: doc({ [LOCALE]: "de" }) }, { layer: "server", key: LOCALE, reason: "notInScope" }],
    ["a project's local layer", { local: doc({ [LOCALE]: "de" }) }, { layer: "local", key: LOCALE, reason: "notInScope" }],
    ["a trusted project file", { project: { trusted: { values: { [LOCALE]: "de" } } } }, { layer: "project", key: LOCALE, reason: "notProjectSettable" }],
    ["a plugin's profile", { packs: [pack("@acme/brand", [], [profile("p", { [LOCALE]: "de" })])], activeProfiles: [on("@acme/brand:p")] }, { layer: "plugin", key: LOCALE, profile: "@acme/brand:p", reason: "notInScope" }],
    ["the person's own profile", { packs: [own("user", [profile("mine", { [LOCALE]: "de" })])], activeProfiles: [on("@local/user:mine")] }, { layer: "user", key: LOCALE, profile: "@local/user:mine", reason: "notInScope" }],
  ] as const)("a_personal_value_is_never_carried_by: %s", (_name, over, ignored) => {
    const r = resolveValues(snapshot(over as Partial<Snapshot>), person);
    expect(r.values[LOCALE]).toEqual(unset);
    expect(r.ignored).toEqual([ignored]);
  });

  test("an_oversize_personal_value_in_the_file_is_ignored", () => {
    const max = 32 * 1024;
    // The cap counts the value as its file holds it: JSON indented by two spaces.
    const fits = { pad: "x".repeat(max - JSON.stringify({ pad: "" }, null, 2).length) };
    const over = { pad: `${fits.pad}x` };
    expect(resolveValues(snapshot({ user: doc({ "ui.arrangements": fits }) }), person).values["ui.arrangements"]?.layer).toBe("user");
    const r = resolveValues(snapshot({ user: doc({ "ui.arrangements": over }) }), person);
    expect(r.values["ui.arrangements"]).toEqual(unset);
    expect(r.ignored).toEqual([{ layer: "user", key: "ui.arrangements", reason: "tooLarge" }]);
  });

  test("an_agent_never_reads_a_personal_value", () => {
    const r = resolveValues(snapshot({ user: doc({ [LOCALE]: "pt-BR", "ui.arrangements": { Edit: {} } }) }), agent);
    expect(Object.keys(r.values).filter((k) => k === LOCALE || k === "ui.arrangements")).toEqual([]);
    expect(resolveValues(snapshot({ user: doc({ [LOCALE]: "pt-BR" }) }), { ...agent, keys: [LOCALE] }).values).toEqual({});
  });
});

