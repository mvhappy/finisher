// A kind's hooks (5C-1 plan Decision 40; 9b review B1, M3): `prepare` before any process and
// `onSucceeded` after the whole group is gone. Each runs as a fiber of the engine's context,
// bounded by `hookTimeoutS` (60 s, or a function of the params: `hookTimeoutOf`; `Infinity`: no bound) and interrupted by a stop request (`prepare`) or a
// simulated crash. A hook reaches the job's files only through `ctx.open` (`openMapped`: no
// link, FIFO or hard link is ever opened), and before `onSucceeded` the job directory is
// checked for anything a worker planted (`checkNoLinks`, then `checkTree`).
import type { FinError, HelperSpec, JobState, JobView, MappedFile } from "@finisher/contracts";
import { Cause, Duration, Effect, Exit, Fiber } from "effect";
import { finError, toFinError } from "../errors.ts";
import { checkNoLinks, type JobDirs, jobDirs } from "./files.ts";
import { checkTree, openMapped } from "./fsafe.ts";
import { plantedError, plantedRollback } from "./planted.ts";
import { helperNames } from "./helpers.ts";
import { type KindSpec, resolveOrFn } from "./kinds.ts";
import type { RunControl } from "./run-control.ts";
import type { RunnerEnv } from "./runner.ts";
import { type JobRow, viewOf } from "./store.ts";
import { materialiseJobOf } from "./materialiser.ts";

export const DEFAULT_HOOK_TIMEOUT_S = 60;

/**
 * A kind's bound of `hook` for a job of `params` (`KindSpec.hookTimeoutS`, a number or a function
 * of the params; 6E Task 13). Per hook (`{prepare, onSucceeded}`, 8L #938: a file job stages its
 * input under a bound and commits under none), `resourceHealthy` takes `prepare`'s. A function
 * that throws or answers anything but a positive number gives the default; `Infinity` is no bound.
 */
export function hookTimeoutOf(kind: Pick<KindSpec, "hookTimeoutS">, params: unknown, hook: "prepare" | "onSucceeded" | "resourceHealthy"): number {
  let v: unknown;
  try {
    v = resolveOrFn(kind.hookTimeoutS ?? DEFAULT_HOOK_TIMEOUT_S, params as never);
  } catch {
    return DEFAULT_HOOK_TIMEOUT_S;
  }
  if (v !== null && typeof v === "object") v = (v as Record<string, unknown>)[hook === "onSucceeded" ? "onSucceeded" : "prepare"];
  return typeof v === "number" && v > 0 ? v : DEFAULT_HOOK_TIMEOUT_S;
}

export type HookOutcome<A> = { ok: true; value: A } | { ok: false; error: FinError };

/** Awaits a fiber's exit. */
export function awaitFiber<A, E>(fiber: Fiber.Fiber<A, E>): Promise<Exit.Exit<A, E>> {
  return new Promise((resolve) => fiber.addObserver(resolve));
}

/**
 * Runs one of a kind's hooks: its value, or its failure as a `FinError` (a defect is
 * `INTERNAL`; past `timeoutS`, `JOB_TIMEOUT {hook, timeoutS}`; an infinite `timeoutS` is no
 * bound). A stop request of `control` interrupts it (`JOB_CANCELLED`).
 */
export async function runHook<A>(
  env: RunnerEnv,
  hook: "prepare" | "onSucceeded" | "resourceHealthy",
  effect: Effect.Effect<A, FinError>,
  timeoutS: number,
  control?: RunControl,
): Promise<HookOutcome<A>> {
  const bounded = !Number.isFinite(timeoutS)
    ? effect
    : effect.pipe(
        Effect.timeoutOrElse({
          duration: Math.max(0, timeoutS * 1000),
          orElse: () => Effect.fail(finError("JOB_TIMEOUT", `the kind's ${hook} hook ran past ${timeoutS} s`, { hook, timeoutS })),
        }),
      );
  const fiber = env.run(Effect.suspend(() => bounded)) as Fiber.Fiber<unknown, unknown>;
  env.hooks.add(fiber);
  const unbind = control?.bind(() => void env.run(Fiber.interrupt(fiber)));
  const exit = (await awaitFiber(fiber)) as Exit.Exit<A, FinError>;
  unbind?.();
  env.hooks.delete(fiber);
  if (Exit.isSuccess(exit)) return { ok: true, value: exit.value };
  if (Cause.hasInterruptsOnly(exit.cause)) return { ok: false, error: finError("JOB_CANCELLED", `the kind's ${hook} hook was stopped`, { hook }) };
  return { ok: false, error: toFinError(Cause.squash(exit.cause)) };
}

/** What a kind's hooks get: the job (params typed), `open` for its mapped files, the attempt. */
export function hookCtx(row: JobRow, dirs: JobDirs, files: ReadonlyArray<MappedFile>, attempt: number) {
  const resources = resourcesOf(row);
  return {
    job: (row as JobView) as JobView & { params: never },
    open: (name: string, how?: "r" | "w" | "rw") => openMapped(dirs.job, files, name, how),
    attempt,
    host: row.host,
    ...(resources === undefined ? {} : { resources }),
  };
}

/** The pools the dispatcher handed this attempt's row (`runDispatched`), when it did. */
function resourcesOf(row: JobRow): ReadonlyArray<string> | undefined {
  return (row as { resources?: ReadonlyArray<string> }).resources;
}

/** The kind's mapped files and helpers for the job's own params (a failure is the hook's). */
function layout(kind: KindSpec, row: JobRow): { files: ReadonlyArray<MappedFile>; helpers: ReadonlyArray<HelperSpec> } {
  return { files: resolveOrFn(kind.files ?? [], row.params as never), helpers: resolveOrFn(kind.helpers ?? [], row.params as never) };
}

/**
 * The success path's hook phase (Decision 40). The caller has persisted the result with
 * `phase: hooks`. A cold worker has exited by now; **a warm worker has not**: it is idle (its
 * job ended with `ready`) and still holds whatever it opened, `out/` files included, so a hook
 * that moves a file out of the directory must copy it (`commitJobOutput(…, copy)`), never rename
 * it into the worker's reach. The directory is checked first (a link, FIFO or hard link a
 * worker planted fails the job, `JOB_FAILED` or its kind's reading of it, `planted.ts`, and the
 * hook never runs); then `onSucceeded`. Answers the final result (the hook's replacement,
 * if any) or the failure. A restart's re-run (`rerun`) goes the same way.
 */
export async function runOnSucceeded(
  env: RunnerEnv,
  row: JobRow,
  kind: KindSpec,
  result: unknown,
  rerun: boolean,
): Promise<{ ok: true; result: unknown } | { ok: false; error: FinError }> {
  const hook = kind.onSucceeded;
  if (hook === undefined) return { ok: true, result };
  const dirs = jobDirs(env.root, row.id);
  // What an earlier run of the hook did outside the folder is undone when the job fails (#942
  // review rounds 3-4: 5C's refusal, the materialiser's failure, the hook's own).
  const undone = (error: FinError) =>
    awaitFiber(env.run(plantedRollback(kind.kind, error, { job: row as JobView, dir: dirs.job, host: row.host, result, rerun })) as Fiber.Fiber<unknown, unknown>).catch(() => undefined);
  let files: ReadonlyArray<MappedFile>;
  try {
    const l = layout(kind, row);
    files = l.files;
    await checkNoLinks(dirs.job, ["tmp/", ...files.map((f) => f.name), ...helperNames(l.helpers)]);
    await checkTree(dirs.job, files);
  } catch (e) {
    const error = plantedError(kind.kind, toFinError(e), row as JobView, result);
    await undone(error);
    return { ok: false, error };
  }
  // `out/` back on this host before the hook reads it (#327: the local materialiser's is nothing).
  const m = env.registry.family(kind.family)?.materialiser;
  if (m !== undefined) {
    const job = materialiseJobOf(row, kind, dirs);
    const collected = await runHook(env, "onSucceeded", Effect.suspend(() => m.collect(job)), hookTimeoutOf(kind, row.params, "onSucceeded"));
    if (!collected.ok) {
      await undone(collected.error);
      return collected;
    }
  }
  const ctx = { ...hookCtx(row, dirs, files, row.attempts), result: result as never, items: env.store.items(row.id), rerun, extra: row.extra };
  const out = await runHook(env, "onSucceeded", Effect.suspend(() => hook(ctx)), hookTimeoutOf(kind, row.params, "onSucceeded"));
  // Any failure of the hook, before its kind's handler too (a manifest gone, a timeout), undoes
  // what an earlier run did outside the folder (#942 review round 4). Not a stop (interrupted
  // only: a crash or a shutdown), whose re-run at the next start continues or undoes it.
  if (!out.ok && !(out.error.code === "JOB_CANCELLED" && (out.error.details as { hook?: unknown } | undefined)?.hook === "onSucceeded")) await undone(out.error);
  if (!out.ok) return out;
  return { ok: true, result: out.value === undefined ? result : out.value };
}

/**
 * Backoff between retries of a post-hook terminal write (on the engine's Effect clock, #1055);
 * past the last step it retries at the last step's pace until the write lands or the engine stops.
 */
export const HOOK_END_RETRY_MS: ReadonlyArray<number> = [50, 100, 250, 500, 1000];

/** Past the backoff, a still-failing write is logged again every this many retries (a minute at its pace). */
export const HOOK_END_REMIND_EVERY = 60;

/** The sleeps between terminal-write retries, per engine: a close or a crash cuts them short. */
const retrySleeps = new WeakMap<RunnerEnv, Set<Fiber.Fiber<unknown, unknown>>>();

/** Close or crash (`restart.ts`): every retry sleeping now wakes at once and tries its last write. */
export function stopTerminalRetries(env: RunnerEnv): void {
  for (const f of retrySleeps.get(env) ?? []) env.run(Fiber.interrupt(f));
}

async function sleepRetry(env: RunnerEnv, ms: number): Promise<void> {
  const fiber = env.run(Effect.sleep(Duration.millis(ms))) as Fiber.Fiber<unknown, unknown>;
  const sleeps = retrySleeps.get(env) ?? new Set();
  retrySleeps.set(env, sleeps);
  sleeps.add(fiber);
  try {
    await awaitFiber(fiber);
  } finally {
    sleeps.delete(fiber);
  }
}

/** What the engine lends `retryTerminalWrite`. */
export interface TerminalRetry {
  /** The engine is closing: a failed write is not tried again. */
  readonly stopping: () => boolean;
  /** The first write failed: the job's slots are free already, so the rest of the queue may run. */
  readonly waiting: () => void;
  /** The write committed though its call threw (its readback failed): the job is finished. */
  readonly recovered: (view: JobView) => void;
}

/**
 * Runs a hook-phase job's terminal transition until it lands (#1055), backing off on the engine's
 * clock (`HOOK_END_RETRY_MS`); the hook never runs again here. A throw after the row was written
 * returns the committed view. Only a close or a crash gives up (`undefined`): the row stays in
 * `phase: hooks`, as a stop during the hook leaves it, and the next start re-runs `onSucceeded`.
 */
export async function retryTerminalWrite(env: RunnerEnv, id: string, outcome: JobState, write: () => JobView, r: TerminalRetry): Promise<JobView | undefined> {
  for (let i = 0; ; i++) {
    try {
      return write();
    } catch (e) {
      if (env.dead()) return undefined;
      const msg = toFinError(e).message;
      const committed = committedView(env, id);
      if (committed !== undefined) {
        r.recovered(committed);
        env.log("error", `job ${id}: terminal write (${outcome}) threw after committing (${committed.state}): ${msg}`);
        return committed;
      }
      if (r.stopping()) {
        env.log("error", `job ${id}: terminal write (${outcome}) after onSucceeded failed at close; it stays in phase: hooks and the next start re-runs the hook: ${msg}`);
        return undefined;
      }
      if (i === 0) {
        // Another job's dispatch failing in this pump is its own: it must never reach this job's run.
        try {
          r.waiting();
        } catch (err) {
          env.log("error", `job ${id}: the queue's pump failed while its terminal write waits: ${toFinError(err).message}`);
        }
      }
      const delay = HOOK_END_RETRY_MS[Math.min(i, HOOK_END_RETRY_MS.length - 1)]!;
      // Every step of the backoff is logged, then a reminder about once a minute (`HOOK_END_REMIND_EVERY`).
      const past = i - HOOK_END_RETRY_MS.length;
      if (past < 0 || past % HOOK_END_REMIND_EVERY === 0) {
        const pace = past < 0 ? `retrying in ${delay} ms` : `still failing after ${i + 1} attempts, retrying every ${delay} ms until it lands or the engine stops`;
        env.log("warning", `job ${id}: terminal write (${outcome}) after onSucceeded failed (${pace}): ${msg}`);
      }
      await sleepRetry(env, delay);
      if (env.dead()) return undefined;
    }
  }
}

function committedView(env: RunnerEnv, id: string): JobView | undefined {
  try {
    const row = env.store.row(id);
    return row !== undefined && row.finishedAt !== undefined ? viewOf(row) : undefined;
  } catch {
    return undefined;
  }
}
