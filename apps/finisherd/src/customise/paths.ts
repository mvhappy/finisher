// Where the customisation layers live in server data (8I Decision 1, fc §4.2): the `server`
// layer's file and pack under `<server-data>/server/`, the `user` pack under
// `<server-data>/user/` (its values are the `customise` key of `settings.json`). Kept apart from
// `config.ts` so the layer readers load without the native module; `settings.json` and
// `managed-settings.json` are named by their owners (`config.ts` `settingsPath`, `agent/trust.ts`
// `MANAGED_SETTINGS`) and passed in.

import { join } from "node:path";

/** The `server` layer's folder: its file and its pack. */
export const SERVER_LAYER_DIR = "server";
/** The `user` layer's folder: its pack. */
export const USER_LAYER_DIR = "user";
export const CUSTOMISE_FILE = "customise.json";
export const PACK_DIR = "pack";

export const serverCustomisePath = (serverData: string): string => join(serverData, SERVER_LAYER_DIR, CUSTOMISE_FILE);
export const serverPackDir = (serverData: string): string => join(serverData, SERVER_LAYER_DIR, PACK_DIR);
export const userPackDir = (serverData: string): string => join(serverData, USER_LAYER_DIR, PACK_DIR);

/** Every file and folder a snapshot reads. */
export interface LayerFiles {
  /** `managed-settings.json`: its `customise` key is the ceiling. */
  readonly managed: string;
  /** `settings.json`: its `customise` key is the `user` layer. */
  readonly settings: string;
  /** `server/customise.json`, the `server` layer. */
  readonly server: string;
  readonly serverPack: string;
  readonly userPack: string;
}

export function layerFiles(serverData: string, owned: { readonly settings: string; readonly managed: string }): LayerFiles {
  return { managed: owned.managed, settings: owned.settings, server: serverCustomisePath(serverData), serverPack: serverPackDir(serverData), userPack: userPackDir(serverData) };
}
