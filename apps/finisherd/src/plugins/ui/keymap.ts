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
const DEFAULT_KEYMAP = "default";

/**
 * `snapshot` with the built-in keymap `default` as a kernel name, so 8I's name resolver answers it
 * at step 5 like any kernel name while a person's alias named `default` still wins at step 1 and a
 * dangling one is still refused (a refusal the resolver reports as `keymapUnknown`).
 */
function withDefaultKeymap(snapshot: Snapshot): Snapshot {
  const keymap = snapshot.kernelNames?.keymap ?? [];
  if (keymap.includes(DEFAULT_KEYMAP)) return snapshot;
  return { ...snapshot, kernelNames: { ...snapshot.kernelNames, keymap: [...keymap, DEFAULT_KEYMAP] } };
}

/** Resolves menus and keybindings using 8I's value and name resolvers over `snapshot`. */
export function resolveUiKeysFromSnapshot(snapshot: Snapshot, ask: UiKeysFromSnapshotAsk = {}): ResolvedUiKeys {
  const { projectId, ...rest } = ask;
  const resolved = resolveValues(snapshot, {
    ...(projectId === undefined ? {} : { projectId }),
    keys: KEYMAP_KEYS,
    audience: "person",
  });
  const names = withDefaultKeymap(snapshot);
  return resolveUiKeys({
    ...rest,
    keymapSelection: resolved.values["ui.keymap"],
    resolveKeymapName: (shortName) => {
      const hit = resolveName(names, "keymap", shortName);
      return "code" in hit ? null : hit.id;
    },
  });
}
