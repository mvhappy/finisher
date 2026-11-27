// Fingerprint reach (owner decision 2026-11-26, Gitea #684; spec 8 §3.6 "Library reach"): the one
// check every by-fingerprint lookup of the analysis cache makes before it answers an artifact it
// does not already serve to the asking project. An asset's `fingerprint` is the client's word
// (`asset.add` checks only its form), so naming a fingerprint never reaches across projects by
// itself: the server needs its own evidence that the project holds that file. Any one counts:
// 1. **vetted**: a server-side probe recorded for this project's asset with that fingerprint (the
//    `vetted_originals` row, `media/vetted.ts`: only a probe this server ran, committed by the
//    principal that probed);
// 2. **catalogued**: a live library catalogue row with that fingerprint in a library the caller
//    reaches (`libraryReach`, `library.read`, cp §7.6), read as `library.lookup` reads it;
// 3. **live**: the asset's file still matches the fingerprint now, by the media path's sampled
//    check (`media/hash-fill.ts` `sampledMatch`, fin-probe's `fingerprint_matches`). Only a
//    location under the project's own folder or a linked folder counts, and only when the file's
//    real path (links followed) stays inside that folder's real path: a link out of it (to
//    another project's original) is no evidence. A `library` location is evidence 2's (the
//    caller's `library.read`), a `legacy` path none. A `blake3:` fingerprint is not read whole
//    here: it needs evidence 1 or 2. Skipped where a caller cannot afford a read per asset
//    (`analysis.status`), or where what serves the project already answers (`rpc.ts`).
// Without evidence a caller answers only what already serves the project, and a refusal is the
// miss's own `ARTIFACT_NOT_FOUND`. The evidence is gathered before the cache is asked, whether or
// not it holds anything, so the time and the answer say nothing of other projects' artifacts.
//
// **Every caller uses `fingerprintReach`**: `analysis.get` by asset and `analysis.status` here
// (`rpc.ts`), and still to come the plugin host's `analysis.find {fingerprint, kind}` (spec 8
// §3.6) and 8C Task 17's run half (a cache hit before an analysis is started). A new evidence
// kind, or a per-library grant, changes this one place.
import type { FinError, Principal } from "@finisher/contracts";
import { Effect } from "effect";
import type { LibraryService } from "../library/service.ts";
import { lookupLibraries, MAX_KEYS } from "../library/lookup.ts";
import { relUnder } from "../library/locate.ts";
import { reachable } from "../library/reach.ts";
import { toFinError } from "../errors.ts";
import { sampledMatch, statOf } from "../media/hash-fill.ts";
import { forClient, isBusy } from "../media/original-fs.ts";
import { asLocation, locationPath, type RootsSource, rootsOfProject } from "../media/roots.ts";
import { realPathUtf8 } from "../chain/resolve.ts";
import type { VettedOriginals } from "../media/vetted.ts";

/** An asset of the asking project and the fingerprint its record holds. */
export interface ReachAsset {
  readonly asset: string;
  /** The asset's model JSON (its `location` is read by the live check). */
  readonly record: unknown;
  readonly fingerprint: string;
}

export interface ReachAsk {
  readonly principal: Pick<Principal, "scopes">;
  readonly projectId: string;
  readonly assets: ReadonlyArray<ReachAsset>;
  /** Whether evidence 3 (a read of each file still unproven) may be used. */
  readonly live: boolean;
  /** Evidence 2 only from these libraries (a plugin job's rights may name some); every one the principal reaches when absent. */
  readonly libraries?: ReadonlyArray<string> | undefined;
}

/** Where the evidence comes from; one a server lacks (no media, no libraries) is never evidence. */
export interface FingerprintReachDeps {
  readonly vetted?: Pick<VettedOriginals, "get"> | undefined;
  /** The fingerprints of `fingerprints` a live catalogue row holds in a library `principal` reaches. */
  readonly catalogued?: ((principal: Pick<Principal, "scopes">, fingerprints: ReadonlyArray<string>, only?: ReadonlyArray<string>) => Effect.Effect<ReadonlySet<string>, FinError>) | undefined;
  /** Whether the asset's file in `projectId` matches `fingerprint` now. */
  readonly liveMatch?: ((projectId: string, record: unknown, fingerprint: string) => Effect.Effect<boolean, FinError>) | undefined;
}

/** The fingerprints of `ask.assets` the project reaches across projects (module docs). */
export function fingerprintReach(deps: FingerprintReachDeps, ask: ReachAsk): Effect.Effect<ReadonlySet<string>, FinError> {
  return Effect.gen(function* () {
    const reached = new Set<string>();
    const fingerprints = new Set(ask.assets.map((a) => a.fingerprint));
    // 1. A probe this server ran for this project's asset, of this fingerprint.
    if (deps.vetted !== undefined) {
      for (const a of ask.assets) if (deps.vetted.get(ask.projectId, a.asset)?.fingerprint === a.fingerprint) reached.add(a.fingerprint);
    }
    // 2. A library file the caller reaches.
    const open = [...fingerprints].filter((f) => !reached.has(f));
    if (deps.catalogued !== undefined && open.length > 0) for (const f of yield* deps.catalogued(ask.principal, open, ask.libraries)) if (fingerprints.has(f)) reached.add(f);
    // 3. The file itself, now.
    if (ask.live && deps.liveMatch !== undefined) {
      for (const a of ask.assets) {
        if (reached.has(a.fingerprint)) continue;
        if (yield* deps.liveMatch(ask.projectId, a.record, a.fingerprint)) reached.add(a.fingerprint);
      }
    }
    return reached;
  });
}

/** Evidence 2 over the server's libraries: `library.lookup`'s query, rows marked `missing` left out; an unreadable catalogue is no evidence. */
export function cataloguedIn(svc: Pick<LibraryService, "registry" | "deps">): NonNullable<FingerprintReachDeps["catalogued"]> {
  return (principal, fingerprints, only) =>
    Effect.gen(function* () {
      const libraries = reachable(svc, principal)
        .map((l) => l.id)
        .filter((id) => only === undefined || only.includes(id));
      const keys = [...new Set(fingerprints)].filter((f) => f.length > 0 && f.length <= 200);
      const found = new Set<string>();
      if (libraries.length === 0) return found;
      for (let at = 0; at < keys.length; at += MAX_KEYS) {
        const r = yield* Effect.orElseSucceed(lookupLibraries(svc.deps.catalogs.reader, { libraries, fingerprints: keys.slice(at, at + MAX_KEYS) }), () => ({ matches: [] }));
        for (const m of r.matches) if (m.state !== "missing") found.add(m.key);
      }
      return found;
    });
}

/** `p`'s real path; `undefined` when it does not resolve or has no UTF-8 spelling (a stalled volume throws, for the client). */
const realOf = (p: string): Promise<string | undefined> =>
  realPathUtf8(p).catch((e: unknown) => {
    if (isBusy(e)) throw forClient(e);
    return undefined;
  });

/**
 * Evidence 3 over the projects' roots (module docs): the file the record's `location` names under
 * the project's folder or a linked folder, by its real path inside that folder's, a regular file
 * whose samples match (a stalled volume fails `MEDIA_BUSY`, retryable, as the media path does).
 */
export function liveMatchIn(roots: RootsSource): NonNullable<FingerprintReachDeps["liveMatch"]> {
  return (projectId, record, fingerprint) =>
    Effect.tryPromise({
      try: async () => {
        const known = rootsOfProject(roots, projectId);
        const location = asLocation((record as { location?: unknown } | null)?.location);
        if (known === undefined || location === undefined) return false;
        const id = (location.root as { id?: unknown }).id;
        const base = location.root.kind === "project" ? known.project : location.root.kind === "folder" && typeof id === "string" && Object.hasOwn(known.folders, id) ? known.folders[id] : undefined;
        const path = locationPath(known, location);
        if (base === undefined || path === undefined) return false;
        const [realBase, real] = await Promise.all([realOf(base), realOf(path)]);
        if (realBase === undefined || real === undefined || relUnder(realBase, real) === undefined) return false;
        const s = await statOf(real);
        return s !== undefined && (await sampledMatch(real, fingerprint, s)) === true;
      },
      catch: toFinError,
    });
}
