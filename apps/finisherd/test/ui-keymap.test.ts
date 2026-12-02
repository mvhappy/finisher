// End-to-end consumer test of 8I's class-V key `ui.keymap` (`customise/resolve.ts`) wired into
// 8K Task 11's pure keybinding resolver (`@finisher/contracts` `resolveUiKeys`).
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import { lookupBinding, resolveUiKeys, type PluginUiKeyContribution } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import { resolveValues } from "../src/customise/resolve.ts";
import type { Snapshot } from "../src/customise/types.ts";

function snapshot(over: Partial<Snapshot> = {}): Snapshot {
  return { kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [], ...over };
}

const PLUGINS: ReadonlyArray<PluginUiKeyContribution> = [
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

describe("ui.keymap through 8I value resolver", () => {
  test("user_and_local_select_keymap_and_project_is_ignored", () => {
    // A trusted project file CANNOT set `ui.keymap` (`projectSettable: false`).
    const proj = resolveValues(
      snapshot({
        user: { values: { "ui.keymap": "@acme/keys:premiere" } },
        project: { trusted: { values: { "ui.keymap": "@acme/keys:capcut" } } },
      }),
      { projectId: "p1", keys: ["ui.keymap"], audience: "person" },
    );
    expect(proj.ignored).toContainEqual({ layer: "project", key: "ui.keymap", reason: "notProjectSettable" });
    expect(proj.values["ui.keymap"]?.layer).toBe("user");

    const fromUser = resolveUiKeys({ plugins: PLUGINS, keymapSelection: proj.values["ui.keymap"] });
    expect(fromUser.conflicts).toEqual([]);
    expect(fromUser.keymap).toEqual({ selected: "@acme/keys:premiere", requested: "@acme/keys:premiere", layer: "user" });
    expect(lookupBinding(fromUser, "space")?.target).toEqual({ kind: "action", action: "transport.stop" });

    // `local` overrides `user`.
    const loc = resolveValues(
      snapshot({
        user: { values: { "ui.keymap": "@acme/keys:premiere" } },
        local: { values: { "ui.keymap": "@acme/keys:capcut" } },
      }),
      { projectId: "p1", keys: ["ui.keymap"], audience: "person" },
    );
    const fromLocal = resolveUiKeys({ plugins: PLUGINS, keymapSelection: loc.values["ui.keymap"] });
    expect(fromLocal.keymap).toEqual({ selected: "@acme/keys:capcut", requested: "@acme/keys:capcut", layer: "local" });
    expect(lookupBinding(fromLocal, "space")?.target).toEqual({ kind: "action", action: "timeline.clip.split" });

    // Unknown ref resolved by 8I leaves host keymap and lists a conflict.
    const unk = resolveValues(
      snapshot({ user: { values: { "ui.keymap": "@acme/keys:gone" } } }),
      { keys: ["ui.keymap"], audience: "person" },
    );
    const fromUnk = resolveUiKeys({ plugins: PLUGINS, keymapSelection: unk.values["ui.keymap"] });
    expect(fromUnk.keymap).toEqual({ requested: "@acme/keys:gone", layer: "user", fallback: "unknownRef" });
    expect(lookupBinding(fromUnk, "space")?.target).toEqual({ kind: "action", action: "transport.play" });
    expect(fromUnk.conflicts).toContainEqual(expect.objectContaining({ reason: "keymapUnknown", ref: "@acme/keys:gone" }));
  });
});
