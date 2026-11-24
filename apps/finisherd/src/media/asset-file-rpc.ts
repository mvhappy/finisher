// The asset-file RPCs of arch D40, out of `handlers.ts` (call-site lines only there):
// `asset.hash` (plan arch-schema9 Task 11: hash an asset's file now, `fin asset hash <id>
// [--wait]`, waited for here with `wait`: the job is the server's own), `asset.relink` (Task 15:
// convert a `legacy` asset, `fin asset relink <id>`) and `media.folder.map` (Task 7: the owner
// maps a linked folder's id to a folder here; the chain checked `library.admin`, the challenge
// and a device's roots). The first two open the project on demand and resolve `branch` as the
// store does; the records they lead to are the system author's (`hash-fill.ts`, `legacy-relink.ts`).
import type { AssetHashRequest, FinError, JobOwner, MediaFolderMapRequest } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import type { HashFill } from "./hash-fill.ts";
import type { LegacyRelink } from "./legacy-relink.ts";
import { type LinkedFolders, mediaFolderMap } from "./linked-folders.ts";
import type { HandlerCtx } from "../handler-ctx.ts";

type Guard = <A, R>(tag: string, self: Effect.Effect<A, FinError, R>) => Effect.Effect<A, FinError, R>;

export interface AssetFileRequest {
  readonly projectId: string;
  readonly asset: string;
  readonly branch: string;
}

export interface AssetFileRpcDeps {
  readonly guard: Guard;
  readonly media: { readonly hashFill?: Pick<HashFill, "hashNow">; readonly legacyRelink?: Pick<LegacyRelink, "relink">; readonly folders?: LinkedFolders } | undefined;
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "resolveBranch">;
  readonly ownerOf: (options: object) => JobOwner;
}

const unserved = (what: string, feature: string) => Effect.fail(finError("SERVER_UNAVAILABLE", `${what} is not served here`, { feature }));

export function assetFileHandlers({ guard, media, registry, ownerOf }: AssetFileRpcDeps) {
  const at = <A>(req: AssetFileRequest, f: (branch: string) => Effect.Effect<A, FinError>): Effect.Effect<A, FinError> =>
    Effect.andThen(registry.ensure(req.projectId), Effect.flatMap(registry.resolveBranch(req.projectId, req.branch), f));
  return {
    "asset.hash": (req: AssetHashRequest) =>
      guard(
        "asset.hash",
        media?.hashFill === undefined ? unserved("hashing", "assetHash") : at(req, (b) => media.hashFill!.hashNow(req.projectId, b, req.asset, { wait: req.wait, timeoutMs: req.timeoutMs })),
      ),
    "asset.relink": (req: AssetFileRequest) =>
      guard("asset.relink", media?.legacyRelink === undefined ? unserved("relinking", "assetRelink") : at(req, (b) => media.legacyRelink!.relink(req.projectId, b, req.asset))),
    "media.folder.map": (req: MediaFolderMapRequest, options: object) =>
      guard("media.folder.map", media?.folders === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "linked folders are not served here", { feature: "linkedFolders" })) : mediaFolderMap(media.folders, req, ownerOf(options))),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => assetFileHandlers({ guard: ctx.guard, media: ctx.mediaProxy, registry: ctx.registry, ownerOf: ctx.ownerOf });
