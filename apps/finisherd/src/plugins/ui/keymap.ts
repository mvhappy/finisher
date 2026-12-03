// Consumer of 8I's class-V key `ui.keymap` and 8I's name resolver (8K Task 11; fc §4.3, §4.4, §5.5).
// Resolves the winning `ui.keymap` value through `customise/resolve.ts`, resolves short names and
// person-defined aliases through `customise/names.ts`, and feeds them into `@finisher/contracts`'
// pure menu and keybinding resolver (`resolveUiKeys`).
import { resolveUiKeys, type ResolveUiKeysInput, type ResolvedUiKeys } from "@finisher/contracts";
import { resolveName } from "../../customise/names.ts";
import { resolveValues } from "../../customise/resolve.ts";
import type { Snapshot } from "../../customise/types.ts";

export interface UiKeysFromSnapshotAsk extends Omit<ResolveUiKeysInput, "keymapSelection" | "resolveKeymapName"> {
  /** Project id whose `local` layer applies (`ui.keymap` is never project-settable). */
  readonly projectId?: string;
}

const KEYMAP_KEYS = ["ui.keymap"] as const;

/** Resolves menus and keybindings using 8I's value and name resolvers over `snapshot`. */
export function resolveUiKeysFromSnapshot(snapshot: Snapshot, ask: UiKeysFromSnapshotAsk = {}): ResolvedUiKeys {
  const { projectId, ...rest } = ask;
  const resolved = resolveValues(snapshot, {
    ...(projectId === undefined ? {} : { projectId }),
    keys: KEYMAP_KEYS,
    audience: "person",
  });
  return resolveUiKeys({
    ...rest,
    keymapSelection: resolved.values["ui.keymap"],
    resolveKeymapName: (shortName) => {
      const hit = resolveName(snapshot, "keymap", shortName);
      return "code" in hit ? null : hit.id;
    },
  });
}
