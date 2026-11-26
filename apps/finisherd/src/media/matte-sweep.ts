// The orphan matte sweep at project open (#363, owner decision 2026-11-23 (a)). A matte hook
// places `assets/matte-<blake3>.mp4` before it commits the `asset.add` that names it, and a
// failed or refused commit leaves the file (#388), so unreferenced matte files can accumulate.
// After each engine load of a project (the registry's `onOpened`, `media/wiring.ts`) fin-node's
// `Engine.sweepMattes` removes those that no record of the log names (any branch, archived ones
// and undone records included), keeping every file on any doubt (an unreadable branch, a
// compacted log, a sole-writer chain broken or not started, a file younger than the least age).
// On sync or network storage only the files this server placed (recorded by `Engine.placeMatte`
// before they appear) are considered; every other doubt still applies (owner decision 2026-11-26).
// - In the project's matte turn (`matte-turn.ts`): a replayed hook may reuse an existing orphan
//   (`Engine.placeMatte`, `created: false`) and commit it; the turn keeps the sweep out meanwhile.
// - Under the commit lock (`ProjectRegistryShape.locked`): no commit or history write lands
//   between the log's read and an unlink. The turn is taken first, as the hook takes it before
//   its commit takes the lock, so the two never wait on each other the other way round.
// - On the engine open now: a project closed before its turn is not reopened for a sweep (its
//   next load sweeps).
// - A failure is logged and never fails the open (the call is fire-and-forget from `onOpened`).
// - Never ENGINE_BUSY for anyone else: `sweepMattes` is the registry's own long call (`locked`),
//   so its calls on the project wait for it, and one that met its `ENGINE_BUSY` runs again after
//   it (`afterOwnLong`, `projects.ts`; `pastOwnLong`, `open-project.ts`, for the open's reads
//   outside `call`): a promise awaited, never a parked thread (NODE-3). The
//   sweep starts a macrotask after `onOpened`, behind the open's own head read, so the open
//   usually answers first; under pool load that read can still land in the sweep and wait for it.
//   A sweep that never settles holds its waiters without bound, as the commit lock it holds does.
import type { MatteSweepReport } from "@finisher/fin-node";
import { Effect } from "effect";
import type { FinError } from "@finisher/contracts";
import { MATTE_HOOK_TIMEOUT_S } from "../jobs/kinds/media.matteEncode.ts";
import type { ProjectRegistryShape } from "../project-registry-shape.ts";
import { matteTurn } from "./matte-turn.ts";

/** The least age of a file the sweep removes: twice the matte hook's time budget. */
export const MATTE_SWEEP_MIN_AGE_S = 2 * MATTE_HOOK_TIMEOUT_S;

export interface MatteSweepDeps {
  readonly projects: Pick<ProjectRegistryShape, "locked">;
  readonly log: (message: string) => void;
  /** Tests only: another least age (fin-node refuses one below its floor of 60 s unless a test hook lowers it). */
  readonly minAgeS?: number | undefined;
}

export interface MatteSweep {
  /** Sweeps `projectId`; resolves to the report, or `undefined` when it did not run or failed (logged). Never rejects. */
  readonly atOpen: (projectId: string) => Promise<MatteSweepReport | undefined>;
}

const plural = (n: number, one: string, many: string): string => `${n} ${n === 1 ? one : many}`;

export function makeMatteSweep(deps: MatteSweepDeps): MatteSweep {
  const minAgeS = deps.minAgeS ?? MATTE_SWEEP_MIN_AGE_S;
  const told = (projectId: string, r: MatteSweepReport): void => {
    if (r.removed.length > 0) {
      const bytes = r.removed.reduce((n, f) => n + f.bytes, 0);
      deps.log(`finisherd: removed ${plural(r.removed.length, "unreferenced matte file", "unreferenced matte files")} (${bytes} bytes) from project ${projectId}`);
    }
    if (r.kept.length > 0) deps.log(`finisherd: the matte sweep of project ${projectId} kept ${r.kept.map((k) => `${k.name} (${k.reason})`).join(", ")}`);
  };
  return {
    atOpen: (projectId) =>
      Effect.runPromise(
        // After the open's own answer (its head read) is on its way: the open usually never waits for the sweep.
        Effect.andThen(Effect.promise(() => new Promise<void>((res) => setImmediate(res))), matteTurn(projectId, deps.projects.locked<MatteSweepReport>(projectId, (engine) => engine.sweepMattes(minAgeS)))).pipe(
          Effect.tap((r) => Effect.sync(() => told(projectId, r))),
          Effect.catch((e: FinError) =>
            Effect.sync(() => {
              // Closed or evicted before its turn: the next load sweeps.
              if (e.code !== "ENGINE_CLOSED") deps.log(`finisherd: the matte sweep of project ${projectId} failed: ${e.message}`);
              return undefined;
            }),
          ),
          Effect.catchDefect((d) => Effect.sync(() => (deps.log(`finisherd: the matte sweep of project ${projectId} failed: ${d instanceof Error ? d.message : String(d)}`), undefined))),
        ),
      ),
  };
}
