// Pure menu and keybinding resolver with `whileInPanel` (first-class spec §4.2, §4.3, §4.5,
// §5.5, §5.16; plan 8K Task 11). Pure, zero I/O, deterministic across input order.
import type { Keybinding, MenuEntry } from "@finisher/core-types";
import type { CustomiseLayer } from "../generated/errors.ts";
import type { ExprJson } from "../ui-expr.ts";
import { SEED_SHELL_ACTIONS, defaultKernelKeybindings, type ShellAction, type WhileInPanel } from "./actions.ts";
import {
  canonicalizeChord,
  isMenuLocation,
  isReservedChord,
  isTrustAction,
  isValidActionId,
  parseChord,
} from "./chords.ts";
import { type KeymapEntry, resolveKeymapSelection } from "./keymap-chain.ts";
import { LAYER_ORDER, cmpBinding, cmpContender, cmpStr, contenderOf, targetKeyOf } from "./order.ts";
import type {
  BindingTarget,
  CommandDescriptor,
  ConflictContender,
  ResolveUiKeysInput,
  ResolvedKeybinding,
  ResolvedMenuEntry,
  ResolvedUiKeys,
  UiKeyConflict,
  UiKeyWarning,
} from "./types.ts";

export type * from "./types.ts";
export { lookupBinding, matchKey, resolveContextBinding } from "./dispatch.ts";

/** The person's own pack (fc §4.2), the only one whose bindings may rebind a reserved chord. */
const LOCAL_USER_PACK = "@local/user";
const CONTENT_NAME_RE = /^[a-z0-9][a-z0-9-]{0,63}$/;
function canonicalJson(v: ExprJson): string {
  if (v === null || typeof v !== "object") return JSON.stringify(v);
  if (Array.isArray(v)) return `[${v.map(canonicalJson).join(",")}]`;
  const keys = Object.keys(v).sort(cmpStr);
  return `{${keys.map((k) => `${JSON.stringify(k)}:${canonicalJson(v[k]!)}`).join(",")}}`;
}

const whenKeyOf = (when: ExprJson | undefined): string => (when === undefined ? "" : canonicalJson(when));
const slotKeyOf = (chord: string, whenKey: string): string => `${chord}\0${whenKey}`;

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

  // Stage 3: Base slots (`kernel` reserved always; non-reserved kernel if default inherited), then
  // plugin proposals (fc §4.5). A proposal is refused (`chordTaken`) only where the default keymap,
  // the selected keymap or (for an installed plugin) an accepted bundled proposal holds the same chord unconditionally or
  // under the same condition, since it could then never dispatch. Every other proposal is kept as a
  // candidate, including two packs' identical ones (`contested`): which one dispatches, or whether
  // overlapping proposals conflict, is decided per context (`resolveContextBinding`).
  const slots = new Map<string, ResolvedKeybinding>();
  for (const [k, b] of kernelSlots) {
    if (kmRes.inheritsKernelDefault || b.reserved) slots.set(k, b);
  }
  const proposals: ResolvedKeybinding[] = [];
  const contested: ResolvedKeybinding[] = [];
  const bundledBase = new Map<string, ResolvedKeybinding>();

  const baseWinnerFor = (chord: string, whenKey: string): ResolvedKeybinding | undefined => {
    for (const base of [selectedKeymapSlots, slots, bundledBase]) {
      const hit = base.get(slotKeyOf(chord, whenKey)) ?? base.get(slotKeyOf(chord, ""));
      if (hit !== undefined) return hit;
    }
    return undefined;
  };

  function applyPluginProposals(targetLayer: "bundled" | "plugin"): void {
    const bySlot = new Map<string, ResolvedKeybinding[]>();
    for (const p of plugins) {
      if (p.layer !== targetLayer || (p.keybindings?.length ?? 0) === 0) continue;
      // Exact canonical duplicates within one pack are `duplicateKeybinding` before packs are compared.
      for (const [sk, b] of collectScopeBindings(p.keybindings!, targetLayer, p.pluginId, p.pluginId, false, false)) {
        const list = bySlot.get(sk);
        if (list === undefined) bySlot.set(sk, [b]);
        else list.push(b);
      }
    }
    const accepted: Array<[string, ResolvedKeybinding]> = [];
    for (const sk of [...bySlot.keys()].sort(cmpStr)) {
      const list = bySlot.get(sk)!.sort(cmpBinding);
      const sample = list[0]!;
      const winner = baseWinnerFor(sample.chord, sample.whenKey);
      if (winner !== undefined) {
        for (const item of list) {
          conflicts.push({
            reason: "chordTaken", layer: targetLayer, source: item.source,
            chord: item.chord, whenKey: item.whenKey, target: item.target,
            winner: contenderOf(winner),
            message: `chord ${item.chord} is already bound by ${winner.source}`,
          });
        }
        continue;
      }
      if (list.length > 1) {
        const contenders: ConflictContender[] = list.map(contenderOf).sort(cmpContender);
        conflicts.push({
          reason: "pluginConflict", layer: targetLayer,
          source: contenders.map((c) => c.source).join(", "),
          chord: sample.chord, whenKey: sample.whenKey, contenders,
          message: `multiple plugins proposed chord ${sample.chord}; left unbound until resolved`,
        });
        contested.push(...list);
        continue;
      }
      proposals.push(sample);
      accepted.push([sk, sample]);
    }
    // Bundled proposals become the base for installed plugins only once every bundled pack is
    // staged: among themselves they contend per context (per-pack precedence, cross-pack conflict).
    if (targetLayer === "bundled") for (const [sk, b] of accepted) bundledBase.set(sk, b);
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
      // A person's pack names its own commands or shell actions (fc §5.5); only `@local/user` in the
      // `user` layer may rebind a reserved chord, never `@local/server` (the workspace pack) nor any
      // other id (fc §2.3; as `fin-plugin-api` `provenance::binds_reserved_chords`).
      const ownBindings = layer === "user" && p.pluginId === LOCAL_USER_PACK;
      const perPack = collectScopeBindings(p.keybindings!, layer, p.pluginId, p.pluginId, false, ownBindings);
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

  // A proposal whose exact (chord, condition) a later layer bound can never dispatch: dropped.
  const unshadowed = (b: ResolvedKeybinding): boolean => !slots.has(slotKeyOf(b.chord, b.whenKey));
  const keybindings = [...slots.values(), ...proposals.filter(unshadowed)].sort(cmpBinding);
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

  return { keymap: kmRes.info, keybindings, contested: contested.filter(unshadowed).sort(cmpBinding), menus, conflicts, warnings };
}
