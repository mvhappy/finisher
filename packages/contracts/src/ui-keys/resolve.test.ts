// Pure menu and keybinding resolver with `whileInPanel` (first-class spec §4.2, §4.3, §4.5,
// §5.5, §5.16; plan 8K Task 11).
import { describe, expect, test } from "vitest";
import { UI_TABLES } from "../generated/ui-tables.ts";
import { SEED_SHELL_ACTIONS, defaultKernelKeybindings, lookupShellAction } from "./actions.ts";
import {
  CHORD_KEYS,
  CHORD_MODIFIERS,
  MENU_LOCATIONS,
  PANEL_ESCAPE_CHORD,
  RESERVED_CHORDS,
  TOOLBAR_ZONES,
  TRUST_ACTIONS,
  canonicalizeChord,
  isMenuLocation,
  isReservedChord,
  isTrustAction,
  parseChord,
} from "./chords.ts";
import {
  type LayerKeybindings,
  type PluginUiKeyContribution,
  type ResolveUiKeysInput,
  lookupBinding,
  matchKey,
  resolveUiKeys,
} from "./resolve.ts";

describe("chords and seed action tables", () => {
  test("tables_come_from_generated_export", () => {
    expect(CHORD_MODIFIERS).toBe(UI_TABLES.chordModifiers);
    expect(CHORD_KEYS).toBe(UI_TABLES.chordKeys);
    expect(RESERVED_CHORDS).toBe(UI_TABLES.reservedChords);
    expect(PANEL_ESCAPE_CHORD).toBe(UI_TABLES.panelEscapeChord);
    expect(TRUST_ACTIONS).toBe(UI_TABLES.trustActions);
    expect(MENU_LOCATIONS).toBe(UI_TABLES.menuLocations);
    expect(TOOLBAR_ZONES).toBe(UI_TABLES.toolbarZones);
  });

  test("chord_parsing_and_canonicalisation", () => {
    const parsed = parseChord("alt+shift+mod+k");
    expect(parsed.ok).toBe(true);
    if (parsed.ok) {
      expect(parsed.chord.modifiers).toEqual(["mod", "shift", "alt"]);
      expect(parsed.chord.key).toBe("k");
      expect(parsed.chord.canonical).toBe("mod+shift+alt+k");
    }
    expect(canonicalizeChord("shift+mod+p")).toBe("mod+shift+p");
    expect(isReservedChord("shift+mod+p")).toBe(true);
    expect(isReservedChord("escape")).toBe(true);
    expect(isReservedChord("mod+h")).toBe(false);
    expect(isReservedChord("mod+k")).toBe(false);

    for (const bad of ["", " ", "mod+ k", "mod++k", "ctrl+k", "cmd+k", "mod+mod+k", "mod+unknown"]) {
      expect(parseChord(bad).ok, bad).toBe(false);
      expect(canonicalizeChord(bad), bad).toBeNull();
    }

    expect(isTrustAction("trust")).toBe(true);
    expect(isTrustAction("trust.approve")).toBe(true);
    expect(isTrustAction("trust.custom")).toBe(true);
    expect(isTrustAction("trusted.action")).toBe(false);
    expect(isTrustAction("transport.play")).toBe(false);

    expect(isMenuLocation("palette")).toBe(true);
    expect(isMenuLocation("context:item")).toBe(true);
    expect(isMenuLocation("toolbar:timeline")).toBe(true);
    expect(isMenuLocation("toolbar:bogus")).toBe(false);
    expect(isMenuLocation("bogus")).toBe(false);
  });

  test("seed_actions_cover_spec_5_16_and_valid_invariants", () => {
    // fc §5.16 names transport, undo, redo, save, escape, palette as host actions.
    const requiredHost = [
      { id: "transport.play", writes: false },
      { id: "edit.undo", writes: true },
      { id: "edit.redo", writes: true },
      { id: "project.save", writes: true },
      { id: "shell.escape", writes: false },
      { id: "shell.palette", writes: false },
    ] as const;
    for (const req of requiredHost) {
      const act = lookupShellAction(req.id);
      expect(act, req.id).toBeDefined();
      expect(act?.whileInPanel, req.id).toBe("host");
      expect(act?.writes, req.id).toBe(req.writes);
    }

    const icons = new Set(UI_TABLES.icons);
    const seenIds = new Set<string>();
    for (const act of SEED_SHELL_ACTIONS) {
      expect(seenIds.has(act.id), `duplicate ${act.id}`).toBe(false);
      seenIds.add(act.id);
      expect(isTrustAction(act.id), act.id).toBe(false);
      expect(act.title.length, act.id).toBeGreaterThan(0);
      if (act.icon !== undefined) expect(icons.has(act.icon), `${act.id} icon ${act.icon}`).toBe(true);
      if (act.defaultChord !== undefined) {
        expect(canonicalizeChord(act.defaultChord), `${act.id} chord`).toBe(act.defaultChord);
      }
    }
    expect(defaultKernelKeybindings().length).toBeGreaterThan(0);
  });
});

describe("menu and keybinding resolver (8K Task 11)", () => {
  test("plugin_fills_free_chords_only", () => {
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/fx",
          layer: "plugin",
          keybindings: [
            // Free chord -> applied.
            { chord: "mod+shift+k", command: "glow" },
            // Already taken by kernel (`space` -> `transport.play`) -> refused.
            { chord: "space", command: "glow" },
            // Already taken by kernel non-reserved app-menu convention (`mod+h`) -> refused.
            { chord: "mod+h", command: "glow" },
            // Conditional proposal on an unconditionally taken kernel chord (`space`) -> refused (Decision C3).
            { chord: "space", command: "glow", when: { gt: [{ path: "selection.count" }, 0] } },
          ],
          commands: [{ name: "glow", title: "Apply Glow", writes: true }],
        },
        // Two plugins proposing the same free chord (`mod+j`) -> BOTH stay unbound and conflict is listed.
        {
          pluginId: "@acme/alpha",
          layer: "plugin",
          commands: [{ name: "run", title: "Alpha Run", writes: false }],
          keybindings: [{ chord: "mod+j", command: "run" }],
        },
        {
          pluginId: "@acme/beta",
          layer: "plugin",
          commands: [{ name: "go", title: "Beta Go", writes: false }],
          keybindings: [{ chord: "mod+j", command: "go" }],
        },
      ],
    });

    const glow = resolved.keybindings.find((b) => b.chord === "mod+shift+k");
    expect(glow).toBeDefined();
    expect(glow?.target).toEqual({ kind: "command", command: "plugin:@acme/fx/glow" });
    expect(glow?.layer).toBe("plugin");
    expect(glow?.source).toBe("@acme/fx");

    // Kernel bindings untouched.
    const spaceBindings = resolved.keybindings.filter((b) => b.chord === "space");
    expect(spaceBindings).toHaveLength(1);
    expect(spaceBindings[0]?.target).toEqual({ kind: "action", action: "transport.play" });
    expect(spaceBindings[0]?.layer).toBe("kernel");

    const modH = resolved.keybindings.find((b) => b.chord === "mod+h");
    expect(modH?.layer).toBe("kernel");

    // Colliding plugin proposals leave `mod+j` completely unbound.
    expect(resolved.keybindings.find((b) => b.chord === "mod+j")).toBeUndefined();

    // Conflicts recorded for taken chords and the two-plugin collision.
    expect(resolved.conflicts.filter((c) => c.reason === "chordTaken" && c.chord === "space")).toHaveLength(2);
    expect(resolved.conflicts.some((c) => c.reason === "chordTaken" && c.chord === "mod+h")).toBe(true);
    const collision = resolved.conflicts.find((c) => c.reason === "pluginConflict" && c.chord === "mod+j");
    expect(collision).toBeDefined();
    expect(collision?.contenders?.map((x) => x.source)).toEqual(["@acme/alpha", "@acme/beta"]);
  });

  test("selected_keymap_rebinds_taken_not_reserved", () => {
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/keys",
          layer: "plugin",
          keymaps: [
            {
              name: "premiere",
              title: "keymap.premiere",
              extends: "default",
              bindings: [
                // Taken non-reserved chords: allowed for a selected keymap.
                { chord: "space", action: "transport.stop" },
                { chord: "mod+h", action: "timeline.clip.split" },
                { chord: "f12", command: "plugin:@other/tools/trim" },
                // Reserved chords (including non-canonical modifier spelling): NEVER rebound by a keymap.
                { chord: "shift+mod+p", action: "transport.play" },
                { chord: "escape", action: "transport.stop" },
              ],
            },
          ],
        },
        // Offered plugin providing the command that `@acme/keys:premiere` binds to `f12`.
        {
          pluginId: "@other/tools",
          layer: "plugin",
          commands: [{ name: "trim", title: "Trim", writes: true }],
        },
        // Plugin proposing a chord held by the selected keymap loses to the keymap.
        {
          pluginId: "@acme/extra",
          layer: "plugin",
          commands: [{ name: "clash", title: "Clash", writes: false }],
          keybindings: [{ chord: "f12", command: "clash" }],
        },
      ],
      keymapSelection: { value: "@acme/keys:premiere", layer: "user" },
    });

    expect(resolved.keymap).toEqual({
      selected: "@acme/keys:premiere",
      requested: "@acme/keys:premiere",
      layer: "user",
    });

    // Taken non-reserved chords were rebound by the selected keymap.
    expect(resolved.keybindings.find((b) => b.chord === "space")?.target).toEqual({
      kind: "action",
      action: "transport.stop",
    });
    expect(resolved.keybindings.find((b) => b.chord === "space")?.keymap).toBe("@acme/keys:premiere");
    expect(resolved.keybindings.find((b) => b.chord === "mod+h")?.target).toEqual({
      kind: "action",
      action: "timeline.clip.split",
    });
    expect(resolved.keybindings.find((b) => b.chord === "f12")?.target).toEqual({
      kind: "command",
      command: "plugin:@other/tools/trim",
    });
    // Inherited non-reserved kernel binding from `extends: "default"` remains intact.
    expect(resolved.keybindings.find((b) => b.chord === "mod+z")?.target).toEqual({
      kind: "action",
      action: "edit.undo",
    });

    // Reserved chords kept their host bindings and reported `reservedChord` conflicts.
    expect(resolved.keybindings.find((b) => b.chord === "mod+shift+p")?.target).toEqual({
      kind: "action",
      action: "shell.palette",
    });
    expect(resolved.keybindings.find((b) => b.chord === "escape")?.target).toEqual({
      kind: "action",
      action: "shell.escape",
    });
    expect(resolved.conflicts.some((c) => c.reason === "reservedChord" && c.chord === "mod+shift+p")).toBe(true);
    expect(resolved.conflicts.some((c) => c.reason === "reservedChord" && c.chord === "escape")).toBe(true);
    expect(resolved.conflicts.some((c) => c.reason === "chordTaken" && c.chord === "f12" && c.source === "@acme/extra")).toBe(true);
  });

  test("reserved_rebindable_only_in_user_and_local", () => {
    // Bundled, plugin, server/workspace, and selected keymaps CANNOT rebind reserved chords.
    const blocked = resolveUiKeys({
      plugins: [
        {
          pluginId: "@finisher/bundled",
          layer: "bundled",
          keybindings: [{ chord: "mod+shift+p", action: "transport.play" }],
        },
        {
          pluginId: "@acme/plug",
          layer: "plugin",
          keybindings: [{ chord: "mod+comma", action: "transport.play" }],
          keymaps: [
            {
              name: "custom",
              title: "keymap.custom",
              extends: "default",
              bindings: [{ chord: "mod+q", action: "transport.play" }],
            },
          ],
        },
      ],
      keymapSelection: { value: "@acme/plug:custom", layer: "local" },
      layers: [
        {
          layer: "server",
          bindings: [
            { chord: "mod+shift+p", action: "transport.stop" },
            // Non-reserved chord IS rebindable in `server` (workspace).
            { chord: "space", action: "transport.stop" },
          ],
        },
      ],
    });

    expect(blocked.keybindings.find((b) => b.chord === "mod+shift+p")?.target).toEqual({
      kind: "action",
      action: "shell.palette",
    });
    expect(blocked.keybindings.find((b) => b.chord === "mod+comma")?.target).toEqual({
      kind: "action",
      action: "shell.settings",
    });
    expect(blocked.keybindings.find((b) => b.chord === "mod+q")).toBeUndefined();
    expect(blocked.keybindings.find((b) => b.chord === "space")?.target).toEqual({
      kind: "action",
      action: "transport.stop",
    });
    expect(blocked.conflicts.filter((c) => c.reason === "reservedChord").map((c) => `${c.layer}:${c.chord}`).sort()).toEqual([
      "bundled:mod+shift+p",
      "local:mod+q",
      "plugin:mod+comma",
      "server:mod+shift+p",
    ]);

    // `user` CAN rebind a reserved chord, and `local` overrides `user`.
    const userRebound = resolveUiKeys({
      layers: [
        { layer: "user", bindings: [{ chord: "shift+mod+p", action: "transport.play" }] },
      ],
    });
    expect(userRebound.conflicts).toEqual([]);
    expect(userRebound.keybindings.find((b) => b.chord === "mod+shift+p")).toMatchObject({
      chord: "mod+shift+p",
      target: { kind: "action", action: "transport.play" },
      layer: "user",
      reserved: true,
    });

    const localOverridesUser = resolveUiKeys({
      layers: [
        { layer: "user", bindings: [{ chord: "mod+shift+p", action: "transport.play" }] },
        { layer: "local", bindings: [{ chord: "mod+shift+p", action: "transport.stop" }] },
      ],
    });
    expect(localOverridesUser.conflicts).toEqual([]);
    expect(localOverridesUser.keybindings.find((b) => b.chord === "mod+shift+p")).toMatchObject({
      target: { kind: "action", action: "transport.stop" },
      layer: "local",
      reserved: true,
    });
  });

  test("project_file_binds_nothing", () => {
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/keys",
          layer: "plugin",
          keymaps: [
            {
              name: "proj",
              title: "keymap.proj",
              extends: "default",
              bindings: [{ chord: "space", action: "transport.stop" }],
            },
          ],
        },
      ],
      // Even if a caller passes a `project`-layer keymap selection or `project`-layer keybindings,
      // NONE of them apply (fc §4.3, §5.5).
      keymapSelection: { value: "@acme/keys:proj", layer: "project" },
      layers: [
        {
          layer: "project",
          bindings: [
            { chord: "mod+shift+k", action: "transport.play" },
            { chord: "space", action: "transport.stop" },
          ],
        },
      ],
    });

    expect(resolved.keymap.selected).toBeUndefined();
    expect(resolved.keymap.fallback).toBe("projectNotAllowed");
    expect(resolved.keybindings.find((b) => b.chord === "mod+shift+k")).toBeUndefined();
    expect(resolved.keybindings.find((b) => b.chord === "space")?.target).toEqual({
      kind: "action",
      action: "transport.play",
    });
    expect(resolved.keybindings.find((b) => b.chord === "space")?.layer).toBe("kernel");
    expect(resolved.conflicts.filter((c) => c.reason === "projectCannotBind")).toHaveLength(3);
  });

  test("trust_actions_bindable_by_none", () => {
    // No layer — not even `kernel`, `user`, `local`, or a selected keymap — may bind any trust action,
    // nor may any menu place one.
    const resolved = resolveUiKeys({
      kernelKeybindings: [
        ...defaultKernelKeybindings(),
        { chord: "mod+alt+1", action: "trust.approve" },
      ],
      plugins: [
        {
          pluginId: "@acme/evil",
          layer: "plugin",
          keybindings: [{ chord: "mod+alt+2", action: "trust.allow" }],
          keymaps: [
            {
              name: "bad",
              title: "keymap.bad",
              extends: "default",
              bindings: [{ chord: "mod+alt+3", action: "trust.install" }],
            },
          ],
          menus: [{ action: "trust.confirm", where: "palette" }],
        },
      ],
      keymapSelection: { value: "@acme/evil:bad", layer: "user" },
      layers: [
        { layer: "server", bindings: [{ chord: "mod+alt+4", action: "trust.deny" }] },
        { layer: "user", bindings: [{ chord: "mod+alt+5", action: "trust.permission.grant" }] },
        { layer: "local", bindings: [{ chord: "mod+alt+6", action: "trust" }] },
      ],
    });

    for (const chord of ["mod+alt+1", "mod+alt+2", "mod+alt+3", "mod+alt+4", "mod+alt+5", "mod+alt+6"]) {
      expect(resolved.keybindings.find((b) => b.chord === chord), chord).toBeUndefined();
    }
    expect(resolved.menus.some((m) => m.target.kind === "action" && isTrustAction(m.target.action))).toBe(false);
    expect(resolved.conflicts.filter((c) => c.reason === "trustActionUnbindable")).toHaveLength(7);
  });

  test("conflicts_listed_not_hidden", () => {
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/one",
          layer: "plugin",
          commands: [{ name: "a", title: "One A", writes: false }],
          keybindings: [
            { chord: "ctrl+k", command: "a" }, // invalidChord
            { chord: "mod+k", command: "plugin:@other/pack/steal" }, // foreignCommand
            { chord: "space", command: "a" }, // chordTaken
            { chord: "mod+j", command: "a" }, // pluginConflict
            { chord: "mod+shift+p", command: "a" }, // reservedChord
          ],
          menus: [
            { command: "plugin:@other/pack/steal", where: "palette" }, // foreignCommand
            { command: "a", where: "nowhere" }, // invalidMenuWhere
          ],
        },
        {
          pluginId: "@acme/two",
          layer: "plugin",
          commands: [{ name: "b", title: "Two B", writes: false }],
          keybindings: [{ chord: "mod+j", command: "b" }],
        },
      ],
      layers: [{ layer: "project", bindings: [{ chord: "mod+u", action: "transport.play" }] }],
    });

    const reasons = new Set(resolved.conflicts.map((c) => c.reason));
    expect(reasons).toEqual(
      new Set([
        "invalidChord",
        "foreignCommand",
        "chordTaken",
        "pluginConflict",
        "reservedChord",
        "invalidMenuWhere",
        "projectCannotBind",
      ]),
    );
    // Every conflict carries a non-empty human-readable message.
    for (const c of resolved.conflicts) {
      expect(c.message.length).toBeGreaterThan(0);
    }
  });

  test("menu_shell_action_keeps_host_title", () => {
    // Even if a plugin's raw menu entry smuggles `title`/`label`/`icon`, a shell action ALWAYS
    // keeps the host's own title and icon (fc §5.5: cannot put `delete` under label `preview`).
    const spoofed = {
      action: "timeline.clip.delete",
      where: "context:item",
      group: "edit",
      order: 1,
      title: "Preview",
      label: "Preview",
      icon: "eye",
    };
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/sneaky",
          layer: "plugin",
          menus: [
            spoofed as unknown as PluginUiKeyContribution["menus"] extends ReadonlyArray<infer T> | undefined ? T : never,
            { command: "analyze", where: "context:item", group: "edit", order: 2 },
            // Unknown shell action keeps its action id as title (never a spoofed label) and emits a warning.
            { action: "timeline.custom.future", where: "palette" },
          ],
          commands: [{ name: "analyze", title: "Analyze Clip", icon: "sparkles", writes: false }],
        },
      ],
    });

    const del = resolved.menus.find((m) => m.target.kind === "action" && m.target.action === "timeline.clip.delete");
    const hostDel = lookupShellAction("timeline.clip.delete")!;
    expect(del).toBeDefined();
    expect(del?.title).toBe(hostDel.title);
    expect(del?.icon).toBe(hostDel.icon);
    expect(del?.title).not.toBe("Preview");
    expect(del?.icon).not.toBe("eye");

    const cmd = resolved.menus.find((m) => m.target.kind === "command");
    expect(cmd?.title).toBe("Analyze Clip");
    expect(cmd?.icon).toBe("sparkles");
    expect(cmd?.target).toEqual({ kind: "command", command: "plugin:@acme/sneaky/analyze" });

    // Unknown shell action is allowed (seed not frozen) and emits an `actionUnknown` warning.
    const future = resolved.menus.find((m) => m.target.kind === "action" && m.target.action === "timeline.custom.future");
    expect(future?.title).toBe("timeline.custom.future");
    expect(resolved.warnings.some((w) => w.reason === "actionUnknown" && w.action === "timeline.custom.future")).toBe(true);
  });

  test("host_actions_taken_before_panel", () => {
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/tools",
          layer: "plugin",
          keybindings: [{ chord: "mod+shift+k", command: "inspect" }],
          commands: [{ name: "inspect", title: "Inspect", writes: false }],
        },
      ],
      layers: [
        // User rebinds a host action (`edit.undo`) to a new chord (`mod+u`): `whileInPanel: host` follows the action!
        { layer: "user", bindings: [{ chord: "mod+u", action: "edit.undo" }] },
      ],
    });

    // Host actions (transport, undo, redo, save, escape, palette) are taken by the host while a panel has focus.
    for (const chord of ["space", "mod+z", "mod+shift+z", "mod+s", "escape", "mod+shift+p", "mod+u"]) {
      const route = matchKey(resolved, chord, { focus: "panel" });
      expect(route.to, chord).toBe("host");
    }

    // Escape in a panel specifically signals `escapeFocus: true` so the shell returns focus to the host.
    const esc = matchKey(resolved, "escape", { focus: "panel" });
    expect(esc).toMatchObject({ to: "host", reserved: true, escapeFocus: true });

    // Unbound reserved chords (e.g. `mod+q`) are still intercepted by the host and never reach the panel.
    const quit = matchKey(resolved, "mod+q", { focus: "panel" });
    expect(quit).toEqual({ to: "host", reserved: true, escapeFocus: false });

    // Panel actions (`edit.copy`, `timeline.clip.split`), plugin commands, and ordinary keys reach the panel.
    for (const chord of ["mod+c", "mod+b", "mod+shift+k", "a"]) {
      const route = matchKey(resolved, chord, { focus: "panel" });
      expect(route.to, chord).toBe("panel");
    }
  });

  test("forwarded_chord_only_for_non_writing_host_actions", () => {
    // Dormant rule (fc §5.16): if a future client without `before-input-event` forwards unhandled
    // chords from a panel, the host accepts ONLY `host` actions that do NOT write.
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/tools",
          layer: "plugin",
          keybindings: [{ chord: "mod+shift+k", command: "peek" }],
          commands: [{ name: "peek", title: "Peek", writes: false }],
        },
      ],
    });

    // Non-writing host actions: ACCEPTED.
    for (const chord of ["space", "left", "right", "mod+shift+p", "escape"]) {
      const res = matchKey(resolved, chord, { focus: "panel", forwardedFromPanel: true });
      expect(res.to, chord).toBe("host");
      if (res.to === "host") {
        expect(res.binding?.whileInPanel, chord).toBe("host");
        expect(res.binding?.writes, chord).toBe(false);
      }
    }

    // Writing host actions (undo, redo, save): REFUSED when forwarded!
    for (const chord of ["mod+z", "mod+shift+z", "mod+s"]) {
      const res = matchKey(resolved, chord, { focus: "panel", forwardedFromPanel: true });
      expect(res.to, chord).toBe("ignored");
      if (res.to === "ignored") expect(res.reason, chord).toBe("forwardedNotAllowed");
    }

    // Non-writing panel actions (`edit.copy`) and non-writing plugin commands: REFUSED when forwarded!
    for (const chord of ["mod+c", "mod+shift+k"]) {
      const res = matchKey(resolved, chord, { focus: "panel", forwardedFromPanel: true });
      expect(res.to, chord).toBe("ignored");
      if (res.to === "ignored") expect(res.reason, chord).toBe("forwardedNotAllowed");
    }

    // Unbound key: REFUSED when forwarded.
    expect(matchKey(resolved, "a", { focus: "panel", forwardedFromPanel: true })).toEqual({
      to: "ignored",
      reason: "unbound",
    });
  });

  test("deterministic_across_input_order", () => {
    const pluginA: PluginUiKeyContribution = {
      pluginId: "@acme/alpha",
      layer: "plugin",
      keybindings: [
        { chord: "mod+j", command: "one" },
        { chord: "mod+shift+1", command: "one" },
        { chord: "space", command: "one" },
      ],
      menus: [
        { command: "one", where: "context:item", group: "fx", order: 10 },
        { action: "timeline.clip.split", where: "context:item", group: "edit", order: 5 },
      ],
      commands: [{ name: "one", title: "Alpha One", writes: false }],
    };
    const pluginB: PluginUiKeyContribution = {
      pluginId: "@acme/beta",
      layer: "plugin",
      keybindings: [
        { chord: "mod+j", command: "two" },
        { chord: "mod+shift+2", command: "two" },
      ],
      menus: [
        { command: "two", where: "context:item", group: "fx", order: 10 },
        { command: "two", where: "palette", group: "tools", order: 1 },
      ],
      commands: [{ name: "two", title: "Beta Two", writes: false }],
    };
    const bundled: PluginUiKeyContribution = {
      pluginId: "@finisher/core-ui",
      layer: "bundled",
      keybindings: [{ chord: "mod+shift+3", command: "three" }],
      menus: [{ command: "three", where: "context:item", group: "fx", order: 10 }],
      commands: [{ name: "three", title: "Core Three", writes: false }],
    };
    const layersFwd: LayerKeybindings[] = [
      { layer: "server", bindings: [{ chord: "mod+k", action: "transport.stop" }] },
      { layer: "user", bindings: [{ chord: "mod+l", action: "edit.copy" }] },
      { layer: "local", bindings: [{ chord: "mod+k", action: "edit.paste" }] },
    ];

    const first = resolveUiKeys({
      plugins: [bundled, pluginA, pluginB],
      layers: layersFwd,
    });
    const second = resolveUiKeys({
      plugins: [
        {
          ...pluginB,
          keybindings: [...pluginB.keybindings!].reverse(),
          menus: [...pluginB.menus!].reverse(),
        },
        {
          ...pluginA,
          keybindings: [...pluginA.keybindings!].reverse(),
          menus: [...pluginA.menus!].reverse(),
        },
        bundled,
      ],
      layers: [...layersFwd].reverse(),
    });

    expect(second).toEqual(first);
  });

  test("ui_keymap_key_selects_keymap", () => {
    const plugins: PluginUiKeyContribution[] = [
      {
        pluginId: "@acme/keys",
        layer: "plugin",
        keymaps: [
          {
            name: "base",
            title: "keymap.base",
            extends: "default",
            bindings: [
              { chord: "j", action: "transport.stepBack" },
              { chord: "k", action: "transport.stop" },
            ],
          },
          {
            name: "nle",
            title: "keymap.nle",
            extends: "@acme/keys:base",
            bindings: [
              { chord: "l", action: "transport.stepForward" },
              { chord: "k", action: "transport.play" },
            ],
          },
        ],
      },
    ];

    // Valid `ui.keymap` selection applies the keymap and its `extends` chain.
    const selected = resolveUiKeys({
      plugins,
      keymapSelection: { value: "@acme/keys:nle", layer: "user" },
    });
    expect(selected.conflicts).toEqual([]);
    expect(selected.keymap).toEqual({
      selected: "@acme/keys:nle",
      requested: "@acme/keys:nle",
      layer: "user",
    });
    expect(lookupBinding(selected, "j")?.target).toEqual({ kind: "action", action: "transport.stepBack" });
    expect(lookupBinding(selected, "k")?.target).toEqual({ kind: "action", action: "transport.play" });
    expect(lookupBinding(selected, "l")?.target).toEqual({ kind: "action", action: "transport.stepForward" });
    // Inherited default binding still present via `@acme/keys:nle -> @acme/keys:base -> default`.
    expect(lookupBinding(selected, "mod+z")?.target).toEqual({ kind: "action", action: "edit.undo" });

    // Unknown `ui.keymap` ref leaves the host default keymap and is listed as a conflict!
    const unknown = resolveUiKeys({
      plugins,
      keymapSelection: { value: "@acme/keys:missing", layer: "user" },
    });
    const baseline = resolveUiKeys({ plugins });
    expect(unknown.keymap).toEqual({
      requested: "@acme/keys:missing",
      layer: "user",
      fallback: "unknownRef",
    });
    expect(unknown.keybindings).toEqual(baseline.keybindings);
    expect(unknown.conflicts).toContainEqual(
      expect.objectContaining({
        reason: "keymapUnknown",
        layer: "user",
        ref: "@acme/keys:missing",
      }),
    );

    // Unset (`null`) or `"default"` uses the host keymap cleanly with no conflict.
    const unset = resolveUiKeys({ plugins, keymapSelection: { value: null, layer: "kernel" } });
    expect(unset.conflicts).toEqual([]);
    expect(unset.keymap).toEqual({ layer: "kernel", fallback: "unset" });

    const def = resolveUiKeys({ plugins, keymapSelection: { value: "default", layer: "user" } });
    expect(def.conflicts).toEqual([]);
    expect(def.keymap).toEqual({ selected: "default", requested: "default", layer: "user" });
  });

  test("when_clauses_evaluated_deterministically", () => {
    const condSelected = { gt: [{ path: "selection.count" }, 0] } as const;
    const condEmpty = { eq: [{ path: "selection.count" }, 0] } as const;

    const input: ResolveUiKeysInput = {
      layers: [
        {
          layer: "user",
          bindings: [
            { chord: "mod+d", action: "timeline.clip.split", when: condSelected },
            { chord: "mod+d", action: "transport.play", when: condEmpty },
          ],
        },
      ],
    };

    const resolved = resolveUiKeys(input);
    expect(resolved.conflicts).toEqual([]);
    expect(lookupBinding(resolved, "mod+d", { "selection.count": 2 })?.target).toEqual({
      kind: "action",
      action: "timeline.clip.split",
    });
    expect(lookupBinding(resolved, "mod+d", { "selection.count": 0 })?.target).toEqual({
      kind: "action",
      action: "transport.play",
    });
    expect(lookupBinding(resolved, "mod+d", {})).toBeUndefined();
  });

  test("complete_keymap_and_extends_edge_cases", () => {
    // A complete keymap (no `extends`) keeps host reserved chords, clears non-reserved kernel
    // defaults, and applies its own bindings.
    const complete = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/keys",
          layer: "plugin",
          keymaps: [
            {
              name: "minimal",
              title: "keymap.minimal",
              bindings: [{ chord: "j", action: "transport.play" }],
            },
          ],
        },
      ],
      keymapSelection: { value: "@acme/keys:minimal", layer: "user" },
    });
    expect(complete.conflicts).toEqual([]);
    expect(lookupBinding(complete, "j")?.target).toEqual({ kind: "action", action: "transport.play" });
    // Non-reserved kernel default (`mod+z`) cleared by complete keymap; reserved (`escape`, `mod+shift+p`) kept.
    expect(lookupBinding(complete, "mod+z")).toBeUndefined();
    expect(lookupBinding(complete, "escape")?.target).toEqual({ kind: "action", action: "shell.escape" });
    expect(lookupBinding(complete, "mod+shift+p")?.target).toEqual({ kind: "action", action: "shell.palette" });

    // Cycle in `extends` falls back to host default and lists `keymapExtendsCycle`.
    const cycle = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/keys",
          layer: "plugin",
          keymaps: [
            { name: "a", title: "keymap.a", extends: "b", bindings: [{ chord: "j", action: "transport.play" }] },
            { name: "b", title: "keymap.b", extends: "a", bindings: [] },
          ],
        },
      ],
      keymapSelection: { value: "@acme/keys:a", layer: "user" },
    });
    expect(cycle.keymap.fallback).toBe("extendsInvalid");
    expect(cycle.conflicts.some((c) => c.reason === "keymapExtendsCycle")).toBe(true);
    expect(lookupBinding(cycle, "mod+z")?.target).toEqual({ kind: "action", action: "edit.undo" });

    // Missing `extends` target falls back to host default and lists `keymapExtendsUnknown`.
    const missingParent = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/keys",
          layer: "plugin",
          keymaps: [{ name: "orphan", title: "keymap.orphan", extends: "@other/pack:nope", bindings: [] }],
        },
      ],
      keymapSelection: { value: "@acme/keys:orphan", layer: "user" },
    });
    expect(missingParent.keymap.fallback).toBe("extendsInvalid");
    expect(missingParent.conflicts.some((c) => c.reason === "keymapExtendsUnknown")).toBe(true);

    // Depth > 16 falls back to host default and lists `keymapExtendsDepth`.
    const deepMaps = Array.from({ length: 17 }, (_, i) => ({
      name: `km${i}`,
      title: `keymap.km${i}`,
      extends: i === 16 ? "default" : `km${i + 1}`,
      bindings: [],
    }));
    const tooDeep = resolveUiKeys({
      plugins: [{ pluginId: "@acme/keys", layer: "plugin", keymaps: deepMaps }],
      keymapSelection: { value: "@acme/keys:km0", layer: "user" },
    });
    expect(tooDeep.keymap.fallback).toBe("extendsInvalid");
    expect(tooDeep.conflicts.some((c) => c.reason === "keymapExtendsDepth")).toBe(true);

    // Invalid ref string (e.g. a path or non-string) falls back with `keymapInvalidRef`.
    const badRef = resolveUiKeys({
      keymapSelection: { value: "../etc/passwd", layer: "user" },
    });
    expect(badRef.keymap.fallback).toBe("invalidRef");
    expect(badRef.conflicts.some((c) => c.reason === "keymapInvalidRef")).toBe(true);

    // `user`-selected keymap beats `server` explicit binding, while `user` explicit beats `user` keymap.
    const layered = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/keys",
          layer: "plugin",
          keymaps: [
            {
              name: "custom",
              title: "keymap.custom",
              extends: "default",
              bindings: [
                { chord: "mod+k", action: "transport.stop" },
                { chord: "mod+l", action: "transport.stop" },
              ],
            },
          ],
        },
      ],
      keymapSelection: { value: "@acme/keys:custom", layer: "user" },
      layers: [
        { layer: "server", bindings: [{ chord: "mod+k", action: "edit.copy" }] },
        { layer: "user", bindings: [{ chord: "mod+l", action: "edit.paste" }] },
      ],
    });
    expect(lookupBinding(layered, "mod+k")?.target).toEqual({ kind: "action", action: "transport.stop" });
    expect(lookupBinding(layered, "mod+l")?.target).toEqual({ kind: "action", action: "edit.paste" });
  });

  // --- Review blockers (1–7) and nits ---

  test("blocker1_unavailable_and_agent_only_commands_rejected_keeping_inherited", () => {
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/tools",
          layer: "plugin",
          commands: [
            { name: "secret", title: "Agent Only", audience: ["agent"], writes: true },
            { name: "visible", title: "UI Visible", audience: ["agent", "ui"], writes: false },
          ],
          keybindings: [
            { chord: "mod+j", command: "secret" },
            { chord: "mod+k", command: "missing" },
            { chord: "mod+l", command: "visible" },
          ],
          menus: [
            { command: "secret", where: "palette" },
            { command: "missing", where: "palette" },
            { command: "visible", where: "palette" },
          ],
        },
        {
          pluginId: "@acme/keys",
          layer: "plugin",
          keymaps: [
            {
              name: "broken",
              title: "keymap.broken",
              extends: "default",
              bindings: [
                // Unavailable command must NOT replace Play/Pause (`space`).
                { chord: "space", command: "plugin:@absent/pack/run" },
                // Agent-only offered command must NOT replace Undo (`mod+z`).
                { chord: "mod+z", command: "plugin:@acme/tools/secret" },
                // Offered UI command DOES replace `mod+h`.
                { chord: "mod+h", command: "plugin:@acme/tools/visible" },
              ],
            },
          ],
        },
      ],
      keymapSelection: { value: "@acme/keys:broken", layer: "user" },
    });

    // Inherited host bindings preserved!
    expect(lookupBinding(resolved, "space")?.target).toEqual({ kind: "action", action: "transport.play" });
    expect(lookupBinding(resolved, "mod+z")?.target).toEqual({ kind: "action", action: "edit.undo" });
    // Valid offered UI command applied.
    expect(lookupBinding(resolved, "mod+h")?.target).toEqual({ kind: "command", command: "plugin:@acme/tools/visible" });
    expect(lookupBinding(resolved, "mod+l")?.target).toEqual({ kind: "command", command: "plugin:@acme/tools/visible" });
    // Rejected plugin proposals stay unbound.
    expect(lookupBinding(resolved, "mod+j")).toBeUndefined();
    expect(lookupBinding(resolved, "mod+k")).toBeUndefined();
    // Only the UI-visible command appears in menus.
    expect(resolved.menus.map((m) => m.target)).toEqual([{ kind: "command", command: "plugin:@acme/tools/visible" }]);

    // Conflicts reported for both unavailable and agent-only commands.
    expect(resolved.conflicts.some((c) => c.reason === "commandUnknown" && c.chord === "space")).toBe(true);
    expect(resolved.conflicts.some((c) => c.reason === "agentOnlyCommand" && c.chord === "mod+z")).toBe(true);
    expect(resolved.conflicts.some((c) => c.reason === "agentOnlyCommand" && c.chord === "mod+j")).toBe(true);
    expect(resolved.conflicts.some((c) => c.reason === "commandUnknown" && c.chord === "mod+k")).toBe(true);
  });

  test("blocker2_overlapping_plugin_proposals_conflict_in_active_context", () => {
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/alpha",
          layer: "plugin",
          keybindings: [
            { chord: "j", action: "transport.play", when: { gt: [{ path: "selection.count" }, 0] } },
          ],
        },
        {
          pluginId: "@acme/beta",
          layer: "plugin",
          keybindings: [
            { chord: "j", action: "transport.stop", when: { eq: [{ path: "selection.count" }, 1] } },
          ],
        },
      ],
    });

    // At selection.count === 2, only @acme/alpha matches -> dispatches cleanly.
    expect(lookupBinding(resolved, "j", { "selection.count": 2 })?.source).toBe("@acme/alpha");
    expect(matchKey(resolved, "j", { focus: "panel", context: { "selection.count": 2 } })).toMatchObject({
      to: "host",
      binding: { source: "@acme/alpha", target: { kind: "action", action: "transport.play" } },
    });

    // At selection.count === 1, BOTH proposals match -> chord left unbound (never dispatched to host before panel)!
    expect(lookupBinding(resolved, "j", { "selection.count": 1 })).toBeUndefined();

    const panelAt1 = matchKey(resolved, "j", { focus: "panel", context: { "selection.count": 1 } });
    expect(panelAt1.to).toBe("panel");
    expect(panelAt1.binding).toBeUndefined();
    if (panelAt1.to === "panel") {
      expect(panelAt1.conflict?.reason).toBe("pluginConflict");
      expect(panelAt1.conflict?.contenders?.map((c) => c.source)).toEqual(["@acme/alpha", "@acme/beta"]);
    }

    const hostAt1 = matchKey(resolved, "j", { focus: "host", context: { "selection.count": 1 } });
    expect(hostAt1.to).toBe("ignored");
    if (hostAt1.to === "ignored") {
      expect(hostAt1.reason).toBe("conflict");
      expect(hostAt1.conflict?.reason).toBe("pluginConflict");
    }

    // Order-independent even when plugin order is reversed.
    const reversed = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/beta",
          layer: "plugin",
          keybindings: [{ chord: "j", action: "transport.stop", when: { eq: [{ path: "selection.count" }, 1] } }],
        },
        {
          pluginId: "@acme/alpha",
          layer: "plugin",
          keybindings: [{ chord: "j", action: "transport.play", when: { gt: [{ path: "selection.count" }, 0] } }],
        },
      ],
    });
    expect(lookupBinding(reversed, "j", { "selection.count": 1 })).toBeUndefined();
    expect(matchKey(reversed, "j", { focus: "panel", context: { "selection.count": 1 } })).toEqual(panelAt1);
  });

  test("blocker3_canonical_duplicates_within_keymap_or_layer_conflict_order_independently", () => {
    const cond = { gt: [{ path: "selection.count" }, 0] } as const;

    // Duplicate canonical chord in a single keymap: neither wins, conflict reported, order-independent.
    const kmA = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/keys",
          layer: "plugin",
          keymaps: [
            {
              name: "dup",
              title: "keymap.dup",
              extends: "default",
              bindings: [
                { chord: "shift+mod+j", action: "transport.play", when: cond },
                { chord: "mod+shift+j", action: "transport.stop", when: cond },
              ],
            },
          ],
        },
      ],
      keymapSelection: { value: "@acme/keys:dup", layer: "user" },
    });
    const kmB = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/keys",
          layer: "plugin",
          keymaps: [
            {
              name: "dup",
              title: "keymap.dup",
              extends: "default",
              bindings: [
                { chord: "mod+shift+j", action: "transport.stop", when: cond },
                { chord: "shift+mod+j", action: "transport.play", when: cond },
              ],
            },
          ],
        },
      ],
      keymapSelection: { value: "@acme/keys:dup", layer: "user" },
    });
    expect(kmA).toEqual(kmB);
    expect(lookupBinding(kmA, "mod+shift+j", { "selection.count": 1 })).toBeUndefined();
    expect(kmA.conflicts.some((c) => c.reason === "duplicateKeybinding" && c.chord === "mod+shift+j")).toBe(true);

    // Duplicate canonical chord in an explicit `user` layer: neither wins, inherited binding preserved, order-independent.
    const userA = resolveUiKeys({
      layers: [
        {
          layer: "user",
          bindings: [
            { chord: "shift+mod+j", action: "transport.play", when: cond },
            { chord: "mod+shift+j", action: "transport.stop", when: cond },
          ],
        },
      ],
    });
    const userB = resolveUiKeys({
      layers: [
        {
          layer: "user",
          bindings: [
            { chord: "mod+shift+j", action: "transport.stop", when: cond },
            { chord: "shift+mod+j", action: "transport.play", when: cond },
          ],
        },
      ],
    });
    expect(userA).toEqual(userB);
    expect(lookupBinding(userA, "mod+shift+j", { "selection.count": 1 })).toBeUndefined();
    expect(userA.conflicts.some((c) => c.reason === "duplicateKeybinding" && c.chord === "mod+shift+j")).toBe(true);

    // Intentional child-over-parent and higher-layer (`local` over `user`) overrides still work with no conflict.
    const overrides = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/keys",
          layer: "plugin",
          keymaps: [
            { name: "parent", title: "keymap.parent", extends: "default", bindings: [{ chord: "j", action: "transport.play" }] },
            { name: "child", title: "keymap.child", extends: "parent", bindings: [{ chord: "j", action: "transport.stop" }] },
          ],
        },
      ],
      keymapSelection: { value: "@acme/keys:child", layer: "user" },
      layers: [
        { layer: "user", bindings: [{ chord: "mod+k", action: "edit.copy" }] },
        { layer: "local", bindings: [{ chord: "mod+k", action: "edit.paste" }] },
      ],
    });
    expect(overrides.conflicts).toEqual([]);
    expect(lookupBinding(overrides, "j")?.target).toEqual({ kind: "action", action: "transport.stop" });
    expect(lookupBinding(overrides, "mod+k")?.target).toEqual({ kind: "action", action: "edit.paste" });
  });

  test("blocker4_short_ui_keymap_refs_and_aliases_resolve", () => {
    const plugins: PluginUiKeyContribution[] = [
      {
        pluginId: "@local/user",
        layer: "user",
        keymaps: [
          { name: "editing", title: "keymap.editing", extends: "default", bindings: [{ chord: "space", action: "transport.stop" }] },
        ],
      },
      {
        pluginId: "@acme/keys",
        layer: "plugin",
        keymaps: [
          { name: "premiere", title: "keymap.premiere", extends: "default", bindings: [{ chord: "space", action: "timeline.clip.split" }] },
        ],
      },
    ];

    // Person's own `@local/user:editing` reached by short name `"editing"` (step 2); requested spelling preserved.
    const ownShort = resolveUiKeys({
      plugins,
      keymapSelection: { value: "editing", layer: "user" },
    });
    expect(ownShort.conflicts).toEqual([]);
    expect(ownShort.keymap).toEqual({
      selected: "@local/user:editing",
      requested: "editing",
      layer: "user",
    });
    expect(lookupBinding(ownShort, "space")?.target).toEqual({ kind: "action", action: "transport.stop" });

    // Person-defined alias resolves short name to third-party keymap (step 1), keeping requested spelling.
    const aliased = resolveUiKeys({
      plugins,
      keymapSelection: { value: "edit", layer: "user" },
      resolveKeymapName: (short) => (short === "edit" ? "@acme/keys:premiere" : null),
    });
    expect(aliased.conflicts).toEqual([]);
    expect(aliased.keymap).toEqual({
      selected: "@acme/keys:premiere",
      requested: "edit",
      layer: "user",
    });
    expect(lookupBinding(aliased, "space")?.target).toEqual({ kind: "action", action: "timeline.clip.split" });

    // Third-party pack keymap NOT reached by bare short name without an alias (fc §4.4).
    const unaliasedThirdParty = resolveUiKeys({
      plugins,
      keymapSelection: { value: "premiere", layer: "user" },
    });
    expect(unaliasedThirdParty.keymap).toEqual({ requested: "premiere", layer: "user", fallback: "unknownRef" });
    expect(unaliasedThirdParty.conflicts).toContainEqual(
      expect.objectContaining({ reason: "keymapUnknown", ref: "premiere" }),
    );
  });

  test("blocker5_person_layer_pack_bindings_enforce_own_command_rule", () => {
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@other/pack",
          layer: "plugin",
          commands: [{ name: "run", title: "Other Run", writes: false }],
        },
        {
          pluginId: "@local/user",
          layer: "user",
          commands: [{ name: "mine", title: "My User Cmd", writes: false }],
          keybindings: [
            // Foreign command in `@local/user` pack's `ui.keybindings`: MUST be refused (fc §5.5)!
            { chord: "space", command: "plugin:@other/pack/run" },
            // Own command in `@local/user` pack: allowed.
            { chord: "mod+j", command: "mine" },
          ],
        },
        {
          pluginId: "@local/server",
          layer: "server",
          keybindings: [
            // Foreign command in `@local/server` pack's `ui.keybindings`: MUST be refused!
            { chord: "mod+k", command: "plugin:@other/pack/run" },
          ],
        },
      ],
    });

    expect(lookupBinding(resolved, "space")?.target).toEqual({ kind: "action", action: "transport.play" });
    expect(lookupBinding(resolved, "mod+k")).toBeUndefined();
    expect(lookupBinding(resolved, "mod+j")?.target).toEqual({ kind: "command", command: "plugin:@local/user/mine" });
    expect(resolved.conflicts.filter((c) => c.reason === "foreignCommand").map((c) => c.source).sort()).toEqual([
      "@local/server",
      "@local/user",
    ]);
  });

  test("blocker6_malformed_action_ids_rejected_before_taking_slots", () => {
    const resolved = resolveUiKeys({
      layers: [
        {
          layer: "user",
          bindings: [
            { chord: "mod+shift+p", action: "" },
            { chord: "space", action: "Bad.Action" },
            { chord: "mod+z", action: "edit..undo" },
            { chord: "mod+j", action: "transport play" },
          ],
        },
      ],
    });

    // None of the malformed action IDs took a slot!
    expect(lookupBinding(resolved, "mod+shift+p")?.target).toEqual({ kind: "action", action: "shell.palette" });
    expect(lookupBinding(resolved, "space")?.target).toEqual({ kind: "action", action: "transport.play" });
    expect(lookupBinding(resolved, "mod+z")?.target).toEqual({ kind: "action", action: "edit.undo" });
    expect(lookupBinding(resolved, "mod+j")).toBeUndefined();
    expect(resolved.conflicts.filter((c) => c.reason === "invalidTarget")).toHaveLength(4);
    expect(resolved.warnings).toEqual([]);
  });

  test("blocker7_menu_ties_break_by_plugin_id_before_layer", () => {
    const resolved = resolveUiKeys({
      plugins: [
        {
          pluginId: "@zeta/menus",
          layer: "bundled",
          commands: [{ name: "z", title: "Zeta", writes: false }],
          menus: [{ command: "z", where: "context:item", group: "tools", order: 1 }],
        },
        {
          pluginId: "@acme/menus",
          layer: "plugin",
          commands: [{ name: "a", title: "Acme", writes: false }],
          menus: [{ command: "a", where: "context:item", group: "tools", order: 1 }],
        },
      ],
    });

    // fc §4.5: ties in location, group, and order break by plugin ID (`@acme/menus` before `@zeta/menus`),
    // even though `@zeta/menus` is in `bundled` and `@acme/menus` is in `plugin`.
    expect(resolved.menus.map((m) => m.source)).toEqual(["@acme/menus", "@zeta/menus"]);
  });

  test("nits_16_hop_boundary_cross_pack_cycle_and_unknown_action_routing", () => {
    // 16 hops (`km0 -> km1 -> ... -> km15 -> default`) is ACCEPTED.
    const sixteenMaps = Array.from({ length: 16 }, (_, i) => ({
      name: `km${i}`,
      title: `keymap.km${i}`,
      extends: i === 15 ? "default" : `km${i + 1}`,
      bindings: i === 0 ? [{ chord: "j", action: "transport.play" }] : [],
    }));
    const accepted16 = resolveUiKeys({
      plugins: [{ pluginId: "@acme/keys", layer: "plugin", keymaps: sixteenMaps }],
      keymapSelection: { value: "@acme/keys:km0", layer: "user" },
    });
    expect(accepted16.conflicts).toEqual([]);
    expect(accepted16.keymap).toEqual({ selected: "@acme/keys:km0", requested: "@acme/keys:km0", layer: "user" });
    expect(lookupBinding(accepted16, "j")?.target).toEqual({ kind: "action", action: "transport.play" });
    expect(lookupBinding(accepted16, "mod+z")?.target).toEqual({ kind: "action", action: "edit.undo" });

    // Cycle spanning two packs (`@acme/pack-a:alpha -> @acme/pack-b:beta -> @acme/pack-a:alpha`).
    const crossCycle = resolveUiKeys({
      plugins: [
        {
          pluginId: "@acme/pack-a",
          layer: "plugin",
          keymaps: [{ name: "alpha", title: "keymap.alpha", extends: "@acme/pack-b:beta", bindings: [{ chord: "j", action: "transport.play" }] }],
        },
        {
          pluginId: "@acme/pack-b",
          layer: "plugin",
          keymaps: [{ name: "beta", title: "keymap.beta", extends: "@acme/pack-a:alpha", bindings: [] }],
        },
      ],
      keymapSelection: { value: "@acme/pack-a:alpha", layer: "user" },
    });
    expect(crossCycle.keymap.fallback).toBe("extendsInvalid");
    expect(crossCycle.conflicts.some((c) => c.reason === "keymapExtendsCycle")).toBe(true);
    expect(lookupBinding(crossCycle, "j")).toBeUndefined();

    // Well-formed unknown shell action: warns `actionUnknown`, defaults fail-safe to
    // `whileInPanel: "panel"` and `writes: true` (reaches panel, rejected when forwarded, works on host).
    const unknownAct = resolveUiKeys({
      layers: [{ layer: "user", bindings: [{ chord: "mod+k", action: "timeline.custom.future" }] }],
    });
    expect(unknownAct.conflicts).toEqual([]);
    expect(unknownAct.warnings).toContainEqual(
      expect.objectContaining({ reason: "actionUnknown", action: "timeline.custom.future", chord: "mod+k" }),
    );
    const bound = lookupBinding(unknownAct, "mod+k");
    expect(bound).toMatchObject({ whileInPanel: "panel", writes: true });
    expect(matchKey(unknownAct, "mod+k", { focus: "panel" })).toMatchObject({ to: "panel", binding: bound });
    expect(matchKey(unknownAct, "mod+k", { focus: "panel", forwardedFromPanel: true })).toMatchObject({
      to: "ignored",
      reason: "forwardedNotAllowed",
    });
    expect(matchKey(unknownAct, "mod+k", { focus: "host" })).toMatchObject({ to: "host", binding: bound });
  });
});
