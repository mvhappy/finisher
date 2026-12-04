// Seed shell action registry (first-class spec §3.8, §5.5, §5.16; plan 8K Task 11).
// Sub-project 9 replaces this seed table with its exported action registry; passing a custom
// `actions` table into `resolveUiKeys` overrides it without changing resolver logic.
import type { Keybinding } from "@finisher/core-types";
import { PANEL_ESCAPE_CHORD } from "./chords.ts";

/** Whether the host intercepts an action before a focused panel view sees the key (fc §5.16). */
export type WhileInPanel = "host" | "panel";

/** One shell action in the host action registry. */
export interface ShellAction {
  readonly id: string;
  /** Host-owned display title: a plugin menu entry targeting this action always keeps it (fc §5.5). */
  readonly title: string;
  /** Optional host-owned icon name from `UI_TABLES.icons`. */
  readonly icon?: string;
  /** `"host"` actions are taken before a panel sees the key; `"panel"` actions reach the panel. */
  readonly whileInPanel: WhileInPanel;
  /**
   * Whether the action writes project or host state. Used by the dormant forwarded-chord rule
   * (fc §5.16): forwarded chords are accepted ONLY for `host` actions with `writes: false`.
   */
  readonly writes: boolean;
  /** Optional canonical chord in the built-in kernel keymap. */
  readonly defaultChord?: string;
}

/**
 * Seeded kernel actions named by fc §5.16 (transport, undo, redo, save, escape, palette) plus
 * common panel-scoped editing actions and the non-reserved app-menu defaults noted in fc §5.5
 * (`mod+h`, `mod+m`, `mod+r`, `f12`).
 */
export const SEED_SHELL_ACTIONS: ReadonlyArray<ShellAction> = Object.freeze([
  // Transport (`whileInPanel: host`, non-writing).
  Object.freeze({ id: "transport.play", title: "Play / Pause", icon: "play", whileInPanel: "host", writes: false, defaultChord: "space" }),
  Object.freeze({ id: "transport.stop", title: "Stop", icon: "stop", whileInPanel: "host", writes: false }),
  Object.freeze({ id: "transport.stepBack", title: "Step Back", icon: "skip-back", whileInPanel: "host", writes: false, defaultChord: "left" }),
  Object.freeze({ id: "transport.stepForward", title: "Step Forward", icon: "skip-forward", whileInPanel: "host", writes: false, defaultChord: "right" }),

  // History and project persistence (`whileInPanel: host`, writing).
  Object.freeze({ id: "edit.undo", title: "Undo", icon: "undo", whileInPanel: "host", writes: true, defaultChord: "mod+z" }),
  Object.freeze({ id: "edit.redo", title: "Redo", icon: "redo", whileInPanel: "host", writes: true, defaultChord: "mod+shift+z" }),
  Object.freeze({ id: "project.save", title: "Save", icon: "save", whileInPanel: "host", writes: true, defaultChord: "mod+s" }),

  // Shell controls (`whileInPanel: host`, non-writing; bound to reserved chords).
  Object.freeze({ id: "shell.escape", title: "Escape / Focus Host", icon: "x", whileInPanel: "host", writes: false, defaultChord: PANEL_ESCAPE_CHORD }),
  Object.freeze({ id: "shell.palette", title: "Command Palette", icon: "search", whileInPanel: "host", writes: false, defaultChord: "mod+shift+p" }),
  Object.freeze({ id: "shell.settings", title: "Settings", icon: "settings", whileInPanel: "host", writes: false, defaultChord: "mod+comma" }),

  // Editing and timeline actions (`whileInPanel: panel` so panels handle their own text/selection).
  Object.freeze({ id: "timeline.clip.split", title: "Split Clip", icon: "split", whileInPanel: "panel", writes: true, defaultChord: "mod+b" }),
  Object.freeze({ id: "timeline.clip.delete", title: "Delete Selection", icon: "trash", whileInPanel: "panel", writes: true, defaultChord: "backspace" }),
  Object.freeze({ id: "edit.copy", title: "Copy", icon: "copy", whileInPanel: "panel", writes: false, defaultChord: "mod+c" }),
  Object.freeze({ id: "edit.cut", title: "Cut", icon: "cut", whileInPanel: "panel", writes: true, defaultChord: "mod+x" }),
  Object.freeze({ id: "edit.paste", title: "Paste", icon: "paste", whileInPanel: "panel", writes: true, defaultChord: "mod+v" }),
  Object.freeze({ id: "edit.selectAll", title: "Select All", whileInPanel: "panel", writes: false, defaultChord: "mod+a" }),

  // App-menu conventions held by the default keymap (fc §5.5: not reserved, so selected keymaps
  // can rebind them while plugins cannot steal them).
  Object.freeze({ id: "view.hide", title: "Hide", icon: "eye-off", whileInPanel: "panel", writes: false, defaultChord: "mod+h" }),
  Object.freeze({ id: "view.minimize", title: "Minimize", icon: "minus", whileInPanel: "panel", writes: false, defaultChord: "mod+m" }),
  Object.freeze({ id: "view.reload", title: "Reload", icon: "refresh", whileInPanel: "panel", writes: false, defaultChord: "mod+r" }),
  Object.freeze({ id: "view.inspector", title: "Toggle Inspector", icon: "sliders", whileInPanel: "panel", writes: false, defaultChord: "f12" }),
]);

/** Fast lookup map for `SEED_SHELL_ACTIONS`. */
export const SEED_ACTION_MAP: ReadonlyMap<string, ShellAction> = new Map(SEED_SHELL_ACTIONS.map((a) => [a.id, a]));

/** Looks up a shell action by id in `registry` (defaults to `SEED_ACTION_MAP`). */
export function lookupShellAction(
  id: string,
  registry?: ReadonlyArray<ShellAction> | ReadonlyMap<string, ShellAction>,
): ShellAction | undefined {
  if (registry === undefined) return SEED_ACTION_MAP.get(id);
  if (registry instanceof Map) return registry.get(id);
  return (registry as ReadonlyArray<ShellAction>).find((a) => a.id === id);
}

/** Builds the default kernel keybindings from `actions` (each action with a `defaultChord`). */
export function defaultKernelKeybindings(actions: ReadonlyArray<ShellAction> = SEED_SHELL_ACTIONS): ReadonlyArray<Keybinding> {
  const out: Keybinding[] = [];
  for (const act of actions) {
    if (act.defaultChord !== undefined) {
      out.push({ chord: act.defaultChord, action: act.id });
    }
  }
  return out;
}
