// The value resolver's class-V rules (8I Task 5's contract, as far as 8K Task 4 needs it): the
// kernel keys over `server < user < folder < project < local`, `managed` as a ceiling, a trusted
// project's file limited to `projectSettable` keys.

import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import { describe, expect, test } from "vitest";
import { resolveValues } from "../src/customise/resolve.ts";
import type { Snapshot } from "../src/customise/types.ts";

const person = { principal: { human: true } } as const;

function snapshot(over: Partial<Snapshot> = {}): Snapshot {
  return { kernel: KERNEL_KEYS, server: {}, user: {}, managed: {}, ...over };
}

describe("customise value resolver", () => {
  test("empty_snapshot_is_kernel_defaults", () => {
    const { values, ignored } = resolveValues(snapshot(), person);
    expect(ignored).toEqual([]);
    for (const row of KERNEL_KEYS.filter((r) => r.param === undefined)) {
      expect(values[row.name]).toEqual({ value: row.default, layer: "kernel", overrides: [] });
    }
    // A parameterised row has no value until a layer sets one of its keys.
    expect(Object.keys(values).some((k) => k.startsWith("defaults.provider."))).toBe(false);
  });

  test("local_beats_project_beats_user_beats_server", () => {
    const key = "defaults.export.template";
    const all = snapshot({
      server: { values: { [key]: "@a/p:server" } },
      user: { values: { [key]: "@a/p:user" } },
      project: { trusted: { values: { [key]: "@a/p:project" } } },
      local: { values: { [key]: "@a/p:local" } },
    });
    const ask = { ...person, projectId: "p1", keys: [key] };
    expect(resolveValues(all, ask).values[key]).toEqual({
      value: "@a/p:local",
      layer: "local",
      overrides: [
        { layer: "project", value: "@a/p:project" },
        { layer: "user", value: "@a/p:user" },
        { layer: "server", value: "@a/p:server" },
        { layer: "kernel", value: null },
      ],
    });
    const { local: _, ...noLocal } = all;
    expect(resolveValues(noLocal, ask).values[key]?.layer).toBe("project");
    expect(resolveValues({ ...noLocal, project: { trusted: null } }, ask).values[key]?.layer).toBe("user");
    // The project layer is read only for a request naming a project.
    expect(resolveValues(noLocal, { ...person, keys: [key] }).values[key]?.layer).toBe("user");
  });

  test("folder_layer_never_read", () => {
    const s = snapshot({ user: { values: { "ui.theme": "@a/p:user" } }, folder: { values: { "ui.theme": "@a/p:folder", "ui.nonsense": 1 } } });
    const { values, ignored } = resolveValues(s, { ...person, keys: ["ui.theme"] });
    expect(values["ui.theme"]?.layer).toBe("user");
    expect(ignored).toEqual([]);
  });

  test("project_applies_project_settable_only", () => {
    const s = snapshot({
      user: { values: { "ui.keymap": "@a/p:mine" } },
      project: { trusted: { values: { "ui.keymap": "@a/p:theirs", "ui.layout": "@a/p:edit", "defaults.qa.profile": "@a/p:strict" } } },
    });
    const { values, ignored } = resolveValues(s, { ...person, projectId: "p1" });
    expect(values["ui.keymap"]).toMatchObject({ value: "@a/p:mine", layer: "user" });
    expect(values["defaults.qa.profile"]).toMatchObject({ value: null, layer: "kernel" });
    expect(values["ui.layout"]).toMatchObject({ value: "@a/p:edit", layer: "project" });
    expect(ignored).toEqual([
      { layer: "project", key: "ui.keymap", reason: "notProjectSettable" },
      { layer: "project", key: "defaults.qa.profile", reason: "notProjectSettable" },
    ]);
  });

  test("unknown_keys_listed_in_their_layer", () => {
    const s = snapshot({
      server: { values: { "ui.nonsense": 1 } },
      user: { values: { "defaults.provider.teleport": "@a/p:x" } },
      managed: { values: { "made.up": true } },
    });
    expect(resolveValues(s, person).ignored).toEqual([
      { layer: "server", key: "ui.nonsense", reason: "unknownKey" },
      { layer: "user", key: "defaults.provider.teleport", reason: "unknownKey" },
      { layer: "managed", key: "made.up", reason: "unknownKey" },
    ]);
  });

  test("capability_keys_resolve_through_their_row", () => {
    const key = "defaults.provider.transcribe:en";
    const s = snapshot({ server: { values: { [key]: "@a/p:whisper" } }, user: { values: { [key]: "@a/p:parakeet" } } });
    expect(resolveValues(s, { ...person, keys: [key] }).values[key]).toEqual({
      value: "@a/p:parakeet",
      layer: "user",
      overrides: [{ layer: "server", value: "@a/p:whisper" }],
    });
    // Guarded: a project's file never sets it.
    const fromProject = snapshot({ project: { trusted: { values: { [key]: "@a/p:x" } } } });
    const r = resolveValues(fromProject, { ...person, projectId: "p1", keys: [key] });
    expect(r.values[key]).toBeUndefined();
    expect(r.ignored).toEqual([{ layer: "project", key, reason: "notProjectSettable" }]);
  });

  test("managed_lock_wins_and_marks_locked", () => {
    const s = snapshot({
      user: { values: { "ui.theme": "@a/p:user" } },
      local: { values: { "ui.theme": "@a/p:local" } },
      managed: { values: { "ui.theme": "@corp/brand:house" } },
    });
    expect(resolveValues(s, { ...person, keys: ["ui.theme"] }).values["ui.theme"]).toEqual({
      value: "@corp/brand:house",
      layer: "managed",
      locked: true,
      overrides: [
        { layer: "local", value: "@a/p:local" },
        { layer: "user", value: "@a/p:user" },
        { layer: "kernel", value: null },
      ],
    });
  });

  test("agent_view_filters_keys_and_provenance", () => {
    const s = snapshot({
      user: { values: { "ui.theme": "@a/p:user", "defaults.export.template": "@a/p:tall" } },
      project: { trusted: { values: { "ui.keymap": "@a/p:x" } } },
    });
    const { values, ignored } = resolveValues(s, { projectId: "p1", principal: { human: false } });
    expect(values["ui.theme"]).toBeUndefined();
    expect(values["defaults.export.template"]).toEqual({ value: "@a/p:tall", layer: "user" });
    // `ui.keymap` is not agent-visible: its ignored entry is not either.
    expect(ignored).toEqual([]);
  });

  test("defaults_are_copies", () => {
    const first = resolveValues(snapshot(), { ...person, keys: ["profiles.active"] }).values["profiles.active"];
    (first?.value as string[]).push("@a/p:changed");
    const row = KERNEL_KEYS.find((r) => r.name === "profiles.active");
    expect(row?.default).toEqual([]);
    expect(resolveValues(snapshot(), { ...person, keys: ["profiles.active"] }).values["profiles.active"]?.value).toEqual([]);
  });
});
