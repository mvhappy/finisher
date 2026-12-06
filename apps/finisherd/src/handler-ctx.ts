// The one context of the `FinRpcs` handlers (#230, XCUT-8 Task 6): every service the handlers use
// and the helper closures over them, built once per transport (`HandlersLive` is `Layer.fresh` per
// transport, with that transport's `Connections`). A handler module exports
// `rpcHandlers(ctx: HandlerCtx)` and picks what it needs; the generated index lists the modules
// (`generated/handlers-index.ts`) and `assembleHandlers` merges their tables, refusing a tag two
// modules answer, so `FinRpcs.toLayer` sees one table with every tag.
import { type FinError, FinRpcs, isAgentSession } from "@finisher/contracts";
import { Effect, Option } from "effect";
import type { RpcGroup } from "effect/rpc";
import { HandshakeTag } from "./auth/handshake.ts";
import { TicketsTag } from "./auth/tickets.ts";
import { CredentialsTag } from "./auth/credentials.ts";
import { PairingTag } from "./auth/pairing.ts";
import { DeviceAccessTag } from "./net/remote-wiring.ts";
import { RemoteListenerTag } from "./net/remote.ts";
import { defaultProjectRoots, readServerSettings } from "./net/server-settings.ts";
import { EnvironmentTag } from "./env/descriptor.ts";
import { chainOf, credentialOf, writeGuardOf } from "./chain/chain.ts";
import { AuditTag } from "./control/audit.ts";
import { ConnectionRegistryTag, ConnectionsTag } from "./connections.ts";
import { actorFor, type CallMeta, Diagnostics } from "./diagnostics.ts";
import { cliLineage } from "./agent/cli-lineage.ts";
import { finError, toFinError } from "./errors.ts";
import { agentAsk as agentAskPort } from "./agent/approvals/index.ts";
import { AgentCoreTag } from "./agent/core.ts";
import type { PlaceDeps } from "./agent/workspace/place.ts";
import { withOutcomes } from "./agent/outcomes.ts";
import { agentChainHooks, BranchReach, PathReach } from "./agent/reach.ts";
import { withReviewLink } from "./agent/review-link.ts";
import { agentPresenceOf, tracksOfProject, withAgentPresence } from "./agent/presence.ts";
import { hubOf } from "./presence-rpc.ts";
import { workspaceDeps } from "./agent/workspace/rpc.ts";
import { type GcRequest, gcListRefusal } from "./agent/workspace/gc.ts";
import { commandRules } from "./agent/command-rules.ts";
import { renderMinutes } from "./agent/rules.ts";
import { AgentRuntimeTag } from "./agent/wiring.ts";
import { agentBranchLimitsExcept } from "./chain/policy.ts";
import { protectedBranches } from "./chain/protected.ts";
import { Fonts } from "./fonts.ts";
import { JobEngineTag } from "./jobs/layer.ts";
import { IngestTag } from "./ingest/wiring.ts";
import { MediaCacheTag } from "./media/cache.ts";
import { CapTokensTag } from "./media/cap-tokens.ts";
import { mediaCapabilities } from "./media/caps.ts";
import { MediaProxyTag, type ProxyService } from "./media/proxy.ts";
import { refreshPolicy } from "./media/refresh-wiring.ts";
import { LibraryServiceTag } from "./library/layer.ts";
import { declaredStages, libraryStageGate, libraryRefusal, stagePluginOf } from "./analysis/stage-gate.ts";
import { enablerReach } from "./library/stage-enablers.ts";
import { egressNow, pluginRecordOrNone } from "./library/stage-hold.ts";
import { cataloguedAt } from "./library/reach.ts";
import type { AnalysesService } from "./analysis/api.ts";
import { locateOrt } from "./analysis/ort.ts";
import type { ReachAsk } from "./analysis/reach.ts";
import { analysisRunsOf } from "./analysis/run-wiring.ts";
import { analysisRpcsLive, modelsLive } from "./analysis/wiring.ts";
import { cataloguedIn, fingerprintReach, liveMatchIn } from "./analysis/reach.ts";
import { PluginFilesTag } from "./plugins/files/service.ts";
import { PluginCommandsTag } from "./plugins/host/command-rpc.ts";
import { SvgChecksTag } from "./media/svg-check.ts";
import { TemplateChecksTag } from "./media/template-check.ts";
import { PluginsTag } from "./plugins/registries.ts";
import { ProjectRegistry } from "./projects.ts";
import { type AdminDeps, ServerControlTag } from "./server-admin.ts";
import { reporterFor } from "./sandbox/status.ts";
import { ReviewsTag } from "./reviews/service.ts";
import { CustomiseTag } from "./customise/tag.ts";

/** Defects (thrown exceptions, bugs) become `INTERNAL` instead of an RPC defect frame. */
const defectsAsErrors = <A, R>(self: Effect.Effect<A, FinError, R>) =>
  Effect.catchDefect(self, (defect) => Effect.fail(toFinError(defect)));

/** A chained handler, as a plugin command's commit calls it. */
type ChainedHandler = (payload: unknown, options: object) => Effect.Effect<unknown, FinError>;

/**
 * The services and helpers of one transport's handlers. The journal's source and a call's actor
 * come from the call's principal (`sourceOf`, `actorFor`; 5A Decision 27), never from the
 * transport. Every non-stream call is timed into `rpc.stats` (`guard`); the stream handlers do not
 * use it. Every write takes the chain's guard to the store (`withMeta`).
 */
export const makeHandlerCtx = Effect.gen(function* () {
  const registry = yield* ProjectRegistry;
  const fonts = yield* Fonts;
  const diagnostics = yield* Diagnostics;
  const connections = yield* ConnectionsTag;
  const handshake = yield* HandshakeTag;
  const audit = yield* AuditTag;
  const plugins = yield* PluginsTag;
  const engine = yield* JobEngineTag;
  const tickets = yield* TicketsTag;
  const everyConnection = yield* ConnectionRegistryTag;
  const credentials = yield* CredentialsTag;
  const library = yield* LibraryServiceTag;
  const jobEngine = yield* JobEngineTag;
  const agents = yield* AgentCoreTag;
  // Task AM-Q6: a person's principal from a session's CLI's own processes (`agent/cli-lineage.ts`).
  everyConnection.useLineage(cliLineage(agents.store.root));
  const agentRuntime = yield* AgentRuntimeTag;
  const reviews = yield* ReviewsTag;
  const environment = yield* EnvironmentTag;
  const pairing = yield* PairingTag;
  const deviceAccess = yield* DeviceAccessTag;
  const remoteListener = yield* RemoteListenerTag;
  const mediaCache = yield* MediaCacheTag;
  const capTokens = yield* CapTokensTag;
  // Plugin commands (sp8b Task 9): served only where the plugin host runs.
  const pluginCommands = Option.getOrUndefined(yield* Effect.serviceOption(PluginCommandsTag));
  // File commands (8L Task 7), served where the plugin host runs too.
  const pluginFiles = Option.getOrUndefined(yield* Effect.serviceOption(PluginFilesTag));
  // `media.svgCheck`'s verdicts (6D Decision 13): served where the job engine runs media checks.
  const svgChecks = Option.getOrUndefined(yield* Effect.serviceOption(SvgChecksTag));
  const templateChecks = Option.getOrUndefined(yield* Effect.serviceOption(TemplateChecksTag)); // 6D Decision 17
  const customise = Option.getOrUndefined(yield* Effect.serviceOption(CustomiseTag)); // 8I Task 8: served where `server.ts` wires it
  const ingest = Option.getOrUndefined(yield* Effect.serviceOption(IngestTag)); // remote ingest's sessions, where the server has data
  const placing: PlaceDeps = { placements: agents.store.placements, ensure: registry.ensure, dirOf: (id) => registry.dirOf(id), indexedDirOf: (id) => registry.indexedDirOf(id), isSession: (p, s) => agents.store.get(s)?.projectId === p, now: agents.clock.now, lock: agents.store.placements.lock, log: (m) => void process.stderr.write(`finisherd: ${m}\n`) }; // 7G Task 10
  const admin: AdminDeps = {
    control: yield* ServerControlTag,
    audit,
    connections: everyConnection,
    journalEnabled: () => diagnostics.enabled(),
    jobCaps: () => jobEngine.workers().caps,
    sandboxReporter: reporterFor(diagnostics.journal),
    ...(pluginCommands?.enabledCode === undefined ? {} : { enabledCodePlugins: pluginCommands.enabledCode }),
    hooks: () => agentRuntime.hookWiring.engine.stats(),
  };
  /** The principal the chain bound to this call (`anonymous` outside it: fail closed). */
  const principalOf = (options: object) => chainOf(options)?.principal ?? connections.principalOf((options as { client: { id: number } }).client.id);
  const guard = <A, R>(tag: string, self: Effect.Effect<A, FinError, R>) => diagnostics.timed(tag, defectsAsErrors(self));
  /**
   * `f` with a write's `metaJson`: its actor and the chain's write guard. A write that did not
   * pass the chain, or a branch-limited principal's write without an allow-list, is a defect
   * (`INTERNAL`), never an open guard (review of Task 5, H1 and L3).
   */
  const withMeta = <A>(options: { readonly headers: unknown }, f: (meta: CallMeta) => Effect.Effect<A, FinError>) =>
    Effect.flatMap(writeGuardOf(options), (guard) => f({ ...actorFor(principalOf(options), options.headers), guard }));
  /**
   * `f` with a `metaJson` whose guard names only the caller's credential, for the changes made
   * outside `Store::write` (review of 5A Tasks 8–9, L1): refused once the credential is ended.
   * A call that did not pass the chain is a defect, as a write's is.
   */
  const withCredential = <A>(options: { readonly headers: unknown }, f: (meta: CallMeta) => Effect.Effect<A, FinError>) =>
    Effect.suspend(() => {
      const c = chainOf(options);
      if (c === undefined) return Effect.die(new Error("a credential-checked call reached its handler without the chain"));
      const credential = credentialOf(c.principal);
      return f({ ...actorFor(c.principal, options.headers), guard: { denyBranches: [], ...(credential === undefined ? {} : { credential }) } });
    });
  /** An `ok` audit row of `kind` for the call's principal (consent changes, purges). */
  const auditAs = (options: object, kind: "consent.change" | "diagnostics.purge" | "history.drop", details: Record<string, string | number>) => {
    const p = principalOf(options);
    audit.append({ kind, principal: { kind: p.kind, id: p.id }, outcome: "ok", details: { ...details, transport: connections.transport } });
  };
  /** The owner's revocations (`auth.credential.revoke`, `rotateMaster`): the one revoke path. */
  const ownerRevoke = {
    audit,
    tickets,
    connections: everyConnection,
    revoke: (ref: { kind: "agent" | "mcp"; id: string }) => credentials.markEnded(ref, "owner"),
    persist: () => credentials.persist(),
  };
  // `media.look` and `media.capabilities` (6A Task 13): jobs on the engine's `media` family.
  const mediaDeps = { registry, engine };
  // 6B-1 Task 14: the server's one capability cache and its proxy service, when it has them.
  const mediaProxy = Option.getOrUndefined(yield* Effect.serviceOption(MediaProxyTag));
  // 6E Task 25: the vetted-originals record (probes noted, commits matched), where media runs.
  const vetted = mediaProxy?.vetted;
  const capabilitiesOf = mediaProxy?.capabilities ?? mediaCapabilities(mediaDeps);
  const proxiesOf = <A>(f: (p: ProxyService) => Effect.Effect<A, FinError>): Effect.Effect<A, FinError> =>
    mediaProxy === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "proxies are not served here", { feature: "mediaProxy" })) : f(mediaProxy.proxies);
  const ownerOf = (options: object) => {
    const p = principalOf(options);
    return { kind: p.kind, id: p.id };
  };
  const projects = {
    isOpen: registry.isOpen,
    dirOf: registry.dirOf,
    indexedDirOf: registry.indexedDirOf,
    resolveBranch: registry.resolveBranch,
    branches: (projectId: string) => Effect.map(registry.branches(projectId, true), (r) => r.branches),
    // 5D Decision 47: reach to a library file is a catalogued row, never a path prefix.
    libraryFile: (path: string) => cataloguedAt(library, path),
    ...(mediaProxy?.rootDirs === undefined ? {} : { assetRoots: mediaProxy.rootDirs }), // arch D40: where a commit's locations lead
    // 5B Decision 32: a device's roots, read live (`settings.write` changes them).
    allowedRoots: () =>
      Effect.sync(() => [
        ...(admin.control.serverData === undefined ? defaultProjectRoots() : readServerSettings(admin.control.serverData).projectRoots),
        ...library.registry.list().map((l) => l.root),
        ...registry.openDirs(),
      ]),
  };
  // Agent sessions (7A Task 7): branch reach over their root's subtree, path reach over their
  // project folder and its libraries, the server's author, `session_txs` after every write.
  const reach = new BranchReach(agents.store, agents.lineage, projects);
  // 6E Task 27: the automatic refresh's server side (where agents write, live session subtrees,
  // protected branches); without server data nothing refreshes on its own.
  const refreshData = admin.control.serverData;
  if (refreshData !== undefined) mediaProxy?.bindRefresh?.(refreshPolicy({ serverData: refreshData, projectDirs: () => registry.knownDirs(), sessions: agents.store, lineage: agents.lineage, projects, protectedBranches: (id) => reviews.chain.protectedBranches(id) }));
  // Then the outcome tracker (Task 11), once the session's own rows are written.
  // Then the review link (7B Task 11): a session's `review.request` is recorded and `branchReady` emitted.
  const workspace = workspaceDeps({ registry, store: agents.store, now: agents.clock.now, audit, transport: connections.transport }); // 7G Task 11
  const tracked = withOutcomes(agentChainHooks({ reach, paths: new PathReach(agents.store, projects), sessions: agents.store, clock: agents.clock.now, attribution: agentRuntime.attribution, gcList: (tag, payload) => (tag === "workspace.gc" ? gcListRefusal(workspace, payload as GcRequest) : undefined) }), agents.outcomes, projects);
  // Then `PostCommand` and `PostMerge` (7F Task 7), queued off the call's path.
  // Then agent presence (#321, plan Task 8): a session's write sets where it works; one per server.
  const agentPresence = agentPresenceOf(hubOf(everyConnection), agentRuntime.runtime, () => ({
    sessions: { get: (id) => agents.store.get(id), defaultBranch: (id) => agents.store.state(id).defaultBranch },
    resolveBranch: (projectId, ref) => Effect.runPromise(registry.resolveBranch(projectId, ref)),
    tracksOf: (projectId, branch) => Effect.runPromise(Effect.map(registry.snapshot(projectId, branch), (s) => tracksOfProject(s.project))),
    log: (m) => void process.stderr.write(`finisherd: ${m}\n`),
  }));
  const hooks = agentRuntime.hookWiring.wrapAfter(withAgentPresence(withReviewLink(tracked, agents.reviewLink, reach), agentPresence));
  // Then command rules (7B Task 2), for agent principals only; a person's allow is a one-time grant (Task 5).
  // Then protected branches (5E Task 6), for every principal without `branch.protected`.
  // Then the `PreCommand` and `PreMerge` hooks (7F Task 7): a rule's deny or ask comes first.
  // An agent's `library.set` that would turn on a stage able to send data out is refused (8J Task 4 review).
  const stageDeps = { records: agentRuntime.pluginRecords, registered: (name: string) => library.stages.registered(name), library: (ref: string) => library.registry.resolve(ref) };
  const stageGate = libraryStageGate(stageDeps);
  // And again at the write, with the principal the chain carried (`library/admin.ts`).
  library.stageGate = (principal, patch, current, present) => libraryRefusal(stageDeps, principal, patch, current, present);
  // A stage runs only while its enabler reaches its library (8J Task 4 review, item iii).
  const stageReach = enablerReach({
    credential: (kind, id) => credentials.lookup({ kind: kind as never, id })?.principal,
    device: (id) => deviceAccess.devices.get(id) !== undefined,
  });
  library.stages.enablerReaches = stageReach;
  // And one whose plugin can send data out now runs only while a person who reaches the library turned it on (`library/stage-hold.ts`): at submission, and at dispatch.
  library.stages.egressOf = (spec) => {
    const of = spec.plugin !== undefined ? { plugin: spec.plugin, appInstalled: spec.appInstalled === true } : stagePluginOf({}, spec.name);
    return of !== undefined && egressNow(pluginRecordOrNone(agentRuntime.pluginRecords, of.plugin), of.appInstalled);
  };
  library.stages.declared = () => declaredStages({});
  if (pluginCommands !== undefined) pluginCommands.host.stageReach = stageReach;
  // The command rules, also met by an agent's plugin job's `ui.reveal` (`plugins/ui/host-calls.ts`).
  const commandPolicy = commandRules(agentRuntime.rules, agents.store, { grants: agentRuntime.grants, lifts: agentRuntime.lifts, minutes: renderMinutes(registry), naming: agentRuntime.naming, plugins: agentRuntime.pluginRecords });
  const policies = [reach.policy, agentBranchLimitsExcept((p) => reach.covers(p)), protectedBranches, stageGate, commandPolicy, ...agentRuntime.hookWiring.policies];
  // A running session's rule ask becomes a durable card (7B Task 4): `APPROVAL_PENDING`.
  const agentAsk = agentAskPort(agentRuntime.approvals, agents.store, agentRuntime.approvalKey);
  /** An agent session's default branch, for `auth.whoami` (Decision 14a); none for any other principal. */
  const defaultBranchOf = (p: { readonly kind: string; readonly id: string }) => {
    const s = isAgentSession(p) ? agents.store.get(p.id) : undefined;
    return s === undefined ? {} : { defaultBranch: agents.store.state(s.id).defaultBranch };
  };
  /** The chained handlers (`withChain`'s result), set once served: a plugin command commits through them as its invoker. */
  const chained: { current: Record<string, ChainedHandler> } = { current: {} };
  // The `models.*` handlers over the control store, when the server has one (8C Task 13).
  const modelWiring = yield* modelsLive({ serverData: admin.control.serverData, guard, log: (m) => void process.stderr.write(`${m}\n`) });
  const models = modelWiring.rpcs;
  // The `analysis.*` read handlers over the server's analysis cache (8C Task 17, read half); a
  // cross-project hit only on the server's evidence (`fingerprintReach`, Gitea #684).
  const reachEvidence = { vetted, catalogued: cataloguedIn(library), liveMatch: liveMatchIn(registry) };
  const reachOf = (ask: ReachAsk) => fingerprintReach(reachEvidence, ask);
  // The run half (17-run) where the plugin host runs (`run-wiring.ts`).
  const runsOf = (analyses: AnalysesService) =>
    pluginCommands === undefined
      ? undefined
      : analysisRunsOf({ analyses, host: pluginCommands.host, engine: jobEngine, pcm: mediaProxy?.pcm, library, media: mediaCache, models: modelWiring.manager, project: (projectId, branch) => Effect.map(registry.snapshot(projectId, branch), (s) => s.project), reach: reachOf, sessionOf: (p) => agents.store.get(p.id), ort: () => locateOrt(), journal: diagnostics.journal, log: (m) => void process.stderr.write(`${m}\n`) });
  const analysis = yield* analysisRpcsLive({ guard, reach: reachOf, runsOf, assets: (projectId, branch) => Effect.map(registry.snapshot(projectId, branch), (s) => ((s.project as { assets?: Record<string, { fingerprint?: unknown }> } | null)?.assets ?? {})) });
  return {
    registry, fonts, diagnostics, connections, handshake, audit, plugins, engine, tickets, everyConnection, credentials, library, jobEngine, agents,
    agentRuntime, reviews, environment, pairing, deviceAccess, remoteListener, mediaCache, capTokens, pluginCommands, pluginFiles, svgChecks, templateChecks, customise,
    placing, admin, principalOf, guard, withMeta, withCredential, auditAs, ownerRevoke, mediaDeps, mediaProxy, vetted, capabilitiesOf, proxiesOf,
    ownerOf, projects, reach, workspace, hooks, policies, commandPolicy, agentAsk, defaultBranchOf, chained, models, analysis, ingest,
  };
});

export type HandlerCtx = Effect.Success<typeof makeHandlerCtx>;

/** Every `FinRpcs` handler, by tag. */
export type FinHandlers = RpcGroup.HandlersFrom<RpcGroup.Rpcs<typeof FinRpcs>>;

/**
 * A part of the handler table, typed per tag as `FinRpcs.of` types the whole. A misspelt tag
 * still compiles here, as with `FinRpcs.of`; `handlers-assembly.test.ts` refuses a table whose
 * tags are not exactly `FinRpcs`'.
 */
export const handlersOf = <const H extends Partial<FinHandlers>>(handlers: H): H => handlers;

type UnionToIntersection<U> = (U extends unknown ? (u: U) => void : never) extends (i: infer I) => void ? I : never;
type HandlerModule = readonly [path: string, rpcHandlers: (ctx: HandlerCtx) => object];

/**
 * The handler modules' tables as one, each built over `ctx`. A tag two modules answer is refused
 * (naming the tag and both modules), never resolved by spread order.
 */
export function assembleHandlers<const M extends ReadonlyArray<HandlerModule>>(modules: M, ctx: HandlerCtx): UnionToIntersection<ReturnType<M[number][1]>> {
  const owner = new Map<string, string>();
  const all: Record<string, unknown> = {};
  for (const [path, rpcHandlers] of modules) {
    for (const [tag, handler] of Object.entries(rpcHandlers(ctx))) {
      const first = owner.get(tag);
      if (first !== undefined) throw new Error(`${tag} is answered by two handler modules: ${first} and ${path}`);
      owner.set(tag, path);
      all[tag] = handler;
    }
  }
  return all as never;
}
