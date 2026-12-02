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
      server: doc({ [TEMPLATE]: "@a/b:server", [STYLE]: "@a/b:s-server" }),
      user: doc({ [TEMPLATE]: "@a/b:user", [STYLE]: "@a/b:s-user" }),
      project: { trusted: { values: { [TEMPLATE]: "@a/b:project" } } },
      local: doc({ [TEMPLATE]: "@a/b:local" }),
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@a/b:local", layer: "local" });
    expect(r.values[STYLE]).toMatchObject({ value: "@a/b:s-user", layer: "user" });
    const { local: _l, ...noLocalSnap } = s;
    const noLocal = resolveValues(noLocalSnap, person);
    expect(noLocal.values[TEMPLATE]).toMatchObject({ value: "@a/b:project", layer: "project" });
    const untrusted = resolveValues({ ...noLocalSnap, project: { trusted: null } }, person);
    expect(untrusted.values[TEMPLATE]).toMatchObject({ value: "@a/b:user", layer: "user" });
  });

  test("folder_layer_never_read", () => {
    const s = snapshot({ user: doc({ [TEMPLATE]: "@a/b:user" }), folder: doc({ [TEMPLATE]: "@a/b:folder", [STYLE]: "@a/b:folder" }) });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@a/b:user", layer: "user", overrides: [] });
    expect(r.values[STYLE]).toMatchObject({ value: null, layer: "kernel" });
    expect(r.ignored).toEqual([]);
  });

  test("explicit_value_beats_same_layer_profile", () => {
    const s = snapshot({
      packs: [own("user", [profile("mine", { [TEMPLATE]: "@a/b:profile", [STYLE]: "@a/b:s-profile" })])],
      user: doc({ [TEMPLATE]: "@a/b:explicit" }),
      activeProfiles: [on("@local/user:mine")],
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toEqual({
      value: "@a/b:explicit",
      layer: "user",
      overrides: [{ layer: "user", value: "@a/b:profile" }],
    });
    expect(r.values[STYLE]).toMatchObject({ value: "@a/b:s-profile", layer: "user", profile: "@local/user:mine" });
  });

  test("later_profile_entry_wins", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("one", { [TEMPLATE]: "@a/b:one", [STYLE]: "@a/b:s-one" }), profile("two", { [TEMPLATE]: "@a/b:two" })])],
      activeProfiles: [on("@acme/brand:one"), on("@acme/brand:two", "local")],
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@a/b:two", layer: "plugin", profile: "@acme/brand:two" });
    expect(r.values[TEMPLATE]?.overrides).toEqual([{ layer: "plugin", value: "@a/b:one" }]);
    expect(r.values[STYLE]).toMatchObject({ value: "@a/b:s-one", profile: "@acme/brand:one" });
    const swapped = resolveValues({ ...s, activeProfiles: [on("@acme/brand:two"), on("@acme/brand:one")] }, person);
    expect(swapped.values[TEMPLATE]).toMatchObject({ value: "@a/b:one", profile: "@acme/brand:one" });
  });

  test("stronger_layer_beats_any_profile", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("loud", { [TEMPLATE]: "@a/b:pack" })]), own("server", [profile("house", { [TEMPLATE]: "@a/b:house" })])],
      user: doc({ [TEMPLATE]: "@a/b:user" }),
      activeProfiles: [on("@acme/brand:loud"), on("@local/server:house")],
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@a/b:user", layer: "user" });
    expect(r.values[TEMPLATE]?.overrides).toEqual([
      { layer: "server", value: "@a/b:house" },
      { layer: "plugin", value: "@a/b:pack" },
    ]);
    // Without the user's value the server's own profile (`@local/server`) beats the pack's.
    const r2 = resolveValues({ ...s, user: {} }, person);
    expect(r2.values[TEMPLATE]).toMatchObject({ value: "@a/b:house", layer: "server", profile: "@local/server:house" });
  });

  test("project_profile_applies_project_settable_only", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("client-x", { [TEMPLATE]: "@a/b:x", [QA]: "@a/b:lax", "ui.theme": "@a/b:dark" })])],
      user: doc({ "ui.theme": "@a/b:light" }),
      project: { trusted: { profile: "@acme/brand:client-x", values: { [STYLE]: "@a/b:s-project" } } },
    });
    const r = resolveValues(s, person);
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@a/b:x", layer: "project", profile: "@acme/brand:client-x" });
    expect(r.values["ui.theme"]).toMatchObject({ value: "@a/b:dark", layer: "project", profile: "@acme/brand:client-x" });
    expect(r.values[QA]).toMatchObject({ value: null, layer: "kernel" });
    expect(r.values[STYLE]).toMatchObject({ value: "@a/b:s-project", layer: "project" });
    expect(r.ignored).toContainEqual({ layer: "project", key: QA, profile: "@acme/brand:client-x", reason: "notProjectSettable" });
    // The project file itself is held to the same rule.
    const own = resolveValues(snapshot({ project: { trusted: { values: { [QA]: "@a/b:lax" } } } }), person);
    expect(own.values[QA]).toMatchObject({ layer: "kernel" });
    expect(own.ignored).toEqual([{ layer: "project", key: QA, reason: "notProjectSettable" }]);
  });

  test("changed_pin_profile_does_not_apply", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("one", { [TEMPLATE]: "@a/b:one" })])],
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
      user: doc({ [QA]: "@a/b:mine" }),
      local: doc({ [QA]: "@a/b:here" }),
      managed: { values: { [QA]: "@corp/qa:strict" } },
    });
    const r = resolveValues(s, person);
    expect(r.values[QA]).toEqual({
      value: "@corp/qa:strict",
      layer: "managed",
      locked: true,
      overrides: [
        { layer: "local", value: "@a/b:here" },
        { layer: "user", value: "@a/b:mine" },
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
      user: doc({ [TEMPLATE]: "@a/b:user", "ui.theme": "@a/b:dark", "@acme/tools:loud": true }),
      managed: { values: { [STYLE]: "@corp/s:house" } },
    });
    const r = resolveValues(s, agent);
    const visible = KERNEL_KEYS.filter((k) => k.agentVisible && k.param === undefined).map((k) => k.name);
    expect(Object.keys(r.values).sort()).toEqual([...visible, "@acme/tools:loud"].sort());
    expect(r.values[TEMPLATE]).toEqual({ value: "@a/b:user", layer: "user" });
    expect(r.values[STYLE]).toEqual({ value: "@corp/s:house", layer: "managed" });
    expect(r.values["@acme/tools:loud"]).toEqual({ value: true, layer: "user" });
    expect(r.ignored).toEqual([]);
    // Asking for a hidden key by name returns nothing for it.
    expect(resolveValues(s, { ...agent, keys: ["ui.theme", "@acme/tools:secret"] }).values).toEqual({});
  });

  test("overrides_listed_in_order", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("p", { [STYLE]: "@a/b:pack" })])],
      server: doc({ [STYLE]: "@a/b:server" }),
      user: doc({ [STYLE]: "@a/b:user" }),
      project: { trusted: { values: { [STYLE]: "@a/b:project" } } },
      local: doc({ [STYLE]: "@a/b:local" }),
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
    const set = resolveValues(snapshot({ user: doc({ "defaults.provider.transcribe:en": { provider: "@a/asr" } }) }), person);
    expect(set.values).not.toBe(a.values);
    expect(set.values["defaults.provider.transcribe:en"]).toMatchObject({ layer: "user" });
  });

  test("managed_only_keys_are_listed_and_unknown_ones_ignored", () => {
    const s = snapshot({ managed: { values: { "defaults.provider.matte": { provider: "@corp/m" }, "no.such": 1 } } });
    const r = resolveValues(s, person);
    expect(r.values["defaults.provider.matte"]).toEqual({ value: { provider: "@corp/m" }, layer: "managed", locked: true, overrides: [] });
    expect(r.ignored).toEqual([{ layer: "managed", key: "no.such", reason: "unknownKey" }]);
  });

  test("profiles_active_is_read_from_the_layer_documents", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", [], [profile("one", { [TEMPLATE]: "@a/b:one" })])],
      user: doc({}, ["@acme/brand:one"]),
      local: doc({}, []),
      activeProfiles: [on("@acme/brand:one")],
    });
    const r = resolveValues(s, person);
    expect(r.values["profiles.active"]).toEqual({ value: [], layer: "local", overrides: [{ layer: "user", value: ["@acme/brand:one"] }, { layer: "kernel", value: [] }] });
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@a/b:one", profile: "@acme/brand:one" });
    // Set alone, an empty list is still the user's choice, not the kernel's.
    const empty = resolveValues(snapshot({ user: doc({}, []) }), person);
    expect(empty.values["profiles.active"]).toMatchObject({ layer: "user" });
  });

  test("callers_cannot_change_the_kernel_defaults", () => {
    const fast = resolveValues(snapshot(), person).values["profiles.active"];
    expect(() => (fast?.value as unknown[]).push("@x/y:z")).toThrow();
    expect(() => (fast?.overrides as Overridden[]).push({ layer: "user", value: 1 })).toThrow();
    const slow = resolveValues(snapshot({ user: doc({ [TEMPLATE]: "@a/b:u" }) }), person).values["profiles.active"];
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

  test("a_server_wide_read_never_sees_the_project_layer", () => {
    const s = snapshot({
      user: doc({ [TEMPLATE]: "@a/b:user" }),
      project: { trusted: { values: { [TEMPLATE]: "@a/b:project" }, profile: "@acme/brand:p" } },
      packs: [pack("@acme/brand", [], [profile("p", { [STYLE]: "@a/b:named" })])],
    });
    const wide = resolveValues(s, { audience: "person" });
    expect(wide.values[TEMPLATE]).toMatchObject({ value: "@a/b:user", layer: "user" });
    expect(wide.values[STYLE]).toMatchObject({ layer: "kernel" });
    expect(resolveValues(s, person).values[TEMPLATE]).toMatchObject({ value: "@a/b:project", layer: "project" });
  });
});
