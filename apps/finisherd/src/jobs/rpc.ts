// The `jobs.*` handlers (5C-2 plan, spec §6.7). The chain has checked the scopes (`RPC_SCOPES`:
// `jobs.submit` with the kind's own, `jobs.read`, and by ownership `jobs.submit` or
// `jobs.control`) and the reach of a `project` the call names; these handlers check, per job,
// that the caller sees it (`access.ts`), and answer a job it does not see as an unknown one.
// Bounds (5C-2 review): `JOB_CALLS_MAX` open `jobs.wait`/`jobs.watch` calls per principal
// (`TOO_MANY_WATCHES`); a submit's params and `idemKey` sizes; `interactive` priority for people only.
// An agent caller (an agent or MCP principal, or any principal from an agent session's process)
// gets each `media.look` view with the frames in the server's held folder unnamed (#365,
// `media/held-frames.ts` `hideHeldView`): `jobs.get`, `jobs.list`, `jobs.wait`, `jobs.watch`,
// `jobs.pause`, `jobs.resume` alike; and each plugin-family job's `result` (a `plugin.command`,
// a `plugin.analyze`, any job `via` a plugin) as a command's `data` is answered to it
// (`plugins/host/command-data.ts`, 8J Task 3): scrubbed, spilled to its session's workspace when
// large, so a job's result is never a way around the scrub; and its error as `plugin.command.run`
// answers one (the plugin's fix dropped, the rest scrubbed), and its progress phase scrubbed. A plugin job's result is shown
// only once it succeeded (`checkedOnly`): before, it is the plugin's unchecked answer.
import {
  type FinError,
  IDEM_KEY_MAX,
  JOB_IDS_MAX,
  JOB_LIST_MAX,
  JOB_PARAMS_MAX_BYTES,
  JOB_STATES_MAX,
  JOB_WAIT_DEFAULT_MS,
  JOB_WAIT_MAX_MS,
  type JobState,
  type JobView,
  type Principal,
  type Priority,
  type Scope,
} from "@finisher/contracts";
import { Effect, Exit, Stream } from "effect";
import { CallSlots } from "../call-slots.ts";
import { chainOf } from "../chain/chain.ts";
import type { ChainJobs } from "../chain/resolve.ts";
import { finError, toFinError } from "../errors.ts";
import { ANONYMOUS, personPresent } from "../principal.ts";
import { canSee, jobNotFound, listQuery, ownerOf, relationOf } from "./access.ts";
import type { JobEngine } from "./api.ts";
import { watchJobs } from "./watch.ts";
import type { HandlerCtx } from "../handler-ctx.ts";
import { heldFramesRoots, hideHeldView } from "../media/held-frames.ts";
import { callerOf, type CommandDataDeps, commandDataOf, type DataCtx, dataCtx, errorForAgent, forCaller } from "../plugins/host/command-data.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

export interface JobRpcDeps {
  readonly engine: JobEngine;
  /** `handlers.ts`' `guard`: defects become `INTERNAL`, the call is timed into `rpc.stats`. */
  readonly guard: Guard;
  /** The held-frames root's spellings (`heldFramesRoots`, #365): what an agent caller's views name no file below; absent: none. */
  readonly heldRoots?: readonly string[];
  /** Open waits and watches per principal (default: `JOB_CALLS_MAX` each). */
  readonly slots?: CallSlots;
  /** What a plugin-family job's result is scrubbed with and spilled to for an agent caller (`command-data.ts`). */
  readonly commandData?: CommandDataDeps;
}

/** The chain's principal of a call (`anonymous` outside it: fail closed, it sees nothing). */
const principalOf = (options: object): Principal => chainOf(options)?.principal ?? ANONYMOUS;

const invalid = (field: string, message: string, details: Record<string, unknown> = {}): FinError =>
  finError("INVALID_REQUEST", message, { field, ...details });

/** A job's current view, read synchronously; `undefined` when unknown. */
function viewOf(engine: JobEngine, id: string): JobView | undefined {
  const exit = Effect.runSyncExit(engine.get(id));
  return Exit.isSuccess(exit) ? exit.value : undefined;
}

/** The job, when `p` sees it; else `JOB_NOT_FOUND` as for an unknown id. */
function visible(engine: JobEngine, p: Principal, id: string): Effect.Effect<JobView, FinError> {
  return Effect.suspend(() => {
    const v = viewOf(engine, id);
    return v !== undefined && canSee(p, v) ? Effect.succeed(v) : Effect.fail(jobNotFound(id));
  });
}

/** What the chain's `job` and `jobKind` resolvers read (5C-2 Decision 4). */
export function chainJobs(engine: JobEngine): ChainJobs {
  return {
    relation: (p, id) => relationOf(p, viewOf(engine, id)),
    kindScopes: (kind) => {
      const k = engine.kinds.kind(kind);
      // A kind's scopes are names of `SCOPES`; one that is not is held by no principal (fail closed).
      return k?.rpc === true ? (k.scopes as ReadonlyArray<Scope>) : undefined;
    },
    kindBranchFields: (kind) => {
      const k = engine.kinds.kind(kind);
      return k?.rpc === true ? (k.branchFields ?? []) : undefined;
    },
  };
}

/** Why a submit's own fields are refused (review M3–M4), or `undefined`. */
function submitRefusal(p: Principal, req: { readonly params: unknown; readonly idemKey?: string | undefined; readonly project?: string | undefined }): FinError | undefined {
  // A job without a project is in every principal's reach: one limited to some names one (M3).
  if (p.projects !== "*" && req.project === undefined) {
    return invalid("project", "a credential limited to some projects names the job's project", { tag: "jobs.submit" });
  }
  if (req.idemKey !== undefined && req.idemKey.length > IDEM_KEY_MAX) {
    return invalid("idemKey", `idemKey is at most ${IDEM_KEY_MAX} characters, not ${req.idemKey.length}`, { max: IDEM_KEY_MAX });
  }
  const bytes = Buffer.byteLength(JSON.stringify(req.params ?? null) ?? "null");
  if (bytes > JOB_PARAMS_MAX_BYTES) {
    const errors = [`params: at most ${JOB_PARAMS_MAX_BYTES} bytes as JSON, not ${bytes}`];
    return finError("JOB_PARAMS_INVALID", `the job's ${errors[0] as string}`, { errors, max: JOB_PARAMS_MAX_BYTES });
  }
  return undefined;
}

/** `{job} | {all: true}`, exactly one. */
/** `jobs.pause` / `jobs.resume`'s answer (#571 item 23): the jobs touched, and dispatch's hold. */
function targetAnswer(engine: JobEngine, jobs: ReadonlyArray<JobView>) {
  return { jobs: [...jobs], dispatch: engine.pausedAll ? ("paused" as const) : ("running" as const) };
}

function target(req: { readonly job?: string | undefined; readonly all?: boolean | undefined }, tag: string) {
  const all = req.all === true;
  if (all === (req.job !== undefined)) {
    return Effect.fail(invalid("job", `${tag} takes either a job or all: true`, { tag }));
  }
  return Effect.succeed(all ? ({ all: true } as const) : { job: req.job as string });
}

/** A job whose result or error a plugin wrote: the `plugin` family, or any job `via` a plugin. */
const pluginJob = (v: JobView): boolean => v.family === "plugin" || v.via?.plugin !== undefined;

/**
 * A plugin job's `result` only once it succeeded: before (a running job in `phase: hooks`) or
 * after a refusal (failed) it is the plugin's raw answer, which the kind's hook has not checked
 * (a receipt's url, a file list), so no client sees it (#940 review).
 */
export const checkedOnly = (v: JobView): JobView => {
  if (v.result === undefined || v.state === "succeeded" || !pluginJob(v)) return v;
  const { result: _raw, ...rest } = v;
  return rest as JobView;
};

/**
 * A plugin-family job's result as an agent caller views it (`forCaller`). A command's data
 * (`{kind: "data", value}`, what `plugin.command.run` answers from) keeps its `kind`: `value`
 * inline, else `spilled` or `truncated` beside it, as the run answers, and the spill is the run's
 * own file (the same name and the same scrubbed `value`, so it is not written again). Any other
 * result is answered scrubbed, or as a handle marked by its `kind` (`{kind: "spilled", spilled}`,
 * `{kind: "truncated", truncated, bytes}`). Residual: a small result the plugin itself shaped as
 * such a handle reads as one (it names a file the host did not write for it).
 */
function resultForAgent(result: unknown, ctx: DataCtx): Effect.Effect<unknown> {
  const out = result as { readonly kind?: unknown; readonly value?: unknown } | null;
  if (out !== null && typeof out === "object" && out.kind === "data" && "value" in out) {
    return Effect.map(forCaller(true, out.value, ctx), (shown) => ({ kind: "data", ...("data" in shown ? { value: shown.data } : shown) }));
  }
  return Effect.map(forCaller(true, result, ctx), (shown) => ("data" in shown ? shown.data : "spilled" in shown ? { kind: "spilled", ...shown } : { kind: "truncated", ...shown }));
}

/**
 * The views `options`' caller is answered (module docs): an agent caller's plugin-family results
 * as a command's `data` (`forCaller`, ahead of the held-frames part and whatever `roots` holds)
 * and its `media.look` views with no held frame named. Who the caller is is asked once a call,
 * and only for a view that needs it.
 */
function viewsFor(options: object, roots: readonly string[], data: CommandDataDeps): (v: JobView) => Effect.Effect<JobView> {
  let caller: ReturnType<typeof callerOf> | undefined;
  const who = () => (caller ??= callerOf(options));
  return (answered) => {
    const v = checkedOnly(answered);
    if (pluginJob(v) && (v.result !== undefined || v.error !== undefined || v.progress?.phase !== undefined)) {
      if (!who().agent) return Effect.succeed(v);
      const command = (v.params as { readonly command?: unknown } | null)?.command;
      // The run's own spill name (`command-run.ts`): a view of a command's data reuses its file.
      const ctx = dataCtx(data, who(), v.project, `${typeof command === "string" ? command : v.kind}-${v.id}`);
      const scrub = ctx.scrub();
      // The plugin's progress phase is its text too (M2).
      const phased = v.progress?.phase === undefined ? v : { ...v, progress: { ...v.progress, phase: scrub(v.progress.phase) } };
      const failed = phased.error === undefined ? phased : { ...phased, error: errorForAgent(phased.error, scrub) };
      if (v.result === undefined) return Effect.succeed(failed);
      return Effect.map(resultForAgent(v.result, ctx), (result) => ({ ...failed, result: result as JobView["result"] & {} }));
    }
    if (roots.length === 0 || v.kind !== "media.look") return Effect.succeed(v);
    const hidden = hideHeldView(v, roots);
    return Effect.succeed(hidden !== v && who().agent ? hidden : v);
  };
}

export function jobHandlers({ engine, guard, slots = new CallSlots(), heldRoots = [], commandData = {} }: JobRpcDeps) {
  const shown = (options: object) => viewsFor(options, heldRoots, commandData);
  return {
    "jobs.submit": (
      req: { kind: string; params: unknown; priority?: Priority | undefined; idemKey?: string | undefined; project?: string | undefined },
      options: object,
    ) =>
      guard(
        "jobs.submit",
        Effect.suspend(() => {
          const kind = engine.kinds.kind(req.kind);
          // A kind clients may not submit answers as an unknown one (Decision 6).
          if (kind?.rpc !== true) return Effect.fail(finError("JOB_KIND_UNKNOWN", `no job kind ${req.kind}`, { kind: req.kind }));
          const p = principalOf(options);
          const refused = submitRefusal(p, req);
          if (refused !== undefined) return Effect.fail(refused);
          // `interactive` jumps the queue: a person present's only (not the owner's key from an
          // agent's process, #579); anyone else gets the kind's default (M4).
          const origin = chainOf(options)?.origin;
          const priority = req.priority === "interactive" && !(origin !== undefined && personPresent(p, origin)) ? undefined : req.priority;
          // Never a `via` (only the plugin host sets one, and it admits a session's job past its mode).
          // An idemKey replay or a joined job may be one that finished: shown as any view is.
          return Effect.flatMap(
            engine.submit(ownerOf(p), {
              kind: req.kind,
              params: req.params,
              ...(priority === undefined ? {} : { priority }),
              ...(req.idemKey === undefined ? {} : { idemKey: req.idemKey }),
              ...(req.project === undefined ? {} : { project: req.project }),
            }),
            shown(options),
          );
        }),
      ),
    "jobs.get": ({ job }: { job: string }, options: object) => guard("jobs.get", Effect.flatMap(visible(engine, principalOf(options), job), shown(options))),
    "jobs.list": (
      req: {
        state?: ReadonlyArray<JobState> | undefined;
        kind?: string | undefined;
        project?: string | undefined;
        mine?: boolean | undefined;
        cursor?: string | undefined;
        limit?: number | undefined;
      },
      options: object,
    ) =>
      guard(
        "jobs.list",
        Effect.suspend(() => {
          const l = req.limit;
          if (l !== undefined && !(Number.isInteger(l) && l >= 1 && l <= JOB_LIST_MAX)) {
            return Effect.fail(invalid("limit", `limit is 1 to ${JOB_LIST_MAX}, not ${l}`, { max: JOB_LIST_MAX }));
          }
          // A state filter is a short set (review L3): deduped, at most `JOB_STATES_MAX` given.
          if (req.state !== undefined && req.state.length > JOB_STATES_MAX) {
            return Effect.fail(invalid("state", `state lists at most ${JOB_STATES_MAX} states, not ${req.state.length}`, { max: JOB_STATES_MAX }));
          }
          const filter = req.state === undefined ? req : { ...req, state: [...new Set(req.state)] };
          const show = shown(options);
          return Effect.try({ try: () => engine.list(listQuery(principalOf(options), filter)), catch: toFinError }).pipe(Effect.flatMap((l) => Effect.map(Effect.forEach(l.jobs, show), (jobs) => ({ ...l, jobs }))));
        }),
      ),
    "jobs.wait": (req: { ids: ReadonlyArray<string>; any?: boolean | undefined; timeoutMs?: number | undefined }, options: object) =>
      guard(
        "jobs.wait",
        Effect.gen(function* () {
          if (req.ids.length < 1 || req.ids.length > JOB_IDS_MAX) {
            return yield* Effect.fail(invalid("ids", `jobs.wait takes 1 to ${JOB_IDS_MAX} ids, not ${req.ids.length}`, { max: JOB_IDS_MAX }));
          }
          const t = req.timeoutMs ?? JOB_WAIT_DEFAULT_MS;
          if (!(Number.isInteger(t) && t >= 1 && t <= JOB_WAIT_MAX_MS)) {
            return yield* Effect.fail(invalid("timeoutMs", `timeoutMs is 1 to ${JOB_WAIT_MAX_MS}, not ${t}`, { max: JOB_WAIT_MAX_MS }));
          }
          const p = principalOf(options);
          for (const id of req.ids) yield* visible(engine, p, id);
          const wait = Effect.andThen(slots.hold(p), engine.wait(req.ids, { timeoutMs: t, ...(req.any === true ? { any: true } : {}) }));
          const jobs = yield* Effect.scoped(wait);
          return { jobs: yield* Effect.forEach(jobs, shown(options)) };
        }),
      ),
    "jobs.watch": (req: { ids?: ReadonlyArray<string> | undefined }, options: object) => {
      const p = principalOf(options);
      // The slot is held for the stream's life and given back when it ends, however it ends.
      const show = shown(options);
      return Stream.unwrap(Effect.as(slots.hold(p), watchJobs(engine, (id) => viewOf(engine, id), p, req))).pipe(
        Stream.mapEffect((e) => Effect.map(show(e.job), (job) => ({ ...e, job }))),
        Stream.catchDefect((d) => Stream.fail(toFinError(d))),
      );
    },
    // A cancelled job's cancel is answered with its view (an earlier cancel included); any other
    // ended state is `JOB_ENDED`: nothing was cancelled (#571 item 23).
    "jobs.cancel": ({ job }: { job: string }, options: object) =>
      guard(
        "jobs.cancel",
        Effect.flatMap(visible(engine, principalOf(options), job), () =>
          Effect.flatMap(engine.cancel(job), (v) =>
            v.state === "cancelled"
              ? shown(options)(v)
              : Effect.fail(finError("JOB_ENDED", `job ${job} had already ${v.state === "running" ? "passed its last cancellable phase" : `ended (${v.state})`}`, { job, state: v.state }, `fin job show ${job} shows how it ended`)),
          ),
        ),
      ),
    "jobs.pause": (req: { job?: string | undefined; all?: boolean | undefined }, options: object) =>
      guard(
        "jobs.pause",
        Effect.gen(function* () {
          const t = yield* target(req, "jobs.pause");
          if ("all" in t) return yield* Effect.map(engine.pause(t), () => targetAnswer(engine, []));
          yield* visible(engine, principalOf(options), t.job);
          yield* engine.pause(t);
          return targetAnswer(engine, [yield* shown(options)(yield* engine.get(t.job))]);
        }),
      ),
    "jobs.resume": (req: { job?: string | undefined; all?: boolean | undefined }, options: object) =>
      guard(
        "jobs.resume",
        Effect.gen(function* () {
          const t = yield* target(req, "jobs.resume");
          if ("all" in t) return yield* Effect.map(engine.resume(t), () => targetAnswer(engine, []));
          yield* visible(engine, principalOf(options), t.job);
          yield* engine.resume(t);
          return targetAnswer(engine, [yield* shown(options)(yield* engine.get(t.job))]);
        }),
      ),
    "jobs.workers": () => guard("jobs.workers", Effect.sync(() => engine.workers())),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const serverData = ctx.admin.control.serverData;
  return jobHandlers({ engine: ctx.jobEngine, guard: ctx.guard, commandData: commandDataOf(ctx), ...(serverData === undefined ? {} : { heldRoots: heldFramesRoots(serverData) }) });
};
