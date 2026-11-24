// Sample payloads of the `asset.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P, W } from "./shared.ts";

export const ASSET_PAYLOADS: { readonly [T in Extract<FinRpcTag, `asset.${string}`>]: Record<string, unknown> } = {
  "asset.probe": { projectId: P, path: "/nowhere/a.png" },
  "asset.reprobe": { ...W, asset: "a1", branch: "main", deep: true },
  "asset.hash": { projectId: P, asset: "a1", branch: "main" },
  "asset.relink": { projectId: P, asset: "a1", branch: "main" },
};
