// One open provider instance of a session (plan 7A Task 6b): its scope, the pump that forwards
// its bound events to the runtime, and the per-run bookkeeping the engine keeps beside the
// store (calls in flight, a stop waiting for a safe point, held steers, budget reservations);
// the harnesses' detected capabilities and an instance's call gate (moved out of `runtime-engine.ts`).
import type { FinError, Harness, Session } from "@finisher/contracts";
import { Cause, Effect, Exit, Fiber, Option, Scope, Stream } from "effect";
import type { BoundEvent, CallGate, Capabilities, ProviderAdapter, ProviderSession, SessionSpec } from "./adapter.ts";
import type { Budget, Reading, Reservation } from "./budget.ts";
import type { Said } from "./client-context.ts";
import { finError, toFinError } from "../errors.ts";
import { budgetError, type OpenEnvironment, type RuntimeDeps } from "./runtime-deps.ts";
import type { SessionSandbox } from "./sandbox.ts";
import { unconfinedOf } from "./sandbox-input.ts";

export interface Call {
  readonly callId: string;
  readonly runId: string;
}

export interface Live {
  readonly sessionId: string;
  readonly provider: ProviderSession;
  readonly instance: string;
  readonly caps: Capabilities;
  readonly env: OpenEnvironment;
  /** A CLI harness's session sandbox, opened in `scope` (plan 7C Task 11). */
  readonly sandbox: SessionSandbox | undefined;
  /** The sandbox's notices are written (once per instance). */
  noticed?: boolean;
  /** The last `roleChanged` current hash noticed on this instance (`""` when missing). */
  roleChangeNoticed?: string;
  readonly scope: Scope.Closeable;
  pump: Fiber.Fiber<void, never> | null;
  /** Set once its scope is being closed. */
  closed: boolean;
  /** The run this instance is working on, else null. */
  runId: string | null;
  /** The last run this instance worked on: a late `usage` of its turn is charged there (7D Task 9). */
  served: string | null;
  /** Announced calls without a result, by the provider's id. */
  readonly calls: Map<string, Call>;
  /** Calls the runtime is executing, by call id. */
  readonly running: Map<string, AbortController>;
  /** A budget stop waiting for the running tool calls to finish (the safe point). */
  pendingStop: Reading | null;
  /** When a pending stop stops waiting and aborts the running calls (`stopGraceMs`). */
  stopDeadline: ReturnType<typeof setTimeout> | null;
  /** Steers for a provider that cannot take them mid-run: the next run's prompt (`joinSaid`). */
  readonly held: Said[];
  /** Tokens and money held by `CallGate.beforeCall`, settled by `usage` events, oldest first. */
  readonly reservations: (Reservation | null)[];
}

/**
 * Opens `adapter` for `spec` in a scope of its own and starts pumping its events to `onEvent`.
 * `onEnd` runs when the event stream ends by itself (the instance is gone). `sandbox` (a CLI
 * harness's) is opened first in the same scope, so the instance's end kills its processes;
 * the adapter gets it as `spec.sandbox` and its environment as `spec.env`.
 */
export async function openLive(
  adapter: ProviderAdapter,
  spec: SessionSpec,
  env: OpenEnvironment,
  caps: Capabilities,
  onEvent: (b: BoundEvent, live: Live) => void,
  onEnd: (live: Live) => void,
  sandbox?: Effect.Effect<SessionSandbox, FinError, Scope.Scope>,
): Promise<Live> {
  const scope = await Effect.runPromise(Scope.make());
  const exit = await Effect.runPromiseExit(
    Scope.provide(scope)(
      Effect.gen(function* () {
        const box = sandbox === undefined ? undefined : yield* sandbox;
        const provider = yield* adapter.open(box === undefined ? spec : { ...spec, env: box.env, sandbox: box });
        return { provider, box };
      }),
    ),
  );
  if (Exit.isFailure(exit)) {
    await Effect.runPromise(Scope.close(scope, Exit.void));
    throw failureOf(exit);
  }
  const { provider, box } = exit.value;
  const live: Live = {
    sessionId: spec.sessionId,
    provider,
    instance: provider.instance,
    caps,
    env: box === undefined ? env : { ...env, env: box.env },
    sandbox: box,
    scope,
    pump: null,
    closed: false,
    runId: null,
    served: null,
    calls: new Map(),
    running: new Map(),
    pendingStop: null,
    stopDeadline: null,
    held: [],
    reservations: [],
  };
  live.pump = Effect.runFork(
    Stream.runForEach(provider.events, (b) => Effect.sync(() => onEvent(b, live))).pipe(
      Effect.catchCause(() => Effect.void),
      Effect.ensuring(Effect.sync(() => onEnd(live))),
    ),
  );
  return live;
}

/** How long `closeLive` waits for an instance's queued events before it cuts the pump. */
export const DRAIN_MS = 5_000;

/**
 * Closes the instance's scope, then lets the pump forward what it already queued and waits for
 * its end (7D Task 9: an interrupt's `result` and its usage, charged as the turn's tail).
 * Closing the scope seals the producer: the adapter's finalizers end its event stream (the
 * `ProviderSession.events` contract), so the pump ends once the backlog is through. A stream
 * that does not end within `drainMs` is cut, and logged.
 */
export async function closeLive(live: Live, log?: (message: string, details: Record<string, unknown>) => void, drainMs = DRAIN_MS): Promise<void> {
  live.closed = true;
  if (live.stopDeadline !== null) clearTimeout(live.stopDeadline);
  live.stopDeadline = null;
  const pump = live.pump;
  live.pump = null;
  await Effect.runPromise(Scope.close(live.scope, Exit.void));
  if (pump === null) return;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const cut = new Promise<false>((r) => {
    timer = setTimeout(() => r(false), drainMs);
  });
  const drained = await Promise.race([Effect.runPromise(Fiber.await(pump)).then(() => true as const), cut]);
  clearTimeout(timer);
  if (!drained) {
    log?.("agent runtime: an instance's events did not drain; the rest are dropped", { sessionId: live.sessionId, instance: live.instance, drainMs });
    await Effect.runPromise(Fiber.interrupt(pump));
  }
}

/** 6E Task 25: an instance that starts or takes a prompt outside an enforced sandbox stamps `lastUnconfinedSessionAt`. */
export function unconfinedSeen(stamp: RuntimeDeps["unconfined"], live: Live, log: (message: string, details: Record<string, unknown>) => void): Live {
  if (unconfinedOf(live.sandbox) === false) return live;
  try {
    stamp?.seen(live.sessionId);
  } catch (e) {
    log("agent runtime: the unconfined session was not recorded", { sessionId: live.sessionId, error: toFinError(e).code });
  }
  return live;
}

/** 6E Task 25: the instance's unconfined row ends with it; best effort (a stale row only stamps the next start again). */
export function unconfinedEnded(stamp: RuntimeDeps["unconfined"], sessionId: string): void {
  try {
    stamp?.ended(sessionId);
  } catch {
    // Best effort.
  }
}

/** Closes the scope once the pump has ended by itself (a detached, exited instance). */
export function closeScope(live: Live): Promise<void> {
  live.closed = true;
  return Effect.runPromise(Scope.close(live.scope, Exit.void));
}

/** Runs a provider call, answering its error (if any) rather than throwing. */
export async function call(e: Effect.Effect<void, FinError>): Promise<FinError | null> {
  const exit = await Effect.runPromiseExit(e);
  return Exit.isFailure(exit) ? failureOf(exit) : null;
}

function failureOf<A>(exit: Exit.Failure<A, FinError>): FinError {
  const err = Cause.findErrorOption(exit.cause);
  if (Option.isSome(err)) return err.value;
  throw Cause.squash(exit.cause);
}

/** Each harness's capabilities, detected once (a failed detection is tried again next time). */
export class CapsCache {
  readonly #caps = new Map<Harness, Promise<Capabilities>>();

  of(adapter: ProviderAdapter): Promise<Capabilities> {
    let c = this.#caps.get(adapter.harness);
    if (c === undefined) {
      c = Effect.runPromise(adapter.detect()).then((d) => d.capabilities);
      this.#caps.set(adapter.harness, c);
      c.catch(() => this.#caps.delete(adapter.harness));
    }
    return c;
  }
}

/** What one instance's gate reads of the engine (`instanceGate`). */
export interface GateOf {
  readonly sessionId: string;
  /** The instance, while it is still the session's current one. */
  readonly current: () => Live | undefined;
  readonly session: () => Session | undefined;
  readonly budget: (s: Session) => Budget;
  /** Stops the session for `r`, in its queue (`requestStop`). */
  readonly stop: (live: Live, r: Reading) => void;
}

/** The gate of one instance: a replaced instance's late calls are refused, never charged (moved out of `runtime-engine.ts`). */
export function instanceGate(g: GateOf): CallGate {
  return {
    beforeCall: (projected) => {
      const live = g.current();
      const s = g.session();
      if (live === undefined || s === undefined) {
        return { ok: false, error: finError("SESSION_INTERRUPTED", "this provider instance is no longer the session's", { sessionId: g.sessionId }) };
      }
      const a = g.budget(s).canCall(projected);
      if (a.ok) {
        live.reservations.push(a.reservation);
        return { ok: true };
      }
      // A per-run cap ends the run only; anything else stops the session.
      if (a.kind !== "modelCalls") g.stop(live, a);
      return { ok: false, error: budgetError(a) };
    },
    release: () => {
      const live = g.current();
      const s = g.session();
      if (live && s) g.budget(s).release(live.reservations.shift());
    },
  };
}
