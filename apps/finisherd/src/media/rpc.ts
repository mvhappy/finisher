// The media, asset, eval and fonts handlers of contracts' `rpc/media.ts` that no other module
// answers, as a handler module over the server's one context (#230). `preview-rpc.ts` and
// `asset-file-rpc.ts` beside it answer the rest of that contract's tags.
import { testHooks } from "@finisher/fin-node";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { mediaUrl } from "./cap-tokens.ts";
import { listen as mediaListen } from "./listen.ts";
import { cacheProxyOf, render as mediaRender } from "./render.ts";
import { templates as mediaTemplates } from "./templates.ts";
import { makeTemplateNames } from "../plugins/template-names.ts";
import { look as mediaLook } from "./look.ts";
import { framesHeld, heldFramesRoots } from "./held-frames.ts";
import { probeDeep } from "./probe-deep.ts";
import { reprobe } from "./reprobe.ts";
import { mediaRefresh } from "./refresh-rpc.ts";
import { mediaProbeWorker } from "./probe-worker.ts";
import { matteEncode } from "./matte.ts";
import { capsAnswer } from "./caps.ts";
import { chainOf } from "../chain/chain.ts";
import { finError } from "../errors.ts";
import { assetProbe } from "../handlers-asset.ts";
import { type HandlerCtx, handlersOf } from "../handler-ctx.ts";
import type { AutoRefresh } from "./refresh.ts";

/** 6E Task 27: the export preflight's automatic refresh, once it is bound. */
const refreshOf = (m: { readonly refresh?: () => AutoRefresh | undefined } | undefined): { readonly refresh?: AutoRefresh } => {
  const r = m?.refresh?.();
  return r === undefined ? {} : { refresh: r };
};

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { registry, fonts, engine, agents, mediaCache, capTokens, svgChecks, templateChecks, placing, admin, principalOf, guard, withMeta, mediaDeps, mediaProxy, vetted, capabilitiesOf, proxiesOf, ownerOf, projects, plugins, agentRuntime, ingest, customise } = ctx;
  // Remote ingest (Task 7): a file an upload placed takes the upload's hash.
  const ingestHash = ingest === undefined ? {} : { ingestHash: (projectId: string, path: string, fingerprint: string) => ingest.placedHash(projectId, path, fingerprint) };
  // MEDIAIO-2 part 2: a probe over the in-process sample limit is a cold `media.probe` job.
  const mediaProbes = mediaProbeWorker({ engine: () => engine });
  // P0 Task 8: bare template names reach `@finisher/formats` by the bundled-name step.
  const templateNames = makeTemplateNames(plugins.content.definers);
  const serverData = admin.control.serverData;
  // #365: an agent's look answer names no file in the held folder.
  const heldRoots = serverData === undefined ? [] : heldFramesRoots(serverData);
  // 8I Task 11c review: the plugin packs' font catalogs are synced before a fonts read, so a
  // `fontCatalogs` kind (or plugin) `managed` forbade since the last sync is gone from it (a no-op
  // otherwise); a replacement the font manager refuses fails the read, never serves the old set.
  const freshFonts = <A, E>(read: Effect.Effect<A, E>): Effect.Effect<A, E | FinError> => Effect.andThen(plugins.content.syncFonts(), read);
  return handlersOf({
    // Protocol 2, beneath the project's folder for a principal with roots, `as: "matte"`, an
    // SVG checked in `media.svgCheck`'s throwaway worker and its unpinned fonts refused (`handlers-asset.ts`).
    "asset.probe": ({ projectId, path, as, branch, place }, options) =>
      guard("asset.probe", assetProbe({ registry, projects, place: placing, mediaProbes, ...ingestHash, ...(svgChecks === undefined ? {} : { svgChecks }), ...(templateChecks === undefined ? {} : { templateChecks }), ...(vetted === undefined ? {} : { vetted }) }, chainOf(options)?.principal, projectId, path, as, branch, place)),
    "eval.frame": ({ projectId, branch, timeline, at, rev }) =>
      guard("eval.frame", registry.evalFrame(projectId, branch ?? "main", timeline, at, rev)),
    "eval.audio": ({ projectId, branch, timeline, from, to, rev }) =>
      guard("eval.audio", registry.evalAudio(projectId, branch ?? "main", timeline, from, to, rev)),
    // #365: with frames withheld, no `out` from an agent (its principal, or its session's process).
    "media.look": (req, options) =>
      guard("media.look", mediaLook({ ...mediaDeps, capabilities: capabilitiesOf, ...(serverData === undefined ? {} : { framesHeld: (id: string) => framesHeld(serverData, id), heldRoots }) }, ownerOf(options), req, () => chainOf(options)?.origin?.())),
    // 6E Task 30: `requalify` (`fin media caps --requalify`) checks the hardware encoders' export quality again.
    "media.capabilities": (req, options) =>
      guard("media.capabilities", Effect.map(req.requalify === true ? capabilitiesOf.requalify(ownerOf(options)) : capabilitiesOf(ownerOf(options)), capsAnswer)),
    // The media cache (6B-1 Task 13): its state, and an eviction down to the cap or `toGiB`.
    "media.cache.status": () => guard("media.cache.status", mediaCache.status()),
    "media.cache.gc": ({ toGiB }) => guard("media.cache.gc", mediaCache.gc(toGiB)),
    // 6B-1 Task 17: a capability URL, with reach over the entry's projects (the chain checked `project.read`).
    "media.url": (req, options) => guard("media.url", mediaUrl({ cache: mediaCache, tokens: capTokens, assets: mediaProxy?.assetUrls }, principalOf(options), req)),
    "media.probeDeep": (req, options) => guard("media.probeDeep", probeDeep({ ...mediaDeps, capabilities: capabilitiesOf }, ownerOf(options), req)),
    // 6B-1 Task 14: a proxy of a project asset, and the state of its tiers.
    "media.proxy": (req, options) => guard("media.proxy", proxiesOf((p) => p.request(ownerOf(options), req))),
    "media.proxy.status": (req, options) => guard("media.proxy.status", proxiesOf((p) => p.status(ownerOf(options), req))),
    // 6C Task 18: an asset's pcm48 or pcm16m feed.
    "media.pcm": (req, options) =>
      guard("media.pcm", mediaProxy?.pcm === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "PCM feeds are not served here", { feature: "mediaPcm" })) : mediaProxy.pcm.request(ownerOf(options), req)),
    // 6C Task 19: an asset's waveform peaks.
    "media.waveform": (req, options) =>
      guard("media.waveform", mediaProxy?.wave === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "waveforms are not served here", { feature: "mediaWaveform" })) : mediaProxy.wave.request(ownerOf(options), req)),
    // 6C Task 21: `fin listen`'s measurements of a range.
    "media.listen": (req, options) => guard("media.listen", mediaListen(mediaDeps, ownerOf(options), req)),
    // 6E Task 14: an export, after its preflight and `PreRender`; server data holds its commit record;
    // at the head the policy measured its minutes at, if it did (#20).
    "media.render": (req, options) =>
      guard("media.render", admin.control.serverData === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "exports need the server's data folder", { feature: "mediaRender" })) : mediaRender({ serverData: admin.control.serverData, registry, engine, caps: () => mediaProxy?.capabilities.current(), checking: (codec) => mediaProxy?.capabilities.checking(codec) ?? [], packs: (ref) => plugins.content.templateByRef(ref, req.projectId), bare: templateNames.resolve, proxyOf: cacheProxyOf(() => mediaCache.cache), graphics: { ...(templateChecks === undefined ? {} : { templateChecks }), ...(svgChecks === undefined ? {} : { svgChecks }) }, ...refreshOf(mediaProxy), hooks: { engine: agentRuntime.hookWiring.engine, notices: agentRuntime.hookWiring.notices, sessions: agents.store } }, { owner: ownerOf(options), principal: principalOf(options) }, req, chainOf(options)?.read)),
    // 6E Task 15: `fin render --list-templates`.
    "media.templates": (req, options) => {
      const offered = customise === undefined ? {} : { offered: (projectId: string | undefined) => Effect.map(customise.enablement.offer(projectId, { captured: projectId === undefined ? undefined : chainOf(options)?.facts.projectDirs?.[projectId] }), (o) => (id: string) => o.offeredKind(id, "formatTemplates")) };
      return guard("media.templates", mediaTemplates({ caps: () => mediaProxy?.capabilities.current(), packs: plugins.content.templates, names: templateNames, ...offered }, req));
    },
    // 6D Task 17: a matte asset for a video asset (a producer, then `media.matteEncode`).
    "media.matte.encode": (req, options) =>
      guard("media.matte.encode", withMeta(options, (m) => matteEncode({ ...mediaDeps, stagings: mediaProxy?.mattes }, ownerOf(options), m, req, testHooks !== undefined))),
    // 6E Task 28: a person's refresh of changed originals (`fin asset refresh`).
    "media.refresh": (req, options) =>
      guard(
        "media.refresh",
        withMeta(options, (m) => {
          const auto = mediaProxy?.refresh?.();
          const declined = mediaProxy?.declined;
          const settled = mediaProxy?.settled;
          return mediaRefresh({ registry, projects, mediaProbes, ...(vetted === undefined ? {} : { vetted }), ...(declined === undefined ? {} : { declined }), ...(auto === undefined ? {} : { auto }), ...(settled === undefined ? {} : { settled }) }, chainOf(options)?.principal, m, req);
        }),
      ),
    "asset.reprobe": (req, options) =>
      guard(
        "asset.reprobe",
        withMeta(options, (m) => reprobe({ ...mediaDeps, registry, capabilities: capabilitiesOf, projects, mediaProbes }, chainOf(options)?.principal, ownerOf(options), m, req)),
      ),
    "fonts.catalog": () => guard("fonts.catalog", freshFonts(fonts.catalog())),
    "fonts.status": () => guard("fonts.status", freshFonts(fonts.status())),
    // `pinned` needs the project open (its pins are the engine's): opened on demand.
    "fonts.fetch": (req) =>
      guard("fonts.fetch", freshFonts(Effect.andThen(req.pinned === undefined ? Effect.void : registry.ensure(req.pinned), fonts.fetch(req)))),
    "fonts.plan": ({ projectId, branch, ops, schemaVersion, minSchemaVersion }) =>
      guard("fonts.plan", freshFonts(registry.fontsPlan(projectId, branch, ops, { schemaVersion, minSchemaVersion }))),
  });
};
