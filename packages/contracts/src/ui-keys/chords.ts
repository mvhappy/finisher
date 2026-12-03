// Platform-neutral chord grammar, reserved chords, unbindable trust actions, and closed menu
// locations (first-class spec §5.5, §5.16; plan 8K Tasks 5 & 11). Every closed table is read
// directly from the schema export (`generated/ui-tables.ts`), never copied by hand.
import { UI_TABLES } from "../generated/ui-tables.ts";

/** Closed table of platform-neutral chord modifiers, in canonical order (`mod`, `shift`, `alt`). */
export const CHORD_MODIFIERS: ReadonlyArray<string> = UI_TABLES.chordModifiers;

/** Closed table of lowercase ASCII chord key names. */
export const CHORD_KEYS: ReadonlyArray<string> = UI_TABLES.chordKeys;

/**
 * Chords reserved by the host shell or any supported OS (flat platform-neutral union table).
 * No plugin binding or keymap (bundled ones included) may bind these; only `user` and `local`
 * layers may rebind them.
 */
export const RESERVED_CHORDS: ReadonlyArray<string> = UI_TABLES.reservedChords;

/** Plain `escape`: returns focus from a focused panel to the host and returns tools to select. */
export const PANEL_ESCAPE_CHORD: string = UI_TABLES.panelEscapeChord;

/** Seeded trust-dialog actions (the entire `trust` / `trust.*` namespace is bindable by no layer). */
export const TRUST_ACTIONS: ReadonlyArray<string> = UI_TABLES.trustActions;

/** Closed non-toolbar `ui.menus[].where` locations. */
export const MENU_LOCATIONS: ReadonlyArray<string> = UI_TABLES.menuLocations;

/** Closed toolbar zones for `toolbar:<zone>` menu placements. */
export const TOOLBAR_ZONES: ReadonlyArray<string> = UI_TABLES.toolbarZones;

const MODIFIER_INDEX: ReadonlyMap<string, number> = new Map(CHORD_MODIFIERS.map((m, i) => [m, i]));
const KEY_SET: ReadonlySet<string> = new Set(CHORD_KEYS);
const RESERVED_SET: ReadonlySet<string> = new Set(RESERVED_CHORDS);
const TRUST_SET: ReadonlySet<string> = new Set(TRUST_ACTIONS);
const MENU_LOCATION_SET: ReadonlySet<string> = new Set(MENU_LOCATIONS);
const TOOLBAR_ZONE_SET: ReadonlySet<string> = new Set(TOOLBAR_ZONES);
const ACTION_ID_RE = /^[a-z][A-Za-z0-9]*(?:\.[a-z][A-Za-z0-9]*)*$/;

/** A parsed, canonicalised platform-neutral chord (`mod+shift+alt+<key>`). */
export interface ParsedChord {
  /** Modifiers in `CHORD_MODIFIERS` order, each at most once. */
  readonly modifiers: ReadonlyArray<string>;
  /** Key from `CHORD_KEYS`. */
  readonly key: string;
  /** Canonical string spelling (`mod+shift+k`, `space`, `escape`). */
  readonly canonical: string;
}

export type ChordErrorKind = "empty" | "emptySegment" | "whitespace" | "unknownModifier" | "duplicateModifier" | "unknownKey";

export interface ChordParseError {
  readonly kind: ChordErrorKind;
  readonly token?: string;
  readonly message: string;
}

export type ChordParseResult =
  | { readonly ok: true; readonly chord: ParsedChord }
  | { readonly ok: false; readonly error: ChordParseError };

/** Parses a chord string such as `"mod+shift+k"` or `"space"` into canonical form. */
export function parseChord(raw: string): ChordParseResult {
  if (raw.length === 0) {
    return { ok: false, error: { kind: "empty", message: "chord is empty" } };
  }
  if (/\s/.test(raw)) {
    return { ok: false, error: { kind: "whitespace", message: "chord must not contain whitespace" } };
  }
  const parts = raw.split("+");
  if (parts.some((p) => p.length === 0)) {
    return { ok: false, error: { kind: "emptySegment", message: "chord has an empty segment around `+`" } };
  }
  const keyRaw = parts[parts.length - 1]!;
  const seen = new Array<boolean>(CHORD_MODIFIERS.length).fill(false);
  for (let i = 0; i < parts.length - 1; i++) {
    const modRaw = parts[i]!;
    const idx = MODIFIER_INDEX.get(modRaw);
    if (idx === undefined) {
      return {
        ok: false,
        error: {
          kind: "unknownModifier",
          token: modRaw,
          message: `${JSON.stringify(modRaw)} is not a platform-neutral modifier (use ${CHORD_MODIFIERS.join(", ")})`,
        },
      };
    }
    if (seen[idx]) {
      const mod = CHORD_MODIFIERS[idx]!;
      return {
        ok: false,
        error: { kind: "duplicateModifier", token: mod, message: `modifier ${JSON.stringify(mod)} is repeated` },
      };
    }
    seen[idx] = true;
  }
  if (!KEY_SET.has(keyRaw)) {
    return {
      ok: false,
      error: {
        kind: "unknownKey",
        token: keyRaw,
        message: `${JSON.stringify(keyRaw)} is not a key in the chord key table`,
      },
    };
  }
  const modifiers: string[] = [];
  for (let i = 0; i < seen.length; i++) {
    if (seen[i]) modifiers.push(CHORD_MODIFIERS[i]!);
  }
  const canonical = modifiers.length === 0 ? keyRaw : `${modifiers.join("+")}+${keyRaw}`;
  return { ok: true, chord: { modifiers, key: keyRaw, canonical } };
}

/** Returns the canonical chord string, or `null` if `raw` fails the chord grammar. */
export function canonicalizeChord(raw: string): string | null {
  const res = parseChord(raw);
  return res.ok ? res.chord.canonical : null;
}

/** Whether `chord` (canonicalised) is in `RESERVED_CHORDS`. Invalid strings return `false`. */
export function isReservedChord(chord: string | ParsedChord): boolean {
  const canon = typeof chord === "string" ? canonicalizeChord(chord) : chord.canonical;
  return canon !== null && RESERVED_SET.has(canon);
}

/**
 * Whether `action` is an unbindable trust action: the entire `trust` namespace (`trust` or
 * `trust.*`), case-sensitive, plus any seeded entry in `TRUST_ACTIONS`.
 */
export function isTrustAction(action: string): boolean {
  return action === "trust" || action.startsWith("trust.") || TRUST_SET.has(action);
}

/** Whether `action` matches the dotted shell action-id grammar (`[a-z][A-Za-z0-9]*` segments). */
export function isValidActionId(action: string): boolean {
  return ACTION_ID_RE.test(action);
}

/** Whether `where` is a valid `ui.menus[].where` location (`MENU_LOCATIONS` or `toolbar:<zone>`). */
export function isMenuLocation(where: string): boolean {
  if (MENU_LOCATION_SET.has(where)) return true;
  if (where.startsWith("toolbar:")) return TOOLBAR_ZONE_SET.has(where.slice("toolbar:".length));
  return false;
}
