// The cold plugin kind (8C Task 15, Decision 13; pl §3.5; arch D46): a reusable `KindSpec` of
// the `plugin` family for kinds with file inputs and outputs (8C's `plugin.analyze`, later 8H's
// matte producers and 8L's `plugin.file`). One process per job, never `--warm`, in 5C's job
// directory: `in/` mapped read-only and `out/` its only write root, named to the plugin as the
// handles `in` and `out` (`PluginContext.handles`). A kind may add read-only handles
// (`model:<id>`, `runtime:<name>`): `prepareCold` resolves them before the process starts
// (every attempt); their roots are kept in the job's host-only `extra` (`$coldRoots`, never in
// `start`: `workerExtra` drops `$` keys), granted read-only (`reads`), and handed to the
// `plugin` family for this job's spawn (`coldSpawnOf`): the family starts the process in the job
// directory (the `plugin` sandbox profile's call directory, whose `in/` it reads and `out/` it
// writes), sets every root's `FIN_PLUGIN_ROOT_*` variable and, for a `node` plugin, names them
// in Node's `--allow-fs-*` flags. After the process exited (5C runs `onSucceeded` once the whole
// group is gone, and walks the job directory for links first), `onOutput` validates and commits
// the answer from the host's own `out/` path; its refusal fails the job, never retried (failure
// class `hook`). A batch item the engine poisoned after a crash on the last attempt fails the
// job `PLUGIN_CRASHED`, which the crash loop counts.
import { join } from "node:path";
import type { FinError, JobView } from "@finisher/contracts";
import type { JobError as JobErrorMsg, PluginContext } from "@finisher/core-types";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { BatchSpec, ItemOutcome, KindSpec, MemoryRule, PoolName } from "../../jobs/kinds.ts";
import { JOB_TIMEOUT_EXTRA } from "../../jobs/materialiser.ts";
import type { ContextOptions } from "./processes.ts";

/** The `extra` key holding a cold job's extra handle roots (host-only: `workerExtra` drops `$` keys). */
export const COLD_ROOTS = "$coldRoots";

/** A read-only handle a kind adds, with its root on this host. */
export interface ColdHandle {
  /** `model:<id>`, `runtime:<name>`. */
  readonly handle: string;
  readonly root: string;
}

/** What `prepareCold` resolved for one job. */
export interface ColdPrepared {
  readonly handles?: ReadonlyArray<ColdHandle>;
  readonly runtimes?: PluginContext["runtimes"];
}

export interface ColdKindSpec<P, R> {
  readonly kind: string;
  readonly version: number;
  /** The kind's time limit, and the ceiling of `timeoutOf`'s. */
  readonly timeoutS: number;
  /**
   * This job's own time limit, at most `timeoutS` (8L: a file command's `timeoutS`): its process
   * is given it (`PluginContext.limits.timeoutS`) and stopped at it (`JOB_TIMEOUT`, through the
   * prepared `extra`'s `JOB_TIMEOUT_EXTRA`); read at each attempt's `prepare`.
   */
  readonly timeoutOf?: (params: P, job: JobView & { params: P }) => number;
  readonly stallS?: number;
  readonly maxAttempts?: number;
  readonly defaultPriority: KindSpec["defaultPriority"];
  readonly qos?: KindSpec["qos"];
  readonly resources?: ReadonlyArray<PoolName>;
  readonly batch?: BatchSpec<P>;
  readonly crashRestarts?: boolean;
  readonly dedupe?: (params: P) => string | undefined;
  readonly memory?: MemoryRule | ((params: P, job: JobView) => MemoryRule);
  /** The bound of the kind's hooks, or per hook (`KindSpec.hookTimeoutS`; the engine's default when unset). */
  readonly hookTimeoutS?: number | { readonly prepare: number; readonly onSucceeded: number };
  /** `<server-data>/jobs` (the job's `in/` and `out/` are under `<jobsRoot>/<id>/`). */
  readonly jobsRoot: string;
  /** `PluginHost.contextOf`. */
  readonly contextOf: (job: JobView, opts: ContextOptions) => PluginContext;
  /**
   * The kind's checks, inputs and extra handles, before the process starts (each attempt);
   * `ctx.host` is the submitter's host-only state (`SubmitSpec.host`: 8L's input source).
   */
  readonly prepareCold?: (job: JobView & { params: P }, ctx: { readonly host?: unknown }) => Effect.Effect<ColdPrepared, FinError>;
  /**
   * The kind's reading of the plugin's error answer (`t: error`), before the family's
   * `pluginAnswerError`: an answer is the host's own error, made from what the host knows (8C
   * Task 29: the analyze kind's detected language whose models are not chosen); `undefined`
   * leaves it to the family ([`coldWorkerError`]).
   */
  readonly workerError?: (e: JobErrorMsg, job: JobView & { params: P }) => JobErrorMsg | undefined;
  /**
   * After the process exited: the answer checked and committed from `outDir` (the host's path).
   * `rerun`: a restart runs it again for a job whose last run stopped in it (`restart.ts`), so
   * what it commits may already be committed. `host`: the submitter's state, persisted with the
   * job (`SubmitSpec.host`).
   */
  readonly onOutput: (ctx: { readonly job: JobView & { params: P }; readonly result: unknown; readonly outDir: string; readonly rerun: boolean; readonly host?: unknown }) => Effect.Effect<R, FinError>;
}

const HANDLE_ID = /^[a-z0-9._-]{1,128}$/;

/**
 * The spawn variable naming `handle`'s root (`fin_plugin_api::protocol::handles::root_env_name`,
 * held to it by the shared handle vectors): `FIN_PLUGIN_ROOT_<SCHEME>`, and for a `model:` or
 * `runtime:` handle `_<HEX>`, the upper-case hex of the id's UTF-8. `undefined` for another string.
 */
export function rootEnvName(handle: string): string | undefined {
  if (["pkg", "data", "tmp", "in", "out"].includes(handle)) return `FIN_PLUGIN_ROOT_${handle.toUpperCase()}`;
  const at = handle.indexOf(":");
  const scheme = handle.slice(0, at);
  const id = handle.slice(at + 1);
  if (at < 0 || (scheme !== "model" && scheme !== "runtime") || !HANDLE_ID.test(id)) return undefined;
  return `FIN_PLUGIN_ROOT_${scheme.toUpperCase()}_${Buffer.from(id, "utf8").toString("hex").toUpperCase()}`;
}

/** The kinds made by `coldPluginKind` (one process per job in its job directory). */
const COLD_KINDS = new Set<string>();
/** Each running cold job's extra handle roots, from its last `prepare` (`forgetColdJob` at its end). */
const preparedRoots = new Map<string, Readonly<Record<string, string>>>();

/** Whether `kind` is a cold plugin kind (its jobs have an `in/` a host call may deliver files into). */
export function isColdKind(kind: string): boolean {
  return COLD_KINDS.has(kind);
}

/** What the `plugin` family needs for a cold spawn of `job`, or `undefined` for any other spawn. */
export function coldSpawnOf(job: Pick<JobView, "id" | "kind">): { readonly roots: Readonly<Record<string, string>> } | undefined {
  if (!COLD_KINDS.has(job.kind)) return undefined;
  const roots = preparedRoots.get(job.id);
  // `prepare` runs before every attempt in this process: a spawn without it never starts unrooted.
  if (roots === undefined) throw finError("INTERNAL", "a cold plugin job's handles were not prepared in this run", { job: job.id });
  return { roots };
}

/** `job` ended: its prepared roots go. */
export function forgetColdJob(id: string): void {
  preparedRoots.delete(id);
}

/** The variables naming a cold job's roots: `in`, `out` (under `jobDir`) and its extra handles'. */
export function coldRootEnv(jobDir: string, roots: Readonly<Record<string, string>>): Record<string, string> {
  const env: Record<string, string> = { FIN_PLUGIN_ROOT_IN: join(jobDir, "in"), FIN_PLUGIN_ROOT_OUT: join(jobDir, "out") };
  for (const [handle, root] of Object.entries(roots)) {
    const name = rootEnvName(handle);
    if (name !== undefined) env[name] = root;
  }
  return env;
}

/** The extra handles' roots kept in a job's `extra`. */
const coldRootsOf = (extra: unknown): Readonly<Record<string, string>> => {
  const r = (extra as Record<string, unknown> | null | undefined)?.[COLD_ROOTS];
  return r !== null && typeof r === "object" ? (r as Record<string, string>) : {};
};

/** The job's error when an item failed (a crash poisoned it on the last attempt), else `undefined`. */
export function itemFailure(items: ReadonlyMap<string, ItemOutcome>): FinError | undefined {
  for (const [item, o] of items) {
    if (!("error" in o)) continue;
    const cause = (o.error.details as { cause?: unknown } | undefined)?.cause;
    if (o.error.code === "POISON_ITEM" && cause === "WORKER_CRASHED") {
      return finError("PLUGIN_CRASHED", "the plugin's process crashed on every attempt", { cause: "WORKER_CRASHED", item });
    }
    return o.error;
  }
  return undefined;
}

/** Each cold kind's reading of its plugin's error answers (`ColdKindSpec.workerError`). */
const workerErrors = new Map<string, (e: JobErrorMsg, job: JobView & { params: never }) => JobErrorMsg | undefined>();

/** A cold job's error answer as its kind reads it, or `undefined` (the plugin family's `workerError` asks first). */
export function coldWorkerError(e: JobErrorMsg, job: JobView): JobErrorMsg | undefined {
  return workerErrors.get(job.kind)?.(e, job as JobView & { params: never });
}

export function coldPluginKind<P, R>(spec: ColdKindSpec<P, R>): KindSpec<P, R> {
  COLD_KINDS.add(spec.kind);
  if (spec.workerError !== undefined) workerErrors.set(spec.kind, spec.workerError as (e: JobErrorMsg, job: JobView & { params: never }) => JobErrorMsg | undefined);
  return {
    kind: spec.kind,
    version: spec.version,
    family: "plugin",
    scopes: [],
    resources: spec.resources ?? [],
    warm: false,
    defaultPriority: spec.defaultPriority,
    qos: spec.qos ?? "normal",
    timeoutS: spec.timeoutS,
    ...(spec.stallS === undefined ? {} : { stallS: spec.stallS }),
    maxAttempts: spec.maxAttempts ?? 1,
    ...(spec.batch === undefined ? {} : { batch: spec.batch }),
    ...(spec.crashRestarts === undefined ? {} : { crashRestarts: spec.crashRestarts }),
    ...(spec.dedupe === undefined ? {} : { dedupe: spec.dedupe }),
    ...(spec.memory === undefined ? {} : { memory: spec.memory }),
    ...(spec.hookTimeoutS === undefined ? {} : { hookTimeoutS: spec.hookTimeoutS }),
    files: [
      { name: "in/", mode: "read" },
      { name: "out/", mode: "write" },
    ],
    // Models and runtimes may change between attempts (a model re-checked, removed).
    prepareEachAttempt: true,
    prepare: (ctx) =>
      Effect.gen(function* () {
        const prepared = spec.prepareCold === undefined ? {} : yield* spec.prepareCold(ctx.job, { host: ctx.host });
        const extra = prepared.handles ?? [];
        const handles: PluginContext["handles"] = {
          in: { kind: "dir", access: "read" },
          out: { kind: "dir", access: "readWrite" },
          ...Object.fromEntries(extra.map((h) => [h.handle, { kind: "dir" as const, access: "read" as const }])),
        };
        const own = spec.timeoutOf?.(ctx.job.params, ctx.job);
        const timeoutS = own !== undefined && Number.isInteger(own) && own > 0 && own < spec.timeoutS ? own : spec.timeoutS;
        const context = yield* Effect.try({
          try: () => spec.contextOf(ctx.job, { timeoutS, handles, ...(prepared.runtimes === undefined ? {} : { runtimes: prepared.runtimes }) }),
          catch: toFinError,
        });
        const roots = Object.fromEntries(extra.map((h) => [h.handle, h.root]));
        preparedRoots.set(ctx.job.id, roots);
        return { extra: { ...context, [COLD_ROOTS]: roots, ...(timeoutS < spec.timeoutS ? { [JOB_TIMEOUT_EXTRA]: timeoutS } : {}) } };
      }),
    reads: (extra) => Object.values(coldRootsOf(extra)),
    onSucceeded: (ctx) =>
      Effect.gen(function* () {
        const failed = itemFailure(ctx.items);
        if (failed !== undefined) return yield* Effect.fail(failed);
        return yield* spec.onOutput({ job: ctx.job, result: ctx.result, outDir: join(spec.jobsRoot, ctx.job.id, "out"), rerun: ctx.rerun, host: ctx.host });
      }),
  };
}
