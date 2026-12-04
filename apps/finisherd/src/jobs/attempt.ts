// What a cold and a warm attempt share (spec §6.2–6.4, 5C-1 plan Tasks 9a, 9b, 11): the worker's
// `start`, its messages (items, progress, checkpoints, diagnostics, host calls, the answer),
// the stop (cancel, pause, close: `cancel` to a started worker, its processes killed after the
// grace), the job's helpers, and the attempt's facts for the retry policy. A cold attempt
// (`runner.ts`) spawns its worker and ends with its exit; a warm one (`warm-run.ts`) borrows a
// ready worker of the pool and ends with its `ready`.
import type { CancelReason, Hello, HelperGrant, HostMsg, JobError as JobErrorMsg, Retry, StartJob, WorkerMsg } from "@finisher/core-types";
import { FinError, isJobRights, type JobProgress, type JobView, type MappedFile } from "@finisher/contracts";
import { finError, toFinError } from "../errors.ts";
import { CallRouter } from "./calls.ts";
import { lifetimeSeconds, type WorkerExitEvent } from "./events.ts";
import { type JobDirs, mappedPath } from "./files.ts";
import { Helpers } from "./helpers.ts";
import { ItemGate, type ItemRefusal, outcomeBytes } from "./item-gate.ts";
import { jobTimeoutS, workerExtra } from "./materialiser.ts";
import { type ExitVerdict, type JobHostExitInfo, refusedBySandbox } from "./host.ts";
import { exitPluginId, familyStderr, type FamilySpec, type ItemOutcome, type KindSpec } from "./kinds.ts";
import type { RunControl, StopReason } from "./run-control.ts";
import type { FailureCause, RunnerEnv } from "./runner.ts";
import type { JobRow } from "./store.ts";
import { CheckpointWriter, ItemWriter } from "./writers.ts";

export const DEFAULT_STALL_S = 600;
export { MAX_ITEM_BYTES, MAX_ITEM_CHARS, MAX_JOB_ITEM_BYTES, MAX_JOB_ITEMS } from "./item-gate.ts";

export type Outcome =
  | { readonly ok: true; readonly value: unknown }
  | {
      readonly ok: false;
      readonly error: FinError;
      readonly cause: FailureCause;
      /** A worker `error`'s retry hint. */
      readonly retry?: Retry;
      readonly exit?: JobHostExitInfo;
    };

export type Answer = { readonly value: unknown } | { readonly error: JobErrorMsg; readonly retry: Retry };

/** What the attempt learned as it ran. */
export interface Facts {
  done: string[];
  inFlight: Set<string>;
  helpers: number;
  stopSent: boolean;
}

export interface AttemptSpec {
  readonly env: RunnerEnv;
  readonly row: JobRow;
  readonly kind: KindSpec;
  readonly family: FamilySpec;
  readonly params: unknown;
  readonly dirs: JobDirs;
  readonly files: ReadonlyArray<MappedFile>;
  readonly extra: unknown;
  readonly facts: Facts;
  readonly control: RunControl;
}

export type KillReason = "helperFailed" | "jobEnded" | "cancel";

export const jobErr = (e: JobErrorMsg): FinError => new FinError({ code: e.code, message: e.message, details: e.details ?? {} });

export const stopped = (): FinError => finError("JOB_CANCELLED", "the job was cancelled");

/** `WORKER_PROTOCOL_MISMATCH` when the worker's `hello` does not serve the kind, else `undefined`. */
export function helloMismatch(hello: Hello, family: FamilySpec, kind: KindSpec, warm: boolean): FinError | undefined {
  const kinds = hello.kinds ?? [];
  const serves = hello.role === "worker" && hello.family === family.family && kinds.some((k) => k.kind === kind.kind && k.version === kind.version);
  if (serves && (!warm || hello.warm === true)) return undefined;
  return finError("WORKER_PROTOCOL_MISMATCH", `the ${warm ? "warm " : ""}worker does not serve ${family.family}'s ${kind.kind} v${kind.version}`, {
    expected: { role: "worker", family: family.family, kind: kind.kind, version: kind.version, ...(warm ? { warm: true } : {}) },
    got: { role: hello.role, family: hello.family ?? null, kinds, ...(warm ? { warm: hello.warm ?? false } : {}) },
  });
}

/**
 * Sends a `worker.exit` (a sink that throws is logged). `plugin`: the plugin it names, from
 * the job's or the warm worker's `via` (sp8b Decision 3b; the family's own `pluginId` wins).
 */
export function sendWorkerExit(
  env: RunnerEnv,
  family: FamilySpec,
  info: JobHostExitInfo,
  reason: WorkerExitEvent["reason"],
  jobsServed: number,
  job: string,
  plugin: string | undefined = family.pluginId,
): void {
  const exit: WorkerExitEvent = {
    role: "worker",
    family: family.family,
    reason,
    jobsServed,
    lifetimeS: lifetimeSeconds(info.lifetimeMs),
    sandboxed: env.host.caps().sandboxed,
    ...(info.code === undefined ? {} : { exitCode: info.code }),
    ...(info.signal === undefined ? {} : { signal: info.signal }),
    ...(plugin === undefined ? {} : { pluginId: plugin }),
    ...(refusedBySandbox(info) ? { cause: "sandbox" as const } : {}),
  };
  try {
    env.sink.workerExit(exit);
  } catch (e) {
    env.log("error", `${job}: worker.exit failed: ${toFinError(e).message}`);
  }
}

export abstract class AttemptBase {
  protected readonly a: AttemptSpec;
  protected readonly items: ItemWriter;
  protected readonly checkpoints: CheckpointWriter;
  protected readonly calls: CallRouter;
  protected readonly helpers: Helpers;
  protected proc: number | undefined;
  protected started = false;
  protected answer: Answer | undefined;
  /** Why the attempt failed before or beside the worker's own outcome (the first one counts). */
  protected fault: { error: FinError; cause: FailureCause } | undefined;
  protected cancelKill: (() => void) | undefined;
  protected settle: (o: Outcome) => void = () => {};
  protected unbind: () => void = () => {};
  #diagnostics = false;
  #promoteSent = false;
  readonly #gate: ItemGate;
  /**
   * The job's view, read once at the attempt's first item: item events carry it plus their own
   * delta (CTRL-J4). `null`: not read yet; `undefined`: the row was gone (not read again).
   */
  #view: JobView | undefined | null = null;

  /** `helperGroup`: the group the job's helpers are spawned in. */
  constructor(a: AttemptSpec, helperGroup: () => number) {
    this.a = a;
    const { env, row, family } = a;
    this.items = new ItemWriter(env, row.id);
    this.checkpoints = new CheckpointWriter(env, row.id);
    this.calls = new CallRouter(
      family.onCall,
      () => ({
        job: env.store.get(row.id) ?? row,
        role: "worker",
        owner: row.owner,
        ...(row.via === undefined ? {} : { via: row.via }),
        ...(isJobRights(row.rights) ? { rights: row.rights } : {}),
        ...(row.host === undefined ? {} : { host: row.host }),
        ...(this.workerKey() === undefined ? {} : { workerKey: this.workerKey() as string }),
        jobDir: a.dirs.job,
      }),
      (msg) => (this.proc === undefined ? "gone" : env.host.send(this.proc, msg)),
      env.run,
    );
    this.helpers = new Helpers(env, row, a.dirs, a.files, { group: helperGroup, qos: () => this.qos(), fail: (e) => this.failWith(e, "helper", "helperFailed") });
    this.#gate = new ItemGate(a.kind.batch?.items(row.params as never), env.store.itemSizes(row.id));
  }

  /**
   * The QoS its processes spawn at: `normal` for an interactive job, else the kind's, a
   * background one raised to utility once the run was promoted (spec 5 §6.2, Gitea #84).
   */
  protected qos(): "normal" | "utility" | "background" {
    const { row, kind, control } = this.a;
    if (row.priority === "interactive") return "normal";
    return kind.qos === "background" && control.promoted ? "utility" : kind.qos;
  }

  /** The worker is spawned at `qos`: one spawned above background never needs `promote`. */
  protected spawnedAt(qos: string | undefined): void {
    if (qos !== "background") this.#promoteSent = true;
  }

  /** The run was promoted: the worker (and the helpers) get `promote`, bundled processes only. */
  protected promote(): void {
    this.helpers.promote();
    if (this.a.family.profile === "plugin" || this.#promoteSent || this.proc === undefined) return;
    this.#promoteSent = true;
    this.a.env.host.send(this.proc, { t: "promote" });
  }

  /** The warm worker's key (a cold attempt has none). */
  protected workerKey(): string | undefined {
    return undefined;
  }

  /** A stderr line of the job's process: the family's hook, else the debug log. */
  protected stderr(line: string, key?: string): void {
    const { env, row, family } = this.a;
    familyStderr(family, line, { job: row.id, ...(key === undefined ? {} : { key }) }, env.log, `[job ${row.id} ${family.family}]`);
  }

  /** Kills the job's processes (cold: its group; warm: its helper group and the worker). */
  protected abstract kill(reason: KillReason): void;

  /** The worker answered: what ends the attempt now (cold: its exit; warm: its `ready`). */
  protected abstract afterAnswer(): void;

  /** A `ready` from the worker (only a warm worker sends one). */
  protected onReady(_memory: number | undefined): void {}

  /** Records the attempt's failure (the first one counts) and kills the job's processes. */
  protected failWith(error: FinError, cause: FailureCause, kill: KillReason): void {
    if (this.fault !== undefined || this.answer !== undefined) return;
    this.fault = { error, cause };
    this.kill(kill);
  }

  /** Cancel or pause (Decisions 23, 37): `cancel` to a started worker, its processes killed after the grace. */
  protected stop(reason: StopReason, graceMs: number): void {
    const { env, row } = this.a;
    if (this.answer !== undefined) return; // it answered: the attempt ends on its own
    this.a.facts.stopSent = true;
    if (this.started && this.proc !== undefined) {
      const wire: CancelReason = reason === "cancel" ? "cancel" : "pause";
      env.host.send(this.proc, { t: "cancel", job: row.id, reason: wire });
      this.cancelKill?.();
      this.cancelKill = env.timers.after(graceMs, () => this.kill("cancel"));
    } else this.kill("cancel");
  }

  /**
   * Writes the `start` and arms the job's stall and timeout timers. The worker gets the
   * kind's projection of the params (`workerParams`) and the `extra` without its grants (#327):
   * no host path beyond the job directory, cold, warm or after a warm-to-cold fallback alike.
   */
  protected sendStart(memoryBytes: number | undefined, helpers: HelperGrant[]): void {
    const { env, row, kind, dirs, files } = this.a;
    const params = kind.workerParams === undefined ? this.a.params : kind.workerParams(this.a.params as never);
    const extra = workerExtra(this.a.extra);
    if (this.proc === undefined) return;
    this.started = true;
    this.#diagnostics = env.diagnostics();
    const job: StartJob = {
      id: row.id,
      kind: row.kind,
      kindVersion: row.kindVersion,
      params,
      attempt: row.attempts,
      ...(row.checkpoint === undefined ? {} : { checkpoint: row.checkpoint as NonNullable<StartJob["checkpoint"]> }),
      ...(extra === undefined ? {} : { extra: extra as NonNullable<StartJob["extra"]> }),
    };
    const start: HostMsg = {
      t: "start",
      job,
      limits: { aliveMs: env.aliveMs, ...(memoryBytes === undefined ? {} : { memoryBytes }) },
      files: files.map((f) => ({ name: f.name, path: mappedPath(dirs.job, f.name), mode: f.mode, ...(f.bytes === undefined ? {} : { bytes: f.bytes }) })),
      helpers,
      dirs: { job: dirs.job, tmp: dirs.tmp },
      diagnostics: this.#diagnostics,
    };
    env.host.send(this.proc, start);
    const timeoutMs = jobTimeoutS(kind.timeoutS, this.a.extra) * 1000;
    const stallMs = (kind.stallS ?? DEFAULT_STALL_S) * 1000;
    // A stall that cannot fall due before the time limit is not armed: at a tie the host would
    // report the stall first (it arms it first), and the job's end is its time limit's (#937).
    env.host.watch(this.proc, { job: row.id, ...(stallMs < timeoutMs ? { stallMs } : {}), timeoutMs });
  }

  /** A refused item report is a protocol error (the job's processes are ended), deterministic: the job fails at once (`classify`). */
  #refuse(r: ItemRefusal): void {
    this.failWith(finError("WORKER_CRASHED", r.message, r.details), "protocol", "jobEnded");
  }

  /** Takes an item's outcome (bounded, CTRL-J4): `false` when it was refused and the attempt ends. */
  #takeItem(item: string, outcome: ItemOutcome, bytes: number): boolean {
    const { env, row, facts } = this.a;
    const verdict = this.#gate.ack(item, bytes);
    if (verdict === "repeat") return true;
    if (verdict !== "take") {
      this.#refuse(verdict);
      return false;
    }
    facts.inFlight.delete(item);
    facts.done.push(item);
    this.items.add(item, outcome);
    if (this.#view === null) this.#view = env.store.get(row.id);
    if (this.#view !== undefined) env.item(this.#view, item, outcome);
    return true;
  }

  protected onMessage(msg: WorkerMsg, memory?: number): void {
    const { env, row, family, facts } = this.a;
    if ((this.answer !== undefined || this.fault !== undefined) && msg.t !== "ready" && msg.t !== "call") {
      // Nothing counts after the answer (9a review M1): no item, checkpoint or progress is taken.
      env.log("warning", `job ${row.id}: ${msg.t} after the worker's answer is refused (INVALID_REQUEST)`);
      return;
    }
    switch (msg.t) {
      case "begin": {
        const bad = this.#gate.begin(msg.item, facts.inFlight);
        if (bad === undefined) facts.inFlight.add(msg.item);
        else this.#refuse(bad);
        return;
      }
      case "item": {
        const outcome: ItemOutcome = msg.error !== undefined ? { error: jobErr(msg.error) } : msg.value === undefined ? {} : { value: msg.value };
        this.#takeItem(msg.item, outcome, outcomeBytes(msg.value, msg.error));
        return;
      }
      case "progress": {
        const p: JobProgress = {
          done: msg.done,
          unit: msg.unit,
          updatedAt: env.now(),
          ...(msg.total === undefined ? {} : { total: msg.total }),
          ...(msg.phase === undefined ? {} : { phase: msg.phase }),
        };
        env.progress(row.id, p);
        return;
      }
      case "checkpoint":
        this.checkpoints.add(msg.data);
        return;
      case "result": {
        const taken = family.workerResult?.(msg.value, row) ?? { value: msg.value };
        this.answered("error" in taken ? { error: taken.error, retry: "never" } : { value: taken.value });
        return;
      }
      case "error":
        for (const ie of msg.itemErrors ?? []) {
          if (!this.#takeItem(ie.item, { error: jobErr(ie.error) }, outcomeBytes(undefined, ie.error))) return;
        }
        this.answered({ error: family.workerError?.(msg.error, row) ?? msg.error, retry: msg.error.retry ?? "never" });
        return;
      case "diag":
        if (this.#diagnostics && (family.diagKinds ?? []).includes(msg.kind)) {
          env.sink.forward({ family: family.family, job: msg.job ?? row.id }, msg.kind, msg.payload);
        } else env.diagDropped();
        return;
      case "call":
        this.calls.call(msg.id, msg.method, msg.params);
        return;
      case "ready":
        this.onReady(memory);
        return;
      default:
        return; // a repeated `hello`, `alive`
    }
  }

  #answered(a: Answer): void {
    const { env } = this.a;
    this.answer = a;
    this.calls.refuse("after the job's answer");
    this.helpers.answered();
    this.cancelKill?.();
    if (this.proc !== undefined) env.host.watch(this.proc, null);
  }

  protected answered(a: Answer): void {
    if (this.answer !== undefined || this.fault !== undefined) return;
    this.#answered(a);
    this.afterAnswer();
  }

  /** The outcome: a fault first, then the worker's answer, else the exit's error. */
  protected outcomeOf(info: JobHostExitInfo | undefined, exitError: FinError | undefined): Outcome {
    const exit = info === undefined ? {} : { exit: info };
    if (this.fault !== undefined) return { ok: false, ...this.fault, ...exit };
    const a = this.answer;
    if (a !== undefined && "value" in a) return { ok: true, value: a.value };
    if (a !== undefined) return { ok: false, error: jobErr(a.error), cause: "worker", retry: a.retry, ...exit };
    return { ok: false, error: exitError ?? finError("INTERNAL", "the attempt ended without an outcome"), cause: "exit", ...exit };
  }

  /** The items and the checkpoint held, written (a failure is logged). */
  protected flush(): void {
    try {
      this.items.flush();
      this.checkpoints.flush();
    } catch (e) {
      this.a.env.log("error", `job ${this.a.row.id}: flushing items or the checkpoint failed: ${toFinError(e).message}`);
    }
  }

  /** The verdict's exit, as a `worker.exit` of this attempt's worker. */
  protected workerExit(info: JobHostExitInfo, verdict: ExitVerdict, jobsServed: number): void {
    sendWorkerExit(this.a.env, this.a.family, info, verdict.reason, jobsServed, `job ${this.a.row.id}`, exitPluginId(this.a.family, this.a.row.via));
  }
}

/** The family's refusal of `row` now (`FamilySpec.usable`), a throw included; undefined: it may run. */
export function usableNow(family: Pick<FamilySpec, "usable">, row: JobRow): FinError | undefined {
  try {
    return family.usable?.(row);
  } catch (e) {
    return toFinError(e);
  }
}
