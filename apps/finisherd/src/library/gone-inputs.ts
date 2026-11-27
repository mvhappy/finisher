// The stage pump's files whose inputs are gone (plan 8C Task 18): `StageSpec.inputsGone` names a
// dependency whose output is gone though its row is `done` (a `pcm16m` entry the media cache
// evicted). That row is set `stale` (`INPUT_GONE`, no attempt spent) so the dependency makes it
// again, once an hour per stage and file (a prioritize always), and the file is passed over;
// a file passed over is left out of the stage's reads for that hour (`passedOver`), so such
// files never fill the pump's window.
import { Effect } from "effect";
import type { StageFile, StageSpec } from "./api.ts";
import { RETRY_AFTER_MS, type StageRegistry } from "./stages.ts";

/** Fingerprints a read leaves out (stage-rows' `notFps` cap). */
const PASSED_OVER_MAX = 10_000;

export interface StaleRow {
  readonly fp: string;
  readonly stage: string;
  readonly version: string;
  readonly state: "stale";
  readonly code: "INPUT_GONE";
  readonly at: number;
}

export class GoneInputs {
  /** Per stage, fingerprints found gone, and when their dependencies' rows were last set `stale`. */
  readonly #seen = new Map<string, Map<string, number>>();
  readonly #stages: StageRegistry;

  constructor(stages: StageRegistry) {
    this.#stages = stages;
  }

  /** `stage`'s fingerprints passed over within the hour, the expired ones forgotten. */
  passedOver(stage: string, now: number): string[] {
    const m = this.#seen.get(stage);
    if (m === undefined) return [];
    for (const [fp, at] of m) if (now - at >= RETRY_AFTER_MS) m.delete(fp);
    return [...m.keys()].slice(-PASSED_OVER_MAX);
  }

  /** The dependencies of `file` whose output is gone (pass over it when any), and their rows to set `stale`. */
  async check(spec: StageSpec, file: StageFile, now: number, force: boolean): Promise<{ gone: string[]; stale: StaleRow[] }> {
    const none = { gone: [], stale: [] };
    if (spec.inputsGone === undefined) return none;
    const named = await Effect.runPromise(spec.inputsGone(file.fp, file).pipe(Effect.orElseSucceed((): ReadonlyArray<string> => [])));
    const gone = named.filter((d) => (spec.dependsOn ?? []).includes(d) && this.#stages.get(d) !== undefined);
    const seen = this.#seen.get(spec.name);
    if (gone.length === 0) {
      seen?.delete(file.fp);
      return none;
    }
    const at = seen?.get(file.fp);
    if (!force && at !== undefined && now - at < RETRY_AFTER_MS) return { gone, stale: [] };
    if (seen === undefined) this.#seen.set(spec.name, new Map([[file.fp, now]]));
    else seen.set(file.fp, now);
    return { gone, stale: gone.map((d) => ({ fp: file.fp, stage: d, version: this.#stages.get(d)!.version, state: "stale", code: "INPUT_GONE", at: now })) };
  }

  /** An unregistered stage. */
  forget(stage: string): void {
    this.#seen.delete(stage);
  }
}
