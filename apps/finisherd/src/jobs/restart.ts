// Start-up recovery, retention and close (spec §6.5, 5C-1 plan Decisions 28–30). At start:
// leftover directories are swept (but those of `phase: hooks` jobs), `job.done` goes out for
// terminal rows whose announcement was cut short (9a review H2; the bus and `onDone` get them
// once listeners can attach, 9b review M5), `phase: hooks` rows re-run their `onSucceeded`
// with `rerun: true`, other `running` rows are interrupted (a crash: the run counts as an
// attempt) and the resumable ones with attempts left go back to the queue; `paused` rows stay
// paused. Retention runs at start and hourly, the hourly pass also deleting leftover
// directories of finished jobs (9b review L2). `close` stops running jobs and re-queues the
// resumable ones without spending an attempt (9b review L6), so a clean stop leaves no
// `running` row in `phase: run`.
import { Fiber } from "effect";
import { finError, toFinError } from "../errors.ts";
import { data, type Engine } from "./engine.ts";
import { sweep, sweepLeftovers } from "./files.ts";
import { releaseInputs } from "./materialiser.ts";
import { awaitFiber, stopTerminalRetries } from "./hooks.ts";
import type { KindSpec } from "./kinds.ts";
import { memoOf } from "./retry.ts";
import type { JobRow, JobStore } from "./store.ts";

export const RETENTION_EVERY_MS = 60 * 60_000;
/** How long `close` gives a running job to checkpoint before its group is killed. */
export const CLOSE_GRACE_MS = 2000;
const SHUTDOWN_GRACE_MS = 2000;
const CRASH_WAIT_MS = 5000;
/**
 * How long after a start a queued row whose kind is not registered waits for it (a plugin's
 * kind registered late) before it fails `JOB_KIND_UNKNOWN` (readiness audit CTRL-J6). Counted
 * from the start, on the engine's clock.
 */
export const UNKNOWN_KIND_GRACE_MS = 5 * 60_000;

/** A batch kind's items not yet acknowledged in `job_items`. */
function itemsLeft(store: JobStore, row: JobRow, kind: KindSpec): ReadonlyArray<string> | undefined {
  if (kind.batch === undefined) return undefined;
  const done = store.items(row.id);
  return kind.batch.items(row.params as never).filter((i) => !done.has(i));
}

/** A `resumable` kind, or a batch kind with items left (Decision 28). */
export function isResumable(store: JobStore, row: JobRow, kind: KindSpec): boolean {
  if (kind.resumable === true) return true;
  const left = itemsLeft(store, row, kind);
  return left !== undefined && left.length > 0;
}

/**
 * A `running` row in `phase: run` whose run is over without an outcome: straight back to
 * `queued` when resumable with attempts left, else `interrupted` with
 * `JOB_INTERRUPTED`. After a crash (`graceful` undefined: the next start found the row) the
 * interrupted run counts as an attempt: an isolation run, whose dispatch counted none
 * (readiness audit CTRL-J7), is counted now (audit-p review B1), so crashes under isolation
 * end too. After a graceful `close` it does not, as for a pause (9b review L6, owner
 * decision): `graceful.refund` is what the stopped run spent, nothing for an isolation run.
 */
export async function interruptRow(e: Engine, row: JobRow, kind: KindSpec | undefined, graceful?: { readonly refund: boolean }): Promise<void> {
  const error = data(finError("JOB_INTERRUPTED", "the job was interrupted by a server stop", {}, "submit it again"));
  const isolationRun = memoOf(row).isolation !== undefined;
  const attempts = graceful === undefined ? row.attempts + (isolationRun ? 1 : 0) : graceful.refund ? Math.max(0, row.attempts - 1) : row.attempts;
  if (kind !== undefined && attempts < row.maxAttempts && isResumable(e.d.store, row, kind)) {
    // `running → queued` in one write: a crash between an `interrupted` write and a `queued`
    // one would leave the row terminal, never announced nor resumed (readiness audit CTRL-J5).
    const view = e.transition(row.id, "queued", { error: null, attempts });
    e.dropProgress(row.id);
    e.publish({ type: "state", job: view });
    if (!e.closing) e.enqueue(view, kind);
    return;
  }
  await e.end(row.id, "interrupted", { error, attempts });
}

/** Start-up recovery (Decision 28) and the first retention pass. */
export async function recover(e: Engine): Promise<void> {
  const { store, root, log } = e.d;
  const keep = new Set(store.inHooks().map((j) => j.id));
  const removed = await sweep(root, keep);
  if (removed.length > 0) log("debug", `job engine: swept ${removed.length} leftover job directories`);
  // What a materialiser made for those jobs beyond their directories (#327; local: nothing).
  for (const id of removed) await releaseInputs(e.kinds, store.row(id)?.kind, id, log);
  for (const row of store.unannounced()) e.reannounce(row);
  for (const row of store.rowsIn("running")) {
    const kind = e.kinds.kind(row.kind);
    if (row.phase === "hooks") {
      if (kind === undefined) {
        await e.end(row.id, "failed", { error: data(finError("JOB_KIND_UNKNOWN", `no kind ${row.kind}`, { kind: row.kind })) });
      } else {
        log("warning", `job ${row.id}: the last run stopped in its onSucceeded hook; it runs again`);
        e.track(e.runHooks(row, kind, row.result, true));
      }
      continue;
    }
    await interruptRow(e, row, kind);
  }
  let unknown = 0;
  for (const j of store.queued()) {
    const kind = e.kinds.kind(j.kind);
    if (kind === undefined) {
      unknown++;
      log("warning", `job ${j.id}: its kind ${j.kind} is not registered; it fails in ${UNKNOWN_KIND_GRACE_MS / 1000} s unless the kind registers`);
      continue;
    }
    e.enqueue(j, kind);
  }
  if (unknown > 0) e.stopKindGrace = e.d.timers.after(UNKNOWN_KIND_GRACE_MS, () => settleUnknownKinds(e));
  retention(e, false);
}

/**
 * `UNKNOWN_KIND_GRACE_MS` after the start: each queued row the engine never indexed is queued
 * now when its kind has registered since, else fails `JOB_KIND_UNKNOWN`.
 */
function settleUnknownKinds(e: Engine): void {
  e.stopKindGrace = undefined;
  if (e.closing || e.crashed) return;
  for (const j of e.d.store.queued()) {
    if (e.resources.has(j.id)) continue; // indexed (or held) already
    const kind = e.kinds.kind(j.kind);
    if (kind !== undefined) e.enqueue(j, kind);
    else e.track(e.end(j.id, "failed", { error: data(finError("JOB_KIND_UNKNOWN", `no kind ${j.kind}`, { kind: j.kind })) }));
  }
  e.pump();
}

/**
 * Decision 30: now, then every hour on the engine's clock; the hourly pass then deletes the
 * directories of finished jobs a failed delete left behind (Decision 38, 9b review L2). Each
 * pass is tracked, so `close` waits for it (9b review L5).
 */
function retention(e: Engine, leftovers: boolean): void {
  if (e.closing) return;
  const fiber = e.d.run(e.d.store.retention(e.d.now()));
  e.track(
    awaitFiber(fiber).then(async (exit) => {
      if (exit._tag === "Failure") e.d.log("warning", `job retention failed: ${String(exit.cause)}`);
      if (!leftovers || e.closing) return;
      const removed = await sweepLeftovers(e.d.root, (id) => {
        const row = e.d.store.row(id);
        return (row !== undefined && row.finishedAt === undefined) || e.warmPools.owns(id);
      });
      if (removed.length > 0) e.d.log("debug", `job engine: deleted ${removed.length} leftover job directories`);
    }),
  );
  e.stopRetention = e.d.timers.after(RETENTION_EVERY_MS, () => retention(e, true));
}

function stopTimers(e: Engine): void {
  e.closing = true;
  e.stopRetention?.();
  e.stopKindGrace?.();
  e.held.stop();
  e.cancelWake();
  stopTerminalRetries(e.env);
}

/**
 * Graceful close (Decision 29): dispatch stops; jobs in their hook phase finish it (bounded by
 * `hookTimeoutS`); running jobs get `cancel {reason: pause}` and 2 s, then their groups are
 * killed; a resumable one goes back to `queued` without spending an attempt, one paused before
 * stays `paused` (9b review M2, L6); then retention passes in flight end and the host shuts down.
 */
export function closeEngine(e: Engine): Promise<void> {
  // A second `close` waits for the first (9b review L5).
  if (e.closeDone === undefined) e.closeDone = e.closing ? Promise.resolve() : doClose(e);
  return e.closeDone;
}

async function doClose(e: Engine): Promise<void> {
  stopTimers(e);
  for (const [id, control] of e.runs) {
    // An unreadable row is asked to stop too: a run in its hook phase ignores the request, and the
    // close goes on to drain its work and shut down whatever the store does (#1055).
    let phase: string | undefined = "run";
    try {
      phase = e.d.store.row(id)?.phase;
    } catch (err) {
      e.d.log("warning", `job ${id}: its row could not be read at close: ${toFinError(err).message}`);
    }
    if (phase === "run") control.request("close", CLOSE_GRACE_MS);
  }
  while (e.active.size > 0) await Promise.allSettled([...e.active]);
  e.dropAllProgress();
  await e.warmPools.close();
  await e.d.host.shutdown(SHUTDOWN_GRACE_MS).catch((err) => e.d.log("warning", `job host shutdown: ${toFinError(err).message}`));
  e.shutdownBus();
}

/** A simulated crash (tests): nothing more is written; the host goes at once. */
export async function crashEngine(e: Engine): Promise<void> {
  if (e.crashed) return;
  e.crashed = true;
  stopTimers(e);
  for (const f of e.env.hooks) e.d.run(Fiber.interrupt(f));
  await e.d.host.shutdown(0).catch(() => {});
  // Real time: a test's TestClock may stand still.
  let timer: ReturnType<typeof setTimeout> | undefined;
  await Promise.race([Promise.allSettled([...e.active]), new Promise<void>((r) => (timer = setTimeout(r, CRASH_WAIT_MS)))]);
  clearTimeout(timer);
  e.dropAllProgress();
  e.shutdownBus();
}
