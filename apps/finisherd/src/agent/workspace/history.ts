// The project-folder files a project's records name (plan 7G Task 11; Gitea #502): what
// `fin workspace ls` calls registered and what `fin workspace gc` must never delete.
//
// - `headPaths`: the files the assets of some branch heads reference (`ls`'s `registered`:
//   the project's main branch and the caller's).
// - `committedPaths`: every file an `asset.add` or `asset.update` of any commit on any branch,
//   archived ones too, ever named. A placement any commit named is never collected (Decision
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
import { locationPath, projectRoots } from "../../media/roots.ts";

export interface HistorySource {
  /** Every branch of the project, archived ones too. */
  readonly branches: (projectId: string) => Effect.Effect<ReadonlyArray<{ readonly id: string }>, FinError>;
  readonly snapshot: (projectId: string, branch: string) => Effect.Effect<{ readonly project: unknown }, FinError>;
  /** The records of `branch` after `rev` (`Engine.opsSince`). */
  readonly opsSince: (projectId: string, branch: string, rev: number) => Effect.Effect<ReadonlyArray<{ readonly tx?: { readonly ops?: unknown } }>, FinError>;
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
export function committedPaths(src: HistorySource, projectId: string, dir: string): Effect.Effect<Set<string>, FinError> {
  return Effect.gen(function* () {
    const forms = yield* Effect.promise(() => formsOf(dir));
    const roots = projectRoots(forms[0]!);
    const out = new Set<string>();
    for (const b of yield* src.branches(projectId)) {
      for (const r of yield* src.opsSince(projectId, b.id, 0)) {
        for (const f of opFiles(r.tx?.ops)) {
          const abs = opFilePath(f, roots);
          if (abs === undefined) continue;
          // As written, and where it leads now (a link on the way: review 15, as `classify` reads it).
          const real = yield* Effect.promise(() => realpath(abs).catch(() => undefined));
          for (const p of real === undefined || real === abs ? [abs] : [abs, real]) {
            const rel = relativeIn(forms, p);
            if (rel !== undefined) out.add(rel);
          }
        }
      }
    }
    return out;
  });
}
