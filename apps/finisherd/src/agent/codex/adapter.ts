// The Codex adapter (plan 7E Task 10; Decisions 4, 8, 10, 12, 16, 17): `CodexAdapter` opens one
// `app-server` per instance, through the session sandbox only (`spec.sandbox`: the spawn gate,
// Review Focus 3), after detection and the capability probe, and hands it to `CodexInstance`
// (`session.ts`).
//
// Per instance: the setting (`agents.codex.enabled`, read at each open), detection (cached; **any
// detection problem refuses the instance**, and a waiting account change refuses a new session),
// the probe (cached per `(version, flags hash, OS)`), the launch plan, the process (recorded in
// `provider.pid`), then the handshake (`handshake.ts`), whose facts the instance's gate checks
// before anything reaches the runtime. The thread id `thread/start` answers is the session's
// provider reference (`{kind: "codex", id}`), which the runtime writes to the session row as the
// open returns, before the first `turn/start` (Decision 12). Idle close and the lazy resume
// (`thread/resume`, `threadResumeParams`) are `cli/instances.ts`'s.
//
// The adapter is always registered; planning (live: detected and `agents.codex.enabled`) decides
// whether a session may start on it, and each open checks the setting again. Nothing runs Codex
// at boot.
import { dirname, join } from "node:path";
import type { FinError, Node, ProviderEvent, Session } from "@finisher/contracts";
import { Effect } from "effect";
import type { KeyFs } from "../../auth/keys.ts";
import { finError, toFinError } from "../../errors.ts";
import type { Detection, ProviderAdapter, ProviderRef, ProviderSession, SessionSpec } from "../adapter.ts";
import { turnProjection } from "../claude/usage.ts";
import { accountProblem } from "../cli/account.ts";
import { CliSession, type EventSink, IDLE_CLOSE_MS } from "../cli/instances.ts";
import { interruptedNote, resumeState, toldIds } from "../cli/resume.ts";
import type { Ids } from "../clock.ts";
import { systemIds } from "../clock.ts";
import { aliveProcesses, forgetProcess, recordProcess } from "../provider-pid.ts";
import type { SandboxedChild, SessionSandbox, SessionSandboxDeps } from "../sandbox.ts";
import { codexSettings } from "../settings.ts";
import { CODEX_CAPABILITIES, type CodexDetection, detectCodex } from "./detect.ts";
import { handshake } from "./handshake.ts";
import { codexHomeFor } from "./home.ts";
import { type CodexLaunch, codexLaunch, threadResumeParams } from "./launch.ts";
import { SIGNIN_FIX, TotalDeltaUsage } from "./map.ts";
import type { CodexModelCache } from "./models.ts";
import { type CodexProbeResult, checkInstance, codexProbeFlagsHash, completeProbe, type InstanceFacts, probeCodex } from "./probe.ts";
import { codexRpc } from "./rpc.ts";
import { type CodexRequestPort, refusingPort } from "./server-requests.ts";
import { CLOSE_EXIT_WAIT_MS, CodexInstance } from "./session.ts";

/** How long the handshake (initialize … `thread/start`) may take (Task 0: well under a second). */
export const HANDSHAKE_TIMEOUT_MS = 30_000;
/** The models of an instance whose account has no hash. */
export const UNKNOWN_ACCOUNT = "unknown";

/** What makes an instance's request port: `emit` is the instance's, `rerun` names a call an earlier process announced. */
export type CodexRequests = (emit: (e: ProviderEvent) => void, ctx: { readonly rerun: (callId: string) => boolean }) => CodexRequestPort;

export interface CodexDeps {
  /** The host sandboxes' dependencies (detection, the probe); sessions' processes use `spec.sandbox`. */
  readonly sandbox: SessionSandboxDeps;
  readonly sessions: { get(id: string): Session | undefined };
  /** Where each instance's `model/list` goes (Decision 10, Task 9). */
  readonly models: CodexModelCache;
  /** A session's nodes, oldest first: what a resumed instance is told (`cli/resume.ts`). */
  readonly nodes?: (sessionId: string) => Promise<readonly Node[]> | readonly Node[];
  /** What is left of a session's token budget (the per-turn projection the gate reserves). */
  readonly remaining?: (sessionId: string) => { readonly tokens: number | null; readonly moneyMicros: number | null };
  readonly turnEstimateTokens?: number;
  readonly os?: NodeJS.Platform;
  readonly ids?: Ids;
  /** Detection (default `detectCodex` over `sandbox`; tests). */
  readonly detect?: () => Effect.Effect<CodexDetection, FinError>;
  /** The capability probe of `binary` (default `probeCodex`; tests). */
  readonly probe?: (binary: string) => Effect.Effect<CodexProbeResult, FinError>;
  /** `agents.codex.enabled`, read at each open (default: `settings.json`); off refuses the open. */
  readonly enabled?: () => boolean;
  /** Where server requests go (default `refusingPort`, until Tasks 11–12). */
  readonly requests?: CodexRequests;
  /**
   * The instance's check (default `checkInstance` against its plan).
   * TODO(7E sign-in decision): the rework that runs Codex on the user's own home (owner decision
   * 2026-11-14) strips the predicate's isolation parts; the session takes whatever it answers.
   */
  readonly check?: (facts: InstanceFacts, plan: CodexLaunch) => FinError | null;
  /** Decision 12's idle close (default: `agents.codex.idleCloseS`, 300 s); ≤ 0 never. */
  readonly idleCloseMs?: number;
  /** Decision 16's waits (tests shorten them). */
  readonly interruptWaitMs?: number;
  readonly stdinGraceMs?: number;
  readonly closeGraceMs?: number;
  readonly exitWaitMs?: number;
  readonly handshakeTimeoutMs?: number;
  /** The file calls `provider.pid`'s record makes, and its start-time reader (tests inject failures). */
  readonly pidIo?: KeyFs;
  readonly processStart?: (pid: number) => string | null;
  readonly log?: (message: string, details: Record<string, unknown>) => void;
}

const asDetection = (d: CodexDetection): Detection => ({ installed: true, version: d.version, supported: `= ${d.pinned}`, signedIn: d.signedIn === true, capabilities: CODEX_CAPABILITIES });
const attempt = <A>(f: () => A | Promise<A>) => Effect.tryPromise({ try: async () => f(), catch: toFinError });
/** Until Task 13's `thread/revert`: nothing to roll back while no process runs either. */
const noRollback = () => Effect.fail(finError("PROVIDER_UNAVAILABLE", "rolling a Codex thread back is not built yet", { harness: "codex", reason: "rollbackNotBuilt" }));

/**
 * Detection's answer as a refusal (7E-1 follow-up): **any** `problem` (a version other than the
 * pin, an unsupported account, a ChatGPT account naming no label, a state that could not be
 * read) refuses every instance; not signed in is `PROVIDER_AUTH`; a waiting account change
 * refuses a new session only (Decision 20: a running session's later process goes on).
 */
export function detectionRefusal(d: CodexDetection, serverData: string, newSession: boolean): FinError | null {
  if (d.problem !== undefined) return d.problem;
  if (d.signedIn !== true) return finError("PROVIDER_AUTH", "Codex is not signed in on this server", { harness: "codex", reason: "signedOut" }, SIGNIN_FIX);
  return newSession ? (accountProblem(serverData, "codex") ?? null) : null;
}

export function CodexAdapter(deps: CodexDeps): ProviderAdapter {
  const os = deps.os ?? deps.sandbox.platform ?? process.platform;
  const ids = deps.ids ?? systemIds();
  const detect = deps.detect ?? (() => detectCodex({ sandbox: deps.sandbox }));
  const probe = deps.probe ?? ((binary: string) => probeCodex({ sandbox: deps.sandbox, binary, os }));
  const log = deps.log ?? (() => {});
  const idleCloseMs = () => deps.idleCloseMs ?? (codexSettings(deps.sandbox.serverData).idleCloseS ?? IDLE_CLOSE_MS / 1000) * 1000;
  const sessionDir = (id: string) => join(deps.sandbox.serverData, "agents", id);

  return {
    harness: "codex",
    detect: () => Effect.map(detect(), asDetection),
    open: (spec: SessionSpec) =>
      Effect.gen(function* () {
        // Review Focus 3: the session sandbox is the only way this adapter starts a process.
        const box = spec.sandbox;
        if (box === undefined) return yield* Effect.fail(finError("SANDBOX_UNAVAILABLE", "a Codex session starts only in its session sandbox", { harness: "codex", sessionId: spec.sessionId }));
        if (deps.sessions.get(spec.sessionId) === undefined) return yield* Effect.fail(finError("SESSION_NOT_FOUND", "no such session", { sessionId: spec.sessionId }));
        // Codex names the thread (Decision 12): known from the session row on a resume, else from
        // the first process's `thread/start`.
        let threadId: string | null = spec.providerRef?.id ?? null;
        const ref = (): ProviderRef | null => (threadId === null ? null : { kind: "codex", id: threadId });
        const resumed = spec.providerRef !== null;
        const state = resumed && deps.nodes !== undefined ? resumeState(yield* Effect.promise(async () => deps.nodes!(spec.sessionId))) : undefined;
        const note = interruptedNote(state?.interrupted ?? []);
        const instance = ids.ulid();
        const start = ({ resume, sink, rerun }: { readonly resume: boolean; readonly sink: EventSink; readonly rerun: (id: string) => boolean }) =>
          Effect.map(startProcess(spec, box, instance, sink, rerun, threadId, !resumed && !resume), (r) => {
            threadId = r.threadId;
            return r.instance;
          });
        const session = yield* CliSession.open(
          { harness: "codex", rollbackIdle: noRollback, instance, ref, start, idleCloseMs, log, ...(state === undefined ? {} : { known: state.known }), ...(note === undefined ? {} : { note, told: toldIds(state?.interrupted ?? []) }) },
          resumed,
        );
        yield* Effect.addFinalizer(() => Effect.promise(() => session.close()));
        return session.session() satisfies ProviderSession;
      }),
  };

  /**
   * One process of the session's instance: the setting, detection, the probe, the plan, the spawn
   * through the session sandbox (recorded in `provider.pid`), the handshake and the check. A
   * refused process is killed before the failure. `thread` resumes that thread; null starts one.
   */
  function startProcess(spec: SessionSpec, box: SessionSandbox, instance: string, sink: EventSink, rerun: (id: string) => boolean, thread: string | null, newSession: boolean) {
    return Effect.gen(function* () {
      const s = deps.sessions.get(spec.sessionId);
      if (s === undefined) return yield* Effect.fail(finError("SESSION_NOT_FOUND", "no such session", { sessionId: spec.sessionId }));
      // Planning reads the setting live; so does each open (it may have been turned off since).
      if (!(deps.enabled ?? (() => codexSettings(deps.sandbox.serverData).enabled))()) {
        return yield* Effect.fail(finError("PROVIDER_UNAVAILABLE", "Codex is off on this server", { harness: "codex", reason: "disabled" }, "set agents.codex.enabled to true in settings.json"));
      }
      const d = yield* detect();
      const refused = detectionRefusal(d, deps.sandbox.serverData, newSession);
      if (refused !== null) return yield* Effect.fail(refused);
      const found = yield* probe(d.path);
      const dir = sessionDir(s.id);
      // Decision 17: never a second process beside one still alive on this thread.
      if (aliveProcesses(dir, deps.processStart).length > 0) {
        return yield* Effect.fail(finError("PROVIDER_UNAVAILABLE", "an earlier Codex process of this session is still running", { harness: "codex", reason: "previousProcessAlive" }, "try again in a moment"));
      }
      // TODO(7E sign-in decision): 7E-1 planned provider hygiene and the `models_cache.json`
      // removal here, before each instance; the owner's decision of 2026-11-14 (Codex on the
      // user's own home) drops both, and the rework removes the 7E-1 isolation code.
      const plan = yield* attempt(() => codexLaunch(s, spec, found, os, { binary: d.path }));
      // Decision 4: a thread that declared `shell` resumes only on a pin known to restore it.
      const resume = thread === null ? undefined : yield* attempt(() => threadResumeParams(plan, thread));
      const codexHome = yield* attempt(() => codexHomeFor(box.env));
      // The bundled directory holds exactly the pin's kept files (`codex`, `rg`: Task 2's gate), and
      // Codex looks for `rg` beside itself: the directory is read, nothing else of the install.
      const spawned = yield* box.spawn(plan.argv, { cwd: box.workspace, stdio: "pipe", env: plan.env, extraRead: [dirname(plan.argv[0]!)] });
      const child = yield* tracked(dir, instance, spawned);
      const notices: ProviderEvent[] = plan.tools.dropped.map((tool) => ({ type: "notice", name: "toolDropped", details: { harness: "codex", tool } }));
      const rpc = codexRpc({ stdin: child.stdin, stdout: child.stdout });
      const check = deps.check ?? checkInstance;
      let named = thread;
      const factory = deps.requests ?? ((emit: (e: ProviderEvent) => void) => refusingPort(emit));
      const i = CodexInstance.start({
        instance,
        sink,
        child,
        rpc,
        check: (facts) => check(facts, plan),
        requests: (emit) => factory(emit, { rerun }),
        notices,
        usage: new TotalDeltaUsage(),
        ref: () => (named === null ? null : { kind: "codex", id: named }),
        ...(spec.gate === undefined ? {} : { gate: spec.gate, projection: () => turnProjection(deps.remaining?.(s.id).tokens ?? null, deps.turnEstimateTokens) }),
        ...(deps.interruptWaitMs === undefined ? {} : { interruptWaitMs: deps.interruptWaitMs }),
        ...(deps.stdinGraceMs === undefined ? {} : { stdinGraceMs: deps.stdinGraceMs }),
        ...(deps.closeGraceMs === undefined ? {} : { closeGraceMs: deps.closeGraceMs }),
        ...(deps.exitWaitMs === undefined ? {} : { exitWaitMs: deps.exitWaitMs }),
      });
      const refuse = (e: FinError) => Effect.andThen(Effect.promise(() => i.close()), Effect.fail(e));
      const ms = deps.handshakeTimeoutMs ?? HANDSHAKE_TIMEOUT_MS;
      const late = Symbol("late");
      const hs = yield* Effect.result(
        attempt(() => Promise.race([handshake(rpc, plan, { codexHome, ...(resume === undefined ? {} : { resume }) }), new Promise<typeof late>((r) => setTimeout(() => r(late), ms).unref())])),
      );
      if (hs._tag === "Failure") return yield* refuse(hs.failure);
      if (hs.success === late) return yield* refuse(finError("PROVIDER_PROTOCOL", "Codex did not answer its start-up requests in time", { harness: "codex", reason: "handshakeTimeout", timeoutMs: ms }));
      const { facts, threadId, models } = hs.success;
      // The check: nothing of the instance reached the runtime before it passed.
      const failed = i.verify(facts, threadId);
      if (failed !== null) return yield* refuse(failed);
      named = threadId;
      if (models.length > 0) deps.models.recordInstanceModels(d.version, d.accountHash ?? UNKNOWN_ACCOUNT, models);
      if (found.initPending === true) {
        const key = { version: d.version, flagsHash: codexProbeFlagsHash(os), os };
        void Effect.runPromise(Effect.result(completeProbe(deps.sandbox.serverData, key, facts, plan))).then((r) => {
          if (r._tag === "Failure") log("codex probe not completed", { sessionId: s.id, code: r.failure.code });
        });
      }
      // TODO(7E Task 14): the instance's own `account/read` and `account/updated` (Decision 20).
      return { instance: i, threadId };
    });
  }

  /**
   * Decision 17: the process is in `provider.pid` while it runs. A record that cannot be written
   * refuses the process: its group is killed (and waited for) before the failure; a process gone
   * already needs no record. The end is `clean` when Codex exited by itself with code 0 (stdin's
   * end, Task 0).
   */
  function tracked(dir: string, instance: string, child: SandboxedChild): Effect.Effect<SandboxedChild, FinError> {
    const unrecorded = Effect.promise(async () => {
      try {
        recordProcess(dir, instance, child.pid, { ...(deps.pidIo === undefined ? {} : { io: deps.pidIo }), ...(deps.processStart === undefined ? {} : { start: deps.processStart }) });
        return null;
      } catch (e) {
        if (await Promise.race([child.exited.then(() => true), new Promise<boolean>((r) => setTimeout(() => r(false), 200).unref())])) return null;
        child.kill("SIGKILL");
        await Promise.race([child.exited, new Promise((r) => setTimeout(r, deps.exitWaitMs ?? CLOSE_EXIT_WAIT_MS).unref())]);
        return String(e).slice(0, 200);
      }
    });
    return Effect.flatMap(unrecorded, (error) => {
      if (error !== null) return Effect.fail(finError("INTERNAL", "the Codex process could not be recorded for the orphan sweep", { harness: "codex", reason: "processNotRecorded", error }));
      const exited = child.exited.then((e) => {
        try {
          forgetProcess(dir, child.pid, (e.signal ?? null) === null && e.code === 0 ? "clean" : "killed");
        } catch (err) {
          log("codex process end not recorded", { pid: child.pid, error: String(err).slice(0, 200) });
        }
        return e;
      });
      return Effect.succeed({ pid: child.pid, stdin: child.stdin, stdout: child.stdout, stderr: child.stderr, exited, kill: (signal?: NodeJS.Signals) => child.kill(signal) });
    });
  }
}
