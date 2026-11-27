// The analyses this server is making (plan 8C Task 17-run; the making half of `analysis.status`),
// by artifact id, in memory: what `analysis.run` and `analysis.runLibrary` started and has not
// ended. A row is noted while the run makes the input's `pcm16m` feed (`feed`), then names the
// `plugin.analyze` job it submitted, and goes when that job ends. Every project a run asked for
// is kept on the row: a request that joins another's run (the same artifact, so the engine's
// dedupe joins its job, Decision 13) has its project served once the artifact is committed
// (the kind serves only the job's own project). Each caller still on its way to the job (a
// request, or the background work of a `wait: false` one) is counted per project: one that
// fails takes only its own part away (its project, once none of its calls waits), and the row
// goes only when no caller waits and no job was submitted (review O3). A note counts once and
// only on the row it was made on (re-check 4). Nothing survives a
// restart: the jobs do, and a run asked again finds the cached artifact or joins the job by its
// dedupe.
import type { FinError, JobView } from "@finisher/contracts";
import { Effect } from "effect";
import type { JobEngine } from "../jobs/api.ts";

export type MakingState = "feed" | "queued" | "running" | "paused";

export interface MakingRow {
  readonly artifact: string;
  readonly kind: string;
  /** The analyzer's qualified id. */
  readonly analyzer: string;
  readonly fingerprint: string;
  readonly state: MakingState;
  readonly job: string | null;
  readonly startedAt: number;
}

/** One caller's part of a row (`note`'s answer), opaque to callers. */
export type MakingNote = { readonly __brand: "MakingNote" };

interface Note {
  readonly row: Row;
  readonly projectId: string | undefined;
  done: boolean;
}

interface Row {
  readonly artifact: string;
  readonly kind: string;
  readonly analyzer: string;
  readonly fingerprint: string;
  readonly projects: Set<string>;
  /** Callers still on their way to the job, per project (`""`: a library's). */
  readonly waiting: Map<string, number>;
  /** Projects one of whose callers settled without failing: a later caller's failure keeps them. */
  readonly kept: Set<string>;
  job: string | null;
  readonly startedAt: number;
}

export interface MakingDeps {
  readonly engine: Pick<JobEngine, "onDone" | "get">;
  /** Records that `artifact` serves `projectId` (the analysis cache's `serve`). */
  readonly serve: (projectId: string, artifact: string) => Effect.Effect<void, FinError>;
  readonly now?: () => number;
  readonly log?: (message: string) => void;
}

const LIVE = new Set(["queued", "running", "paused"]);

export function makeMaking(deps: MakingDeps) {
  const rows = new Map<string, Row>();
  const now = deps.now ?? Date.now;

  const ended = (job: JobView): void => {
    for (const [artifact, r] of rows) {
      if (r.job !== job.id) continue;
      rows.delete(artifact);
      if (job.state !== "succeeded") continue;
      for (const p of r.projects) {
        Effect.runPromise(deps.serve(p, artifact)).catch((e: unknown) => deps.log?.(`finisherd: analysis: ${artifact} could not serve a project (${(e as { code?: string }).code ?? "error"})`));
      }
    }
  };
  const unsubscribe = deps.engine.onDone(ended);

  /**
   * A caller's note is done: `failed`, it takes its project away once none of its calls waits
   * and none settled without failing (a joiner of shared work that went on: re-check 1);
   * the row goes when no caller waits and no job was submitted. A note counts once, and only on
   * the row it was made on (a newer row of the same artifact is not its: re-check 4).
   */
  const settled = (note: MakingNote, failed: boolean): void => {
    const n = note as unknown as Note;
    if (n.done) return;
    n.done = true;
    const row = n.row;
    if (rows.get(row.artifact) !== row) return;
    const key = n.projectId ?? "";
    const left = (row.waiting.get(key) ?? 0) - 1;
    if (!failed) row.kept.add(key);
    if (left > 0) row.waiting.set(key, left);
    else {
      row.waiting.delete(key);
      if (failed && n.projectId !== undefined && !row.kept.has(key)) row.projects.delete(n.projectId);
    }
    if (row.job === null && row.waiting.size === 0) rows.delete(row.artifact);
  };

  return {
    /**
     * A caller for `projectId` (none: a library's) began making `artifact`; joins a row already
     * there. Its note is settled once, with `settled`.
     */
    note(r: { readonly artifact: string; readonly kind: string; readonly analyzer: string; readonly fingerprint: string; readonly projectId?: string | undefined }): MakingNote {
      const row = rows.get(r.artifact) ?? { artifact: r.artifact, kind: r.kind, analyzer: r.analyzer, fingerprint: r.fingerprint, projects: new Set<string>(), waiting: new Map<string, number>(), kept: new Set<string>(), job: null, startedAt: now() };
      if (r.projectId !== undefined) row.projects.add(r.projectId);
      const key = r.projectId ?? "";
      row.waiting.set(key, (row.waiting.get(key) ?? 0) + 1);
      rows.set(r.artifact, row);
      const n: Note = { row, projectId: r.projectId, done: false };
      return n as unknown as MakingNote;
    },
    /** The run of `artifact` submitted `job` (or joined it); a job that already ended ends the row. */
    submitted(artifact: string, job: JobView): void {
      const row = rows.get(artifact);
      if (row === undefined) return;
      row.job = job.id;
      if (!LIVE.has(job.state)) ended(job);
    },
    settled,
    /** The rows of `projectId`, with their jobs' states now (a row whose job ended is left out). */
    list(projectId: string): Effect.Effect<MakingRow[]> {
      return Effect.gen(function* () {
        const out: MakingRow[] = [];
        for (const r of rows.values()) {
          if (!r.projects.has(projectId)) continue;
          let state: MakingState = "feed";
          if (r.job !== null) {
            const v = yield* Effect.orElseSucceed(deps.engine.get(r.job), () => undefined);
            if (v === undefined || !LIVE.has(v.state)) continue;
            state = v.state as MakingState;
          }
          out.push({ artifact: r.artifact, kind: r.kind, analyzer: r.analyzer, fingerprint: r.fingerprint, state, job: r.job, startedAt: r.startedAt });
        }
        return out.sort((a, b) => a.startedAt - b.startedAt || (a.artifact < b.artifact ? -1 : 1));
      });
    },
    /** How many rows are kept (tests). */
    size: (): number => rows.size,
    close: (): void => {
      unsubscribe();
      rows.clear();
    },
  };
}

export type Making = ReturnType<typeof makeMaking>;
