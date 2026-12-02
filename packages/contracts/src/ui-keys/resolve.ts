// Pure menu and keybinding resolver with `whileInPanel` (first-class spec §4.2, §4.3, §4.5,
// §5.5, §5.16; plan 8K Task 11). Pure, zero I/O, deterministic across input order.
import type { Keybinding, MenuEntry } from "@finisher/core-types";
import type { CustomiseLayer } from "../generated/errors.ts";
import { evalExpr, truthy, type ExprHostContext, type ExprJson } from "../ui-expr.ts";
import { SEED_SHELL_ACTIONS, defaultKernelKeybindings, type ShellAction, type WhileInPanel } from "./actions.ts";
import { PANEL_ESCAPE_CHORD, canonicalizeChord, isMenuLocation, isReservedChord, isTrustAction, parseChord } from "./chords.ts";
import { type KeymapEntry, resolveKeymapSelection } from "./keymap-chain.ts";
import type {
  BindingTarget,
  CommandDescriptor,
  ConflictContender,
  KeyDispatchResult,
  KeyFocusTarget,
  MatchKeyOptions,
  ResolveUiKeysInput,
  ResolvedKeybinding,
  ResolvedMenuEntry,
  ResolvedUiKeys,
  UiKeyConflict,
  UiKeyWarning,
} from "./types.ts";

export type * from "./types.ts";

const LAYER_ORDER: Readonly<Record<CustomiseLayer, number>> = {
  kernel: 0, bundled: 1, plugin: 2, server: 3, user: 4, folder: 5, project: 6, local: 7, managed: 8,
};

const cmpStr = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);

/** Effective keybinding precedence for lookup (Decision C3: kernel beats plugin proposals). */
function bindingRank(b: ResolvedKeybinding): number {
  if (b.keymap !== undefined) {
    if (b.layer === "local") return 8;
    if (b.layer === "user") return 6;
    if (b.layer === "managed") return 5;
    return 4;
  }
  switch (b.layer) {
    case "plugin": return 1;
    case "bundled": return 2;
    case "kernel": return 3;
    case "server": return 5;
    case "user": return 7;
    case "local": return 9;
    default: return 0;
  }
}

function canonicalJson(v: ExprJson): string {
  if (v === null || typeof v !== "object") return JSON.stringify(v);
  if (Array.isArray(v)) return `[${v.map(canonicalJson).join(",")}]`;
  const keys = Object.keys(v).sort(cmpStr);
  return `{${keys.map((k) => `${JSON.stringify(k)}:${canonicalJson(v[k]!)}`).join(",")}}`;
}

const whenKeyOf = (when: ExprJson | undefined): string => (when === undefined ? "" : canonicalJson(when));
const slotKeyOf = (chord: string, whenKey: string): string => `${chord}\0${whenKey}`;
const targetKeyOf = (t: BindingTarget): string => (t.kind === "action" ? `action:${t.action}` : `command:${t.command}`);

function parseQualifiedPlugin(cmd: string): string | null {
  if (!cmd.startsWith("plugin:")) return null;
  const rest = cmd.slice("plugin:".length);
  const slash = rest.lastIndexOf("/");
  return slash > 0 && slash < rest.length - 1 ? rest.slice(0, slash) : null;
}

interface ValidatedBinding {
  readonly chord: string;
  readonly target: BindingTarget;
  readonly when?: ExprJson;
  readonly whenKey: string;
  readonly reserved: boolean;
  readonly whileInPanel: WhileInPanel;
  readonly writes: boolean;
}

function makeBinding(v: ValidatedBinding, layer: CustomiseLayer, source: string, keymap?: string): ResolvedKeybinding {
  return {
    chord: v.chord,
    target: v.target,
    ...(v.when === undefined ? {} : { when: v.when }),
    whenKey: v.whenKey,
    layer,
    source,
    ...(keymap === undefined ? {} : { keymap }),
    reserved: v.reserved,
    whileInPanel: v.whileInPanel,
    writes: v.writes,
  };
}

/**
 * Resolves menus and keybindings across all customisation layers (fc §4.2, §4.5, §5.5, §5.16),
 * returning active keybindings, ordered menus, explicit conflicts, and non-blocking warnings.
 */
export function resolveUiKeys(input: ResolveUiKeysInput = {}): ResolvedUiKeys {
  const actionList = input.actions ?? SEED_SHELL_ACTIONS;
  const actionMap = new Map<string, ShellAction>(actionList.map((a) => [a.id, a]));
  const conflicts: UiKeyConflict[] = [];
  const warnings: UiKeyWarning[] = [];

  const plugins = [...(input.plugins ?? [])].sort(
    (a, b) => LAYER_ORDER[a.layer] - LAYER_ORDER[b.layer] || cmpStr(a.pluginId, b.pluginId),
  );

  const commandMap = new Map<string, CommandDescriptor>();
  const keymapIndex = new Map<string, KeymapEntry>();
  for (const p of plugins) {
    for (const cmd of p.commands ?? []) {
      const qual = cmd.name.startsWith("plugin:") ? cmd.name : `plugin:${p.pluginId}/${cmd.name}`;
      commandMap.set(qual, cmd);
    }
    for (const km of p.keymaps ?? []) {
      const id = `${p.pluginId}:${km.name}`;
      if (!keymapIndex.has(id)) keymapIndex.set(id, { id, pluginId: p.pluginId, keymap: km });
    }
  }

  function validateTarget(
    raw: { readonly command?: string; readonly action?: string },
    layer: CustomiseLayer,
    source: string,
    ownerPluginId: string | undefined,
    allowForeign: boolean,
    ctx: { readonly chord?: string; readonly where?: string },
  ): BindingTarget | null {
    if ((raw.command !== undefined) === (raw.action !== undefined)) {
      conflicts.push({ reason: "invalidTarget", layer, source, ...ctx, message: "entry must name exactly one of command or action" });
      return null;
    }
    if (raw.action !== undefined) {
      if (isTrustAction(raw.action)) {
        conflicts.push({
          reason: "trustActionUnbindable", layer, source, ...ctx,
          target: { kind: "action", action: raw.action },
          message: `trust action ${raw.action} cannot be bound by any layer`,
        });
        return null;
      }
      if (!actionMap.has(raw.action)) {
        warnings.push({
          reason: "actionUnknown", layer, source, action: raw.action, ...ctx,
          message: `shell action ${raw.action} is not in the host action table`,
        });
      }
      return { kind: "action", action: raw.action };
    }
    const cmdRaw = raw.command!;
    if (cmdRaw.startsWith("plugin:")) {
      const cmdPlugin = parseQualifiedPlugin(cmdRaw);
      if (cmdPlugin === null) {
        conflicts.push({ reason: "invalidTarget", layer, source, ...ctx, message: `${JSON.stringify(cmdRaw)} is not a valid plugin command reference` });
        return null;
      }
      if (!allowForeign && ownerPluginId !== undefined && cmdPlugin !== ownerPluginId) {
        conflicts.push({
          reason: "foreignCommand", layer, source, ...ctx,
          target: { kind: "command", command: cmdRaw },
          message: `${cmdRaw} belongs to another plugin; only ${ownerPluginId}'s own commands or a shell action may be named here`,
        });
        return null;
      }
      return { kind: "command", command: cmdRaw };
    }
    return { kind: "command", command: ownerPluginId !== undefined ? `plugin:${ownerPluginId}/${cmdRaw}` : cmdRaw };
  }

  function validateBinding(
    kb: Keybinding,
    layer: CustomiseLayer,
    source: string,
    ownerPluginId: string | undefined,
    allowForeign: boolean,
    allowReserved: boolean,
  ): ValidatedBinding | null {
    const parsed = parseChord(kb.chord);
    if (!parsed.ok) {
      conflicts.push({ reason: "invalidChord", layer, source, chord: kb.chord, message: parsed.error.message });
      return null;
    }
    const canon = parsed.chord.canonical;
    const when = kb.when as ExprJson | undefined;
    const whenKey = whenKeyOf(when);
    const target = validateTarget(kb, layer, source, ownerPluginId, allowForeign, { chord: canon });
    if (target === null) return null;
    const reserved = isReservedChord(parsed.chord);
    if (reserved && !allowReserved) {
      conflicts.push({
        reason: "reservedChord", layer, source, chord: canon, whenKey, target,
        message: `chord ${canon} is reserved; only user and local layers may rebind it`,
      });
      return null;
    }
    let whileInPanel: WhileInPanel = "panel";
    let writes = true;
    if (target.kind === "action") {
      const act = actionMap.get(target.action);
      if (act !== undefined) {
        whileInPanel = act.whileInPanel;
        writes = act.writes;
      }
    } else {
      const desc = commandMap.get(target.command);
      if (desc?.writes !== undefined) writes = desc.writes;
    }
    return { chord: canon, target, ...(when === undefined ? {} : { when }), whenKey, reserved, whileInPanel, writes };
  }

  // Stage 1: Kernel defaults.
  const kernelSlots = new Map<string, ResolvedKeybinding>();
  for (const kb of input.kernelKeybindings ?? defaultKernelKeybindings(actionList)) {
    const valid = validateBinding(kb, "kernel", "kernel", undefined, true, true);
    if (valid !== null) kernelSlots.set(slotKeyOf(valid.chord, valid.whenKey), makeBinding(valid, "kernel", "kernel"));
  }

  // Stage 2: Resolve `ui.keymap` selection and validate its bindings (never reserved).
  const kmRes = resolveKeymapSelection(input.keymapSelection, keymapIndex, conflicts);
  const selLayer = kmRes.info.layer;
  const selectedKeymapSlots = new Map<string, ResolvedKeybinding>();
  if (kmRes.chain !== null) {
    for (const entry of kmRes.chain) {
      for (const kb of entry.keymap.bindings) {
        const valid = validateBinding(kb, selLayer, entry.id, entry.pluginId, true, false);
        if (valid !== null) {
          selectedKeymapSlots.set(slotKeyOf(valid.chord, valid.whenKey), makeBinding(valid, selLayer, entry.id, entry.id));
        }
      }
    }
  }

  // Stage 3: Base slots (`kernel` reserved always; non-reserved kernel if default inherited) + plugin proposals.
  const slots = new Map<string, ResolvedKeybinding>();
  for (const [k, b] of kernelSlots) {
    if (kmRes.inheritsKernelDefault || b.reserved) slots.set(k, b);
  }

  const baseWinnerFor = (chord: string, whenKey: string): ResolvedKeybinding | undefined =>
    selectedKeymapSlots.get(slotKeyOf(chord, whenKey)) ??
    selectedKeymapSlots.get(slotKeyOf(chord, "")) ??
    slots.get(slotKeyOf(chord, whenKey)) ??
    slots.get(slotKeyOf(chord, ""));

  function applyPluginProposals(targetLayer: "bundled" | "plugin"): void {
    const proposals = new Map<string, Array<{ source: string; binding: ValidatedBinding }>>();
    for (const p of plugins) {
      if (p.layer !== targetLayer) continue;
      for (const kb of p.keybindings ?? []) {
        const valid = validateBinding(kb, targetLayer, p.pluginId, p.pluginId, false, false);
        if (valid === null) continue;
        const sk = slotKeyOf(valid.chord, valid.whenKey);
        const list = proposals.get(sk);
        if (list === undefined) proposals.set(sk, [{ source: p.pluginId, binding: valid }]);
        else list.push({ source: p.pluginId, binding: valid });
      }
    }
    for (const sk of [...proposals.keys()].sort(cmpStr)) {
      const list = proposals.get(sk)!;
      const sample = list[0]!.binding;
      const winner = baseWinnerFor(sample.chord, sample.whenKey);
      if (winner !== undefined) {
        const sorted = [...list].sort(
          (a, b) => cmpStr(a.source, b.source) || cmpStr(targetKeyOf(a.binding.target), targetKeyOf(b.binding.target)),
        );
        for (const item of sorted) {
          conflicts.push({
            reason: "chordTaken", layer: targetLayer, source: item.source,
            chord: item.binding.chord, whenKey: item.binding.whenKey, target: item.binding.target,
            winner: { layer: winner.layer, source: winner.source, target: winner.target },
            message: `chord ${item.binding.chord} is already bound by ${winner.source}`,
          });
        }
        continue;
      }
      if (list.length > 1) {
        const contenders: ConflictContender[] = list
          .map((item) => ({ layer: targetLayer, source: item.source, target: item.binding.target }))
          .sort((a, b) => cmpStr(a.source, b.source) || cmpStr(targetKeyOf(a.target), targetKeyOf(b.target)));
        conflicts.push({
          reason: "pluginConflict", layer: targetLayer,
          source: contenders.map((c) => c.source).join(", "),
          chord: sample.chord, whenKey: sample.whenKey, contenders,
          message: `multiple plugins proposed chord ${sample.chord}; left unbound until resolved`,
        });
        continue;
      }
      slots.set(sk, makeBinding(list[0]!.binding, targetLayer, list[0]!.source));
    }
  }

  applyPluginProposals("bundled");
  applyPluginProposals("plugin");

  // Stage 4: Explicit layer overrides (`server` < `user` < `local`), rejecting `project`.
  const explicitByLayer = new Map<CustomiseLayer, Array<{ source: string; ownerPluginId?: string; kb: Keybinding }>>();
  for (const p of plugins) {
    if (p.layer !== "server" && p.layer !== "user") continue;
    for (const kb of p.keybindings ?? []) {
      const list = explicitByLayer.get(p.layer) ?? [];
      list.push({ source: p.pluginId, ownerPluginId: p.pluginId, kb });
      explicitByLayer.set(p.layer, list);
    }
  }
  for (const entry of input.layers ?? []) {
    if (entry.layer === "folder") continue;
    if (entry.layer === "project") {
      for (const kb of entry.bindings) {
        const canon = canonicalizeChord(kb.chord) ?? kb.chord;
        conflicts.push({
          reason: "projectCannotBind", layer: "project", source: "project", chord: canon,
          message: `project layer cannot bind chord ${canon}`,
        });
      }
      continue;
    }
    const list = explicitByLayer.get(entry.layer) ?? [];
    for (const kb of entry.bindings) list.push({ source: entry.layer, kb });
    explicitByLayer.set(entry.layer, list);
  }

  const applySelectedKeymap = (): void => {
    for (const [sk, b] of selectedKeymapSlots) slots.set(sk, b);
  };
  const applyExplicitLayer = (layer: "server" | "user" | "local"): void => {
    const allowReserved = layer === "user" || layer === "local";
    for (const item of explicitByLayer.get(layer) ?? []) {
      const valid = validateBinding(item.kb, layer, item.source, item.ownerPluginId, true, allowReserved);
      if (valid !== null) slots.set(slotKeyOf(valid.chord, valid.whenKey), makeBinding(valid, layer, item.source));
    }
  };

  if (kmRes.chain !== null && (selLayer === "kernel" || selLayer === "bundled" || selLayer === "plugin" || selLayer === "server")) {
    applySelectedKeymap();
  }
  applyExplicitLayer("server");
  if (kmRes.chain !== null && (selLayer === "managed" || selLayer === "user")) applySelectedKeymap();
  applyExplicitLayer("user");
  if (kmRes.chain !== null && selLayer === "local") applySelectedKeymap();
  applyExplicitLayer("local");

  // Stage 5: Menus (fc §4.5, §5.5).
  const menus: ResolvedMenuEntry[] = [];
  function addMenu(entry: MenuEntry, layer: CustomiseLayer, source: string, ownerPluginId?: string): void {
    if (!isMenuLocation(entry.where)) {
      conflicts.push({ reason: "invalidMenuWhere", layer, source, where: entry.where, message: `${JSON.stringify(entry.where)} is not a valid menu location` });
      return;
    }
    const target = validateTarget(entry, layer, source, ownerPluginId, false, { where: entry.where });
    if (target === null) return;
    if (target.kind === "action" && entry.args !== undefined) {
      conflicts.push({
        reason: "menuActionArgs", layer, source, where: entry.where, target,
        message: `menu entry for shell action ${target.action} cannot bind command arguments`,
      });
      return;
    }
    // Host owns title and icon of every shell action; any extra field on `entry` is ignored.
    const meta = target.kind === "action" ? actionMap.get(target.action) : commandMap.get(target.command);
    const title = meta?.title ?? (target.kind === "action" ? target.action : target.command);
    const icon = meta?.icon;
    const when = entry.when as ExprJson | undefined;
    menus.push({
      where: entry.where,
      target,
      title,
      ...(icon === undefined ? {} : { icon }),
      ...(when === undefined ? {} : { when }),
      ...(entry.group === undefined ? {} : { group: entry.group }),
      ...(entry.order === undefined ? {} : { order: entry.order }),
      ...(entry.args === undefined ? {} : { args: entry.args }),
      layer,
      source,
    });
  }

  for (const entry of input.kernelMenus ?? []) addMenu(entry, "kernel", "kernel");
  for (const p of plugins) {
    for (const entry of p.menus ?? []) addMenu(entry, p.layer, p.pluginId, p.pluginId);
  }

  const keybindings = [...slots.values()].sort((a, b) => cmpStr(a.chord, b.chord) || cmpStr(a.whenKey, b.whenKey));
  menus.sort((a, b) =>
    cmpStr(a.where, b.where) ||
    ((a.group === undefined ? 1 : 0) - (b.group === undefined ? 1 : 0)) ||
    cmpStr(a.group ?? "", b.group ?? "") ||
    ((a.order ?? 0) - (b.order ?? 0)) ||
    (LAYER_ORDER[a.layer] - LAYER_ORDER[b.layer]) ||
    cmpStr(a.source, b.source) ||
    cmpStr(targetKeyOf(a.target), targetKeyOf(b.target)) ||
    cmpStr(whenKeyOf(a.when), whenKeyOf(b.when)),
  );
  conflicts.sort((a, b) =>
    cmpStr(a.reason, b.reason) ||
    cmpStr(a.chord ?? "", b.chord ?? "") ||
    cmpStr(a.whenKey ?? "", b.whenKey ?? "") ||
    cmpStr(a.where ?? "", b.where ?? "") ||
    (LAYER_ORDER[a.layer] - LAYER_ORDER[b.layer]) ||
    cmpStr(a.source, b.source) ||
    cmpStr(a.target ? targetKeyOf(a.target) : "", b.target ? targetKeyOf(b.target) : "") ||
    cmpStr(a.ref ?? "", b.ref ?? ""),
  );
  warnings.sort((a, b) =>
    cmpStr(a.reason, b.reason) ||
    cmpStr(a.action, b.action) ||
    (LAYER_ORDER[a.layer] - LAYER_ORDER[b.layer]) ||
    cmpStr(a.source, b.source) ||
    cmpStr(a.chord ?? a.where ?? "", b.chord ?? b.where ?? ""),
  );

  return { keymap: kmRes.info, keybindings, menus, conflicts, warnings };
}

/**
 * Looks up the active resolved binding for `rawChord` in `context` (evaluating `when` clauses
 * with `evalExpr`). Higher effective layer precedence wins, then conditional over unconditional,
 * then deterministic code-unit order on `whenKey`.
 */
export function lookupBinding(
  resolved: ResolvedUiKeys,
  rawChord: string,
  context: ExprHostContext = {},
): ResolvedKeybinding | undefined {
  const canon = canonicalizeChord(rawChord);
  if (canon === null) return undefined;
  let best: ResolvedKeybinding | undefined;
  for (const b of resolved.keybindings) {
    if (b.chord !== canon) continue;
    if (b.when !== undefined && !truthy(evalExpr(b.when, context))) continue;
    if (best === undefined) {
      best = b;
      continue;
    }
    const rankDiff = bindingRank(b) - bindingRank(best);
    if (rankDiff > 0) {
      best = b;
      continue;
    }
    if (rankDiff < 0) continue;
    const specDiff = (b.when !== undefined ? 1 : 0) - (best.when !== undefined ? 1 : 0);
    if (specDiff > 0 || (specDiff === 0 && cmpStr(b.whenKey, best.whenKey) < 0)) best = b;
  }
  return best;
}

/**
 * Decides how `rawChord` routes for `focus` (`host` or `panel`) against a resolved keymap (fc §5.16).
 */
export function matchKey(
  resolved: ResolvedUiKeys,
  rawChord: string,
  options: MatchKeyOptions = {},
): KeyDispatchResult {
  const canon = canonicalizeChord(rawChord);
  if (canon === null) return { to: "ignored", reason: "invalidChord" };
  const binding = lookupBinding(resolved, canon, options.context ?? {});
  const reserved = isReservedChord(canon);
  const escapeFocus = canon === PANEL_ESCAPE_CHORD;

  if (options.forwardedFromPanel === true) {
    if (binding === undefined) return { to: "ignored", reason: "unbound" };
    if (binding.target.kind === "action" && binding.whileInPanel === "host" && !binding.writes) {
      return { to: "host", binding, reserved, escapeFocus };
    }
    return { to: "ignored", reason: "forwardedNotAllowed", binding };
  }

  const focus: KeyFocusTarget = options.focus ?? "host";
  if (focus === "panel") {
    if (escapeFocus || reserved) {
      return { to: "host", ...(binding === undefined ? {} : { binding }), reserved: true, escapeFocus };
    }
    if (binding !== undefined && binding.whileInPanel === "host") {
      return { to: "host", binding, reserved: false, escapeFocus: false };
    }
    return { to: "panel", ...(binding === undefined ? {} : { binding }), reserved: false, escapeFocus: false };
  }

  if (binding !== undefined || reserved) {
    return { to: "host", ...(binding === undefined ? {} : { binding }), reserved, escapeFocus };
  }
  return { to: "ignored", reason: "unbound" };
}
