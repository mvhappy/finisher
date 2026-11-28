// The stage pump's files whose inputs are gone (plan 8C Task 18): `StageSpec.inputsGone` names a
// dependency whose output is gone though its row is `done` (a `pcm16m` entry the media cache
// evicted). That row is set `stale` (`INPUT_GONE`, no attempt spent) so the dependency makes it
// again, once an hour per stage and file (a prioritize always), and the file is passed over.
// Once that dependency is done again the file is read as before. Found gone again within the
// hour (its row not set `stale` again), it is left out of the stage's reads until the hour
// ends (`passedOver`), so such files never fill the pump's window.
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
  /**
   * Per stage, fingerprints found gone: when their dependencies' rows were last set `stale`, and
   * whether they are left out of reads (found gone again since, within the hour).
   */
  readonly #seen = new Map<string, Map<string, { at: number; out: boolean }>>();
  readonly #stages: StageRegistry;

  constructor(stages: StageRegistry) {
    this.#stages = stages;
  }

  /** `stage`'s fingerprints left out of reads now, the expired ones forgotten. */
  passedOver(stage: string, now: number): string[] {
    const m = this.#seen.get(stage);
    if (m === undefined) return [];
    const out: string[] = [];
    for (const [fp, e] of m) {
      if (now - e.at >= RETRY_AFTER_MS) m.delete(fp);
      else if (e.out) out.push(fp);
    }
    return out.slice(-PASSED_OVER_MAX);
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
    const was = seen?.get(file.fp);
    if (!force && was !== undefined && now - was.at < RETRY_AFTER_MS) {
      was.out = true;
      return { gone, stale: [] };
    }
    const e = { at: now, out: false };
    if (seen === undefined) this.#seen.set(spec.name, new Map([[file.fp, e]]));
    else seen.set(file.fp, e);
    return { gone, stale: gone.map((d) => ({ fp: file.fp, stage: d, version: this.#stages.get(d)!.version, state: "stale", code: "INPUT_GONE", at: now })) };
  }

  /** An unregistered stage. */
  forget(stage: string): void {
    this.#seen.delete(stage);
  }
}
