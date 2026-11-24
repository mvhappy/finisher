// `FinRpcs` handlers. Every failure reaches the client as `FinError { code, message, details, fix }`.
import { randomBytes } from "node:crypto";
import { FinRpcs, isDevice, isDryRunCommit, SERVER_FEATURES } from "@finisher/contracts";
import { Effect, Stream } from "effect";
import { SERVER_VERSION } from "./config.ts";
import { revokeSelf } from "./auth/handshake.ts";
import { KEY_BYTES } from "./auth/crypto.ts";
import { revokeCredential, rotateMaster } from "./auth/revoke.ts";
import { deviceHandlers } from "./auth/device-rpc.ts";
import { settingsHandlers } from "./net/settings-rpc.ts";
import { envMoved } from "./env/descriptor.ts";
import { envHandlers } from "./env/rpc.ts";
import { chainOf, withChain } from "./chain/chain.ts";
import { byIdAnswer, createProject, openTarget, projectListHandlers } from "./project-list.ts";
import { patchStream } from "./patch-stream.ts";
import { withoutVia } from "./chain/client-via.ts";
import { issueChallenge, mayChallenge, noteMinted } from "./auth/challenges.ts";
import { ticketRefused } from "./chain/authorize.ts";
import { finError, toFinError } from "./errors.ts";
import { placingCommit } from "./agent/workspace/place.ts";
import { agentHandlers } from "./agent/rpc.ts";
import { workspaceHandlers } from "./agent/workspace/rpc.ts";
import { rulesHandlers } from "./agent/rules-rpc.ts";
import { SavedPrompts } from "./agent/saved-prompts.ts";
import { savedPromptHandlers } from "./agent/saved-prompts-rpc.ts";
import { stampedAuthor, whoamiAuthor } from "./chain/policy.ts";
import { branchSeenHandlers, seedFirstWrite } from "./branch-seen.ts";
import { hooksHandlers } from "./hooks/rpc.ts";
import { chainJobs, jobHandlers } from "./jobs/rpc.ts";
import { mediaUrl } from "./media/cap-tokens.ts";
import { previewHandlers } from "./media/preview-rpc.ts";
import { assetFileHandlers } from "./media/asset-file-rpc.ts";
import { listen as mediaListen } from "./media/listen.ts";
import { cacheProxyOf, render as mediaRender } from "./media/render.ts";
import { templates as mediaTemplates } from "./media/templates.ts";
import { look as mediaLook } from "./media/look.ts";
import { probeDeep } from "./media/probe-deep.ts";
import { reprobe } from "./media/reprobe.ts";
import { matteEncode } from "./media/matte.ts";
import { testHooks } from "@finisher/fin-node";
import { requireAbsoluteOpt } from "./paths.ts";
import { dropPayload, metaJson } from "./history.ts";
import { libraryHandlers } from "./library/rpc.ts";
import { askerOf, pluginHandlers } from "./plugins/rpc.ts";
import { commandHandlers } from "./plugins/host/command-rpc.ts";
import { txToCommit } from "./plugins/host/commit-channel.ts";
import type { CommittedTx, PluginCommandRunRequest } from "@finisher/core-types";
import { assetProbe } from "./handlers-asset.ts";
import { auditList, auditPurge, serverStatus, serverStop } from "./server-admin.ts";
import { observingArchive, observingMerge } from "./reviews/conflicts.ts";
import { principalKey } from "./reviews/workflow.ts";
import { reviewHandlers } from "./reviews/rpc.ts";
import { makeHandlerCtx } from "./handler-ctx.ts";

/** The RPC tags this server implements. */
export const RPC_TAGS: ReadonlyArray<string> = [...FinRpcs.requests.keys()].sort();
/** Advertised in `server.hello`: the RPC tags and the features (`tx.commit.dryRun`), sorted. */
export const CAPABILITIES: ReadonlyArray<string> = [...RPC_TAGS, ...SERVER_FEATURES].sort();

/** The audit's word for a purge selector (never the project id or the date). */
const purgeReason = (selector: unknown): string =>
  selector === "all" ? "all" : selector !== null && typeof selector === "object" && "before" in selector ? "before" : "project";

/**
 * The handlers of one transport, over its context (`makeHandlerCtx`, `handler-ctx.ts`): built once
 * per transport (`Layer.fresh`), with that transport's `Connections`. Every RPC passes the
 * middleware chain first (`withChain`, 5A Task 5): authentication, resolvers, scopes, reach and
 * policy; every write takes the chain's guard to the store (`withMeta`).
 */
export const HandlersLive = FinRpcs.toLayer(
  Effect.gen(function* () {
    const ctx = yield* makeHandlerCtx;
    const { registry, fonts, diagnostics, connections, handshake, audit, plugins, engine, tickets, everyConnection, credentials, library, jobEngine, agents } = ctx;
    const { agentRuntime, reviews, environment, pairing, deviceAccess, remoteListener, mediaCache, capTokens, pluginCommands, svgChecks, templateChecks } = ctx;
    const { placing, admin, principalOf, guard, withMeta, withCredential, auditAs, ownerRevoke, mediaDeps, mediaProxy, vetted, capabilitiesOf, proxiesOf } = ctx;
    const { ownerOf, projects, reach, workspace, hooks, policies, agentAsk, defaultBranchOf, models } = ctx;
    const commands = commandHandlers({
      service: pluginCommands,
      projects: registry,
      chained: () => ctx.chained.current,
      sessionOf: (p) => agents.store.get(p.id),
      authorOf: (p) => hooks.authorOf?.(p),
      cursorOf: (a, p, b) => agents.store.cursors.get(a, p, b), // arch D41: an agent's command commits under the cursor read at invoke
      guard,
    });
    const served = withChain(FinRpcs.of({
      // Public: the handshake (5A Decisions 8 and 9).
      "server.hello": (req, { client }) =>
        guard(
          "server.hello",
          Effect.map(handshake.hello(connections.get(client.id), connections.endpoint(), req), ({ protocolVersion, ...proof }) => ({
            protocolVersion,
            serverVersion: SERVER_VERSION,
            capabilities: CAPABILITIES,
            ...proof,
          })),
        ),
      "auth.prove": (req, { client }) => guard("auth.prove", handshake.prove(connections, client.id, req)),
      // One-time WebSocket tickets (5A Decision 23), bound to the caller's principal.
      "auth.ticket": ({ ttlS }, options) =>
        guard(
          "auth.ticket",
          Effect.try({ try: () => {
            const principal = principalOf(options);
            // No person's ticket for an agent's own process (AM-Q6, `ticketRefused`).
            const refused = ticketRefused(principal, () => connections.agentOriginOf(options.client.id));
            if (refused !== undefined) {
              const details = { rpc: "auth.ticket", transport: connections.transport, rule: "humanOnly", reason: "agentProcess" };
              audit.append({ kind: "auth.denied", principal: { kind: principal.kind, id: principal.id }, outcome: "denied", code: refused.code, details });
              throw refused;
            }
            // `TICKET_LIMIT` past the principal's mint rate or the global cap.
            const minted = tickets.mint(principal, ttlS, `${connections.transport}:${options.client.id}`);
            audit.append({
              kind: "auth.ticket",
              principal: { kind: principal.kind, id: principal.id },
              outcome: "ok",
              details: { transport: connections.transport },
            });
            return minted;
          }, catch: toFinError }),
        ),
      "auth.whoami": (_, options) =>
        guard(
          "auth.whoami",
          Effect.sync(() => {
            const principal = principalOf(options);
            return { principal, ...defaultBranchOf(principal), ...whoamiAuthor(principal, hooks) };
          }),
        ),
      "auth.revokeSelf": (_, options) => {
        const self = principalOf(options);
        // A device revokes itself through the one device path (5B Decision 24); its own connection answers, then closes.
        if (isDevice(self)) {
          return guard(
            "auth.revokeSelf",
            Effect.sync(() => {
              deviceAccess.revoke(self.id, {
                reason: "self",
                by: { kind: self.kind, id: self.id },
                except: { transport: connections.transport, clientId: options.client.id },
              });
              connections.link(options.client.id)?.closeAfterReply();
              return {};
            }),
          );
        }
        return guard(
          "auth.revokeSelf",
          revokeSelf(
            {
              audit,
              tickets,
              connections: everyConnection,
              ...(handshake.deps.revoke === undefined ? {} : { revoke: handshake.deps.revoke }),
              persist: () => credentials.persist(),
            },
            principalOf(options),
            {
              transport: connections.transport,
              clientId: options.client.id,
              closeAfterReply: () => connections.link(options.client.id)?.closeAfterReply(),
            },
          ),
        );
      },
      // The console's confirmations (Decision 30): a code for this connection only, which the
      // console sends itself once the person has confirmed.
      "console.challenge": (_, options) =>
        guard(
          "console.challenge",
          Effect.suspend(() => {
            const c = connections.get(options.client.id);
            // Every human principal (5B Decision 22): the console and paired devices.
            if (!mayChallenge(principalOf(options)) || c === undefined) {
              return Effect.fail(finError("INVALID_REQUEST", "console.challenge is for the server's console and paired devices", { tag: "console.challenge" }));
            }
            return Effect.succeed(issueChallenge(c));
          }),
        ),
      // The server itself and the owner's audit log (5A Task 8, `server-admin.ts`).
      "server.status": () => guard("server.status", serverStatus(admin)),
      "server.stop": (_, options) => guard("server.stop", serverStop(admin, connections.link(options.client.id)?.afterReply)),
      "auth.audit.list": (req) => guard("auth.audit.list", auditList(admin, req)),
      "auth.audit.purge": (req, options) => guard("auth.audit.purge", auditPurge(admin, req, principalOf(options), connections.transport)),
      // The owner's agent and MCP credentials (5A Task 9, `auth/credentials.ts`): revoking goes
      // the one revoke path (the store, tickets, connections and streams, writes in flight).
      "auth.credential.mint": (req, options) =>
        guard(
          "auth.credential.mint",
          Effect.try({
            try: () => {
              const minted = credentials.mint(principalOf(options), req);
              noteMinted(connections.get(options.client.id), minted.credential.id);
              return minted;
            },
            catch: toFinError,
          }),
        ),
      "auth.credential.list": ({ all }) => guard("auth.credential.list", Effect.sync(() => ({ credentials: credentials.list(all === true) }))),
      "auth.credential.revoke": ({ id }) =>
        guard(
          "auth.credential.revoke",
          Effect.sync(() => {
            const kind = credentials.kindOf(id);
            if (kind === undefined) return { revoked: false };
            return { revoked: revokeCredential(ownerRevoke, { kind, id }, { rpc: "auth.credential.revoke", reason: "owner" }).revoked };
          }),
        ),
      // A new `credential.master` (review of Tasks 8–9, M3): every credential ends with it.
      "auth.credential.rotateMaster": (_, options) =>
        guard("auth.credential.rotateMaster", Effect.try({ try: () => rotateMaster({ ...ownerRevoke, rotate: () => credentials.rotateMaster(randomBytes(KEY_BYTES)) }, principalOf(options), connections.transport), catch: toFinError })),
      // Paths are absolute and normalised, or `INVALID_PATH` (5A Decision 35), counted in rpc.stats.
      "project.create": ({ dir, name, rate, idemKey }) =>
        guard("project.create", createProject(admin.control.serverData, { dir, name, rate, idemKey }, registry.create)), // without `dir`: in the server's project folder (#318)
      // The chain resolved `dir` to its real path and read the project it names: the registry
      // opens only that project, and only attaches when loading needed a scope not checked (H2).
      "project.open": ({ dir, relocate, projectId }, options) =>
        guard(
          "project.open",
          Effect.flatMap(openTarget(dir, projectId, chainOf(options)?.openedProject), (d) => {
            const c = chainOf(options);
            return byIdAnswer(projectId, registry.open(d, relocate, { projectId: c?.openedProject, attachOnly: c?.facts.attached === true }));
          }).pipe(
            // A project open means looks are coming: a media worker is started now (a family or
            // a pool that cannot, or an engine that is closing, is nothing the caller needs).
            Effect.tap(() => Effect.ignore(engine.warm("media"))),
          ),
        ),
      // Protocol 2, beneath the project's folder for a principal with roots, `as: "matte"`, an
      // SVG checked in `media.svgCheck`'s throwaway worker and its unpinned fonts refused (`handlers-asset.ts`).
      "asset.probe": ({ projectId, path, as, branch, place }, options) =>
        guard("asset.probe", assetProbe({ registry, projects, place: placing, ...(svgChecks === undefined ? {} : { svgChecks }), ...(templateChecks === undefined ? {} : { templateChecks }), ...(vetted === undefined ? {} : { vetted }) }, chainOf(options)?.principal, projectId, path, as, branch, place)),
      // The chain strips a client's `via` (backstop); the plugin host's commit (sp8b Task 9) adds its own or, dry, commits nothing. `dryRun`: the store's plan,
      // no gate, vet or publishing (a committed txId's is that commit, `deduped: true`, #617). `expectRev` (7G) rides in the meta. No `workspace/` asset path (7G Task 10, plans too); a real commit marks `committedAt`.
      "tx.commit": (payload, options) => {
        const [{ projectId, tx, generation, expectRev }, plan] = [payload, isDryRunCommit(payload)];
        const sent = txToCommit(tx, options, withoutVia);
        const vet = (c: CommittedTx) => (plan ? Effect.void : (vetted?.committed(projectId, chainOf(options)?.principal, c) ?? Effect.void));
        return guard("tx.commit", withMeta(options, (m) => ("dryRun" in sent ? Effect.succeed(sent as never) : Effect.tap(placingCommit(placing, projectId, sent.tx, registry.commit(projectId, sent.tx, generation, expectRev === undefined ? m : { ...m, expectRev }, { principal: chainOf(options)?.principal, projects }, plan), { plan }), (c) => Effect.andThen(vet(c), seedFirstWrite(agents.store.cursors, options, plan))))));
      },
      "snapshot.get": ({ projectId, branch }) => guard("snapshot.get", registry.snapshot(projectId, branch)),
      // Errors (unknown project, bad range) travel in the stream's error channel.
      "ops.subscribe": ({ projectId, branch, fromRev, generation }) =>
        registry
          .subscribe(projectId, branch, fromRev, generation)
          .pipe(Stream.catchDefect((defect) => Stream.fail(toFinError(defect)))),
      "patches.subscribe": ({ projectId, branch, fromRev, generation }) => patchStream(registry.subscribe, projectId, branch, fromRev, generation).pipe(Stream.catchDefect((defect) => Stream.fail(toFinError(defect)))),
      "project.events": ({ projectId }) =>
        registry.events(projectId).pipe(Stream.catchDefect((defect) => Stream.fail(toFinError(defect)))),
      "project.status": ({ projectId }) => guard("project.status", registry.status(projectId)),
      "project.close": ({ projectId }) => guard("project.close", registry.close(projectId)),
      "project.takeover": ({ projectId, confirm }) => guard("project.takeover", registry.takeover(projectId, confirm)),
      "project.verify": ({ projectId }) => guard("project.verify", registry.verify(projectId)),
      "project.rebuild": ({ projectId }) => guard("project.rebuild", registry.rebuild(projectId)),
      "project.compact": ({ projectId }) => guard("project.compact", registry.compact(projectId)),
      "project.recover": (payload, options) =>
        guard(
          "project.recover",
          Effect.andThen(
            requireAbsoluteOpt("importDir", payload.importDir),
            withMeta(options, (m) => registry.history(payload.projectId, "recover", payload, m)),
          ),
        ),
      "branch.create": (payload, options) =>
        guard("branch.create", withMeta(options, (m) => registry.history(payload.projectId, "branchCreate", payload, m))),
      "branch.list": ({ projectId, all }) => guard("branch.list", registry.branches(projectId, all === true)),
      "branch.set": (payload, options) =>
        guard("branch.set", withMeta(options, (m) => registry.history(payload.projectId, "branchSet", payload, m).pipe(observingArchive(reviews.workflow, principalKey(principalOf(options)), payload)))),
      "history.undo": (payload, options) =>
        guard("history.undo", withMeta(options, (m) => registry.history(payload.projectId, "undo", payload, m))),
      "history.redo": (payload, options) =>
        guard("history.redo", withMeta(options, (m) => registry.history(payload.projectId, "redo", payload, m))),
      "history.checkpoint": (payload, options) =>
        guard("history.checkpoint", withMeta(options, (m) => registry.history(payload.projectId, "checkpoint", payload, m))),
      "history.merge": (payload, options) =>
        guard("history.merge", withMeta(options, (m) => registry.history(payload.projectId, "merge", payload, m).pipe(observingMerge(reviews.workflow, principalKey(principalOf(options)), payload)))),
      "history.cherryPick": (payload, options) =>
        guard("history.cherryPick", withMeta(options, (m) => registry.history(payload.projectId, "cherryPick", payload, m))),
      "history.revert": (payload, options) =>
        guard("history.revert", withMeta(options, (m) => registry.history(payload.projectId, "revert", payload, m))),
      // 5E: a rejection that outlives the review. Audited with a count only: no review text, no txIds.
      "history.drop": (payload, options) =>
        guard(
          "history.drop",
          Effect.tap(
            withMeta(options, (m) => registry.history(payload.projectId, "drop", dropPayload(payload), m)),
            () => Effect.sync(() => (payload.dryRun === true ? undefined : auditAs(options, "history.drop", { count: (payload.drops?.length ?? 0) + (payload.undrops?.length ?? 0) }))),
          ),
        ),
      // Not records, but changes a revoked credential must not make either (L1): the guard's credential.
      "project.acknowledgeRewind": ({ projectId, branch, generation }, options) =>
        guard(
          "project.acknowledgeRewind",
          withCredential(options, (meta) => Effect.map(registry.acknowledgeRewind(projectId, branch, generation, meta), (acknowledged) => ({ acknowledged }))),
        ),
      "project.acknowledgeSalvage": ({ projectId, copy }, options) =>
        guard("project.acknowledgeSalvage", withCredential(options, (meta) => Effect.map(registry.acknowledgeSalvage(projectId, copy, meta), (acknowledged) => ({ acknowledged })))),
      "tx.get": ({ projectId, txId }) => guard("tx.get", registry.txGet(projectId, txId)),
      "history.log": ({ projectId, branch, before, limit }) => guard("history.log", registry.historyLog(projectId, branch, before, limit)),
      ...branchSeenHandlers({ guard, principalOf, authorOf: (p) => stampedAuthor(p, hooks), cursors: agents.store.cursors, resolveBranch: registry.resolveBranch, summary: (projectId, b, from, upTo, reader) => registry.on(projectId, (e) => e.branchSeen(b, from, upTo, reader)) }), // arch D41 (#303)
      "eval.frame": ({ projectId, branch, timeline, at, rev }) =>
        guard("eval.frame", registry.evalFrame(projectId, branch ?? "main", timeline, at, rev)),
      "eval.audio": ({ projectId, branch, timeline, from, to, rev }) =>
        guard("eval.audio", registry.evalAudio(projectId, branch ?? "main", timeline, from, to, rev)),
      "media.look": (req, options) => guard("media.look", mediaLook({ ...mediaDeps, capabilities: capabilitiesOf }, ownerOf(options), req)),
      // 6E Task 30: `requalify` (`fin media caps --requalify`) checks the hardware encoders' export quality again.
      "media.capabilities": (req, options) => guard("media.capabilities", req.requalify === true ? capabilitiesOf.requalify(ownerOf(options)) : capabilitiesOf(ownerOf(options))),
      // The media cache (6B-1 Task 13): its state, and an eviction down to the cap or `toGiB`.
      "media.cache.status": () => guard("media.cache.status", mediaCache.status()),
      "media.cache.gc": ({ toGiB }) => guard("media.cache.gc", mediaCache.gc(toGiB)),
      // 6B-1 Task 17: a capability URL, with reach over the entry's projects (the chain checked `project.read`).
      "media.url": (req, options) => guard("media.url", mediaUrl({ cache: mediaCache, tokens: capTokens, assets: mediaProxy?.assetUrls }, principalOf(options), req)),
      "media.probeDeep": (req, options) => guard("media.probeDeep", probeDeep({ ...mediaDeps, capabilities: capabilitiesOf }, ownerOf(options), req)),
      // 6B-1 Task 14: a proxy of a project asset, and the state of its tiers.
      "media.proxy": (req, options) => guard("media.proxy", proxiesOf((p) => p.request(ownerOf(options), req))),
      "media.proxy.status": (req, options) => guard("media.proxy.status", proxiesOf((p) => p.status(ownerOf(options), req))),
      // 6B-1 Task 15 thumbnails; 6F's preview frames, SVG verdicts and font URLs (`media/preview-rpc.ts`).
      ...previewHandlers({ guard, media: mediaProxy, registry, svgChecks, ownerOf, principalOf }),
      // Arch D40: `asset.hash`, `asset.relink` and `media.folder.map` (`media/asset-file-rpc.ts`).
      ...assetFileHandlers({ guard, media: mediaProxy, registry, ownerOf }),
      // 6C Task 18: an asset's pcm48 or pcm16m feed.
      "media.pcm": (req, options) =>
        guard("media.pcm", mediaProxy?.pcm === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "PCM feeds are not served here", { feature: "mediaPcm" })) : mediaProxy.pcm.request(ownerOf(options), req)),
      // 6C Task 19: an asset's waveform peaks.
      "media.waveform": (req, options) =>
        guard("media.waveform", mediaProxy?.wave === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "waveforms are not served here", { feature: "mediaWaveform" })) : mediaProxy.wave.request(ownerOf(options), req)),
      // 6C Task 21: `fin listen`'s measurements of a range.
      "media.listen": (req, options) => guard("media.listen", mediaListen(mediaDeps, ownerOf(options), req)),
      // 6E Task 14: an export, after its preflight and `PreRender`; server data holds its commit record.
      "media.render": (req, options) =>
        guard("media.render", admin.control.serverData === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "exports need the server's data folder", { feature: "mediaRender" })) : mediaRender({ serverData: admin.control.serverData, registry, engine, caps: () => mediaProxy?.capabilities.current(), checking: (codec) => mediaProxy?.capabilities.checking(codec) ?? [], packs: plugins.content.templateByRef, proxyOf: cacheProxyOf(() => mediaCache.cache), hooks: { engine: agentRuntime.hookWiring.engine, notices: agentRuntime.hookWiring.notices, sessions: agents.store } }, { owner: ownerOf(options), principal: principalOf(options) }, req)),
      // 6E Task 15: `fin render --list-templates`.
      "media.templates": (req) => guard("media.templates", mediaTemplates({ caps: () => mediaProxy?.capabilities.current(), packs: plugins.content.templates }, req)),
      // 6D Task 17: a matte asset for a video asset (a producer, then `media.matteEncode`).
      "media.matte.encode": (req, options) =>
        guard("media.matte.encode", withMeta(options, (m) => matteEncode({ ...mediaDeps, stagings: mediaProxy?.mattes }, ownerOf(options), m, req, testHooks !== undefined))),
      "asset.reprobe": (req, options) =>
        guard(
          "asset.reprobe",
          withMeta(options, (m) => reprobe({ ...mediaDeps, registry, capabilities: capabilitiesOf, projects }, chainOf(options)?.principal, ownerOf(options), m, req)),
        ),
      "fonts.catalog": () => guard("fonts.catalog", fonts.catalog()),
      "fonts.status": () => guard("fonts.status", fonts.status()),
      // `pinned` needs the project open (its pins are the engine's): opened on demand.
      "fonts.fetch": (req) =>
        guard("fonts.fetch", Effect.andThen(req.pinned === undefined ? Effect.void : registry.ensure(req.pinned), fonts.fetch(req))),
      "fonts.plan": ({ projectId, branch, ops }) => guard("fonts.plan", registry.fontsPlan(projectId, branch, ops)),
      "diagnostics.status": () => guard("diagnostics.status", diagnostics.status()),
      // Content only on explicit request (`content: true`, a person present, #242); otherwise, and for a caller
      // that is not a person, it is removed (Decision 22; owner decision, review of Task 7 L4).
      "diagnostics.export": (req, options) => guard("diagnostics.export", diagnostics.export(req, !askerOf(options).present || req.content !== true)),
      "diagnostics.purge": ({ selector }, options) =>
        guard(
          "diagnostics.purge",
          Effect.tap(diagnostics.purge(selector), () =>
            Effect.sync(() => auditAs(options, "diagnostics.purge", { reason: purgeReason(selector) })),
          ),
        ),
      "diagnostics.project": ({ projectId, collect }, options) =>
        guard(
          "diagnostics.project",
          // Through the registry's `on` (NODE-5): counted as a call, retried on a reopened engine, evicting a dead one.
          withCredential(options, (meta) => registry.on<{ project: string; collect: "default" | "never" }>(projectId, (engine) => engine.setCollect(collect, metaJson(meta)))),
        ),
      "diagnostics.consent": ({ purpose, value }, options) =>
        guard(
          "diagnostics.consent",
          Effect.tap(diagnostics.consent(principalOf(options), purpose, value), () => Effect.sync(() => auditAs(options, "consent.change", { purpose, value }))),
        ),
      "diagnostics.record": (req, options) =>
        guard(
          "diagnostics.record",
          diagnostics.record({ principal: principalOf(options), connection: `${connections.transport}:${options.client.id}` }, req, options.headers),
        ),
      ...pluginHandlers({ plugins, audit, guard }),
      "plugin.commands": (payload, options) => commands["plugin.commands"](payload, options),
      "plugin.command.run": (payload, options) => commands["plugin.command.run"](payload as PluginCommandRunRequest, options),
      ...libraryHandlers({ service: library, engine: jobEngine, guard }),
      // The job engine (5C-2): ownership and reach per job in `jobs/rpc.ts`.
      ...jobHandlers({ engine: jobEngine, guard }),
      ...agentHandlers({ guard, store: agents.store, reach, agents: agentRuntime, principalOf, protect: { gate: reviews.gate, protectedBranches: reviews.chain.protectedBranches }, projects: { branches: projects.branches, snapshot: registry.snapshot, dirOf: (id) => registry.dirOf(id) ?? registry.indexedDirOf(id), rootOf: (id) => Effect.runPromise(registry.rootOf(id)) }, now: agents.clock.now }),
      ...workspaceHandlers({ guard, principalOf, workspace }), // 7G Task 11
      ...rulesHandlers({ guard, store: agents.store, rules: agentRuntime.rules, ruleStore: agentRuntime.ruleStore, audit, clock: agents.clock, roles: agentRuntime.roles, dirOf: (id) => registry.dirOf(id) ?? registry.indexedDirOf(id), principalOf }),
      ...hooksHandlers({ guard, hooks: agentRuntime.hooks, dirOf: (id) => registry.dirOf(id) ?? registry.indexedDirOf(id) }),
      ...savedPromptHandlers({ guard, runtime: agentRuntime.runtime, principalOf, hooks: agentRuntime.hooks, prompts: new SavedPrompts({ serverData: agentRuntime.rules.serverData, roles: agentRuntime.roles, dirOf: (id) => registry.dirOf(id) ?? registry.indexedDirOf(id), trustOf: (id) => agentRuntime.ruleStore.trustOf(id) }) }),
      // 5B: pairing, devices, settings writes and the environment.
      ...projectListHandlers({ guard, registry }),
      ...reviewHandlers({ guard, reviews, projects, audit, transport: connections.transport, roles: () => new Set(agentRuntime.roles.keys()), sessionOf: (p) => reach.sessionOf(p) }),
      ...deviceHandlers({ guard, pairing, access: deviceAccess, connections }),
      ...settingsHandlers({
        guard,
        serverData: admin.control.serverData ?? "",
        remote: remoteListener,
        audit,
        transport: connections.transport,
        afterReply: (clientId, requestId) => {
          const link = connections.link(clientId);
          return link?.afterReply === undefined ? undefined : (f) => link.afterReply!(f, requestId);
        },
      }),
      ...envHandlers({ guard, env: environment }),
      ...models, // 8C Task 13
    }), {
      connections,
      projects,
      jobs: chainJobs(jobEngine),
      reviews: reviews.chain,
      gate: reviews.gate,
      audit,
      timed: guard,
      touch: (p) => credentials.touch(p.id),
      hooks,
      policies,
      agentAsk,
      // Copied or moved server data refuses devices until its owner decides (5B Decision 31).
      refuse: (p) => (isDevice(p) && environment.state() === "moved" ? envMoved() : undefined),
      seen: { cursorOf: (a, p, b) => agents.store.cursors.get(a, p, b), resolveBranch: registry.resolveBranch }, // arch D41: an agent write's `seenRev`
      pluginCommands: { writes: (p, name) => (pluginCommands === undefined ? Effect.succeed(undefined) : pluginCommands.registry.writes(p, name)) },
    });
    ctx.chained.current = served as unknown as typeof ctx.chained.current;
    return served;
  }),
);
