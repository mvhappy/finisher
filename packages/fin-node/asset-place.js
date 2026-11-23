// An asset file's limits and the placing of a workspace file into `assets/` (plan 7G Decisions 9
// and 10) over crates/fin-node/src/asset_place.rs; types in `asset-place.d.ts`.
import { call, native } from "./native.js";

/** The limits of `path` (beneath `root` when given); see `asset-place.d.ts`. */
export async function assetCheck(root, path) {
  return JSON.parse(await call(native.assetCheck(root ?? null, path)));
}

/** The staged copy of `path` beneath `root` at `dest`; see `asset-place.d.ts`. */
export async function assetStage(root, path, dest) {
  return JSON.parse(await call(native.assetStage(root, path, dest)));
}

/** The staged copy placed into `dir` by its content; see `asset-place.d.ts`. */
export async function assetPlace(stage, dir, stem, ext) {
  return JSON.parse(await call(native.assetPlace(stage, dir, stem, ext)));
}

/** @internal `test-hooks` builds only: the next `assetStage` of `source` rewrites it with `bytes` after its first piece. */
export const assetStageRewriteForTest = native.assetStageRewriteForTest;
