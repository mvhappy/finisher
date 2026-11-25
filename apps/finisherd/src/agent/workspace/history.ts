// The project-folder files a project's records name (plan 7G Task 11; Gitea #502): what
// `fin workspace ls` calls registered and what `fin workspace gc` must never delete.
//
// - `headPaths`: the files the assets of some branch heads reference (`ls`'s `registered`:
//   the project's main branch and the caller's).
// - `committedPaths`: every file an `asset.add` or `asset.update` of any commit on any branch,
//   archived ones too, ever named. Read incrementally (#668, `CommittedCache`): each listing, and
//   the deletion's check under the workspace lock, reads only the records committed since. A placement any commit named is never collected (Decision
//   13): undo, history, revert and an old revision's render need it, and the commit lands before
//   the placement's `committedAt` is marked (`placingCommit`), so a crash between leaves only
//   this record of it.
//
// Paths are relative to the project folder, `/`-separated (as `asset_placements.path`); a
// location of another root (a library, a linked folder) is none of the project's.
import { realpath } from "node:fs/promises";
import { relative, sep } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { inside, opFilePath, opFiles } from "../../chain/resolve.ts";
import { finError } from "../../errors.ts";
import { locationPath, projectRoots } from "../../media/roots.ts";

/** A branch's generation (`fin-store` `history`): its database's incarnation and rewind count. */
export interface Generation {
  readonly incarnation: string;
  readonly n: number;
}

/** A branch as `history.branches` answers it (`BranchView`'s fields read here). */
export interface HistoryBranch {
  readonly id: string;
  /** The head revision. */
  readonly head: number;
  readonly parent?: string | null;
  readonly forkSeq?: number;
}

/** The records of a branch after a revision, with the generation read together. */
export interface OpsPage {
  readonly generation: Generation;
  readonly ops: ReadonlyArray<{ readonly rev?: number; readonly tx?: { readonly ops?: unknown } }>;
}

export interface HistorySource {
  /** Every branch of the project, archived ones too. */
  readonly branches: (projectId: string) => Effect.Effect<ReadonlyArray<HistoryBranch>, FinError>;
  readonly snapshot: (projectId: string, branch: string) => Effect.Effect<{ readonly project: unknown }, FinError>;
  /** The records of `branch` after `rev` and the branch's generation, read together (`Engine.opsSinceAt`). */
  readonly opsSinceAt: (projectId: string, branch: string, rev: number) => Effect.Effect<OpsPage, FinError>;
}

/** What `committedPaths` read of one branch: through `rev`, at `generation`, under that fork. Never changed once made. */
interface BranchRead {
  readonly generation: Generation;
  readonly parent: string | null;
  readonly forkSeq: number | undefined;
  readonly rev: number;
  /** Every location its records' `asset.add|update` ops named, as written (absolute). */
  readonly files: ReadonlySet<string>;
}

type Reads = ReadonlyMap<string, BranchRead>;

/** The projects a `CommittedCache` keeps (the least recently read dropped past it). */
const CACHED_PROJECTS = 64;

/** Reads of the whole history from rev 0 a listing makes before it fails (`HISTORY_REWOUND`). */
const SETTLE_TRIES = 3;

/**
 * What `committedPaths` has read of each project's branches (#668), so a listing (and the
 * deletion's check under the workspace lock) reads only the records committed since. A read is
 * made into a map of its own from the one installed (never changed in place), and installed
 * only once it is consistent, so concurrent listings never see each other's half-made reads.
 * A branch's entry only grows; the project is read again from rev 0 when anything says a
 * branch's history is not the one read: another generation (an import took records out, or the
 * database was rebuilt), a head below the rev read, or another parent or fork point (a branch
 * made again under the id). A branch no longer listed is forgotten.
 */
export class CommittedCache {
  private readonly projects = new Map<string, { readonly dir: string; readonly reads: Reads }>();

  /** The reads installed for `projectId` in the folder `dir` (none for another folder). */
  get(projectId: string, dir: string): Reads {
    const p = this.projects.get(projectId);
    return p === undefined || p.dir !== dir ? new Map() : p.reads;
  }

  /** Installs a consistent read of `projectId` (the most recently installed one wins). */
  put(projectId: string, dir: string, reads: Reads): void {
    this.projects.delete(projectId);
    this.projects.set(projectId, { dir, reads });
    while (this.projects.size > CACHED_PROJECTS) this.projects.delete(this.projects.keys().next().value!);
  }
}

const sameGeneration = (a: Generation, b: Generation) => a.incarnation === b.incarnation && a.n === b.n;

/**
 * The project's branches read on from `base` (left as it is) into a new map; `false` when a
 * branch's history is not the one `base` read.
 */
function readOn(src: HistorySource, projectId: string, roots: ReturnType<typeof projectRoots>, base: Reads): Effect.Effect<Map<string, BranchRead> | false, FinError> {
  return Effect.gen(function* () {
    const out = new Map<string, BranchRead>();
    for (const b of yield* src.branches(projectId)) {
      const held = base.get(b.id);
      const parent = b.parent ?? null;
      if (held !== undefined && (held.parent !== parent || held.forkSeq !== b.forkSeq || b.head < held.rev)) return false;
      const page = yield* src.opsSinceAt(projectId, b.id, held?.rev ?? 0);
      if (held !== undefined && !sameGeneration(held.generation, page.generation)) return false;
      if (held !== undefined && page.ops.length === 0) {
        out.set(b.id, held);
        continue;
      }
      const files = new Set(held?.files);
      let rev = held?.rev ?? 0;
      for (const r of page.ops) {
        for (const f of opFiles(r.tx?.ops)) {
          const abs = opFilePath(f, roots);
          if (abs !== undefined) files.add(abs);
        }
        if (typeof r.rev === "number" && r.rev > rev) rev = r.rev;
      }
      out.set(b.id, { generation: page.generation, parent, forkSeq: b.forkSeq, rev, files });
    }
    return out;
  });
}

/**
 * The project's branches up to date: read on from what `cache` holds, or, when that is not the
 * history now, read from rev 0 and then read on once more to check that nothing moved meanwhile
 * (a rewind during the read); at most `SETTLE_TRIES` times, then `HISTORY_REWOUND`. Never an
 * empty answer for a history that could not be read.
 */
function settled(src: HistorySource, cache: CommittedCache, projectId: string, dir: string, roots: ReturnType<typeof projectRoots>): Effect.Effect<Reads, FinError> {
  return Effect.gen(function* () {
    let reads = yield* readOn(src, projectId, roots, cache.get(projectId, dir));
    for (let i = 0; reads === false && i < SETTLE_TRIES; i++) {
      const fresh = yield* readOn(src, projectId, roots, new Map());
      reads = fresh === false ? false : yield* readOn(src, projectId, roots, fresh);
    }
    if (reads === false) {
      return yield* Effect.fail(finError("HISTORY_REWOUND", "the project's history kept changing while it was read", { projectId, rev: 0, reason: "GENERATION" }, "try again"));
    }
    cache.put(projectId, dir, reads);
    return reads;
  });
}

/** `abs` relative to the project folder `dir` (any spelling of it), `/`-separated; `undefined` outside it. */
function relativeIn(forms: readonly string[], abs: string): string | undefined {
  for (const form of forms) {
    if (abs !== form && inside(abs, form)) return relative(form, abs).split(sep).join("/");
  }
  return undefined;
}

async function formsOf(dir: string): Promise<string[]> {
  const real = await realpath(dir).catch(() => dir);
  return [...new Set([dir, real])];
}

/** The project-folder paths the assets of `project` (a snapshot's model) reference. */
function assetPaths(forms: readonly string[], project: unknown): string[] {
  const roots = projectRoots(forms[0]!);
  const assets = (project as { assets?: Record<string, { location?: unknown }> } | null)?.assets ?? {};
  return Object.values(assets).flatMap((a) => {
    const abs = locationPath(roots, a.location);
    const rel = abs === undefined ? undefined : relativeIn(forms, abs);
    return rel === undefined ? [] : [rel];
  });
}

/** The files the assets of the heads of `branches` reference (a branch that cannot be read references none). */
export function headPaths(src: HistorySource, projectId: string, dir: string, branches: readonly string[]): Effect.Effect<Set<string>> {
  return Effect.gen(function* () {
    const forms = yield* Effect.promise(() => formsOf(dir));
    const out = new Set<string>();
    for (const b of new Set(branches)) {
      const snap = yield* Effect.option(src.snapshot(projectId, b));
      if (snap._tag === "Some") for (const p of assetPaths(forms, snap.value.project)) out.add(p);
    }
    return out;
  });
}

/** Every project-folder file any commit on any branch named (see the header). Fails when the history cannot be read: gc then deletes no placement. */
export function committedPaths(src: HistorySource, projectId: string, dir: string, cache: CommittedCache): Effect.Effect<Set<string>, FinError> {
  return Effect.gen(function* () {
    const forms = yield* Effect.promise(() => formsOf(dir));
    const roots = projectRoots(forms[0]!);
    const named = new Set<string>();
    for (const b of (yield* settled(src, cache, projectId, dir, roots)).values()) for (const f of b.files) named.add(f);
    // As written, and where each leads now (a link on the way: review 15, as `classify` reads it),
    // resolved again at every listing: a link made since the record still counts.
    return yield* Effect.promise(async () => {
      const out = new Set<string>();
      const all = [...named];
      for (let i = 0; i < all.length; i += REALPATH_BATCH) {
        const batch = all.slice(i, i + REALPATH_BATCH);
        const reals = await Promise.all(batch.map((abs) => realpath(abs).catch(() => undefined)));
        batch.forEach((abs, j) => {
          const real = reals[j];
          for (const p of real === undefined || real === abs ? [abs] : [abs, real]) {
            const rel = relativeIn(forms, p);
            if (rel !== undefined) out.add(rel);
          }
        });
      }
      return out;
    });
  });
}

/** Locations resolved at once (`realpath`). */
const REALPATH_BATCH = 64;
