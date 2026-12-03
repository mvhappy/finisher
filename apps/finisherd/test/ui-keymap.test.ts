// End-to-end consumer test of 8I's class-V key `ui.keymap` (`customise/resolve.ts`) and 8I's name
// resolver (`customise/names.ts`) wired into 8K Task 11's pure keybinding resolver.
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import { lookupBinding, type PluginUiKeyContribution } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import { resolveValues } from "../src/customise/resolve.ts";
import type { Snapshot } from "../src/customise/types.ts";
import { resolveUiKeysFromSnapshot } from "../src/plugins/ui/keymap.ts";

function snapshot(over: Partial<Snapshot> = {}): Snapshot {
  return { kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [], ...over };
}

const PLUGINS: ReadonlyArray<PluginUiKeyContribution> = [
  {
    pluginId: "@local/user",
    layer: "user",
    keymaps: [
      {
        name: "editing",
        title: "keymap.editing",
        extends: "default",
        bindings: [{ chord: "space", action: "transport.stepForward" }],
      },
    ],
  },
  {
    pluginId: "@acme/keys",
    layer: "plugin",
    keymaps: [
      {
        name: "premiere",
        title: "keymap.premiere",
        extends: "default",
        bindings: [{ chord: "space", action: "transport.stop" }],
      },
      {
        name: "capcut",
        title: "keymap.capcut",
        extends: "default",
        bindings: [{ chord: "space", action: "timeline.clip.split" }],
      },
    ],
  },
];

const SNAPSHOT_PACKS: Snapshot["packs"] = [
  {
    id: "@local/user",
    home: "user",
    person: true,
    definitions: { keymap: ["editing"] },
    settings: [],
    profiles: [],
  },
  {
    id: "@acme/keys",
    home: "plugin",
    definitions: { keymap: ["premiere", "capcut"] },
    settings: [],
    profiles: [],
  },
];

describe("ui.keymap through 8I value and name resolvers", () => {
  test("user_and_local_select_keymap_and_project_is_ignored", () => {
    // A trusted project file CANNOT set `ui.keymap` (`projectSettable: false`).
    const projSnap = snapshot({
      packs: SNAPSHOT_PACKS,
      user: { values: { "ui.keymap": "@acme/keys:premiere" } },
      project: { trusted: { values: { "ui.keymap": "@acme/keys:capcut" } } },
    });
    const proj = resolveValues(projSnap, { projectId: "p1", keys: ["ui.keymap"], audience: "person" });
    expect(proj.ignored).toContainEqual({ layer: "project", key: "ui.keymap", reason: "notProjectSettable" });
    expect(proj.values["ui.keymap"]?.layer).toBe("user");

    const fromUser = resolveUiKeysFromSnapshot(projSnap, { projectId: "p1", plugins: PLUGINS });
    expect(fromUser.conflicts).toEqual([]);
    expect(fromUser.keymap).toEqual({ selected: "@acme/keys:premiere", requested: "@acme/keys:premiere", layer: "user" });
    expect(lookupBinding(fromUser, "space")?.target).toEqual({ kind: "action", action: "transport.stop" });

    // `local` overrides `user`.
    const locSnap = snapshot({
      packs: SNAPSHOT_PACKS,
      user: { values: { "ui.keymap": "@acme/keys:premiere" } },
      local: { values: { "ui.keymap": "@acme/keys:capcut" } },
    });
    const fromLocal = resolveUiKeysFromSnapshot(locSnap, { projectId: "p1", plugins: PLUGINS });
    expect(fromLocal.keymap).toEqual({ selected: "@acme/keys:capcut", requested: "@acme/keys:capcut", layer: "local" });
    expect(lookupBinding(fromLocal, "space")?.target).toEqual({ kind: "action", action: "timeline.clip.split" });

    // Unknown ref resolved by 8I leaves host keymap and lists a conflict.
    const unkSnap = snapshot({
      packs: SNAPSHOT_PACKS,
      user: { values: { "ui.keymap": "@acme/keys:gone" } },
    });
    const fromUnk = resolveUiKeysFromSnapshot(unkSnap, { plugins: PLUGINS });
    expect(fromUnk.keymap).toEqual({ requested: "@acme/keys:gone", layer: "user", fallback: "unknownRef" });
    expect(lookupBinding(fromUnk, "space")?.target).toEqual({ kind: "action", action: "transport.play" });
    expect(fromUnk.conflicts).toContainEqual(expect.objectContaining({ reason: "keymapUnknown", ref: "@acme/keys:gone" }));
  });

  test("short_names_and_person_aliases_resolve_through_8i_name_resolver", () => {
    // Person's own `@local/user:editing` selected by short name `"editing"`.
    const ownSnap = snapshot({
      packs: SNAPSHOT_PACKS,
      user: { values: { "ui.keymap": "editing" } },
    });
    const own = resolveUiKeysFromSnapshot(ownSnap, { plugins: PLUGINS });
    expect(own.conflicts).toEqual([]);
    expect(own.keymap).toEqual({ selected: "@local/user:editing", requested: "editing", layer: "user" });
    expect(lookupBinding(own, "space")?.target).toEqual({ kind: "action", action: "transport.stepForward" });

    // Person-defined alias in `user.names.keymap` overrides short name `"editing"` to `@acme/keys:premiere`.
    const aliasSnap = snapshot({
      packs: SNAPSHOT_PACKS,
      user: {
        values: { "ui.keymap": "editing" },
        names: { keymap: { editing: "@acme/keys:premiere" } },
      },
    });
    const aliased = resolveUiKeysFromSnapshot(aliasSnap, { plugins: PLUGINS });
    expect(aliased.conflicts).toEqual([]);
    expect(aliased.keymap).toEqual({ selected: "@acme/keys:premiere", requested: "editing", layer: "user" });
    expect(lookupBinding(aliased, "space")?.target).toEqual({ kind: "action", action: "transport.stop" });

    // Unaliased third-party short name `"premiere"` is NOT reached (fc §4.4) and reports `keymapUnknown` keeping `"premiere"`.
    const unaliasedSnap = snapshot({
      packs: SNAPSHOT_PACKS,
      user: { values: { "ui.keymap": "premiere" } },
    });
    const unaliased = resolveUiKeysFromSnapshot(unaliasedSnap, { plugins: PLUGINS });
    expect(unaliased.keymap).toEqual({ requested: "premiere", layer: "user", fallback: "unknownRef" });
    expect(unaliased.conflicts).toContainEqual(expect.objectContaining({ reason: "keymapUnknown", ref: "premiere" }));
    expect(lookupBinding(unaliased, "space")?.target).toEqual({ kind: "action", action: "transport.play" });
  });

  test("dangling_alias_named_default_reports_its_conflict", () => {
    // Plain `default` is the built-in keymap, answered by 8I's name resolver as a kernel name.
    const plain = resolveUiKeysFromSnapshot(snapshot({ packs: SNAPSHOT_PACKS, user: { values: { "ui.keymap": "default" } } }), { plugins: PLUGINS });
    expect(plain.conflicts).toEqual([]);
    expect(plain.keymap).toEqual({ selected: "default", requested: "default", layer: "user" });

    // A person's alias named `default` wins over the built-in name (fc §4.4 step 1)...
    const aliasUser = (target: string) => ({ values: { "ui.keymap": "default" }, names: { keymap: { default: target } } });
    const live = resolveUiKeysFromSnapshot(snapshot({ packs: SNAPSHOT_PACKS, user: aliasUser("@acme/keys:premiere") }), { plugins: PLUGINS });
    expect(live.keymap).toEqual({ selected: "@acme/keys:premiere", requested: "default", layer: "user" });
    expect(lookupBinding(live, "space")?.target).toEqual({ kind: "action", action: "transport.stop" });

    // ...and a dangling one is refused by 8I: the fallback to the host keymap lists the conflict.
    const dangling = resolveUiKeysFromSnapshot(snapshot({ packs: SNAPSHOT_PACKS, user: aliasUser("@acme/keys:gone") }), { plugins: PLUGINS });
    expect(dangling.keymap).toEqual({ requested: "default", layer: "user", fallback: "unknownRef" });
    expect(dangling.conflicts).toContainEqual(expect.objectContaining({ reason: "keymapUnknown", ref: "default" }));
    expect(lookupBinding(dangling, "space")?.target).toEqual({ kind: "action", action: "transport.play" });
  });
});
