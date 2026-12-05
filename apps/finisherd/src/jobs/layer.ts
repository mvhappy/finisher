// The job engine as a layer (5C-1 plan Task 9a): `<server-data>/jobs/` made private, fin-node's
// job host started, the store and the registry (the test kinds with `testKinds`), the engine
// built and started; released by `engine.close()`, before the control store closes.
import { availableParallelism, totalmem } from "node:os";
import type { JobHostOptions } from "@finisher/core-types";
import { testHooks, workersBinaryPath } from "@finisher/fin-node";
import { Clock, Context, Effect, Layer } from "effect";
import { dirname } from "node:path";
import { type ServerStartError, startFailure } from "../config.ts";
import { ControlStoreTag } from "../control/db.ts";
import { type JobEngine, JobEngineTag, makeJobEngine, QUEUE_LIMIT } from "./engine.ts";
import { JobEventSinkTag } from "./events.ts";
import { ensureJobsRoot } from "./files.ts";
import { type AclBroker, aclBroker } from "../sandbox/broker.ts";
import { EngineHost, type JobHostFactory } from "./host.ts";
import { type FamilySpec, type HelperProgram, type KindRegistry, type KindSpec, makeKindRegistry } from "./kinds.ts";
import { registerTestKinds } from "./kinds/test.ts";
import { defaultPools } from "./pools.ts";
import { JobStore } from "./store.ts";
import { clockTimers } from "./timers.ts";
import { currentSandboxStatus } from "../sandbox/status.ts";
import { realPathNative } from "../real-path.ts";

export { JobEngineTag } from "./engine.ts";

export interface JobEngineOptions {
  /** Where `fin-workers` lives (default: beside the loaded fin-node binary). */
  readonly binaryDir?: string;
  readonly timing?: JobHostOptions["timing"];
  /**
   * Registers the `test`, `testbad` and `testplugin` families. `overrides` replaces fields of
   * test kinds by name (a short `stallS`, a hook), for the engine's own tests.
   */
  readonly testKinds?:
    | boolean
    | {
        readonly overrides?: Readonly<Record<string, Partial<KindSpec>>>;
        readonly families?: Readonly<Record<string, Partial<FamilySpec>>>;
        readonly helper?: Partial<Pick<HelperProgram, "onCall">>;
      };
  readonly cores?: number;
  readonly totalMem?: number;
  readonly cgroups?: "auto" | "off";
  /** The Unix watchdog (default on). */
  readonly watchdog?: boolean;
  /** Default: the Clock of the layer's context (a `TestClock` in tests that provide one). */
  readonly clock?: Clock.Clock;
  /** Whether `start.diagnostics` is on (Decision 7; D4 reads the privacy setting). Default off. */
  readonly diagnostics?: () => boolean;
  /** The unfinished-job limit (50,000; tests lower it). */
  readonly queueLimit?: number;
  /** Unfinished jobs per agent, MCP or plugin owner (1,000; tests lower it). */
  readonly ownerLimit?: number;
  /** Starts the job host (tests pass a fake; default fin-node's `JobHost.start`). */
  readonly jobHost?: JobHostFactory;
  /** Windows: the server's ACL broker, which grants each spawn's table (plan 7C Decision 18). */
  readonly acl?: AclBroker;
  readonly eventQueueBytes?: number;
  /**
   * Registers families and kinds beside the test ones before the engine starts (5D's `library`
   * family; `registerMediaKinds`, 6A Task 12, whose caller holds the project registry the kind
   * reads from): a restart reconciles the jobs it finds against the registry, so every kind must
   * be known by then.
   */
  readonly register?: (kinds: KindRegistry) => void;
  /** The warm workers' held-files check (default: in test-hooks builds; a fake host's tests turn it off). */
  readonly heldFilesCheck?: boolean;
  /** Told the engine once it is built (tests: the server's own engine, as `server.ts` wires it). */
  readonly onEngine?: (engine: JobEngine) => void;
}

/** The engine over `serverData`, its host started; the caller closes it. */
export const buildJobEngine = (serverData: string, opts: JobEngineOptions = {}): Effect.Effect<JobEngine, ServerStartError, ControlStoreTag | JobEventSinkTag> =>
  Effect.gen(function* () {
    const control = yield* ControlStoreTag;
    const sink = yield* JobEventSinkTag;
    const clock = opts.clock ?? (yield* Clock.Clock);
    const context = Context.add(yield* Effect.context<never>(), Clock.Clock, clock);
    const run = Effect.runForkWith(context);
    const now = (): number => clock.currentTimeMillisUnsafe();
    const log = (level: "debug" | "warning" | "error", message: string): void => {
      run(level === "debug" ? Effect.logDebug(message) : level === "warning" ? Effect.logWarning(message) : Effect.logError(message));
    };
    const binaryDir = opts.binaryDir ?? dirname(workersBinaryPath());
    const registry = makeKindRegistry();
    if (opts.testKinds !== undefined && opts.testKinds !== false) {
      const t = opts.testKinds === true ? {} : opts.testKinds;
      registerTestKinds(registry, { binaryDir, overrides: t.overrides ?? {}, families: t.families ?? {}, ...(t.helper === undefined ? {} : { helper: t.helper }) });
    }
    if (opts.register !== undefined) {
      const register = opts.register;
      yield* Effect.try({ try: () => register(registry), catch: startFailure });
    }
    // Links resolved once, for the jobs root (and so every job directory, `cwd` and grant) and
    // the sandbox spawner alike: the profiles' paths must be canonical (plan 7C Task 7).
    const realData = yield* Effect.try({ try: () => realPathNative(serverData), catch: startFailure });
    const root = yield* Effect.try({ try: () => ensureJobsRoot(realData), catch: startFailure });
    const host = yield* Effect.tryPromise({
      try: () =>
        EngineHost.start(
          {
            binaryDir,
            // The sandbox spawner places each process's grants against it (plan 7C Task 7).
            serverData: realData,
            ...(opts.timing === undefined ? {} : { timing: opts.timing }),
            ...(opts.cgroups === undefined ? {} : { cgroups: opts.cgroups }),
            ...(opts.watchdog === undefined ? {} : { watchdog: opts.watchdog }),
            ...(opts.eventQueueBytes === undefined ? {} : { eventQueueBytes: opts.eventQueueBytes }),
          },
          now,
          log,
          opts.jobHost,
          // Windows: every job process's grants go through the server's ACL broker (plan 7C
          // Decision 18), the real host's whoever builds the engine (a test's engine too: a
          // confined plugin's container is otherwise granted nothing, #444).
          opts.acl ?? (process.platform === "win32" && opts.jobHost === undefined ? aclBroker(realData) : undefined),
        ),
      catch: startFailure,
    });
    const caps = host.caps();
    if (!caps.sandboxed) {
      const worker = currentSandboxStatus().worker;
      const why = worker.kind === "disabled" ? worker.reason : worker.kind === "unavailable" ? `needs ${worker.need}` : "enforced";
      log("warning", `job engine: not every process is sandboxed (spawner ${caps.sandbox}: worker ${caps.profiles.worker}, plugin ${caps.profiles.plugin}; worker profile status: ${why}); kill tree ${caps.killTree}`);
    }
    return yield* Effect.tryPromise({
      try: () =>
        makeJobEngine({
          host,
          store: new JobStore(control, now),
          registry,
          pools: defaultPools(opts.cores ?? availableParallelism()),
          sink,
          root,
          totalMem: opts.totalMem ?? totalmem(),
          now,
          run,
          timers: clockTimers(run, (m) => log("error", m)),
          log,
          diagnostics: opts.diagnostics ?? (() => false),
          testHooks: testHooks !== undefined,
          heldFilesCheck: opts.heldFilesCheck ?? testHooks !== undefined,
          queueLimit: opts.queueLimit ?? QUEUE_LIMIT,
          ...(opts.ownerLimit === undefined ? {} : { ownerLimit: opts.ownerLimit }),
        }),
      catch: (e) => {
        void host.shutdown(0);
        return startFailure(e);
      },
    });
  });

/** The engine for the enclosing scope: built and started at build, closed at release. */
export const layerJobEngine = (serverData: string, opts: JobEngineOptions = {}): Layer.Layer<JobEngineTag, ServerStartError, ControlStoreTag | JobEventSinkTag> =>
  Layer.effect(JobEngineTag, Effect.acquireRelease(Effect.tap(buildJobEngine(serverData, opts), (engine) => Effect.sync(() => opts.onEngine?.(engine))), (engine) => engine.close()));
