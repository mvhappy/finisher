// Context-time keybinding dispatch with `whileInPanel` (first-class spec §4.5, §5.5, §5.16; plan
// 8K Task 11). Pure: decides, per chord and active context, between dispatch, conflict and unbound.
import { evalExpr, truthy, type ExprHostContext } from "../ui-expr.ts";
import { PANEL_ESCAPE_CHORD, canonicalizeChord, isReservedChord } from "./chords.ts";
import { cmpContender, cmpStr, contenderOf } from "./order.ts";
import type {
  ContextBindingMatch,
  KeyDispatchResult,
  KeyFocusTarget,
  MatchKeyOptions,
  ResolvedKeybinding,
  ResolvedUiKeys,
} from "./types.ts";

/**
 * Effective precedence for lookup (Decision C3: the kernel and the default keymap beat plugin
 * proposals; a selected keymap and a person's own bindings beat both).
 */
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

const isProposal = (b: ResolvedKeybinding): boolean =>
  b.keymap === undefined && (b.layer === "plugin" || b.layer === "bundled");

/** Condition precedence within one scope: a conditional binding beats an unconditional one, then `whenKey` order. */
function pickByCondition(list: ReadonlyArray<ResolvedKeybinding>): ResolvedKeybinding {
  let best = list[0]!;
  for (let i = 1; i < list.length; i++) {
    const b = list[i]!;
    const specDiff = (b.when !== undefined ? 1 : 0) - (best.when !== undefined ? 1 : 0);
    if (specDiff > 0 || (specDiff === 0 && cmpStr(b.whenKey, best.whenKey) < 0)) best = b;
  }
  return best;
}

/**
 * Decides `rawChord` in `context` (fc §4.5: "a plugin proposes, a person disposes"). Every
 * binding for the chord whose `when` holds is a candidate, contested proposals included; the
 * strongest rank present decides. Among the kernel's, a selected keymap's or a person's bindings,
 * condition precedence picks one. Among proposals, condition precedence first picks each pack's
 * own binding; one pack dispatches, two or more are a `pluginConflict` leaving the chord unbound.
 */
export function resolveContextBinding(
  resolved: ResolvedUiKeys,
  rawChord: string,
  context: ExprHostContext = {},
): ContextBindingMatch {
  const canon = canonicalizeChord(rawChord);
  if (canon === null) return {};
  let topRank = -1;
  let top: ResolvedKeybinding[] = [];
  for (const b of [...resolved.keybindings, ...resolved.contested]) {
    if (b.chord !== canon) continue;
    if (b.when !== undefined && !truthy(evalExpr(b.when, context))) continue;
    const rank = bindingRank(b);
    if (rank > topRank) {
      topRank = rank;
      top = [b];
    } else if (rank === topRank) {
      top.push(b);
    }
  }
  if (top.length === 0) return {};
  if (!top.every(isProposal)) return { binding: pickByCondition(top) };

  const byPack = new Map<string, ResolvedKeybinding[]>();
  for (const b of top) {
    const list = byPack.get(b.source);
    if (list === undefined) byPack.set(b.source, [b]);
    else list.push(b);
  }
  const winners = [...byPack.values()].map(pickByCondition);
  const contested = new Set(resolved.contested);
  if (winners.length === 1 && !contested.has(winners[0]!)) return { binding: winners[0]! };
  const contenders = winners.map(contenderOf).sort(cmpContender);
  return {
    conflict: {
      reason: "pluginConflict",
      layer: top[0]!.layer,
      source: contenders.map((c) => c.source).join(", "),
      chord: canon,
      contenders,
      message: `multiple plugin proposals match chord ${canon} in the active context; left unbound`,
    },
  };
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
