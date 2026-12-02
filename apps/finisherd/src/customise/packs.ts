// Lookups over a snapshot's packs shared by the value and name resolvers (8I Tasks 5, 6).

import type { ProfileContribution } from "@finisher/core-types";
import type { CustomiseLayer, SnapshotPack } from "./types.ts";

/** A qualified id `@publisher/name:<local>` split at its last colon, or `undefined` for a bare name. */
export function splitId(id: string): { readonly owner: string; readonly local: string } | undefined {
  const colon = id.lastIndexOf(":");
  return id.startsWith("@") && colon > 0 ? { owner: id.slice(0, colon), local: id.slice(colon + 1) } : undefined;
}

/** Profile `id`'s definition and the layer it applies at: a pack's at `plugin`, a person's own at its pack's layer (§4.7). */
export function findProfile(packs: ReadonlyArray<SnapshotPack>, id: string): { readonly def: ProfileContribution; readonly layer: CustomiseLayer } | undefined {
  const parts = splitId(id);
  if (parts === undefined) return undefined;
  for (const p of packs) {
    if (p.id !== parts.owner) continue;
    const def = p.profiles.find((x) => x.name === parts.local);
    if (def !== undefined) return { def, layer: p.person === true ? p.home : "plugin" };
  }
  return undefined;
}
