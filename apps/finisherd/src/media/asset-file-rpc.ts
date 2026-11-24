// The asset-file RPCs of arch D40, out of `handlers.ts` (call-site lines only there):
// `asset.hash` (plan arch-schema9 Task 11: hash an asset's file now, `fin asset hash <id>
// [--wait]`) and `asset.relink` (Task 15: convert a `legacy` asset, `fin asset relink <id>`).
// Both open the project on demand and resolve `branch` as the store does; the records they lead
// to are the system author's (`hash-fill.ts`, `legacy-relink.ts`).
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import type { HashFill } from "./hash-fill.ts";
import type { LegacyRelink } from "./legacy-relink.ts";

type Guard = <A, R>(tag: string, self: Effect.Effect<A, FinError, R>) => Effect.Effect<A, FinError, R>;

export interface AssetFileRequest {
  readonly projectId: string;
  readonly asset: string;
  readonly branch: string;
}

export interface AssetFileRpcDeps {
  readonly guard: Guard;
  readonly media: { readonly hashFill?: Pick<HashFill, "hashNow">; readonly legacyRelink?: Pick<LegacyRelink, "relink"> } | undefined;
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "resolveBranch">;
}

const unserved = (what: string, feature: string) => Effect.fail(finError("SERVER_UNAVAILABLE", `${what} is not served here`, { feature }));

export function assetFileHandlers({ guard, media, registry }: AssetFileRpcDeps) {
  const at = <A>(req: AssetFileRequest, f: (branch: string) => Effect.Effect<A, FinError>): Effect.Effect<A, FinError> =>
    Effect.andThen(registry.ensure(req.projectId), Effect.flatMap(registry.resolveBranch(req.projectId, req.branch), f));
  return {
    "asset.hash": (req: AssetFileRequest) =>
      guard("asset.hash", media?.hashFill === undefined ? unserved("hashing", "assetHash") : at(req, (b) => media.hashFill!.hashNow(req.projectId, b, req.asset))),
    "asset.relink": (req: AssetFileRequest) =>
      guard("asset.relink", media?.legacyRelink === undefined ? unserved("relinking", "assetRelink") : at(req, (b) => media.legacyRelink!.relink(req.projectId, b, req.asset))),
  };
}
