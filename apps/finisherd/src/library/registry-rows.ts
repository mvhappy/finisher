// The registry's row codec (split from `registry.ts`, plan arch-schema9 Task 7): the
// `libraries` columns as stored (JSON text for the lists and settings, the detected storage
// beside the owner's override) and the `LibraryRow` the registry hands out.
import type { VolumeIdentity } from "@finisher/core-types";
import type { LibraryRow, LibraryScan, LibraryState, LibraryStorage } from "./registry.ts";
import { parseEnablers } from "./stage-enablers.ts";

export interface DbRow {
  id: string;
  name: string;
  nameKey: string;
  root: string;
  rootKey: string;
  aliases: string;
  volume: string;
  storage: string;
  storageOverride: string | null;
  state: LibraryState;
  offlineReason: string | null;
  include: string | null;
  exclude: string;
  kinds: string;
  scan: string;
  hydrate: number;
  bandwidthMiBs: number | null;
  stages: string;
  stageEnablers: string;
  gen: number;
  createdBy: string;
  createdAt: number;
  lastPollAt: number | null;
  lastFullAt: number | null;
}

/** The effective storage kind: the owner's override, else the detected one (with a sync provider). */
export function effectiveStorage(detected: string, override: LibraryStorage | undefined): { storage: LibraryStorage; provider?: string } {
  const [kind, provider] = detected.split(":") as [string, string | undefined];
  const storage = override ?? (kind === "network" || kind === "sync" ? kind : "local");
  return storage === "sync" && provider !== undefined && kind === "sync" ? { storage, provider } : { storage };
}

export function parseRow(r: DbRow): LibraryRow {
  const override = r.storageOverride === null ? undefined : (r.storageOverride as LibraryStorage);
  const { storage, provider } = effectiveStorage(r.storage, override);
  return {
    id: r.id,
    name: r.name,
    root: r.root,
    rootKey: r.rootKey,
    aliases: JSON.parse(r.aliases) as string[],
    volume: JSON.parse(r.volume) as VolumeIdentity,
    storage,
    ...(provider === undefined ? {} : { provider }),
    storageDetected: r.storage,
    ...(override === undefined ? {} : { storageOverride: override }),
    state: r.state,
    ...(r.offlineReason === null ? {} : { offlineReason: r.offlineReason }),
    ...(r.include === null ? {} : { include: JSON.parse(r.include) as string[] }),
    exclude: JSON.parse(r.exclude) as string[],
    kinds: JSON.parse(r.kinds) as string[] | "all",
    scan: JSON.parse(r.scan) as LibraryScan,
    hydrate: r.hydrate !== 0,
    ...(r.bandwidthMiBs === null ? {} : { bandwidthMiBs: r.bandwidthMiBs }),
    stages: JSON.parse(r.stages) as string[],
    stageEnablers: parseEnablers(r.stageEnablers),
    gen: r.gen,
    createdBy: r.createdBy,
    createdAt: r.createdAt,
    ...(r.lastPollAt === null ? {} : { lastPollAt: r.lastPollAt }),
    ...(r.lastFullAt === null ? {} : { lastFullAt: r.lastFullAt }),
  };
}

export const COLUMNS =
  "id, name, nameKey, root, rootKey, aliases, volume, storage, storageOverride, state, offlineReason, include, exclude, kinds, scan, " +
  "hydrate, bandwidthMiBs, stages, stageEnablers, gen, createdBy, createdAt, lastPollAt, lastFullAt";
