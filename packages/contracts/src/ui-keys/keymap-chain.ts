// `ui.keymap` selection and `extends` chain resolution (first-class spec §4.3, §4.4, §5.5, §6.4;
// plan 8K Task 11). Pure, cycle-safe, bounded at `MAX_KEYMAP_EXTENDS_DEPTH` (16).
import type { Keymap } from "@finisher/core-types";
import type { CustomiseLayer } from "../generated/errors.ts";
import type { KeymapNameResolver, ResolvedKeymapInfo, UiKeyConflict, UiKeymapSelection } from "./types.ts";

/** Maximum `ui.keymaps[].extends` inheritance chain depth (fc §6.4, `manifest::ui::keys`). */
export const MAX_KEYMAP_EXTENDS_DEPTH = 16;

const RESERVED_DEVICE_NAMES: ReadonlySet<string> = new Set([
  "con", "prn", "aux", "nul",
  ...[1, 2, 3, 4, 5, 6, 7, 8, 9].flatMap((n) => [`com${n}`, `lpt${n}`]),
]);
const CONTENT_NAME_RE = /^[a-z0-9][a-z0-9-]{0,63}$/;

function segmentOk(s: string, maxRest: number): boolean {
  return (
    s.length >= 2 &&
    s.length <= maxRest + 1 &&
    /^[a-z0-9][a-z0-9-]*$/.test(s) &&
    !s.includes("--") &&
    !s.endsWith("-") &&
    !RESERVED_DEVICE_NAMES.has(s)
  );
}

/** Whether `ref` is a syntactically valid keymap reference (`@publisher/pack:name` or content name). */
export function isValidKeymapRef(ref: string): boolean {
  if (CONTENT_NAME_RE.test(ref)) return true;
  if (!ref.startsWith("@")) return false;
  const colon = ref.indexOf(":");
  if (colon <= 1) return false;
  const id = ref.slice(1, colon);
  const slash = id.indexOf("/");
  return slash > 0 && segmentOk(id.slice(0, slash), 38) && segmentOk(id.slice(slash + 1), 63) && CONTENT_NAME_RE.test(ref.slice(colon + 1));
}

export interface KeymapEntry {
  readonly id: string;
  readonly pluginId: string;
  readonly layer: CustomiseLayer;
  readonly keymap: Keymap;
}

export interface KeymapResolution {
  readonly info: ResolvedKeymapInfo;
  readonly chain: ReadonlyArray<KeymapEntry> | null;
  readonly inheritsKernelDefault: boolean;
}

/**
 * Fallback short-name lookup following fc §4.4 steps 2 & 5 when no external 8I name resolver is
 * supplied: person's `user` pack, then `server` pack, then a unique `bundled` pack; third-party
 * `plugin` packs are never reached by bare short name.
 */
function resolveShortLocally(short: string, keymapIndex: ReadonlyMap<string, KeymapEntry>): string | undefined {
  const entries = [...keymapIndex.values()].filter((e) => e.keymap.name === short);
  const userOwn = entries.find((e) => e.layer === "user");
  if (userOwn !== undefined) return userOwn.id;
  const serverOwn = entries.find((e) => e.layer === "server");
  if (serverOwn !== undefined) return serverOwn.id;
  const bundled = entries.filter((e) => e.layer === "bundled");
  return bundled.length === 1 ? bundled[0]!.id : undefined;
}

/**
 * Resolves `sel` (the winning value of 8I's `ui.keymap`) against `keymapIndex`, resolving short
 * names via `resolveKeymapName` (8I's `resolveName`) or local fc §4.4 steps while retaining the
 * requested spelling for diagnostics, and expanding `extends` up to `MAX_KEYMAP_EXTENDS_DEPTH`.
 */
export function resolveKeymapSelection(
  sel: UiKeymapSelection | undefined,
  keymapIndex: ReadonlyMap<string, KeymapEntry>,
  conflicts: UiKeyConflict[],
  resolveKeymapName?: KeymapNameResolver,
): KeymapResolution {
  const layer: CustomiseLayer = sel?.layer ?? "kernel";
  if (sel === undefined) return { info: { layer, fallback: "unset" }, chain: null, inheritsKernelDefault: true };
  if (sel.layer === "project") {
    const requested = typeof sel.value === "string" ? sel.value : undefined;
    conflicts.push({
      reason: "projectCannotBind",
      layer: "project",
      source: "project",
      ...(requested === undefined ? {} : { ref: requested }),
      message: "a project file cannot select a keymap",
    });
    return {
      info: { ...(requested === undefined ? {} : { requested }), layer: "project", fallback: "projectNotAllowed" },
      chain: null,
      inheritsKernelDefault: true,
    };
  }
  if (sel.value === null || sel.value === undefined) {
    return { info: { layer, fallback: "unset" }, chain: null, inheritsKernelDefault: true };
  }
  if (typeof sel.value !== "string" || !isValidKeymapRef(sel.value)) {
    const requested = typeof sel.value === "string" ? sel.value : undefined;
    conflicts.push({
      reason: "keymapInvalidRef",
      layer,
      source: layer,
      ...(requested === undefined ? {} : { ref: requested }),
      message: `ui.keymap value ${JSON.stringify(sel.value)} is not a valid keymap reference`,
    });
    return {
      info: { ...(requested === undefined ? {} : { requested }), layer, fallback: "invalidRef" },
      chain: null,
      inheritsKernelDefault: true,
    };
  }

  const requested = sel.value;
  let targetId: string | undefined;
  if (requested.startsWith("@")) {
    targetId = requested;
  } else if (resolveKeymapName !== undefined) {
    // An external resolver answers `"default"` for the built-in keymap; a miss (`null`) is a
    // failed lookup even for the spelling `default` (a dangling alias of that name), never a match.
    const hit = resolveKeymapName(requested);
    if (hit === "default") {
      return { info: { selected: "default", requested, layer }, chain: null, inheritsKernelDefault: true };
    }
    targetId = typeof hit === "string" ? hit : undefined;
  } else if (requested === "default") {
    return { info: { selected: "default", requested, layer }, chain: null, inheritsKernelDefault: true };
  } else {
    targetId = resolveShortLocally(requested, keymapIndex);
  }

  const root = targetId === undefined ? undefined : keymapIndex.get(targetId);
  if (root === undefined) {
    conflicts.push({
      reason: "keymapUnknown",
      layer,
      source: layer,
      ref: requested,
      message: `keymap ${requested} is not installed or offered here; falling back to default keymap`,
    });
    return { info: { requested, layer, fallback: "unknownRef" }, chain: null, inheritsKernelDefault: true };
  }

  const chain: KeymapEntry[] = [];
  const visited = new Set<string>();
  let cur: KeymapEntry | undefined = root;
  let hops = 0;
  let extendsDefault = false;

  while (cur !== undefined) {
    if (visited.has(cur.id)) {
      conflicts.push({
        reason: "keymapExtendsCycle",
        layer,
        source: cur.id,
        ref: cur.id,
        message: `keymap ${cur.id} extends itself in a cycle`,
      });
      return { info: { requested, layer, fallback: "extendsInvalid" }, chain: null, inheritsKernelDefault: true };
    }
    visited.add(cur.id);
    chain.push(cur);
    const ext = cur.keymap.extends;
    if (ext === undefined) break;
    hops++;
    if (hops > MAX_KEYMAP_EXTENDS_DEPTH) {
      conflicts.push({
        reason: "keymapExtendsDepth",
        layer,
        source: root.id,
        ref: requested,
        message: `keymap ${root.id} extends chain exceeds maximum depth ${MAX_KEYMAP_EXTENDS_DEPTH}`,
      });
      return { info: { requested, layer, fallback: "extendsInvalid" }, chain: null, inheritsKernelDefault: true };
    }
    if (ext === "default") {
      extendsDefault = true;
      break;
    }
    const nextId = ext.startsWith("@") ? ext : `${cur.pluginId}:${ext}`;
    const next = keymapIndex.get(nextId);
    if (next === undefined) {
      conflicts.push({
        reason: "keymapExtendsUnknown",
        layer,
        source: cur.id,
        ref: ext,
        message: `keymap ${cur.id} extends unknown keymap ${ext}`,
      });
      return { info: { requested, layer, fallback: "extendsInvalid" }, chain: null, inheritsKernelDefault: true };
    }
    cur = next;
  }

  chain.reverse(); // ancestor first, selected keymap last
  return {
    info: { selected: root.id, requested, layer },
    chain,
    inheritsKernelDefault: extendsDefault,
  };
}
