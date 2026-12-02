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
// Each process reads `agents.codex.guardian` at its start (AM-1): the mode decides the probe
// (per mode and `FIN_SERVER` kind, review S4), the launch (AM-8's thread parameters) and the
// backstop (AM-4); the instance's first events carry `notice {permissionMode}`, AM-8's
// `notice {codexSandbox}` where the probe found Codex's sandbox unusable, and in auto mode with
// `tool:*` rules `notice {rulesAdvisory}` (such rules apply only to what Codex escalates). The
// user's own exec-policy `allow` rules (`exec-rules.ts`, #290), read before each process starts,
// refuse a manual-mode process and give an auto-mode instance `notice {execPolicyAdvisory}` once. The
// app server runs on the user's own Codex home (Task 9R: `SpawnOptions.cliHome`), which its
// `initialize` must name (`codexHomeSpellings`).
//
// Each process also reads `agents.frames` for the session's project (#365): withheld, `view_image`
// is disabled and the developer instructions say why (`launch.ts`), and the instance's first events
// carry `notice {framesWithheld: {harness, reason}}`.
//
// The adapter is always registered; planning (live: detected and `agents.codex.enabled`) decides
// whether a session may start on it, and each open checks the setting again. Nothing runs Codex
// at boot.
import { join } from "node:path";
import { checkProbed, type CliSearch } from "../cli/locate.ts";
import { binaryDeniedRefusal, codexInstallRead } from "./install.ts";
import { CODEX_SPEC } from "./locate.ts";
import { codexLaunchGuard, type CodexLaunchGuard, hostDeniedRefusal, recheckCodeModeHost } from "./host.ts";
import type { FinError, Node, ProviderEvent, Session } from "@finisher/contracts";
import { Effect } from "effect";
import type { KeyFs } from "../../auth/keys.ts";
import { finError, toFinError } from "../../errors.ts";
import type { Detection, ProviderAdapter, ProviderRef, ProviderSession, SessionSpec } from "../adapter.ts";
import { turnProjection } from "../claude/usage.ts";
import { resolveCliHome } from "../cli-home.ts";
import { cliHomeParent } from "../cli-home-choice.ts";
import { accountProblem } from "../cli/account.ts";
import type { ShellAttribution } from "../cli/attribution.ts";
import { CliSession, type EventSink, IDLE_CLOSE_MS } from "../cli/instances.ts";
import { interruptedNote, resumeState, toldIds } from "../cli/resume.ts";
import type { Ids } from "../clock.ts";
import { systemIds } from "../clock.ts";
import { aliveProcesses, type CliBaseline, forgetProcess, lastBaseline, noteResult, recordProcess } from "../provider-pid.ts";
import type { SandboxedChild, SessionSandbox, SessionSandboxDeps } from "../sandbox.ts";
import type { FramesPolicy } from "../builtin/tool-images.ts";
import { codexGuardian, codexSettings, framesPolicy } from "../settings.ts";
import { CODEX_CAPABILITIES, type CodexDetection, detectCodex } from "./detect.ts";
import { detectAllowRules, execPolicyAdvisory, execPolicyRefusal } from "./exec-rules.ts";
import { handshake } from "./handshake.ts";
import { type CodexLaunch, type CodexMode, type CodexTools, codexLaunch, threadResumeParams } from "./launch.ts";
import { SIGNIN_FIX } from "./map.ts";
import { type CodexModelCache, codexUsageCost } from "./models.ts";
import { codexInstanceNotices, codexUntestedNotices } from "./notices.ts";
import { type CodexItems, codexPermissions, type CodexRequestPort } from "./permissions.ts";
import { type CodexProbeResult, checkInstance, codexProbeFlagsHash, completeProbe, type InstanceFacts, probeCodex } from "./probe.ts";
import { type AgentPlaces, codexHomeSpellings, instancePaths, isPlaces, type Placer } from "./probe-check.ts";
import { placerFor } from "./agent-places.ts";
import { codexRpc } from "./rpc.ts";
import { CLOSE_EXIT_WAIT_MS, CodexInstance } from "./session.ts";
import { type ProviderTurns, revertThread } from "./rollback.ts";
import { chargedOf, codexOffset, CodexUsage, serviceTierRefusal, ZERO_CODEX } from "./usage.ts";
import type { Catalogue } from "../catalogue/catalogue.ts";

/** How long the handshake (initialize … `thread/start`) may take (Task 0: well under a second). */
export const HANDSHAKE_TIMEOUT_MS = 30_000;
/** The models of an instance whose account has no hash. */
export const UNKNOWN_ACCOUNT = "unknown";

/**
 * What makes an instance's request port: `emit` is the instance's, `items` what it saw start,
 * `rerun` names a call an earlier process announced, `tools` the role's.
 */
export type CodexRequests = (emit: (e: ProviderEvent) => void, ctx: { readonly rerun: (itemId: string) => boolean; readonly items: CodexItems; readonly tools: CodexTools }) => CodexRequestPort;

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
  /** The money a plan account is shown (OpenRouter's `openai/<model>` price, Decision 11); absent: none. */
  readonly catalogue?: Pick<Catalogue, "projectedMicros">;
  /** `agents.codex.chargePlanMoney`: a plan account's money is charged too (spec §13.1). */
  readonly chargePlanMoney?: () => boolean;
  /** The durable run → Codex turn map (`AgentStore.providerTurns`, Decision 18); absent, no rollback. */
  readonly providerTurns?: ProviderTurns;
  readonly os?: NodeJS.Platform;
  readonly ids?: Ids;
  /** Detection (default `detectCodex` over `sandbox`; tests). */
  readonly detect?: () => Effect.Effect<CodexDetection, FinError>;
  /** The capability probe of `binary` for `mode` (default `probeCodex`; tests). */
  /** Where the user's Codex is looked for (`codexSearch`; default this process's `PATH` alone). */
  readonly search?: CliSearch;
  readonly probe?: (binary: string, mode: CodexMode, version?: string, guard?: CodexLaunchGuard) => Effect.Effect<CodexProbeResult, FinError>;
  /** `agents.codex.enabled`, read at each open (default: `settings.json`); off refuses the open. */
  readonly enabled?: () => boolean;
  /** `agents.codex.guardian`, read at each process start (default: `settings.json`, on): auto mode, else manual (AM-1). */
  readonly guardian?: () => boolean;
  /** `agents.frames` for a project (#365), read at each process start (default: `settings.json`'s `framesPolicy`). */
  readonly frames?: (projectId: string) => FramesPolicy;
  /**
   * The number of `tool:*` `deny`/`ask` rules applying to a session (`claude/auto.ts`
   * `toolRuleCount`): an auto-mode instance's `rulesAdvisory` notice (`wiring.ts` counts the
   * session's layers). Absent: none is given.
   */
  readonly toolRules?: (sessionId: string) => Promise<number> | number;
  /** Codex's commands' attribution windows (AM-5): the open awaits the index; Task 12N announces. */
  readonly attribution?: Pick<ShellAttribution, "ready">;
  /** Where server requests go (default `codexPermissions`: approvals through the runtime). */
  readonly requests?: CodexRequests;
  /** Codex's known-safe commands, for the manual-mode backstop (default: the pin's, none; tests). */
  readonly knownSafe?: (argv: readonly string[]) => boolean;
  /** The instance's check (default `checkInstance` against its plan). */
  readonly check?: (facts: InstanceFacts, plan: CodexLaunch, places: AgentPlaces) => FinError | null;
  /** Places the agent's roots and the instance's listed paths off the event loop (tests); default `placerFor(plan)`. */
  readonly place?: (plan: CodexLaunch) => Placer;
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

const asDetection = (d: CodexDetection): Detection => ({ installed: true, version: d.version, supported: `>= ${d.pinned}`, signedIn: d.signedIn === true, capabilities: CODEX_CAPABILITIES });
const attempt = <A>(f: () => A | Promise<A>) => Effect.tryPromise({ try: async () => f(), catch: toFinError });
/** Without the turn map (`providerTurns`) there is nothing to revert by. */
const noRollback = () => Effect.fail(finError("PROVIDER_UNAVAILABLE", "this Codex session cannot roll its thread back", { harness: "codex", reason: "noRevert" }));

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
  const detect = deps.detect ?? (() => detectCodex({ sandbox: deps.sandbox, ...(deps.search === undefined ? {} : { search: deps.search }) }));
  const probe = deps.probe ?? ((binary: string, mode: CodexMode, version?: string, guard?: CodexLaunchGuard) => probeCodex({ sandbox: deps.sandbox, binary, os, mode, ...(version === undefined ? {} : { version }), ...(guard === undefined ? {} : { guard }) }));
  // One `untestedVersion` notice per version per server (#874; as Claude Code's, spec §4.5).
  const untested = codexUntestedNotices();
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
        // `notice {execPolicyAdvisory}` once per instance, whichever process gives it.
        const told = { execPolicy: false };
        // The `fin` index, so a command's window derives its hashes at its announcement (AM-5).
        if (deps.attribution !== undefined) yield* Effect.promise(() => deps.attribution!.ready());
        const start = ({ resume, sink, rerun }: { readonly resume: boolean; readonly sink: EventSink; readonly rerun: (id: string) => boolean }) =>
          Effect.map(startProcess(spec, box, instance, told, sink, rerun, threadId, !resumed && !resume), (r) => {
            threadId = r.threadId;
            return r.instance;
          });
        const session = yield* CliSession.open(
          { harness: "codex", rollbackIdle: noRollback, rollbackStarts: deps.providerTurns !== undefined, instance, ref, start, idleCloseMs, log, ...(state === undefined ? {} : { known: state.known }), ...(note === undefined ? {} : { note, told: toldIds(state?.interrupted ?? []) }) },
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
  function startProcess(spec: SessionSpec, box: SessionSandbox, instance: string, told: { execPolicy: boolean }, sink: EventSink, rerun: (id: string) => boolean, thread: string | null, newSession: boolean) {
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
      // The mode (AM-1), read per process start: the probe is the mode's and the session's
      // `FIN_SERVER` kind's (`codexLaunch` refuses another's, review S4).
      const mode: CodexMode = (deps.guardian ?? (() => codexGuardian(codexSettings(deps.sandbox.serverData))))() ? "auto" : "manual";
      // The file detection checked and probed, still the same one (reviews of 014e68664, e1c555581).
      const binary = yield* attempt(() => checkProbed(CODEX_SPEC, d.real, d.identity));
      // And its code-mode host, which Codex starts itself (#831): the file detection checked.
      yield* attempt(() => recheckCodeModeHost(d.host, os));
      // The probe runs the same last checks before its exec; it never starts a host, so is granted none (#831).
      const found = yield* probe(binary, mode, d.version, codexLaunchGuard(d, os, { starts: false }));
      const dir = sessionDir(s.id);
      // Decision 17: never a second process beside one still alive on this thread.
      if (aliveProcesses(dir, deps.processStart).length > 0) {
        return yield* Effect.fail(finError("PROVIDER_UNAVAILABLE", "an earlier Codex process of this session is still running", { harness: "codex", reason: "previousProcessAlive" }, "try again in a moment"));
      }
      // Task 13: a resumed thread's totals count from the last process's own baseline (`usage.ts`).
      const charged = chargedOf(s.usage);
      let pid: number | null = null;
      const planMoney = deps.chargePlanMoney?.() === true;
      const usage: CodexUsage = new CodexUsage({
        offset: thread === null ? ZERO_CODEX : codexOffset(lastBaseline(dir), charged),
        cost: (tokens) => (deps.catalogue === undefined ? (d.authMethod === "apiKey" ? {} : { costBasis: "subscription" }) : codexUsageCost(deps.catalogue, { authMethod: d.authMethod, chargePlanMoney: planMoney }, s.model, tokens)),
        onTotal: (cli) => {
          if (pid === null) return;
          try {
            noteResult(dir, pid, { cli, offset: usage.offset, charged });
          } catch (e) {
            // A stale baseline only over-charges a later resume.
            log("codex usage baseline not recorded", { pid, error: String(e).slice(0, 200) });
          }
        },
      });
      // `agents.frames` (#365), read per process start: withheld, `view_image` off and the note.
      const frames = (deps.frames ?? ((p: string) => framesPolicy(deps.sandbox.serverData, p)))(spec.projectId);
      const plan = yield* attempt(() => codexLaunch(s, spec, found, os, { mode, binary, version: d.version, ...(frames.send ? {} : { framesWithheld: true }) }));
      const resume = thread === null ? undefined : yield* attempt(() => threadResumeParams(plan, thread));
      // The user's own Codex home (9R), which `initialize` must name: as written or resolved.
      const home = yield* attempt(async () => resolveCliHome("codex", os, await cliHomeParent("codex", deps.sandbox.serverData, os, deps.sandbox.parent ?? process.env)));
      if (home === undefined) return yield* Effect.fail(finError("INTERNAL", "Codex has no home on this server", { harness: "codex" }));
      const codexHome = codexHomeSpellings(home);
      // #290: the user's exec-policy allows run commands unasked; manual mode refuses them.
      // Codex's cwd as given (`thread/start`) and as resolved: both folders' ancestors are scanned.
      const workspaces = [spec.cwd, box.workspaceGiven, box.workspace].filter((w): w is string => typeof w === "string" && w !== "");
      const allows = yield* Effect.promise(() => detectAllowRules(home.dir, workspaces));
      if (allows.total > 0 && mode === "manual") return yield* Effect.fail(execPolicyRefusal(allows));
      const advise = allows.total > 0 && !told.execPolicy;
      const toolRules = mode === "auto" && deps.toolRules !== undefined ? yield* Effect.promise(async () => deps.toolRules!(s.id)) : 0;
      // The bundled directory holds exactly the pin's kept files (`codex`, `rg`: Task 2's gate), and
      // Codex looks for `rg` beside itself: the directory is read, nothing else of the install.
      // The app server alone runs on the user's own home (`cliHome`, plan 7D Task 19).
      // Again just before the spawn, after the probe's and the policy's awaits (spec 7 §4.5).
      yield* attempt(() => checkProbed(CODEX_SPEC, binary, d.identity));
      yield* attempt(() => recheckCodeModeHost(d.host, os));
      // And as the spawn's last step before the exec, after its own awaits (review of ec8451e37).
      // The session's host is granted (Codex starts it from inside); a grant its profile denies is
      // refused as the binary's (#874) or the host's (#831), one matcher for both (`install.ts`).
      const guard = codexLaunchGuard(d, os, { starts: true });
      const spawned = yield* box.spawn(plan.argv, { cwd: box.workspace, stdio: "pipe", env: plan.env, extraRead: [...codexInstallRead(binary, os), ...guard.extraRead], ...(guard.helper === undefined ? {} : { helper: guard.helper }), ...(guard.packageManifest === undefined ? {} : { packageManifest: guard.packageManifest }), cliHome: true, codexHome: "chosen", beforeExec: guard.beforeExec }).pipe(Effect.mapError((e) => hostDeniedRefusal(binaryDeniedRefusal(e, binary, binary, os), d.host, os)));
      const child = yield* tracked(dir, instance, spawned, () => ({ cli: usage.totals(), offset: usage.offset, charged }));
      pid = child.pid;
      const notices: ProviderEvent[] = [
        ...codexInstanceNotices({ mode, codexSandbox: plan.codexSandbox }),
        ...(d.untested === true ? untested(d.version, d.pinned, d.added) : []),
        ...(frames.send ? [] : [{ type: "notice", name: "framesWithheld", details: { harness: "codex", reason: frames.reason } } satisfies ProviderEvent]),
        ...(toolRules > 0 ? [{ type: "notice", name: "rulesAdvisory", details: { harness: "codex", count: toolRules, message: "in auto mode, tool rules apply only to calls Codex escalates" } } satisfies ProviderEvent] : []),
        ...(advise ? [execPolicyAdvisory(allows)] : []),
        ...plan.tools.dropped.map((tool): ProviderEvent => ({ type: "notice", name: "toolDropped", details: { harness: "codex", tool } })),
      ];
      // Told once: a process refused after this point does not give it again.
      if (advise) told.execPolicy = true;
      const rpc = codexRpc({ stdin: child.stdin, stdout: child.stdout });
      const check = deps.check ?? checkInstance;
      let named = thread;
      const factory: CodexRequests = deps.requests ?? ((emit, ctx) => codexPermissions(emit, ctx));
      const i = CodexInstance.start({
        instance,
        sink,
        child,
        rpc,
        // An API key on an unpriced service tier is refused before any turn (Decision 11, Task 13).
        check: (facts, places) => check(facts, plan, places) ?? serviceTierRefusal(d.authMethod, facts, s.model),
        requests: (emit, items) => factory(emit, { rerun, items, tools: plan.tools }),
        mode,
        tools: plan.tools,
        ...(deps.knownSafe === undefined ? {} : { knownSafe: deps.knownSafe }),
        notices,
        usage,
        ref: () => (named === null ? null : { kind: "codex", id: named }),
        // Decision 18: `thread/revert` by the durable run → turn map (`rollback.ts`).
        ...(deps.providerTurns === undefined ? {} : { revert: (toRun: number, threadId: string) => revertThread({ rpc, sessionId: s.id, threadId, turns: deps.providerTurns!, toRun }) }),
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
      // Its paths placed off the event loop (#530), then the check: nothing of the instance reached the runtime before it passed.
      const places = yield* Effect.promise(() => (deps.place ?? placerFor)(plan)(instancePaths(facts)));
      if (!isPlaces(places)) return yield* refuse(places);
      const failed = i.verify(facts, threadId, places);
      if (failed !== null) return yield* refuse(failed);
      named = threadId;
      if (models.length > 0) deps.models.recordInstanceModels(d.version, d.accountHash ?? UNKNOWN_ACCOUNT, models);
      if (found.initPending === true) {
        const key = { version: d.version, flagsHash: codexProbeFlagsHash(os, mode), os, finServer: found.finServer, sandbox: found.sandbox };
        void Effect.runPromise(Effect.result(completeProbe(deps.sandbox.serverData, key, facts, plan, (deps.place ?? placerFor)(plan)))).then((r) => {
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
   * end, Task 0); either way it keeps the usage baseline (`usage.ts`: Codex's totals survive a kill).
   */
  function tracked(dir: string, instance: string, child: SandboxedChild, baseline: () => CliBaseline): Effect.Effect<SandboxedChild, FinError> {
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
          forgetProcess(dir, child.pid, (e.signal ?? null) === null && e.code === 0 ? "clean" : "killed", baseline());
        } catch (err) {
          log("codex process end not recorded", { pid: child.pid, error: String(err).slice(0, 200) });
        }
        return e;
      });
      return Effect.succeed({ pid: child.pid, stdin: child.stdin, stdout: child.stdout, stderr: child.stderr, exited, kill: (signal?: NodeJS.Signals) => child.kill(signal) });
    });
  }
}
