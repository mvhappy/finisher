// A dispatched job's run (spec §6.0–6.5, 5C-1 plan Tasks 9a, 9b, 11): its attempt, cold or on a
// lent warm worker, then what follows it (success and the hooks, cancel, pause or close, the
// retry policy). Whatever throws, the slots go back and the job ends (9a review H3). Split out
// of `engine.ts` (Task 12).
import { finError, toFinError } from "../errors.ts";
import { pausedAfterRun } from "./control.ts";
import { data, type Engine, finished } from "./engine.ts";
import type { FamilySpec, KindSpec } from "./kinds.ts";
import { interruptRow } from "./restart.ts";
import { afterFailure, afterSuccess, cancelled, completeIsolation, memoOf, runPlan } from "./retry.ts";
import { RunControl } from "./run-control.ts";
import { type AttemptOutcome, memoryPreflight, runAttempt } from "./runner.ts";
import type { JobRow } from "./store.ts";

/** A warm worker lent to one dispatch (`warm.ts`): `run` is its attempt; `release` gives it back unused. */
export interface WarmLease {
  run(row: JobRow, kind: KindSpec, family: FamilySpec, params: unknown, control: RunControl): Promise<AttemptOutcome>;
  release(): void;
}

/**
 * Whether a run stopped by a pause or close ended because of the stop: stopped before the
 * worker started, or after the stop reached it without its own answer (an exit, a helper
 * killed with the group, or the worker's `JOB_CANCELLED`).
 */
export function stoppedRun(o: AttemptOutcome): boolean {
  if (o.ok) return false;
  if (o.cause === "stopped") return true;
  return o.stopSent && (o.cause === "exit" || o.cause === "helper" || (o.cause === "worker" && o.error.code === "JOB_CANCELLED"));
}

/** Delay before retrying a dispatch whose start transition threw (on the engine's clock, #1055). */
export const DISPATCH_RETRY_MS = 50;

/**
 * Starts queued job `id`, cold or on the warm worker `lease` lends; false (slots and lease given
 * back) when it cannot run or its `running` transition throws (leaving it queued for a retry).
 */
export function dispatchJob(e: Engine, id: string, lease?: WarmLease): boolean {
  const resources = e.resources.get(id) ?? [];
  const row = e.d.store.row(id);
  const runnable = row?.state === "queued";
  if (!runnable || !e.d.pools.take(resources, lease === undefined ? undefined : e.warmPools.overrun())) {
    // A warm job whose slots are taken waits in the queue; anything else is a bug.
    if (runnable && lease !== undefined) e.d.log("debug", `job ${id}: its slots are taken; it waits`);
    else {
      e.queue.remove(id);
      e.d.log("error", `job ${id}: dispatched but not runnable (${row?.state ?? "gone"})`);
    }
    lease?.release();
    return false;
  }
  try {
    startRun(e, row, resources, lease);
    return true;
  } catch (err) {
    e.d.pools.give(resources);
    lease?.release();
    try {
      if (e.d.store.row(id)?.state !== "queued") e.queue.remove(id);
    } catch {
      // Leave queued so the next scheduling pass rechecks it once the store recovers.
    }
    if (!e.crashed && !e.closing) {
      e.d.log("error", `job ${id}: failed to start dispatched run (retrying in ${DISPATCH_RETRY_MS} ms): ${toFinError(err).message}`);
      e.wakeAt(e.d.now() + DISPATCH_RETRY_MS);
    }
    return false;
  }
}

/**
 * Starts the run of queued job `row`, its slots taken (`Engine.dispatch`): `running`, its
 * `RunControl` registered (a cancel asked before it registered applies at once; a promoted
 * job's run starts promoted, so each of its spawns starts at utility, spec 5 §6.2, Gitea #84),
 * then the attempt.
 */
export function startRun(e: Engine, row: JobRow, resources: ReadonlyArray<string>, lease?: WarmLease): void {
  const id = row.id;
  // An isolation run spends no attempt (spec §6.5): the job keeps the one that crashed into
  // isolation, and a stop of the run refunds nothing (readiness audit CTRL-J7).
  const spends = memoOf(row).isolation === undefined;
  const view = e.transition(id, "running", { attempts: spends ? row.attempts + 1 : row.attempts, nextRunAt: null, warm: lease !== undefined });
  e.queue.remove(id);
  e.publish({ type: "state", job: view });
  const control = new RunControl(spends);
  // No attempt is bound yet: nothing to tell, every spawn of the run reads `promoted`.
  if (e.promoted.has(id)) control.promote();
  e.runs.set(id, control);
  const asked = e.cancelAsked.get(id);
  if (asked !== undefined) control.request("cancel", asked);
  e.track(runDispatched(e, id, resources, control, lease));
  if (asked !== undefined) e.wakeWaiters(id);
}

/** One attempt of dispatched job `id` and what follows it. */
export async function runDispatched(e: Engine, id: string, resources: ReadonlyArray<string>, control: RunControl, lease?: WarmLease): Promise<void> {
  let given = false;
  const give = (): void => {
    if (given) return;
    given = true;
    e.d.pools.give(resources);
    // The warm worker is ready again (or gone): what waits for it or for the slots goes now.
    if (lease !== undefined) {
      lease.release();
      e.pump();
    }
  };
  try {
    const row = e.d.store.row(id);
    const kind = row === undefined ? undefined : e.kinds.kind(row.kind);
    const family = kind === undefined ? undefined : e.kinds.family(kind.family);
    if (row === undefined || kind === undefined || family === undefined) {
      give();
      if (row !== undefined) await e.end(id, "failed", { error: data(finError("JOB_KIND_UNKNOWN", `no kind ${row.kind}`, { kind: row.kind })) });
      return;
    }
    const plan = runPlan(e, row, kind);
    if ("complete" in plan) {
      give();
      await completeIsolation(e, row, kind);
      return;
    }
    // The pools ride on the row to the hooks (`PrepareCtx.resources`).
    const held = { ...row, resources };
    // The memory preflight (#224) refuses before the job directory, a hook or a process.
    const refused = memoryPreflight(e.env, held, kind, plan.params);
    const outcome: AttemptOutcome =
      refused !== undefined
        ? { ok: false, error: refused, cause: "memory", done: [], inFlight: [], runMicros: 0, helpers: 0, stopSent: false }
        : lease === undefined
          ? await runAttempt(e.env, held, kind, family, plan.params, control)
          : await lease.run(held, kind, family, plan.params, control);
    const stats = e.statsOf(id);
    stats.runMicros += outcome.runMicros;
    stats.helpers += outcome.helpers;
    give();
    if (e.crashed) return;
    await afterAttempt(e, id, row, kind, outcome, control, plan.items ?? []);
  } catch (err) {
    give();
    if (e.crashed) return;
    e.d.log("error", `job ${id}: the runner failed: ${(err as Error).stack ?? String(err)}`);
    const row = e.d.store.row(id);
    // Never overwrite a `phase: hooks` row with a generic `INTERNAL` failure (#1055): the worker
    // succeeded and `onSucceeded` may already have committed its side effect.
    if (row !== undefined && !finished(row) && row.phase !== "hooks") {
      await e.end(id, "failed", { error: data(finError("INTERNAL", `the job's runner failed: ${toFinError(err).message}`)) });
    } else if (row?.phase === "hooks") {
      e.pump();
    }
  } finally {
    // A run the policy dispatched again in this turn (an isolation run, an at-once retry) has
    // its own control by now: only this run's goes (readiness audit CTRL-J1).
    if (e.runs.get(id) === control) e.runs.delete(id);
    e.wakeWaiters(id);
  }
}

async function afterAttempt(e: Engine, id: string, row: JobRow, kind: KindSpec, outcome: AttemptOutcome, control: RunControl, items: ReadonlyArray<string>): Promise<void> {
  if (outcome.ok) return afterSuccess(e, row, kind, outcome, items, control);
  if (control.requested === "cancel") return cancelled(e, id);
  // A pause or close takes over only a run it stopped; a definitive outcome (the worker's own
  // error, a crash before the stop reached it) follows the policy (9b review M1), whose re-queue
  // still honours a cancel or pause asked meanwhile (`requeue`).
  if (control.requested !== undefined && stoppedRun(outcome)) {
    // Only what the run spent is refunded: an isolation run spent nothing (readiness audit CTRL-J7).
    if (control.pauseRequested) pausedAfterRun(e, id, control.spent); // a pause asked before a close holds (9b review M2)
    else await interruptRow(e, e.d.store.row(id) ?? row, kind, { refund: control.spent });
    return;
  }
  await afterFailure(e, row, kind, outcome, items, control);
}
