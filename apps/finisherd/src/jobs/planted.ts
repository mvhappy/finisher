// A kind's reading of the job directory's refusal before `onSucceeded` (`runOnSucceeded`: 5C's
// `checkNoLinks` and `checkTree`, `JOB_FAILED {path, file, problem}`). The refusal stays the
// engine's; a kind may answer its own error for it instead, made from the job and the worker's
// answer (8L Task 6: a `plugin.file` export's link in `out/` is `FILE_OUTPUT_INVALID {file,
// reason}`, the code its caller is promised). A reader answers `undefined` to leave it as is.
// Kept beside `KindSpec` rather than in it (`kinds.ts` is at its size limit); registered when the
// kind is made, as the cold kinds' `workerError` readers are (`plugins/host/cold.ts`).
import type { FinError, JobView } from "@finisher/contracts";
import { Effect } from "effect";

export type PlantedReader = (e: FinError, job: JobView, result: unknown) => FinError | undefined;

const readers = new Map<string, PlantedReader>();

/** Registers `kind`'s reader (a later registration replaces it). */
export function setPlantedReader(kind: string, read: PlantedReader): void {
  readers.set(kind, read);
}

/** Where a refused job's folder is, for its kind's undo. */
export interface PlantedAt {
  readonly job: JobView;
  readonly dir: string;
  readonly host: unknown;
  readonly result: unknown;
  readonly rerun: boolean;
}

export type PlantedRollback = (e: FinError, at: PlantedAt) => Effect.Effect<void>;

const rollbacks = new Map<string, PlantedRollback>();

/** Registers `kind`'s undo for a refused folder (a later registration replaces it): what an earlier run of the job did outside it (a `plugin.file` export's placement, #942 review round 3). */
export function setPlantedRollback(kind: string, undo: PlantedRollback): void {
  rollbacks.set(kind, undo);
}

/** `kind`'s undo for the refusal `e`, when it has one. */
export function plantedRollback(kind: string, e: FinError, at: PlantedAt): Effect.Effect<void> {
  return rollbacks.get(kind)?.(e, at) ?? Effect.void;
}

/** The error a job of `kind` fails with for the directory's refusal `e`. */
export function plantedError(kind: string, e: FinError, job: JobView, result: unknown): FinError {
  return readers.get(kind)?.(e, job, result) ?? e;
}
