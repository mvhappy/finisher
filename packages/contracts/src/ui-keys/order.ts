// Deterministic orderings shared by the menu and keybinding resolver and its dispatch (plan 8K
// Task 11). Pure.
import type { CustomiseLayer } from "../generated/errors.ts";
import type { BindingTarget, ConflictContender, ResolvedKeybinding } from "./types.ts";

export const LAYER_ORDER: Readonly<Record<CustomiseLayer, number>> = {
  kernel: 0, bundled: 1, plugin: 2, server: 3, user: 4, folder: 5, project: 6, local: 7, managed: 8,
};

export const cmpStr = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);

export const targetKeyOf = (t: BindingTarget): string =>
  t.kind === "action" ? `action:${t.action}` : `command:${t.command}`;

/** Contenders by plugin id, then target. */
export const cmpContender = (a: ConflictContender, b: ConflictContender): number =>
  cmpStr(a.source, b.source) || cmpStr(targetKeyOf(a.target), targetKeyOf(b.target));

/** Bindings by chord, condition, layer, source, then target: a total order over distinct bindings. */
export const cmpBinding = (a: ResolvedKeybinding, b: ResolvedKeybinding): number =>
  cmpStr(a.chord, b.chord) ||
  cmpStr(a.whenKey, b.whenKey) ||
  LAYER_ORDER[a.layer] - LAYER_ORDER[b.layer] ||
  cmpStr(a.source, b.source) ||
  cmpStr(targetKeyOf(a.target), targetKeyOf(b.target));

export const contenderOf = (b: ResolvedKeybinding): ConflictContender => ({
  layer: b.layer,
  source: b.source,
  target: b.target,
});
