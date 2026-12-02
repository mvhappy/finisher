#!/usr/bin/env node
// finisherd: serves `FinRpcs` over the local socket/pipe and a ticketed WebSocket.
// Usage: node apps/finisherd/src/main.ts [serve] [--server-data <dir>] [--plugin-dir <dir>]
//        node apps/finisherd/src/main.ts <command> …   (the owner's console, `console/main.ts`)
// Serving logs to stderr only; stdout stays empty. Console commands answer on stdout.
import "./threadpool.ts"; // First: sizes the libuv pool before anything uses it (NODE-3).
import { join } from "node:path";
import { Context, Deferred, Effect, Exit, Layer } from "effect";
import {
  type CliArgs,
  canonicalServerData,
  ensureServerData,
  parseArgs,
  cachedOrigins,
  removeServerInfo,
  startFailure,
  socketPath,
  writeServerInfo,
} from "./config.ts";
import { sandboxHardenProcess, sandboxProtectServerData, serverIdentity } from "@finisher/fin-node";
import { canonicalEndpoint } from "./auth/crypto.ts";
import { isEntry } from "./entry.ts";
import { Handshake, HandshakeTag } from "./auth/handshake.ts";
import { Credentials, CredentialsTag } from "./auth/credentials.ts";
import { sweepEvery } from "./auth/revoke.ts";
import { authDir, excludeFromBackups, KEY_FILES, KeysTag, rotateKeys, writeKeyFile } from "./auth/keys.ts";
import { ConnectionRegistry, ConnectionRegistryTag, Connections, type Transport } from "./connections.ts";
import { AuditTag, layerAudit } from "./control/audit.ts";
import { makeTickets, TicketsTag } from "./auth/tickets.ts";
import { ControlStoreTag, layerControlStore } from "./control/db.ts";
import { DeviceStore } from "./auth/devices.ts";
import { openSecretsAtStart } from "./secrets/vault.ts";
import { checkMoved } from "./env/moved.ts";
import { CAPABILITIES } from "./handlers.ts";
// Registers the `agent` control chain before the store opens (7A-2 Task 3b; 6b wires the runtime).
import { AgentStore } from "./agent/store.ts";
import { followCredentialsScoped } from "./agent/read-cursors.ts";
import { systemClock, systemIds } from "./agent/clock.ts";
import { type AgentCore, AgentCoreTag } from "./agent/core.ts";
import { journalVerdicts, OutcomeTracker } from "./agent/outcomes.ts";
import { ReviewLink } from "./agent/review-link.ts";
import { AgentJournal } from "./agent/journal.ts";
import { SessionCredentials } from "./agent/credentials.ts";
import { agentJobPolicy } from "./agent/job-policy.ts";
import { BranchLineage } from "./agent/reach.ts";
import { sweepCliTmp } from "./agent/cli-tmp.ts";
import { sweepHostSandboxes } from "./agent/session-dirs.ts";
import { layerFonts } from "./fonts.ts";
import { Diagnostics, makeDiagnostics } from "./diagnostics.ts";
import { withServerLock } from "./lock.ts";
// Registers the `jobs` migration chain: imported before the control store opens.
import "./jobs/store.ts";
import { customiseWiring } from "./customise/wiring.ts"; // registers the `customise` chain too
import { CustomiseTag } from "./customise/tag.ts";
import { PluginsTag } from "./plugins/registries.ts";
import { ReviewsTag } from "./reviews/service.ts";
import { JobEventSinkTag } from "./jobs/events.ts";
import { journalSink } from "./jobs/journal-sink.ts";
import { JobEngineTag, layerJobEngine } from "./jobs/layer.ts";
import { LibrariesTag } from "./library/api.ts";
import { CatalogsTag, layerCatalogs } from "./library/catalog/client.ts";
import { LibraryServiceTag, libraryWiring } from "./library/layer.ts";
import { makeMediaCache, MediaCacheTag, releaseAll } from "./media/cache.ts";
import { AnalysesTag, makeAnalyses } from "./analysis/api.ts";
import { locateOrt } from "./analysis/ort.ts";
import { type AnalysisStages, makeAnalysisStages } from "./analysis/stage.ts";
import { lazyModels, ModelsTag } from "./analysis/wiring.ts";
import { MediaProxyTag } from "./media/proxy.ts";
import { mediaWiring } from "./media/wiring.ts";
import { serverKinds } from "./server-kinds.ts";
import { CapTokensTag } from "./media/cap-tokens.ts";
import { IngestTag, wireIngest } from "./ingest/wiring.ts";
import { framesHeld } from "./media/held-frames.ts";
import { rootsSignal } from "./plugins/host/roots.ts";
import { pluginWiring } from "./plugins/host/wiring.ts";
import { SvgChecksTag } from "./media/svg-check.ts";
import { TemplateChecksTag } from "./media/template-check.ts";
import { approveDevPlugin, devRefused } from "./console/dev-plugin.ts";
import { layerProjectRegistry, ProjectRegistry } from "./projects.ts";
import { LookedProjects, retireClosedLooks } from "./jobs/kinds/media.look.ts";
import { MAX_FRAME } from "./protocol.ts";
import { claimSocketPath, makeLocalServer, serveRpc } from "./transport.ts";
import { makeTicketedWebSocketServer, makeUpgradeCheck, WebSocketSlots } from "./upgrade.ts";
import { makeFront, refusalAudits, type Route } from "./http/front.ts";
import { loopbackPolicy } from "./http/policy.ts";
import { RemoteListener, RemoteListenerTag } from "./net/remote.ts";
import { readServerSettings } from "./net/server-settings.ts";
import { EnvironmentTag } from "./env/descriptor.ts";
import { PairingTag } from "./auth/pairing.ts";
import { DeviceAccessTag, serverControlOf, startRemote, wireRemoteAccess } from "./net/remote-wiring.ts";
import { Nonces } from "./auth/nonces.ts";
import { ServerControlTag } from "./server-admin.ts";
import { isServeCommand, runConsole } from "./console/main.ts";
import { aclBroker, sweepAtStart } from "./sandbox/broker.ts";
import { currentSandboxStatus, networkWarning, reporterFor, sandboxWarnings } from "./sandbox/status.ts";
import { AgentRuntimeTag, buildAgentRuntime, startAgentReviews } from "./agent/wiring.ts";
import { serverRoots } from "./agent/portable-roots.ts";
import type { AgentListener } from "./agent/listener.ts";
import { serveAgentListener } from "./agent/listener-serve.ts";
import { start } from "./run-serve.ts";
import type { ServeOptions } from "./serve-options.ts";
import { realPathNative } from "./real-path.ts";
export type { ServeOptions };
export { StderrLogger } from "./run-serve.ts";

/**
 * Runs the server until interrupted or `server.stop`; finalizers stop the transports, close
 * engines and remove `finisherd.json`.
 */
export const serve = ({
  serverData: givenServerData,
  onReady,
  onAgentCore,
  agents: agentOptions,
  onAgentRuntime,
  onAgentListener,
  agentListener: agentListenerRules,
  registry,
  fonts,
  diagnostics: diagnosticsOptions,
  credentials: credentialOptions,
  jobs: jobOptions,
  remote: remoteOptions,
  onRemote,
  dev,
  plugins: pluginOptions, previewHarness, onReviews,
}: ServeOptions) =>
  Effect.scoped(
    Effect.gen(function* () {
      // Windows: this process, its token and its threads closed to the user SID before any secret
      // is read, so the restricted agent CLI tree cannot read the keys from its memory (#189 option
      // B; a no-op elsewhere). A failure fails the start.
      yield* Effect.try({ try: () => sandboxHardenProcess(), catch: startFailure });
      yield* Effect.try({ try: () => ensureServerData(givenServerData), catch: startFailure });
      // Every path below is built from server data as the disk spells it (#870: a worker's
      // fin-shm compares final paths exactly); the pipe name keeps the given spelling.
      const serverData = yield* Effect.try({ try: () => canonicalServerData(givenServerData), catch: startFailure });
      // Held until shutdown, before touching the socket: claim + listen is then race-free.
      yield* withServerLock(serverData);
      // The ACL broker (plan 7C Task 10; Windows, a no-op elsewhere) completes what a crash left
      // in its log and revokes every session, job and call grant before anything listens or
      // grants: none of their processes outlives the server that started them. A revoke that
      // fails stays pending in the log for the next sweep and does not stop the start (review 5):
      // a broker that cannot open at all makes every later grant fail, so agents fail closed.
      const acl = aclBroker(serverData);
      yield* sweepAtStart(acl);
      // Host sandboxes (plan 7D Task 3b) a crash left: none is alive before anything listens.
      yield* Effect.promise(() => sweepHostSandboxes(serverData));
      // Claude Code's CLI temporary directories outside server data (#189): this server's only.
      yield* Effect.promise(() => sweepCliTmp(serverData));
      // The control store (5A Task 1) before any listener: the environment id, the audit log.
      // The id, and why it was just renewed (a copy, or moved): 5B's moved check reads it below.
      const identity = yield* Effect.try({ try: () => serverIdentity(serverData), catch: startFailure });
      const id = identity.id;
      const control = yield* Layer.build(Layer.provideMerge(layerAudit, layerControlStore(serverData, id)));
      // `env.reset` (5B) renews the environment's id while the server runs: read it live.
      const controlStore = Context.get(control, ControlStoreTag);
      // Paired devices (5B Task 1) and the vault with the identity key (Task 2): after the control
      // store, before any listener. A lost identity key revokes every device (a rotation).
      const devices = new DeviceStore(Context.get(control, ControlStoreTag), Context.get(control, AuditTag), credentialOptions?.clock);
      yield* Effect.addFinalizer(() => Effect.sync(() => devices.dispose()));
      // A Keychain dialog at start is waited on, not given up after 2 s (#76); a signal stops the wait.
      const secrets = yield* Effect.tryPromise({
        try: (signal) => openSecretsAtStart({ serverData, store: Context.get(control, ControlStoreTag), audit: Context.get(control, AuditTag), devices }, signal),
        catch: startFailure,
      });
      // New `local.key` and `console.key` (5A Task 2) before the socket is claimed: a key read
      // while this server listens is always this server's. `auth/` and `run/` are private.
      const keys = yield* Effect.try({ try: () => rotateKeys(serverData), catch: startFailure });
      // Windows: the secret set (`auth/`, `secrets/`, the journal, the trace store, `control.db`,
      // `settings.json`) denied to the agent CLI tree's marker SID (#189 option (d)), before any
      // session starts; a no-op elsewhere. A failure fails the start.
      yield* Effect.try({ try: () => sandboxProtectServerData(serverData), catch: startFailure });
      // `auth/` stays out of Time Machine (review of Tasks 8–9, M3): a backup of
      // `credential.master` would outlive every rotation. Best effort: a warning if it fails.
      excludeFromBackups(authDir(serverData));
      const socket = socketPath(givenServerData);
      yield* claimSocketPath(socket);
      const tickets = yield* makeTickets();
      // The journal opens under the settings already read, before any transport listens.
      const diagnostics = yield* makeDiagnostics(serverData, diagnosticsOptions);
      const runLog = Effect.runForkWith(yield* Effect.context<never>()); // the server's (stderr) logger
      const logSink = (level: "debug" | "warning", message: string) => void runLog(level === "debug" ? Effect.logDebug(message) : Effect.logWarning(message));
      // 5D's catalog threads before the job engine (library jobs' hooks call the indexer until the
      // engine stops them), the library service after it, so it closes first.
      const jobsRoot = join(serverData, "jobs");
      const catalogs = Context.get(
        yield* Layer.build(layerCatalogs({ serverData, jobsRoot, onFatal: (e) => logSink("warning", `library catalogs: a thread died (${e.code})`) })),
        CatalogsTag,
      );
      const libraries = libraryWiring({
        serverData, jobsRoot, catalogs, control: Context.get(control, ControlStoreTag), audit: Context.get(control, AuditTag), journal: diagnostics.journal, log: logSink,
      });
      // The media cache (6B-1 Task 13) before the registry: an open project pins its entries (a failed open is logged, CACHE_IO).
      const mediaCache = yield* makeMediaCache(serverData, { log: (m) => logSink("warning", m) });
      // The analysis cache (8C Tasks 14 and 17): adopts what a crash or a copy left, then serves `analysis.*`.
      const analyses = yield* makeAnalyses(serverData, { log: (m) => logSink("warning", m) });
      // Agent and MCP credentials (5A Task 9; before the job engine, whose matte hooks check them, 6D Task 17 B3): proved through the handshake while live;
      // every request re-checks; expired ones are ended by the sweep, revoked ones at once.
      const credentials = new Credentials(Context.get(control, ControlStoreTag), keys.credentialMaster, Context.get(control, AuditTag), credentialOptions?.clock, (key) => writeKeyFile(join(authDir(serverData), KEY_FILES.credentialMaster), key));
      // The job engine (5C-1) after the control store and the journal, so it closes before them
      // (its `close` stops every worker); `<server-data>/jobs/` is made private. Its events go
      // to the journal (D34).
      // The project registry first: the `media.look` kind reads from it (its engine writes a
      // job's inputs), and it closes after the job engine. An open project holds the libraries
      // its assets live in (5D): the library service starts after the engine, so the hook is
      // bound once it has; a project opened before that holds none.
      let libraryHold: ((ids: ReadonlyArray<string>) => { release(): void }) | undefined;
      // The libraries' roots: sandboxed agent sessions read them (plan 7C Decision 6), and so does a
      // confined warm media worker (Decision 19). Bound once the service runs.
      let libraryRoots: () => ReadonlyArray<string> = () => [];
      let onOpened: ((projectId: string) => void) | undefined; // re-derived reviews (5E Decision 22), bound with the reviews
      let ingestOpened: ((projectId: string) => void) | undefined; // remote ingest's waiting finishes (Task 7), bound with its wiring
      const looked = new LookedProjects(); // the projects that ran a look: their close retires the warm media workers
      let retireWarm: ((projectId: string) => void) | undefined; // bound with the engine (retireClosedLooks)
      const pluginRootsChanged = rootsSignal(); // the plugin host's server roots are read again after it (#697)
      const media = mediaWiring(mediaCache, tickets, (m) => logSink("warning", m), realPathNative(serverData), controlStore.db, previewHarness, Context.get(control, AuditTag), () => analyses.cache); // proxies, media URLs (6B-1 Tasks 14, 17), vetted originals (6E Task 25)
      media.onPendingFolders(pluginRootsChanged.bump); // a folder pending in the probe ledger is a root at once (#761)
      const registryContext = yield* Layer.build(
        layerProjectRegistry(serverData, { ...registry, libraryUse: (ids, projectId) => releaseAll([libraryHold?.(ids), mediaCache.holdProject(projectId), { release: () => retireWarm?.(projectId) }]), onOpened: (id) => (onOpened?.(id), media.onOpened(id), ingestOpened?.(id)), onRebuilt: media.onRebuilt, onCommitted: media.onCommitted, commitGate: media.commitGate, reservedTxId: media.reservedTxId, rootDirs: media.rootDirs, onRootsChanged: pluginRootsChanged.bump }),
      );
      const projects = Context.get(registryContext, ProjectRegistry);
      // The code plugins' processes (sp8b Tasks 4, 5): the `plugin` family is registered with
      // the engine's other families (a restart reconciles jobs against them), then bound to it;
      // plugin commands (Task 9) are the enabled plugins' `commands`, run as `plugin.command` jobs.
      const plugins = yield* pluginWiring({ serverData: realPathNative(serverData), control: controlStore, credentials, audit: Context.get(control, AuditTag), journal: diagnostics.journal, log: logSink, projects, analyses, rootDirs: media.rootDirs, rootsChanged: pluginRootsChanged, dev, egress: pluginOptions?.egress });
      // #365: a look's frames go to the server-only held folder while `agents.frames` withholds them.
      const mediaKinds = { serverData, projects, credentials, libraryRoots: () => libraryRoots(), looked, framesHeld: (id: string) => framesHeld(serverData, id) };
      const register = serverKinds({ plugins, media, mediaKinds, extra: jobOptions?.register, libraries });
      const jobsContext = yield* Layer.build(
        // Windows: each job process's grants go through the broker (plan 7C Decision 18).
        layerJobEngine(serverData, { diagnostics: () => diagnostics.enabled(), acl, ...jobOptions, register }).pipe(
          Layer.provide(Layer.mergeAll(Layer.succeedContext(control), Layer.succeed(JobEventSinkTag, journalSink(diagnostics.journal, logSink)))),
        ),
      );
      const engine = Context.get(jobsContext, JobEngineTag);
      retireWarm = (id) => retireClosedLooks(engine, looked, id, (m) => logSink("warning", m));
      plugins.bind(engine);
      const caps = engine.workers().caps;
      yield* Effect.logInfo(
        `finisherd job engine: killTree=${caps.killTree} watchdog=${caps.watchdog} cgroupMemory=${caps.cgroupMemory} leafLimits=${caps.leafLimits} sandbox=${caps.sandbox} sandboxed=${caps.sandboxed}`,
      );
      const library = yield* Effect.acquireRelease(
        Effect.tryPromise({ try: () => libraries.start(engine), catch: startFailure }),
        (s) => Effect.sync(() => s.close()),
      );
      libraryHold = (ids) => library.use(ids);
      libraryRoots = () => library.registry.list().map((l) => l.root);
      // The capability cache's pending re-probe of a provisional answer ends with the server.
      const mediaProxy = yield* Effect.acquireRelease(Effect.sync(() => media.start(engine, library, projects)), (m) => Effect.sync(() => m.capabilities.dispose()));

      const audit = Context.get(control, AuditTag);
      const ingest = yield* wireIngest({ serverData, control: controlStore, audit, tickets, devices, clock: credentialOptions?.clock, projectOpen: projects.isOpen, registry: projects, libraryRoots: () => libraryRoots() }); // remote ingest (plan 2026-11-28): sessions, chunk route, finish
      ingestOpened = ingest.opened;
      // Windows: the native pipe listener (Task 11); a client of another user is refused
      // before its first byte and audited.
      // Each project's container SID is allowed on the pipe once its agents get a container.
      let allowPipe: ((sid: string) => void) | undefined;
      const allowed = new Set<string>();
      const local = yield* makeLocalServer(socket, {
        onAllow: (allow) => {
          allowPipe = allow;
        },
        onRefused: refusalAudits(audit).pipe,
      });
      // The WebSocket (Decision 24): a ticket in `Sec-WebSocket-Protocol`, Host and Origin checked first.
      let wsPort = 0;
      // `server.*` settings (5B Task 10): a fixed loopback port, the remote listener, project roots.
      const serverSettings = readServerSettings(serverData);
      // The loopback listener (5A's lists exactly) and its HTTP front (5B Task 6): the routes are
      // filled in once the pieces they answer from exist (the environment, below).
      const loopbackOrigins = cachedOrigins(serverData);
      const loopback = loopbackPolicy(() => wsPort, loopbackOrigins);
      const check = makeUpgradeCheck({ policy: loopback, tickets });
      const httpRoutes: Record<string, Route> = {};
      // DPoP's server nonces (Task 7): every answer of the front carries the current one.
      const nonces = new Nonces();
      // One pool of WebSocket slots for every listener (Decision 12), the reserve included.
      const slots = new WebSocketSlots();
      const refusals = refusalAudits(audit);
      const { server: ws, port } = yield* Effect.mapError(
        makeTicketedWebSocketServer({
          check,
          // A message over the frame cap and its slack is dropped by ws (close 1009); one just over
          // the cap reaches `protocol.ts`, which answers `FRAME_TOO_LARGE` first.
          maxPayload: MAX_FRAME + 64 * 1024,
          slots,
          policy: loopback,
          ...(serverSettings.loopbackPort === undefined ? {} : { port: serverSettings.loopbackPort }),
          onRequest: makeFront(httpRoutes, loopback, nonces, { onRefused: refusals.front }),
          media: media.http(loopback),
          ingest: ingest.http(loopback),
          onRefused: refusals.upgrade("ws"),
        }),
        (e) => startFailure(e.reason.cause ?? e),
      );
      wsPort = port;
      // The endpoints both MACs bind (Decision 7): the socket's real path or the pipe's name.
      const localEndpoint = canonicalEndpoint(socket);
      const wsEndpoint = `ws://127.0.0.1:${wsPort}`;
      const everyConnection = new ConnectionRegistry();
      const connections = {
        local: everyConnection.add(new Connections(process.platform === "win32" ? "pipe" : "socket", () => localEndpoint)),
        // Each WebSocket carries its ticket's principal from its first frame (`upgrade.ts`).
        ws: everyConnection.add(new Connections("ws", () => wsEndpoint)),
        // The remote listener's WebSockets (5B Task 10), when it runs.
        wss: everyConnection.add(new Connections("wss", () => remote.info()?.endpoint ?? "")),
      };
      everyConnection.useLiveness((p) => credentials.isLive(p));
      // Plugin authority keys (sp8 spec §3.3, Decision 28): a credential minted or ended, or a
      // device revoked, moves its class's policy generation and retires its plugin processes.
      const unwatchAuthority = plugins.host.watch({ credentials, devices });
      yield* Effect.addFinalizer(() => Effect.sync(unwatchAuthority));
      // One last write of ended credentials before the control store closes (it closes after).
      yield* Effect.addFinalizer(() =>
        Effect.sync(() => {
          credentials.persist();
          credentials.dispose();
        }),
      );
      const handshake = new Handshake({
        keys,
        get envId() {
          return controlStore.envId;
        },
        audit,
        credentials: (ref) => credentials.forHello(ref),
        revoke: (ref) => credentials.markEnded(ref, "self"),
      });
      const revokeDeps = {
        audit,
        tickets,
        connections: everyConnection,
        revoke: (ref: { kind: "agent" | "mcp"; id: string }) => credentials.markEnded(ref, "expired"),
        persist: () => credentials.persist(),
      };
      yield* followCredentialsScoped(Context.get(control, ControlStoreTag), credentials); // arch D41 (#634): ended credentials' read cursors go, now and as each ends
      yield* sweepEvery(revokeDeps, () => credentials.expired(), credentialOptions?.sweepMs ?? 60_000);
      // 5B: routes, the environment, pairing, DPoP, device tokens and their HTTP routes.
      const { routes, environment, pairing, access } = yield* wireRemoteAccess({
        store: controlStore,
        audit,
        devices,
        secrets,
        tickets,
        connections: everyConnection,
        credentials,
        revokeDeps, ingest: { endDevice: ingest.revoke },
        nonces,
        capabilities: CAPABILITIES,
        journal: diagnostics.journal,
        loopbackPort: () => wsPort,
        httpRoutes,
        rewriteInfo: () => {
          if (!removed) publish(diagnostics.enabled());
        },
        remoteOrigins: () => remote.originsOf(remote.info()?.port ?? 0),
      });
      // The remote listener (Task 10): off unless `FIN_LISTEN`, the settings or a test asks.
      const remote = new RemoteListener({
        slots,
        tickets,
        audit,
        secrets,
        routes,
        environment,
        nonces,
        httpRoutes,
        maxPayload: MAX_FRAME + 64 * 1024,
        origins: loopbackOrigins,
        onRefused: refusals.front,
        onUpgradeRefused: refusals.upgrade("wss"),
        remoteOf: remoteOptions?.remoteOf,
        media: media.http,
        ingest: ingest.http,
      });
      onRemote?.(remote);
      if (checkMoved(environment, controlStore, identity.renewed)) {
        yield* Effect.logWarning("finisherd: this server data was copied or moved: paired devices wait until its owner adopts or resets it");
      }
      // The agent runtime's shared pieces (7A-2): the session store, each session's credential
      // (minted, refreshed and revoked through the one revoke path) and the branch lineage the
      // chains read for branch reach. Credential effects a crash left in the outbox are done now.
      const agentClock = credentialOptions?.clock === undefined ? systemClock : { now: credentialOptions.clock };
      const agentIds = systemIds(agentClock);
      const agentStore = new AgentStore(Context.get(control, ControlStoreTag), serverData, agentClock, agentIds);
      const sessionCredentials = new SessionCredentials({ store: agentStore, credentials, revoke: { ...revokeDeps, revoke: (ref) => credentials.markEnded(ref, "owner") } });
      sessionCredentials.drain();
      engine.admit(agentJobPolicy(agentStore)); // 7G Task 13: a plan session's jobs only read
      // A revocation lost before it was written (a busy store, then a crash) is done now.
      sessionCredentials.reconcile();
      // Owner decision F2 (plan 7C Decision 23): a profile not enforced on this host runs,
      // warned; `sandbox.unconfined` is recorded once per profile for this start.
      const sandbox = currentSandboxStatus();
      reporterFor(diagnostics.journal, (m) => logSink("warning", m)).report(sandbox);
      for (const w of sandboxWarnings(sandbox)) yield* Effect.logWarning(`finisherd: ${w.code} (${String(w.details.profile)}): ${w.message}`);
      const unfiltered = networkWarning(sandbox);
      if (unfiltered !== undefined) yield* Effect.logWarning(`finisherd: ${unfiltered.code}: ${unfiltered.message} ${unfiltered.fix}`);
      // The outcome tracker (Task 11) emits 5E's `review.verdict` into this journal once the kind exists.
      const lineage = new BranchLineage();
      // Plugin host calls (sp8b Task 7) read live invokers, session branch reach and snapshots.
      plugins.serve({ credentials, devices, sessions: agentStore, lineage, projects }, { engine, media: () => mediaCache.cache, library, vetted: mediaProxy.vetted });
      // 8C Task 18: the server's one model manager (every transport's `models.*` and runs share it)
      // and the library stage per analyzer, which `models.rm` asks (`MODEL_IN_USE`).
      let analysisStages: AnalysisStages | undefined;
      const models = yield* Effect.acquireRelease(
        Effect.sync(() => lazyModels({ serverData: realPathNative(serverData), db: controlStore.db, log: (m) => logSink("warning", m), stageOf: (sha) => analysisStages?.stageOf(sha) })),
        (m) => Effect.sync(() => m.close()),
      );
      analysisStages = yield* Effect.acquireRelease(
        Effect.sync(() =>
          makeAnalysisStages({ libraries: library, indexer: catalogs.indexer, reader: catalogs.reader, analyses, rightsOf: (i, g) => plugins.host.rightsOf(i, g), entriesFor: (fp) => mediaCache.cache?.entriesFor({ fingerprint: fp }) ?? Promise.resolve([]), ort: () => locateOrt(), models, plugins: plugins.tables, log: (m) => logSink("warning", m) }),
        ),
        (s) => Effect.sync(() => s.close()),
      );
      void analysisStages.start();
      const outcomes = new OutcomeTracker({ store: agentStore, lineage, clock: agentClock.now, verdicts: journalVerdicts(diagnostics.journal) });
      // Its journal records metadata to the diagnostics journal and content to the trace store (D34).
      const agentJournal = new AgentJournal({
        diagnostics: diagnostics.journal,
        traces: diagnostics.traces,
        store: agentStore,
        ids: agentIds,
        clock: agentClock,
        log: (message, fields) => logSink("warning", `${message} ${JSON.stringify(fields ?? {})}`),
      });
      const agentCore: AgentCore = {
        store: agentStore,
        credentials: sessionCredentials,
        lineage,
        outcomes,
        // Bound to the reviews once they are built, below.
        reviewLink: new ReviewLink({ store: agentStore }),
        clock: agentClock,
        ids: agentIds,
        journal: agentJournal,
      };
      onAgentCore?.(agentCore);
      // The agent runtime over the project registry (7A Task 12): recovery, the outbox
      // and the credential reconcile run here, before either transport serves a request.
      const projectRegistry = projects; // built above, before the job engine
      let agentListenerRef: AgentListener | undefined;
      const agentRuntime = yield* buildAgentRuntime({
        serverData,
        core: agentCore,
        registry: projectRegistry,
        db: Context.get(control, ControlStoreTag).db,
        control: Context.get(control, ControlStoreTag),
        audit,
        endpoint: socket,
        secretBox: secrets.box,
        // Built below, after the transports; a session sandbox asks for it only once a run starts.
        libraryRoots: () => libraryRoots(),
        // The linked folders and libraries a portable rule's `${folder:<id>}` and `${library:<id>}` name (#687 P5).
        roots: serverRoots(() => mediaProxy.folders?.list() ?? [], () => library.registry.list()),
        agentListener: () => (agentListenerRef === undefined ? Promise.reject(new Error("the agent listener is not built yet")) : agentListenerRef.ensure()),
        log: (message) => logSink("warning", `finisherd: agent runtime: ${message}`),
        ...(agentOptions === undefined ? {} : { options: agentOptions }),
        acl,
        allowPipe: (sid) => {
          if (allowed.has(sid)) return;
          if (allowPipe === undefined) {
            // The pipe listener gave no `allow` (not Windows' native one): the project's
            // container cannot reach `fin`.
            logSink("warning", `finisherd: the pipe listener cannot admit the container ${sid}; its agents cannot reach fin`);
            return;
          }
          allowPipe(sid);
          allowed.add(sid);
        },
      });
      onAgentRuntime?.(agentRuntime);
      const started = startAgentReviews({ control: controlStore, projects, audit, journal: diagnostics.journal, core: agentCore, runtime: agentRuntime.runtime, hooks: agentRuntime.hookWiring, jobs: engine, renderHooks: media.renderHooks, ...(agentOptions?.autoMerge === undefined ? {} : { autoMerge: agentOptions.autoMerge }) });
      onOpened = started.opened;
      onReviews?.(started);
      // One font layer for the handlers and the plugins, which feed it the packs' catalogs.
      const fontsLayer = layerFonts(serverData, fonts);
      // `server.stop` (5A Task 8): `serve` returns, and its scope's finalizers stop everything.
      const stopped = Deferred.makeUnsafe<void>();
      const listeners: Array<{ readonly transport: Transport; readonly endpoint: string }> = [
        { transport: connections.local.transport, endpoint: localEndpoint },
        { transport: connections.ws.transport, endpoint: wsEndpoint },
      ];
      const serverControl = serverControlOf({
        serverData,
        store: controlStore,
        environment,
        routes,
        listeners,
        remote,
        secrets,
        settings: serverSettings,
        stop: () => void Deferred.doneUnsafe(stopped, Exit.void),
      });
      // What every transport's handlers are served with, built once: the agent listener's
      // handlers, built later, share it with the two built now.
      const built = yield* Layer.build(
        Layer.mergeAll(
          Layer.succeedContext(registryContext),
          fontsLayer,
          plugins.served(engine, started.suggestions).pipe(Layer.provide(Layer.succeedContext(control)), Layer.provide(fontsLayer)),
          Layer.succeed(Diagnostics, diagnostics),
          Layer.succeedContext(control),
          Layer.succeedContext(jobsContext),
          Layer.succeed(SvgChecksTag, media.svgChecks), Layer.succeed(TemplateChecksTag, media.templateChecks),
          Layer.succeed(LibrariesTag, library),
          Layer.succeed(LibraryServiceTag, library),
          Layer.succeed(MediaCacheTag, mediaCache),
          Layer.succeed(AnalysesTag, analyses),
          Layer.succeed(ModelsTag, models),
          Layer.succeed(MediaProxyTag, mediaProxy),
          Layer.succeed(CapTokensTag, media.capTokens),
          Layer.succeed(IngestTag, ingest.api),
          Layer.succeed(KeysTag, keys),
          Layer.succeed(HandshakeTag, handshake),
          Layer.succeed(CredentialsTag, credentials),
          Layer.succeed(TicketsTag, tickets),
          Layer.succeed(ConnectionRegistryTag, everyConnection),
          Layer.succeed(ServerControlTag, serverControl),
          Layer.succeed(EnvironmentTag, environment),
          Layer.succeed(PairingTag, pairing),
          Layer.succeed(DeviceAccessTag, access),
          Layer.succeed(RemoteListenerTag, remote),
          Layer.succeed(AgentCoreTag, agentCore),
          Layer.succeed(AgentRuntimeTag, agentRuntime),
          Layer.succeed(ReviewsTag, started.reviews),
        ),
      );
      // 8I Tasks 7, 8: layer sources, the person's packs served, the project file's trust (`CustomiseTag`).
      const served = Context.add(built, CustomiseTag, customiseWiring({ serverData, control: controlStore, plugins: Context.get(built, PluginsTag), agent: agentRuntime, projects, log: (m) => logSink("warning", m) }));
      // The plugins are settled (bundled ones synced in `served`): the agents' pack content is read
      // and checked now, before any transport serves; two bundled definitions of one name stop the start.
      yield* Effect.try({ try: () => agentRuntime.checkPackContent(), catch: startFailure });
      yield* Layer.build(
        Layer.mergeAll(serveRpc(local, connections.local), serveRpc(ws, connections.ws), serveRpc(remote.socketServer(), connections.wss)).pipe(
          Layer.provide(Layer.succeedContext(served)),
        ),
      );
      // The agent listener (plan 7C Task 6): loopback TCP for sandboxed `fin`, started on first need.
      const agentListener = yield* serveAgentListener({ connections: everyConnection, rules: agentListenerRules, served, listeners, warn: (m) => logSink("warning", m) });
      agentListenerRef = agentListener;
      onAgentListener?.(agentListener);

      yield* startRemote(remote, serverSettings, environment, remoteOptions);

      const publish = (enabled: boolean) =>
        writeServerInfo(serverData, { pid: process.pid, wsPort, socket, envId: controlStore.envId, diagnostics: { enabled } });
      // Set when `finisherd.json` is removed: a late gate change must not bring it back.
      let removed = false;
      const info = yield* Effect.acquireRelease(
        Effect.try({ try: () => publish(diagnostics.enabled()), catch: startFailure }),
        () =>
          Effect.sync(() => {
            removed = true;
            removeServerInfo(serverData);
          }),
      );
      // `fin` reads `diagnostics.enabled` to decide whether to send anything (Decision 23).
      diagnostics.onEnabledChange((enabled) => {
        if (removed) return;
        try {
          publish(enabled);
        } catch (e) {
          process.stderr.write(`finisherd: warning: cannot update finisherd.json: ${String(e)}\n`);
        }
      });
      yield* Effect.logInfo(`finisherd ready: socket=${socket} wsPort=${info.wsPort} serverData=${serverData}`);
      onReady?.(info);
      yield* Effect.addFinalizer(() => Effect.logInfo("finisherd shutting down"));
      return yield* Deferred.await(stopped);
    }),
  );

function main(argv: ReadonlyArray<string>): void {
  // Decision 29: no argument, `serve` or only flags serve; any other first word is a console command.
  if (!isServeCommand(argv)) {
    void runConsole(argv).then((code) => {
      process.exitCode = code;
    });
    return;
  }
  let args: CliArgs;
  try {
    args = parseArgs(argv[0] === "serve" ? argv.slice(1) : argv);
  } catch (e) {
    process.stderr.write(`finisherd: ${(e as Error).message}\n`);
    process.exitCode = 2;
    return;
  }
  // Developer mode: the person approves the plugin's permissions here before anything starts.
  // The given server-data spelling is enough (#870): approval only checks that the plugin folder
  // lies outside server data (`loadDevPlugin` resolves both) and builds no worker path; serve()
  // takes the canonical spelling for those.
  void approveDevPlugin(args.pluginDir, args.serverData).then(
    (dev) => start(serve({ serverData: args.serverData, ...(args.previewHarness === undefined ? {} : { previewHarness: args.previewHarness }), ...(dev === undefined ? {} : { dev }) })),
    (e: unknown) => void (process.exitCode = devRefused(e)),
  );
}

if (isEntry(import.meta.url, process.argv[1])) main(process.argv.slice(2));
