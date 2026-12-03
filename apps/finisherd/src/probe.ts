// `asset.probe`'s probe (review of Task 5, M2; the dangling-symlink finding after it).
import type { FinError, Principal, Probe } from "@finisher/contracts";
import { assetCheck, libraryProbeFile, probe, probeAsMatte, probeBeneath } from "@finisher/fin-node";
import { Effect } from "effect";
import { pathNotAllowed } from "./chain/fixes.ts";
import { type ChainProjects, inside, libraryReach, rootsOf } from "./chain/resolve.ts";
import { attempt, attemptJson, finError } from "./errors.ts";
import type { CataloguedFile } from "./library/reach.ts";
import type { Deadline } from "./media/deadline.ts";
import { forClient, ORIGINAL_FS } from "./media/original-fs.ts";
import { inProcessLimit, type MediaProbeWorker } from "./media/probe-worker.ts";
import { LIMITS, type LimitUse, maxBytes } from "@finisher/contracts/limits";

const TAG = "asset.probe";

/**
 * The probe of `path`, canonical and checked by the chain, for `principal`. An unrestricted
 * principal gets a plain probe. A principal with roots (or a call without one, failing closed)
 * gets a probe beneath the root that holds `path` (its project's folder: `projectId`'s, for a
 * protocol 2 probe), opened from that folder without following any symlink. A path check alone
 * cannot do this: a dangling symlink canonicalises to itself, and a symlink can be swapped in
 * after any check; either way the open refuses, `PATH_NOT_ALLOWED`, and nothing of the target
 * is read.
 *
 * `as: "matte"` (6D Decision 22): the probe of a video file as a `matte` asset (fin-probe's
 * `Probe::matte`: its video stream, audio ignored; a file with no video is
 * `UNSUPPORTED_CONTAINER`).
 *
 * `stage` (6D Decision 13): where a sniffed SVG's bytes are copied, for `media.svgCheck` (from the
 * probe's own handle, so the check sees exactly what was probed; fin-node parses no SVG).
 *
 * `worker` (MEDIAIO-2 part 2): a media file whose tables are over the in-process limit
 * (`MEDIA_LIMIT {inProcessLimit}`) is probed by a cold `media.probe` job instead, opened as this
 * probe opened it (`media/probe-worker.ts`), within `deadline` when the caller has one; without
 * one the in-process refusal stands.
 */
export function probeFor(
  principal: Principal | undefined,
  deps: ChainProjects,
  projectId: string | undefined,
  path: string,
  as?: "matte",
  stage?: string,
  worker?: { readonly probes: MediaProbeWorker; readonly deadline?: Deadline },
): Effect.Effect<Probe, FinError> {
  const probed = probeFile(principal, deps, projectId, path, as === "matte" ? undefined : stage, worker);
  return as === "matte" ? Effect.flatMap(probed, (p) => attemptJson<Probe>(async () => probeAsMatte(JSON.stringify(p), path))) : probed;
}

/** A native probe of the original at `path`, under the shared limiter (#218): its deadline, the budget, the stuck mounts. */
const onOriginal = <T>(path: string, f: () => Promise<T>): Promise<T> =>
  ORIGINAL_FS.call(path, f, { kind: "probe" }).catch((e: unknown) => {
    throw forClient(e);
  });

/** How `asset.probe` opens a file for a principal: a catalogued library file, a plain open, or beneath a root (`plugins/files/input.ts` routes an import's source the same way). */
export type Route = { readonly via: "library"; readonly row: CataloguedFile } | { readonly via: "plain" } | { readonly via: "beneath"; readonly root: string };

export function routeOf(principal: Principal | undefined, deps: ChainProjects, projectId: string | undefined, path: string): Effect.Effect<Route, FinError> {
  return Effect.gen(function* () {
    // 5D Decision 47: a catalogued library file is read through the opener with its row, for
    // every principal that reaches its library; `probe(path)` never opens a library file.
    const row = principal === undefined || deps.libraryFile === undefined ? undefined : yield* deps.libraryFile(path);
    if (row !== undefined && principal !== undefined && libraryReach(principal, row.library)) {
      // A placeholder's data is not on this machine: refused without reading, unless the
      // library hydrates (`FILE_CLOUD_ONLY`, `open_for_read` decides the rest).
      if (row.state === "cloudOnly" && !row.hydrate) {
        return yield* Effect.fail(finError("FILE_CLOUD_ONLY", "the file is a cloud placeholder whose data is not on this machine", {}, "Make the file available offline in its sync client, then try again."));
      }
      if (row.offline) {
        return yield* Effect.fail(finError("LIBRARY_OFFLINE", "the file's library is offline", { library: row.library }, "Wait for the library to come back, or ask the owner of this Finisher server to check its folder."));
      }
      return { via: "library", row } as const;
    }
    // "Restricted" is decided by `rootsOf` alone, as the chain decides it (review of Task 7, L3).
    const roots = principal === undefined ? [] : yield* rootsOf(principal, deps, projectId);
    if (roots === undefined) return { via: "plain" } as const;
    // The innermost root that holds it (projects' folders may nest).
    const root = roots.filter((r) => inside(path, r)).sort((a, b) => b.length - a.length)[0];
    if (root === undefined) return yield* Effect.fail(pathNotAllowed(TAG, path));
    return { via: "beneath", root } as const;
  });
}

const beneathRefused = (path: string) => (e: FinError) => (e.code === "PATH_NOT_ALLOWED" ? pathNotAllowed(TAG, path) : e);

function probeFile(
  principal: Principal | undefined,
  deps: ChainProjects,
  projectId: string | undefined,
  path: string,
  stage: string | undefined,
  worker: { readonly probes: MediaProbeWorker; readonly deadline?: Deadline } | undefined,
): Effect.Effect<Probe, FinError> {
  return Effect.flatMap(routeOf(principal, deps, projectId, path), (route) => {
    const here = ((): Effect.Effect<Probe, FinError> => {
      switch (route.via) {
        case "library":
          return attemptJson<Probe>(() => onOriginal(path, () => libraryProbeFile(route.row.root, route.row.rel, route.row.expect, route.row.hydrate, path, stage)));
        case "plain":
          return attemptJson<Probe>(() => onOriginal(path, () => probe(path, stage)));
        case "beneath":
          return Effect.mapError(attemptJson<Probe>(() => onOriginal(path, () => probeBeneath(route.root, path, stage))), beneathRefused(path));
      }
    })();
    if (worker === undefined) return here;
    // MEDIAIO-2 part 2: tables over the in-process limit are read by a cold worker, granted this file alone.
    const via = route.via === "library" ? ({ via: "library", row: route.row } as const) : ({ via: "path" } as const);
    const opts = { ...(worker.deadline === undefined ? {} : { deadline: worker.deadline }), ...(projectId === undefined ? {} : { projectId }) };
    return Effect.catchIf(here, inProcessLimit, (e) => worker.probes.probe(via, path, e, opts));
  });
}

/**
 * The limits of the linked file `path` for `principal` (plan 7G Decision 10, split by #869),
 * opened as `probeFor` opens it, from its size and first bytes only, **before anything probes
 * it**: a linked file is never copied, so a media file or image has no size limit
 * (`linkedMaxBytes`); an SVG or Lottie template, read whole, is `ASSET_TOO_LARGE {path, size, max,
 * kind}` over 16 MiB; a type outside fin-probe's allow-list is `ASSET_TYPE_UNSUPPORTED {path,
 * detected?}`. A catalogued library file is opened only by its catalogue's opener (5D Decision
 * 20), which may hydrate it, so its catalogue row's size is checked first (#668, nothing opened)
 * against the largest linked limit when every kind has one, or, for an `.svg`, `.svgz`,
 * `.lottie` or `.json` name, the 16 MiB limit of that kind (#732: `ASSET_TOO_LARGE {path, size,
 * max, kind, reason: "catalogued"}`); any other kind's own limit is checked from the probe's
 * answer (`probeLimit`, before any check worker runs).
 */
export function assetLimits(principal: Principal | undefined, deps: ChainProjects, projectId: string | undefined, path: string): Effect.Effect<void, FinError> {
  return Effect.flatMap(routeOf(principal, deps, projectId, path), (route) => {
    if (route.via === "library") {
      const size = route.row.expect.size;
      const byName = catalogueKind(path);
      const max = byName === undefined ? LARGEST_LINKED : (maxBytes("linked", byName) ?? LARGEST_LINKED);
      if (max === undefined || size <= max) return Effect.void;
      const details = byName === undefined ? { path, size, max, reason: "catalogued" } : { path, size, max, kind: byName, reason: "catalogued" };
      return Effect.fail(finError("ASSET_TOO_LARGE", `the file is ${size} bytes; an asset is at most ${max} bytes`, details, `use a smaller file: an asset is at most ${Math.floor(max / 2 ** 20)} MiB`));
    }
    const root = route.via === "beneath" ? route.root : undefined;
    return Effect.asVoid(Effect.mapError(attempt(() => ORIGINAL_FS.call(path, () => assetCheck(root, path))), beneathRefused(path)));
  });
}

/**
 * The kind a catalogued file's name suggests, for a size pre-check before it is opened (#732): the
 * catalogue row records no sniffed kind, so only the kinds with a small limit are named
 * (`.svg`/`.svgz`: svg; `.lottie`/`.json`: a Lottie template). The sniff after the probe stays the authority.
 */
function catalogueKind(path: string): "svg" | "lottieTemplate" | undefined {
  const ext = path.slice(path.lastIndexOf(".") + 1).toLowerCase();
  if (ext === "svg" || ext === "svgz") return "svg";
  return ext === "lottie" || ext === "json" ? "lottieTemplate" : undefined;
}

/** The largest of the linked limits, `undefined` when a kind has none: a catalogued file over it is no asset of any kind. */
const LARGEST_LINKED = ((all: ReadonlyArray<number | null>) => (all.includes(null) ? undefined : Math.max(...(all as number[]))))(Object.values(LIMITS.linkedMaxBytes));

/** `ASSET_TOO_LARGE` for a probe answer over its kind's limit for `use` (`@finisher/contracts/limits`), as fin-probe words it. */
export function probeLimit(probed: Pick<Probe, "kind" | "size">, path: string, use: LimitUse): FinError | undefined {
  const kind = probed.kind === "matte" ? "media" : probed.kind;
  const max = maxBytes(use, kind);
  if (max === undefined || probed.size <= max) return undefined;
  return finError("ASSET_TOO_LARGE", `the file is ${probed.size} bytes; a ${kind} asset is at most ${max} bytes`, { path, size: probed.size, max, kind }, `use a smaller file: a ${kind} asset is at most ${Math.floor(max / 2 ** 20)} MiB`);
}
