// The theme and layout a project shows (8K Task 4; plugins-first-class §4.3, §5.6, §5.7): the
// consumer of 8I's class-V kernel keys `ui.theme` and `ui.layout`.
//
// Which layer's value wins is the value resolver's (`customise/resolve.ts`): `local` over a
// trusted project's file over `user` over `server`, `managed` locking over all, and a project's
// value only for a `projectSettable` key. The winning values go to fin-node's
// `Registry.uiSelection`, which resolves each ref to an offered content pack's `ui.themes` or
// `ui.layouts` entry, or falls back to the base theme or the default layout and says why
// (`unset`, `invalidRef`, `unknownRef`). The answer keeps the layer each value came from, so a
// client can say "this project's file picked a theme that is not installed".

import type { UiSelection, UiSelectionRequest, ThemeBase } from "@finisher/core-types";
import { resolveValues } from "../../customise/resolve.ts";
import type { CustomiseLayer, Ignored, Snapshot } from "../../customise/types.ts";

/** Asks `Registry.uiSelection` (the `UiSelectionRequest` JSON in, the `UiSelection` JSON out). */
export type SelectUi = (requestJson: string) => Promise<string>;

/** What a client asks for. */
export interface AppearanceAsk {
  /** The project whose trusted file's layer applies. */
  readonly projectId?: string;
  /** The client's palette, which the base theme follows. */
  readonly base: ThemeBase;
  /** Store folders of the content packs offered here (enabled, and enabled for the project). */
  readonly packs: ReadonlyArray<string>;
  /** The surfaces the client can show; a layout's other surfaces are skipped. */
  readonly surfaces?: ReadonlyArray<string>;
}

/** Where a key's value came from: the layer, `kernel` for the table's default. */
interface FromLayer {
  readonly layer: CustomiseLayer;
}

export interface UiAppearance {
  readonly theme: UiSelection["theme"] & FromLayer;
  readonly layout: UiSelection["layout"] & FromLayer;
  /** Entries of the layers that did not apply to these keys (say, a key a project may not set). */
  readonly ignored: ReadonlyArray<Ignored>;
}

const KEYS = ["ui.theme", "ui.layout"] as const;

/** The theme and layout `snapshot`'s layers pick for `ask`, resolved by `select`. */
export async function uiAppearance(snapshot: Snapshot, ask: AppearanceAsk, select: SelectUi): Promise<UiAppearance> {
  const resolved = resolveValues(snapshot, { ...(ask.projectId === undefined ? {} : { projectId: ask.projectId }), keys: KEYS, audience: "person" });
  const theme = resolved.values["ui.theme"];
  const layout = resolved.values["ui.layout"];
  const request: UiSelectionRequest = {
    theme: theme?.value ?? null,
    layout: layout?.value ?? null,
    base: ask.base,
    packs: [...ask.packs],
    ...(ask.surfaces === undefined ? {} : { surfaces: [...ask.surfaces] }),
  };
  const selection = JSON.parse(await select(JSON.stringify(request))) as UiSelection;
  return {
    theme: { ...selection.theme, layer: theme?.layer ?? "kernel" },
    layout: { ...selection.layout, layer: layout?.layer ?? "kernel" },
    ignored: resolved.ignored.filter((entry) => entry.key !== undefined && (KEYS as ReadonlyArray<string>).includes(entry.key)),
  };
}
