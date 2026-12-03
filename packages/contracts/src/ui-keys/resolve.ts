// Pure menu and keybinding resolver with `whileInPanel` (first-class spec §4.2, §4.3, §4.5,
// §5.5, §5.16; plan 8K Task 11). Pure, zero I/O, deterministic across input order.
import type { Keybinding, MenuEntry } from "@finisher/core-types";
import type { CustomiseLayer } from "../generated/errors.ts";
import { evalExpr, truthy, type ExprHostContext, type ExprJson } from "../ui-expr.ts";
import { SEED_SHELL_ACTIONS, defaultKernelKeybindings, type ShellAction, type WhileInPanel } from "./actions.ts";
import {
  PANEL_ESCAPE_CHORD,
  canonicalizeChord,
  isMenuLocation,
  isReservedChord,
  isTrustAction,
  isValidActionId,
  parseChord,
} from "./chords.ts";
import { type KeymapEntry, resolveKeymapSelection } from "./keymap-chain.ts";
import type {
  BindingTarget,
  CommandDescriptor,
  ConflictContender,
  ContextBindingMatch,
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

const CONTENT_NAME_RE = /^[a-z0-9][a-z0-9-]{0,63}$/;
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

const isProposalBinding = (b: ResolvedKeybinding): boolean =>
  b.keymap === undefined && (b.layer === "plugin" || b.layer === "bundled");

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
  if (slash <= 0 || slash >= rest.length - 1) return null;
  return CONTENT_NAME_RE.test(rest.slice(slash + 1)) ? rest.slice(0, slash) : null;
}

const offersUi = (cmd: CommandDescriptor): boolean => cmd.audience === undefined || cmd.audience.includes("ui");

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
      if (!keymapIndex.has(id)) keymapIndex.set(id, { id, pluginId: p.pluginId, layer: p.layer, keymap: km });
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
      if (!isValidActionId(raw.action)) {
        conflicts.push({ reason: "invalidTarget", layer, source, ...ctx, message: `${JSON.stringify(raw.action)} is not a valid shell action id` });
        return null;
      }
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
    let qual: string;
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
      qual = cmdRaw;
    } else if (ownerPluginId !== undefined && CONTENT_NAME_RE.test(cmdRaw)) {
      qual = `plugin:${ownerPluginId}/${cmdRaw}`;
    } else {
      conflicts.push({ reason: "invalidTarget", layer, source, ...ctx, message: `${JSON.stringify(cmdRaw)} is not a valid command reference` });
      return null;
    }
    const desc = commandMap.get(qual);
    if (desc === undefined) {
      conflicts.push({
        reason: "commandUnknown", layer, source, ...ctx,
        target: { kind: "command", command: qual },
        message: `command ${qual} is not offered here`,
      });
      return null;
    }
    if (!offersUi(desc)) {
      conflicts.push({
        reason: "agentOnlyCommand", layer, source, ...ctx,
        target: { kind: "command", command: qual },
        message: `command ${qual} has audience [agent] only and cannot appear in menus or keybindings`,
      });
      return null;
    }
    return { kind: "command", command: qual };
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

  /** Validates one scope's bindings, rejecting canonical (chord, when) duplicates order-independently. */
  function collectScopeBindings(
    items: ReadonlyArray<Keybinding>,
    layer: CustomiseLayer,
    source: string,
    ownerPluginId: string | undefined,
    allowForeign: boolean,
    allowReserved: boolean,
    keymap?: string,
  ): Map<string, ResolvedKeybinding> {
    const grouped = new Map<string, ValidatedBinding[]>();
    for (const kb of items) {
      const valid = validateBinding(kb, layer, source, ownerPluginId, allowForeign, allowReserved);
      if (valid === null) continue;
      const sk = slotKeyOf(valid.chord, valid.whenKey);
      const list = grouped.get(sk);
      if (list === undefined) grouped.set(sk, [valid]);
      else list.push(valid);
    }
    const out = new Map<string, ResolvedKeybinding>();
    for (const sk of [...grouped.keys()].sort(cmpStr)) {
      const list = grouped.get(sk)!;
      if (list.length > 1) {
        const sample = list[0]!;
        const contenders: ConflictContender[] = list
          .map((v) => ({ layer, source, target: v.target }))
          .sort((a, b) => cmpStr(targetKeyOf(a.target), targetKeyOf(b.target)));
        conflicts.push({
          reason: "duplicateKeybinding", layer, source, chord: sample.chord, whenKey: sample.whenKey, contenders,
          message: `chord ${sample.chord} is bound multiple times with the same condition in ${source}`,
        });
        continue;
      }
      out.set(sk, makeBinding(list[0]!, layer, source, keymap));
    }
    return out;
  }

  // Stage 1: Kernel defaults.
  const kernelSlots = collectScopeBindings(
    input.kernelKeybindings ?? defaultKernelKeybindings(actionList),
    "kernel", "kernel", undefined, true, true,
  );

  // Stage 2: Resolve `ui.keymap` selection (with 8I short-name resolution) and apply ancestor -> child.
  const kmRes = resolveKeymapSelection(input.keymapSelection, keymapIndex, conflicts, input.resolveKeymapName);
  const selLayer = kmRes.info.layer;
  const selectedKeymapSlots = new Map<string, ResolvedKeybinding>();
  if (kmRes.chain !== null) {
    for (const entry of kmRes.chain) {
      const perMap = collectScopeBindings(entry.keymap.bindings, selLayer, entry.id, entry.pluginId, true, false, entry.id);
      for (const [sk, b] of perMap) selectedKeymapSlots.set(sk, b);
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

  // Stage 4: Person-pack bindings (fc §5.5: own commands only, never foreign/reserved) and explicit
  // layer overrides (`server` < `user` < `local`), rejecting `project`.
  const explicitByLayer = new Map<"server" | "user" | "local", Keybinding[]>();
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
    list.push(...entry.bindings);
    explicitByLayer.set(entry.layer, list);
  }

  const applySelectedKeymap = (): void => {
    for (const [sk, b] of selectedKeymapSlots) slots.set(sk, b);
  };
  const applyPersonPackBindings = (layer: "server" | "user"): void => {
    for (const p of plugins) {
      if (p.layer !== layer || (p.keybindings?.length ?? 0) === 0) continue;
      // Pack proposals obey the own-command rule and never rebind reserved chords (fc §5.5).
      const perPack = collectScopeBindings(p.keybindings!, layer, p.pluginId, p.pluginId, false, false);
      for (const [sk, b] of perPack) slots.set(sk, b);
    }
  };
  const applyExplicitLayer = (layer: "server" | "user" | "local"): void => {
    const list = explicitByLayer.get(layer);
    if (list === undefined || list.length === 0) return;
    const perLayer = collectScopeBindings(list, layer, layer, undefined, true, layer === "user" || layer === "local");
    for (const [sk, b] of perLayer) slots.set(sk, b);
  };

  if (kmRes.chain !== null && (selLayer === "kernel" || selLayer === "bundled" || selLayer === "plugin" || selLayer === "server")) {
    applySelectedKeymap();
  }
  applyPersonPackBindings("server");
  applyExplicitLayer("server");
  if (kmRes.chain !== null && (selLayer === "managed" || selLayer === "user")) applySelectedKeymap();
  applyPersonPackBindings("user");
  applyExplicitLayer("user");
  if (kmRes.chain !== null && selLayer === "local") applySelectedKeymap();
  applyExplicitLayer("local");

  // Stage 5: Menus (fc §4.5: by location, group, order, ties by plugin ID before layer).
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
    cmpStr(a.source, b.source) ||
    (LAYER_ORDER[a.layer] - LAYER_ORDER[b.layer]) ||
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
 * Evaluates all bindings for `rawChord` against `context`, returning the winning binding or an
 * explicit `pluginConflict` (leaving the chord unbound) when multiple top-rank plugin proposals
 * match the active context simultaneously (fc §4.5).
 */
export function resolveContextBinding(
  resolved: ResolvedUiKeys,
  rawChord: string,
  context: ExprHostContext = {},
): ContextBindingMatch {
  const canon = canonicalizeChord(rawChord);
  if (canon === null) return {};
  let topRank = -1;
  let topMatches: ResolvedKeybinding[] = [];
  for (const b of resolved.keybindings) {
    if (b.chord !== canon) continue;
    if (b.when !== undefined && !truthy(evalExpr(b.when, context))) continue;
    const rank = bindingRank(b);
    if (rank > topRank) {
      topRank = rank;
      topMatches = [b];
    } else if (rank === topRank) {
      topMatches.push(b);
    }
  }
  if (topMatches.length === 0) return {};
  if (topMatches.length === 1) return { binding: topMatches[0]! };
  if (topMatches.every(isProposalBinding)) {
    const contenders: ConflictContender[] = topMatches
      .map((b) => ({ layer: b.layer, source: b.source, target: b.target }))
      .sort((a, b) => cmpStr(a.source, b.source) || cmpStr(targetKeyOf(a.target), targetKeyOf(b.target)));
    return {
      conflict: {
        reason: "pluginConflict",
        layer: topMatches[0]!.layer,
        source: contenders.map((c) => c.source).join(", "),
        chord: canon,
        contenders,
        message: `multiple plugin proposals match chord ${canon} in the active context; left unbound`,
      },
    };
  }
  // Non-proposal layers: conditional beats unconditional, then deterministic `whenKey` order.
  let best = topMatches[0]!;
  for (let i = 1; i < topMatches.length; i++) {
    const b = topMatches[i]!;
    const specDiff = (b.when !== undefined ? 1 : 0) - (best.when !== undefined ? 1 : 0);
    if (specDiff > 0 || (specDiff === 0 && cmpStr(b.whenKey, best.whenKey) < 0)) best = b;
  }
  return { binding: best };
}

/** Looks up the active resolved binding for `rawChord` in `context` (`undefined` if unbound or conflicted). */
export function lookupBinding(
  resolved: ResolvedUiKeys,
  rawChord: string,
  context: ExprHostContext = {},
): ResolvedKeybinding | undefined {
  return resolveContextBinding(resolved, rawChord, context).binding;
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
  const { binding, conflict } = resolveContextBinding(resolved, canon, options.context ?? {});
  const reserved = isReservedChord(canon);
  const escapeFocus = canon === PANEL_ESCAPE_CHORD;

  if (options.forwardedFromPanel === true) {
    if (conflict !== undefined) return { to: "ignored", reason: "conflict", conflict };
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
    return {
      to: "panel",
      ...(binding === undefined ? {} : { binding }),
      ...(conflict === undefined ? {} : { conflict }),
      reserved: false,
      escapeFocus: false,
    };
  }

  if (conflict !== undefined && !reserved) return { to: "ignored", reason: "conflict", conflict };
  if (binding !== undefined || reserved) {
    return { to: "host", ...(binding === undefined ? {} : { binding }), reserved, escapeFocus };
  }
  return { to: "ignored", reason: "unbound" };
}
