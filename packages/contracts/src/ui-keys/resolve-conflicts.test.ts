// Per-context conflict model of the keybinding resolver (first-class spec §2.3, §4.5, §5.5; plan
// 8K Task 11): every candidate whose `when` holds contends, condition precedence is settled within
// each pack, and only distinct packs conflict.
import type { Keybinding } from "@finisher/core-types";
import { describe, expect, test } from "vitest";
import { type PluginUiKeyContribution, lookupBinding, matchKey, resolveContextBinding, resolveUiKeys } from "./resolve.ts";

const COUNT = (op: "gt" | "eq", n: number) => ({ [op]: [{ path: "selection.count" }, n] });
const plugin = (pluginId: string, keybindings: Keybinding[], layer: PluginUiKeyContribution["layer"] = "plugin"): PluginUiKeyContribution => ({
  pluginId,
  layer,
  keybindings,
});
const sources = (r: ReturnType<typeof resolveUiKeys>, chord: string, ctx: Record<string, unknown>) =>
  resolveContextBinding(r, chord, ctx as never).conflict?.contenders?.map((c) => c.source);

describe("keybinding conflicts decided in the active context", () => {
  test("unconditional_and_conditional_proposals_from_two_packs_conflict_where_both_match", () => {
    for (const order of [0, 1]) {
      const packs = [
        plugin("@acme/alpha", [{ chord: "j", action: "transport.play" }]),
        plugin("@acme/beta", [{ chord: "j", action: "transport.stop", when: COUNT("eq", 1) }]),
      ];
      const r = resolveUiKeys({ plugins: order === 0 ? packs : packs.reverse() });
      // Neither pack took the chord from the other: no `chordTaken` between proposals.
      expect(r.conflicts).toEqual([]);
      expect(lookupBinding(r, "j", { "selection.count": 0 })?.source).toBe("@acme/alpha");
      expect(lookupBinding(r, "j", { "selection.count": 1 })).toBeUndefined();
      expect(sources(r, "j", { "selection.count": 1 })).toEqual(["@acme/alpha", "@acme/beta"]);
      expect(matchKey(r, "j", { context: { "selection.count": 1 } })).toMatchObject({ to: "ignored", reason: "conflict" });
    }
  });

  test("contested_proposals_still_contend_with_a_third_pack", () => {
    const r = resolveUiKeys({
      plugins: [
        plugin("@acme/alpha", [{ chord: "j", action: "transport.play", when: COUNT("gt", 0) }]),
        plugin("@acme/beta", [{ chord: "j", action: "transport.stop", when: COUNT("gt", 0) }]),
        plugin("@acme/gamma", [{ chord: "j", action: "edit.undo", when: { path: "timeline.focused" } }]),
      ],
    });
    expect(r.conflicts.map((c) => c.reason)).toEqual(["pluginConflict"]);
    expect(r.keybindings.filter((b) => b.chord === "j").map((b) => b.source)).toEqual(["@acme/gamma"]);
    expect(r.contested.map((b) => b.source)).toEqual(["@acme/alpha", "@acme/beta"]);
    const both = { "selection.count": 1, "timeline.focused": true };
    expect(lookupBinding(r, "j", both)).toBeUndefined();
    expect(sources(r, "j", both)).toEqual(["@acme/alpha", "@acme/beta", "@acme/gamma"]);
    expect(sources(r, "j", { "selection.count": 1 })).toEqual(["@acme/alpha", "@acme/beta"]);
    expect(lookupBinding(r, "j", { "timeline.focused": true })?.source).toBe("@acme/gamma");
  });

  test("one_pack_overlapping_conditions_resolve_within_the_pack", () => {
    const r = resolveUiKeys({
      plugins: [
        plugin("@acme/alpha", [
          { chord: "j", action: "transport.play", when: COUNT("gt", 0) },
          { chord: "j", action: "transport.stop", when: COUNT("eq", 1) },
          { chord: "k", action: "transport.play" },
          { chord: "k", action: "transport.stop", when: COUNT("eq", 1) },
        ]),
      ],
    });
    expect(r.conflicts).toEqual([]);
    const at1 = resolveContextBinding(r, "j", { "selection.count": 1 } as never);
    expect(at1.conflict).toBeUndefined();
    expect(at1.binding?.source).toBe("@acme/alpha");
    expect(lookupBinding(r, "j", { "selection.count": 2 })?.target).toEqual({ kind: "action", action: "transport.play" });
    // A conditional binding beats the same pack's unconditional one where it holds.
    expect(lookupBinding(r, "k", { "selection.count": 1 })?.target).toEqual({ kind: "action", action: "transport.stop" });
    expect(lookupBinding(r, "k", { "selection.count": 0 })?.target).toEqual({ kind: "action", action: "transport.play" });
  });

  test("exact_duplicates_within_a_pack_are_duplicate_keybinding_not_a_plugin_conflict", () => {
    for (const layer of ["bundled", "plugin"] as const) {
      const r = resolveUiKeys({
        plugins: [
          plugin("@acme/alpha", [
            { chord: "j", action: "transport.play" },
            { chord: "j", action: "transport.stop" },
          ], layer),
        ],
      });
      expect(r.conflicts).toEqual([
        expect.objectContaining({ reason: "duplicateKeybinding", layer, source: "@acme/alpha", chord: "j" }),
      ]);
      expect(lookupBinding(r, "j")).toBeUndefined();
    }
  });

  test("local_user_pack_rebinds_reserved_chords_workspace_and_keymaps_cannot", () => {
    const own = resolveUiKeys({
      plugins: [plugin("@local/user", [{ chord: "shift+mod+p", action: "transport.stop" }], "user")],
    });
    expect(own.conflicts).toEqual([]);
    expect(lookupBinding(own, "mod+shift+p")).toMatchObject({
      source: "@local/user",
      layer: "user",
      reserved: true,
      target: { kind: "action", action: "transport.stop" },
    });

    const workspace = resolveUiKeys({
      plugins: [plugin("@local/server", [{ chord: "mod+shift+p", action: "transport.stop" }], "server")],
    });
    expect(workspace.conflicts.map((c) => `${c.reason}:${c.source}`)).toEqual(["reservedChord:@local/server"]);
    expect(lookupBinding(workspace, "mod+shift+p")?.target).toEqual({ kind: "action", action: "shell.palette" });

    const keymap = resolveUiKeys({
      plugins: [
        {
          pluginId: "@local/user",
          layer: "user",
          keymaps: [{ name: "mine", title: "keymap.mine", extends: "default", bindings: [{ chord: "mod+shift+p", action: "transport.stop" }] }],
        },
      ],
      keymapSelection: { value: "@local/user:mine", layer: "user" },
    });
    expect(keymap.conflicts.map((c) => c.reason)).toEqual(["reservedChord"]);
    expect(lookupBinding(keymap, "mod+shift+p")?.target).toEqual({ kind: "action", action: "shell.palette" });
  });

  test("bundled_proposals_contend_per_context_before_they_take_chords", () => {
    // One bundled pack: its conditional binding wins over its own unconditional one where it holds.
    const one = resolveUiKeys({
      plugins: [
        plugin("@finisher/keys", [
          { chord: "j", action: "transport.play" },
          { chord: "j", action: "edit.undo", when: COUNT("eq", 1) },
        ], "bundled"),
      ],
    });
    expect(one.conflicts).toEqual([]);
    expect(lookupBinding(one, "j", { "selection.count": 1 })?.target).toEqual({ kind: "action", action: "edit.undo" });
    expect(lookupBinding(one, "j", { "selection.count": 0 })?.target).toEqual({ kind: "action", action: "transport.play" });

    // Two bundled packs: both apply at count 1, so neither dispatches there.
    for (const order of [0, 1]) {
      const packs = [
        plugin("@finisher/play", [{ chord: "j", action: "transport.play" }], "bundled"),
        plugin("@finisher/undo", [{ chord: "j", action: "edit.undo", when: COUNT("eq", 1) }], "bundled"),
      ];
      const two = resolveUiKeys({ plugins: order === 0 ? packs : packs.reverse() });
      expect(two.conflicts).toEqual([]);
      expect(lookupBinding(two, "j", { "selection.count": 1 })).toBeUndefined();
      expect(sources(two, "j", { "selection.count": 1 })).toEqual(["@finisher/play", "@finisher/undo"]);
      expect(lookupBinding(two, "j", { "selection.count": 0 })?.source).toBe("@finisher/play");
    }

    // Accepted bundled proposals are still the base an installed plugin's proposal is refused on.
    const taken = resolveUiKeys({
      plugins: [
        plugin("@finisher/play", [{ chord: "j", action: "transport.play" }], "bundled"),
        plugin("@acme/alpha", [{ chord: "j", action: "transport.stop", when: COUNT("eq", 1) }]),
      ],
    });
    expect(taken.conflicts.map((c) => `${c.reason}:${c.source}:${c.winner?.source}`)).toEqual(["chordTaken:@acme/alpha:@finisher/play"]);
  });

  test("only_the_local_user_pack_rebinds_reserved_chords_in_the_user_layer", () => {
    const r = resolveUiKeys({
      plugins: [plugin("@acme/keys", [{ chord: "mod+shift+p", action: "transport.stop" }], "user")],
    });
    expect(r.conflicts.map((c) => `${c.reason}:${c.source}`)).toEqual(["reservedChord:@acme/keys"]);
    expect(lookupBinding(r, "mod+shift+p")?.target).toEqual({ kind: "action", action: "shell.palette" });
  });

  test("a_failed_lookup_of_default_is_not_the_built_in_keymap", () => {
    const r = resolveUiKeys({ keymapSelection: { value: "default", layer: "user" }, resolveKeymapName: () => null });
    expect(r.keymap).toEqual({ requested: "default", layer: "user", fallback: "unknownRef" });
    expect(r.conflicts).toEqual([expect.objectContaining({ reason: "keymapUnknown", ref: "default" })]);
    const ok = resolveUiKeys({ keymapSelection: { value: "default", layer: "user" }, resolveKeymapName: () => "default" });
    expect(ok.conflicts).toEqual([]);
    expect(ok.keymap).toEqual({ selected: "default", requested: "default", layer: "user" });
  });
});
