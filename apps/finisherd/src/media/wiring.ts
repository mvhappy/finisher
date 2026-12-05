// The server's proxy wiring (6B-1 Task 14), kept out of `server.ts`: the capability cache and the
// proxy service, made once the job engine runs; the project registry's hooks (an asset first used
// here, by opening its project or adding it, gets a background 1080 proxy; a commit's added assets
// only; a project opened before the service starts is scanned when it does); the `media.proxy`
// kind's view of the cache and the report; and the `proxy540` stage, registered with the first
// capability answer (which a server asks for at start when it has libraries, or when the answer
// may pin a GPU: `probeAtStart`, 6D review S1). A media job that failed with its pinned adapter
// missing gets a notice; the pin stays (`CapabilitiesCache.adapterMissing`, re-check SF1). Also the capability
// URLs of Task 17: the tokens (dropped with their principal's tickets) and each listener's
// media route. 6C Task 18: the PCM service, its first-use hook (an asset on an audio track gets a
// background pcm48) and the pcm16m stage, registered at start (it needs no capability report).
// 6C Task 19: the waveform service, whose background waveform follows a first-use pcm48's commit.
// Spec 6 §26.7 answer 8: the GPU shader cache media workers read, checked once per run at the
// first media spawn against the capability answer and warmed when its key changed
// (`FIN_SHADER_CACHE=off` turns the cache off: nothing read, nothing warmed; the test-hooks build
// warms only with `FIN_SHADER_CACHE=on`, so test servers do not each run one).
// 6D Decision 13: `media.svgCheck`'s verdicts (`svg-check.ts`), bound to the engine by `start`;
// 6D Decisions 17 and 27: `media.templateCheck`'s (`template-check.ts`) and the commit gate over them.
// 6F Task 19: the `media.previewFrames` service and its job's proxy pins.
// 6E Task 13: `media.render`'s `PostRender` binder (bound by `startAgentReviews`) and the sweep
// of export commit temporaries a killed server left, started here, before any job runs; once the
// engine runs, the export record's entries settle as their jobs end (and at start for those that
// ended meanwhile), so only settled ones are ever pruned (Task 13 delayed review).
// 6F Task 5: `fonts.url` (`font-url.ts`, Decision 18: a pinned font file of the server's font
// cache, `<server-data>/fonts`, or a font asset's file staged in `<server-data>/media/font-urls/`,
// swept at start), made by `start` with the project registry, whose files each listener's media
// route serves by SHA-256.
// 6F Task 12: `media.url`'s asset form (`asset-url.ts`, Decision 17: graphic asset bytes staged in
// `<server-data>/media/asset-urls/`, swept at start), made by `start` with the project registry,
// whose staged files each listener's media route serves; and the preview harness's `/harness/`
// on each listener's raw route (`http/harness.ts`, Decision 24: off unless `--preview-harness`).
// Arch D40: the server's roots (`rootDirs`: the libraries, the linked folders and the folders live
// probes chose) that asset locations resolve under, the project registry told of each change
// (`rootsChanged`: `Engine.setRoots`), and the vetted-originals record given them to choose roots.
// Arch-schema9 Tasks 11 and 15: at open, a writable project's `legacy` assets are converted
// (`legacy-relink.ts`), then every asset without a hash (and each whose file's stat moved) is
// hashed in the background (`hash-fill.ts`); so is each asset a commit adds or changes and
// leaves without a hash (an add, an `asset.update`, a relink: review N4). The store's `rebuilt`
// event runs the open's work again: a seed rebuild's `CATCHING_UP` branches were skipped (#762);
// one run per project at a time, so an open-time rebuild's event joins the open's run.
// #363: after each engine load of a project, the orphan matte sweep (`matte-sweep.ts`; a project
// opened before `start` is swept once it runs).
import type { DatabaseSync } from "node:sqlite";
import type { FinError } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { testHooks } from "@finisher/fin-node";
import { Effect } from "effect";
import type { Tickets } from "../auth/tickets.ts";
import type { Audit } from "../control/audit.ts";
import type { ListenerPolicy } from "../http/policy.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_LISTEN } from "../jobs/kinds/media.listen.ts";
import { MEDIA_FRAMES } from "../jobs/kinds/media.frames.ts";
import { MEDIA_LOOK } from "../jobs/kinds/media.look.ts";
import type { ProxyKindDeps } from "../jobs/kinds/media.proxy.ts";
import { MEDIA_THUMBS } from "../jobs/kinds/media.thumbs.ts";
import { MEDIA_PREVIEW_FRAMES, WHILE_OPEN } from "../jobs/kinds/media.previewFrames.ts";
import { evalFrameVia, makePreviewFramesService, type PreviewFramesService } from "./preview-frames.ts";
import { makePreviewRetry, type PreviewRetry } from "./preview-retry.ts";
import { type LookTemplateJobs, makeLookTemplateJobs, templateJobEnded } from "./template-size-wait.ts";
import type { LibraryService } from "../library/service.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import type { MediaCacheService } from "./cache.ts";
import { CapTokens } from "./cap-tokens.ts";
import { makeMediaHttp, type MediaRequestHandler } from "./http.ts";
import { join } from "node:path";
import { isHarnessRequest, makeHarness, type PreviewHarnessOptions } from "../http/harness.ts";
import { type FontUrls, makeFontUrls } from "./font-url.ts";
import { type AssetUrls, makeAssetUrls } from "./asset-url.ts";
import { adapterMissingOf, type CapabilitiesCache, mediaCapabilities, pinFirst } from "./caps.ts";
import { encoderQuality } from "./encoder-quality.ts";
import { itemsOf, makePcmService, type PcmService, pcm16mStage } from "./pcm.ts";
import { MEDIA_SYSTEM_OWNER, type ProxyService, makeProxyService } from "./proxy.ts";
import { type FramesService, capabilityReprobe, makeFramesService } from "./frames.ts";
import { type ThumbsService, makeThumbsService } from "./thumbs.ts";
import { coalesced } from "./coalesce.ts";
import { makePosters, type Posters } from "../project-poster.ts";
import { type WaveService, makeWaveService } from "./wave.ts";
import { proxy540Stage } from "./stages.ts";
import { ShaderCache } from "./shader-cache.ts";
import { makeLookCheckQueue } from "./look-check-queue.ts";
import { makeSvgChecks, type SvgChecks } from "./svg-check.ts";
import { type MediaProbeWorker, mediaProbeWorker } from "./probe-worker.ts";
import { makeTemplateChecks, type TemplateChecks } from "./template-check.ts";
import { type CommitCheck, type CommitGate, templateGate } from "./template-gate.ts";
import { exportRecordSettler } from "./destination.ts";
import { sweepExportTemporaries } from "./export-sweep.ts";
import { sweepHeldFrames } from "./held-frames.ts";
import { MEDIA_RENDER } from "../jobs/kinds/media.render.ts";
import { RenderHooks } from "./render-hooks.ts";
import { type MatteStagings, matteStagings } from "./matte-staging.ts";
import { type MatteSweep, makeMatteSweep } from "./matte-sweep.ts";
import { UnconfinedSessions, VettedOriginals } from "./vetted.ts";
import { AutoRefresh, changedOfJob } from "./refresh.ts";
import { DeclinedFiles } from "./declined.ts";
import { type AftermathRegistry, type Refreshed, RefreshAftermath } from "./refresh-after.ts";
import { assetUpdates, reservedTxId } from "./refresh-revert.ts";
import type { RefreshPolicy } from "./refresh-wiring.ts";
import { type AnalysisCache, libraryCanonicalRoot } from "@finisher/fin-node";
import type { VolumeIdentity } from "@finisher/core-types";
import type { MediaHashKindDeps } from "../jobs/kinds/media.hash.ts";
// `server.ts` registers the kind after the `library` family it runs on.
export { mediaHashKind } from "../jobs/kinds/media.hash.ts";
import { readBps } from "../library/kind-params.ts";
import { LOCAL } from "../principal.ts";
import { HashFill } from "./hash-fill.ts";
import { HashMarks } from "./hash-marks.ts";
import { LegacyRelink } from "./legacy-relink.ts";
import { locationOf } from "./roots.ts";
import { LinkedFolders } from "./linked-folders.ts";
import type { RootDirs } from "./roots.ts";
import { ORIGINAL_FS } from "./original-fs.ts";

export interface MediaWiring {
  /** The capability URL tokens (Task 17), dropped with their principal. */
  readonly capTokens: CapTokens;
  /** A listener's `/media/` route, under its policy. */
  readonly http: (policy: ListenerPolicy) => MediaRequestHandler;
  readonly onOpened: (projectId: string) => void;
  /** The registry's `onRebuilt`: the open's file work again, for the branches a seed rebuild held (#762). */
  readonly onRebuilt: (projectId: string) => void;
  readonly onCommitted: (projectId: string, committed: CommittedTx) => void;
  /** The registry let a project's engine go (#1148: its pending poster is not drawn). */
  readonly onClosed: (projectId: string) => void;
  /** The server stops: no poster is drawn after it (#1148). */
  readonly stop: () => void;
  /** For `registerMediaKinds`' `proxy`. */
  readonly kindDeps: Pick<ProxyKindDeps, "cache" | "report"> & { readonly checking: (codec: string) => ReadonlyArray<string>; readonly previewRetry?: PreviewRetry };
  /** For `registerMediaKinds`' `shaderCache` (bound to the engine by `start`); given `serverData`. */
  readonly shaderCache: ShaderCache | undefined;
  /** For `registerMediaKinds`' `svgChecks` and `asset.probe` (bound to the engine by `start`). */
  readonly svgChecks: SvgChecks;
  /** For `registerMediaKinds`' `templateChecks` and `asset.probe` (bound to the engine by `start`). */
  readonly templateChecks: TemplateChecks;
  /** For `registerMediaKinds`' `templateJobs` (each job's listing dropped at its end). */
  readonly templateJobs: LookTemplateJobs;
  /** The registry's `commitGate` (6D Decision 27). */
  readonly commitGate: CommitGate;
  /** The registry's `reservedTxId`: a refresh revert's txId, which only the server writes (6E Task 29). */
  readonly reservedTxId: (request: unknown) => FinError | undefined;
  /** For `registerMediaKinds`' `renderHooks` (bound to the hook engine by `startAgentReviews`). */
  readonly renderHooks: RenderHooks;
  /** For `registerMediaKinds`' `exportsSwept`: the start-up sweep of export commit temporaries. */
  readonly exportsSwept: Promise<unknown> | undefined;
  /** Arch D40: the libraries' and linked folders' dirs, a folder a live probe chose included (none until `start`). */
  readonly rootDirs: () => RootDirs;
  /** Calls `changed` when the pending folders in `rootDirs` change (#761: the plugin roots' signal; never the engines' roots, whose change rescans fonts). Answers the unsubscribe. */
  readonly onPendingFolders: (changed: () => void) => () => void;
  /** For the `media.hash` kind: its hook commits through the hash fill (bound by `start`). */
  readonly hashKindDeps: MediaHashKindDeps;
  /** `media.probe` of a file over the in-process sample limit (MEDIAIO-2 part 2; its engine bound by `start`). */
  readonly mediaProbes: MediaProbeWorker;
  /** 6E Task 27: the automatic refresh's server side (`server.ts`); nothing refreshes on its own before it. */
  readonly bindRefresh: (policy: RefreshPolicy) => void;
  /** Makes the cache and the service once the engine and the library service run. */
  readonly start: (
    engine: JobEngine,
    library: Pick<LibraryService, "registerStage" | "registry">,
    projects: Pick<ProjectRegistryShape, "ensure" | "snapshot" | "resolveBranch" | "dirOf" | "rootsOf" | "rootsChanged" | "onBranch" | "commit" | "status" | "branches" | "locked" | "listing" | "whileOpen"> & Partial<Pick<ProjectRegistryShape, "snapshotAt" | "assetLog" | "txGet">>,
  ) => { readonly hashFill: HashFill; readonly legacyRelink: LegacyRelink; readonly capabilities: CapabilitiesCache; readonly proxies: ProxyService; readonly thumbs: ThumbsService; readonly frames: FramesService; readonly pcm: PcmService; readonly wave: WaveService; readonly mattes?: MatteStagings; readonly fontUrls?: FontUrls; readonly assetUrls?: AssetUrls; readonly previewFrames: PreviewFramesService; readonly vetted?: VettedOriginals; readonly folders?: LinkedFolders; readonly rootDirs: () => RootDirs; readonly refresh: () => AutoRefresh | undefined; readonly bindRefresh: (policy: RefreshPolicy) => void; readonly declined?: DeclinedFiles; readonly refreshed: (projectId: string) => Refreshed[]; readonly settled: (projectId: string) => Promise<void> };
}

/**
 * Whether the server asks for the capabilities at start: with libraries (their proxies need the
 * answer), or when it may pin a GPU ([`pinFirst`]; looks wait for it, so it starts early). A
 * test-hooks build asks only with libraries, so test servers do not each run a probe (as the
 * shader-cache warm-up, `FIN_SHADER_CACHE`).
 */
export function probeAtStart(libraries: number, env: Readonly<Record<string, string | undefined>> = process.env, testBuild = testHooks !== undefined): boolean {
  return libraries > 0 || (!testBuild && pinFirst(env));
}

/**
 * The registry's commit gate: arch D40 (review of batch 2, B2) the linked folders the ops name
 * are claimed first (`claimFolders`, which leaves a location the structural check refuses to the
 * template gate or the engine), then the templates are checked. A dry run hears the folder check
 * alone, read-only (`checkFolders`): it registers nothing and submits no template check.
 */
export function commitGateOf(vetted: Pick<VettedOriginals, "claimFolders" | "checkFolders"> | undefined, templates: CommitGate): CommitGate {
  const gate: CommitGate = (projectId, roots, tx, reach) => Effect.andThen(vetted?.claimFolders(tx, reach?.principal) ?? Effect.void, templates(projectId, roots, tx, reach));
  return Object.assign(gate, { dry: ((_p, _r, tx) => vetted?.checkFolders(tx) ?? Effect.void) satisfies CommitCheck });
}

export function mediaWiring(mediaCache: MediaCacheService, tickets: Pick<Tickets, "onDrop">, log: (message: string) => void, serverData?: string, control?: DatabaseSync, previewHarness?: PreviewHarnessOptions, audit?: Pick<Audit, "append">, analysis?: () => AnalysisCache | undefined, clock?: () => number): MediaWiring {
  const capTokens = new CapTokens();
  // The limiter for originals (#218) logs a mount stuck and answering again, path and mount included.
  ORIGINAL_FS.setLog(log);
  // 6E Task 25: the originals this server vetted (in `control.db`, never in a project); arch D40:
  // the linked folders (`media.folder.map`, and where a consumed probe's new folder is written).
  // Bound by `start`: the library registry's roots and the project registry.
  let libraryDirs: () => ReadonlyArray<{ readonly id: string; readonly root: string }> = () => [];
  let registry: Pick<ProjectRegistryShape, "dirOf" | "rootsChanged" | "branches" | "listing"> | undefined;
  const folders = control === undefined ? undefined : new LinkedFolders(control, Date.now, () => registry?.rootsChanged?.(), audit);
  const roots = (projectId: string) => {
    const project = registry?.dirOf(projectId);
    return project === undefined ? undefined : { project, libraries: libraryDirs() };
  };
  const vetted = control === undefined ? undefined : new VettedOriginals(control, { log, roots, ...(folders === undefined ? {} : { folders }) });
  // A folder a live probe chose resolves before the commit that names it registers it (the commit gate, first-use jobs).
  const rootDirs = (): RootDirs => ({
    libraries: Object.fromEntries(libraryDirs().map((l) => [l.id, l.root])),
    folders: Object.fromEntries([...(vetted?.ledger.pending() ?? []), ...(folders?.list() ?? [])].map((f) => [f.id, f.root])),
  });
  const assetStage = serverData === undefined ? undefined : join(serverData, "media", "asset-urls");
  let fontUrls: FontUrls | undefined;
  let assetUrls: AssetUrls | undefined;
  const setting = process.env.FIN_SHADER_CACHE;
  const shaderCache = serverData === undefined ? undefined : new ShaderCache({ serverData, enabled: setting !== "off", warm: testHooks === undefined ? setting !== "off" : setting === "on", log });
  tickets.onDrop((pred) => capTokens.dropWhere(pred));
  // No shared fallback dir (another local user could plant a verdict there): without server data
  // nothing is staged or kept, and every SVG is `SVG_UNCHECKED`.
  // One looks' queue for both kinds: a look's checks run one at a time per server (#568).
  const looks = makeLookCheckQueue();
  let jobEngine: JobEngine | undefined;
  const mediaProbes = mediaProbeWorker({ engine: () => jobEngine });
  const svgChecks = makeSvgChecks({ ...(serverData === undefined ? {} : { serverData }), log, looks });
  const templateChecks = makeTemplateChecks({ ...(serverData === undefined ? {} : { serverData }), log, looks });
  const previewRetry = serverData === undefined ? undefined : makePreviewRetry(serverData, templateChecks, log);
  const templateJobs = makeLookTemplateJobs();
  const exportsSwept =
    serverData === undefined
      ? undefined
      : sweepExportTemporaries(serverData, undefined, { left: (path) => log(`finisherd: an export's recorded removal left ${path}: another file than the one it placed is there`) }).then(
          (removed) => removed.length > 0 && log(`finisherd: removed ${removed.length} export commit temporar${removed.length === 1 ? "y" : "ies"} a stopped server left`),
          (e: unknown) => log(`finisherd: the export temporaries sweep failed: ${e instanceof Error ? e.message : String(e)}`),
        );
  // #365: held frames past their week (each held look sweeps its own project's too).
  if (serverData !== undefined) void sweepHeldFrames(serverData);
  let caps: CapabilitiesCache | undefined;
  let proxies: ProxyService | undefined;
  // 6C Task 18: the pcm48 of an asset first used on an audio track, beside the proxy hook.
  let pcm: PcmService | undefined;
  // Arch-schema9 Tasks 11 and 15 (bound by `start`).
  let hashFill: HashFill | undefined;
  let legacyRelink: LegacyRelink | undefined;
  const marks = control === undefined ? undefined : new HashMarks(control);
  /** Projects opened (or committed to) before `start`: scanned whole once the service runs. */
  const early = new Set<string>();
  /** Projects opened before `start`: their files are looked at once it runs. */
  const opened = new Set<string>();
  let posters: Posters | undefined; // #1148: `project.list`'s poster and duration (bound by `start`; `clock`: the server's, when it was handed one)
  // 6E Task 27: the automatic refresh, made once `start` and `bindRefresh` have both run; the
  // projects opened before it are swept then. The open's sweep follows the open's file work.
  let autoRefresh: AutoRefresh | undefined;
  let refreshPolicy: RefreshPolicy | undefined;
  let refreshRegistry: Pick<ProjectRegistryShape, "resolveBranch" | "snapshot" | "commit" | "dirOf" | "rootsOf"> | undefined;
  const unrefreshed = new Set<string>();
  const sweepAtOpen = (id: string): void => {
    if (autoRefresh === undefined) unrefreshed.add(id);
    else void (running.get(id) ?? Promise.resolve()).then(() => autoRefresh?.sweep(id)).catch((e: unknown) => log(`media: the refresh sweep failed: ${e instanceof Error ? e.message : String(e)}`));
  };
  const bindRefresh = (policy: RefreshPolicy): void => {
    refreshPolicy ??= policy;
    makeRefresh();
  };
  // 6E Task 28: the files a person kept the old one over, for any asset (media migration 0004).
  const declined = control === undefined ? undefined : new DeclinedFiles(control);
  // 6E Task 29: a refresh's notice, `fin status`'s list, its old caches pinned, an undo's decline.
  // Bound by `start`: what a reconcile reads (the branch's log, its snapshots, a copy's origin).
  let aftermathRegistry: AftermathRegistry | undefined;
  const aftermath = new RefreshAftermath({ cache: () => mediaCache.cache, analysis, declined, vetted, registry: () => aftermathRegistry, log });
  const makeRefresh = (): void => {
    if (autoRefresh !== undefined || refreshPolicy === undefined || refreshRegistry === undefined || vetted === undefined || control === undefined) return;
    autoRefresh = new AutoRefresh({ ...refreshPolicy, registry: refreshRegistry, mediaProbes, vetted, ...(declined === undefined ? {} : { declined }), unconfined: new UnconfinedSessions(control), log, refreshed: (d) => aftermath.done(d), settled: (id) => aftermath.settle(id) });
    for (const id of unrefreshed) sweepAtOpen(id);
    unrefreshed.clear();
  };
  // #363: the orphan matte sweep (bound by `start`); projects opened before it, swept once it runs.
  let matteSweep: MatteSweep | undefined;
  const unswept = new Set<string>();
  /** At open: `legacy` assets converted first (they are not hashed), then the hash fill of every live branch. */
  const fileWork = async (id: string): Promise<void> => {
    if (hashFill === undefined || legacyRelink === undefined || registry === undefined) {
      opened.add(id);
      return;
    }
    await legacyRelink.atOpen(id);
    const projects = registry as Pick<ProjectRegistryShape, "branches">;
    const branches = await Effect.runPromise(Effect.orElseSucceed(projects.branches(id, false), () => ({ branches: [] })));
    for (const b of branches.branches) if (b.state === "active") await hashFill.used(id, b.id);
  };
  /**
   * One file work run per project at a time (#762): a call while one runs joins it. An open that
   * rebuilt the database queues its own `rebuilt` (fin-store `open.rs`), so the open's run and
   * that event's would read every file twice. A live seed rebuild's swap comes long after the
   * open's run (it waits for a quiet engine and every record exported) and starts a run of its own.
   */
  const running = new Map<string, Promise<void>>();
  // A call while a run is in flight (a `rebuilt` during the open's run) is not swallowed: one
  // more run follows it, which finds what the first hashed already known (#762).
  const again = new Set<string>();
  const fileWorkOnce = (id: string): Promise<void> => {
    const now = running.get(id);
    if (now !== undefined) {
      again.add(id);
      return now;
    }
    const run = fileWork(id).finally(() => {
      running.delete(id);
      if (again.delete(id)) void fileWorkOnce(id);
    });
    running.set(id, run);
    return run;
  };
  const pcmUses = coalesced((id, branch, items) => pcm?.used(id, items, branch) ?? Promise.resolve());
  const proxyUses = coalesced((id, branch, assets) => proxies?.used(id, assets, branch) ?? Promise.resolve());
  return {
    capTokens,
    http: (policy) => {
      const media = makeMediaHttp({ tokens: capTokens, cache: () => mediaCache.cache, fontFile: (sha, from) => fontUrls?.file(sha, from), assetFile: (name) => assetUrls?.file(name) }, policy);
      const harness = makeHarness(previewHarness, policy, log);
      // Off (or refused on this listener): the media route's own 404, after its Host and Origin checks.
      return (req, res, authorised) => (harness !== undefined && isHarnessRequest(req.url) ? harness(req, res, authorised) : media(req, res, authorised));
    },
    onOpened: (id) => {
      aftermath.opened(id);
      posters?.opened(id);
      if (proxies === undefined) early.add(id);
      else void proxies.used(id);
      if (pcm !== undefined) void pcm.used(id);
      void fileWorkOnce(id);
      if (matteSweep === undefined) unswept.add(id);
      else void matteSweep.atOpen(id);
      sweepAtOpen(id);
    },
    onRebuilt: (id) => void fileWorkOnce(id),
    // The hold an open takes is let go late when its project closed first: by then the project may be open again.
    onClosed: (id) => void (registry?.listing()?.live(id) !== true && posters?.closed(id)),
    stop: () => posters?.stop(),
    // NODE-4: on the branch the record was written on (a merge's or pick's too, through the
    // registry's `history`), coalesced per branch so a burst of commits reads one snapshot.
    onCommitted: (id, committed) => {
      // 6E Task 25: an asset a record removed (an `asset.remove`, an undo of its add) loses its vetted row.
      vetted?.recorded(id, committed);
      declined?.recorded(id, committed);
      aftermath.committed(id, committed);
      posters?.committed(id, committed);
      const items = itemsOf(committed);
      if (items.length > 0) {
        if (pcm === undefined) early.add(id);
        else pcmUses.add(id, committed.tx.branch, items);
      }
      const changed = committed.diff.changes.filter((c) => c.kind === "asset" && c.change !== "removed").map((c) => c.id);
      if (changed.length > 0) void hashFill?.used(id, committed.tx.branch, changed, true);
      // 6E Task 29: an `asset.update` (a refresh, its undo, `fin asset update`) moves the asset to
      // new content: its proxy and, on an audio track, its pcm48 are made in the background, as
      // for a new asset (each keyed by fingerprint, so content asked for already is not again).
      const updated = assetUpdates(committed).map((u) => u.asset);
      if (updated.length > 0) {
        if (proxies === undefined || pcm === undefined) early.add(id);
        else {
          void proxies.changed(id, updated, committed.tx.branch);
          void pcm.changed(id, updated, committed.tx.branch);
        }
      }
      const added = committed.diff.changes.filter((c) => c.kind === "asset" && c.change === "added").map((c) => c.id);
      if (added.length === 0) return;
      if (proxies === undefined) early.add(id);
      else proxyUses.add(id, committed.tx.branch, added);
    },
    kindDeps: { cache: () => mediaCache.cache, report: () => caps?.current(), checking: (codec) => caps?.checking(codec) ?? [], ...(previewRetry === undefined ? {} : { previewRetry }) },
    shaderCache,
    svgChecks,
    templateChecks,
    templateJobs,
    commitGate: commitGateOf(vetted, templateGate({ checks: templateChecks })),
    reservedTxId,
    renderHooks: new RenderHooks(),
    exportsSwept,
    rootDirs,
    onPendingFolders: (changed) => vetted?.ledger.onPendingChange(changed) ?? (() => undefined),
    mediaProbes,
    hashKindDeps: { settle: (host, hash, job) => (hashFill === undefined ? Effect.succeed({}) : hashFill.settle(host, hash, job)) },
    bindRefresh,
    start(engine, library, projects) {
      libraryDirs = () => library.registry.list();
      registry = projects;
      library.registry.onRootsChanged(() => projects.rootsChanged?.());
      // A project opened before the library service ran knows its folder alone so far.
      projects.rootsChanged?.();
      jobEngine = engine;
      svgChecks.bind(engine);
      templateChecks.bind(engine);
      if (serverData !== undefined) void exportRecordSettler(serverData, engine, MEDIA_RENDER).catch((e: unknown) => log(`finisherd: the export record could not be settled: ${e instanceof Error ? e.message : String(e)}`));
      let staged = false;
      const capabilities = mediaCapabilities({
        engine,
        log,
        // 6E Task 30: the hardware encoders' export quality, kept in server data only.
        ...(serverData === undefined ? {} : { quality: encoderQuality({ serverData, engine, log }) }),
        onAnswer: () => {
          if (staged) return;
          staged = true;
          library.registerStage(proxy540Stage({ report: () => caps?.current(), cache: () => mediaCache.cache }));
        },
      });
      caps = capabilities;
      shaderCache?.bind(engine, capabilities);
      // The pins of a look or thumbnails job on the proxies its manifest lists (6B-1 Tasks 16 and
      // 15), and of a listen on its pcm48 entries (6C Task 21), end with the job, however it ends.
      // A frame feed job that ended teaches the frames service the worker's GPU (6B-2 Decision 17).
      let frames: FramesService | undefined;
      engine.onDone((job) => {
        hashFill?.jobDone(job);
        // 6E Task 27: a media job that met a changed original asks for its refresh.
        const changed = changedOfJob(job);
        if (changed !== undefined) void autoRefresh?.consider(changed.projectId, changed.branch, changed.assets, { fileChanged: true }).catch(() => undefined);
        if (job.kind === MEDIA_FRAMES) frames?.jobEnded(job);
        if (job.kind === MEDIA_LOOK || job.kind === MEDIA_THUMBS || job.kind === MEDIA_LISTEN || job.kind === MEDIA_PREVIEW_FRAMES) void mediaCache.cache?.release(`job:${job.id}`).catch(() => undefined);
        // Looks', preview frames' and exports' listings end with the job; an export refused for an unchecked size class asks for it (6E Task 19).
        templateJobEnded(templateJobs, templateChecks, job);
        const missing = adapterMissingOf(job);
        if (missing !== undefined) capabilities.adapterMissing(missing);
      });
      const delay = testHooks === undefined ? 0 : Number(process.env.FIN_TEST_PROXY_DELAY_MS ?? 0);
      proxies = makeProxyService({ registry: projects, engine, capabilities, cache: () => mediaCache.cache, log, ...(Number.isFinite(delay) && delay > 0 ? { testDelayMs: delay } : {}) });
      if (probeAtStart(library.registry.list().length)) void Effect.runPromise(Effect.ignore(capabilities(MEDIA_SYSTEM_OWNER)));
      // 6C Task 19: the waveform of a first-use pcm48 follows its commit (the service needs the PCM one, which calls back).
      let wave: WaveService | undefined;
      pcm = makePcmService({ registry: projects, engine, cache: () => mediaCache.cache, log, afterPcm48: (p, job) => wave?.afterPcm48(p, job) });
      wave = makeWaveService({ registry: projects, pcm, engine, cache: () => mediaCache.cache, log });
      library.registerStage(pcm16mStage({ cache: () => mediaCache.cache }));
      for (const id of early) {
        void proxies.used(id);
        void pcm.used(id);
      }
      early.clear();
      // 6D Task 17 review S4: the matte stagings go with their jobs; an earlier run's at start.
      const mattes = serverData === undefined ? undefined : matteStagings(engine, serverData, log);
      void mattes?.sweep();
      if (serverData !== undefined) {
        fontUrls = makeFontUrls({ registry: projects, tokens: capTokens, fontsDir: join(serverData, "fonts"), stageDir: join(serverData, "media", "font-urls"), log });
        void fontUrls.sweep();
      }
      if (assetStage !== undefined) {
        assetUrls = makeAssetUrls({ registry: projects, tokens: capTokens, stageDir: assetStage, log });
        void assetUrls.sweep();
      }
      // 6F Task 19: server-rendered preview frames (Decision 22).
      const previewFrames = makePreviewFramesService({ registry: projects, evalFrame: evalFrameVia(projects.onBranch), engine, capabilities, cache: () => mediaCache.cache, ...(previewRetry === undefined ? {} : { retry: previewRetry }) });
      // Arch-schema9 Tasks 11 and 15: the hash fill and the conversion of `legacy` assets.
      hashFill = new HashFill({
        registry: projects,
        engine,
        ...(marks === undefined ? {} : { marks }),
        library: (lib) => {
          const row = library.registry.get(lib);
          return row === undefined ? undefined : { root: row.root, volume: row.volume, hydrate: row.hydrate, readBps: readBps(row) };
        },
        ...(serverData === undefined ? {} : { volumeOf: async (root: string) => (JSON.parse(await libraryCanonicalRoot(root, serverData)) as { identity: VolumeIdentity }).identity }),
        log,
      });
      legacyRelink = new LegacyRelink({
        registry: projects,
        locate: async (projectId, path, fingerprint) => {
          const f = vetted === undefined ? undefined : await Effect.runPromise(Effect.orElseSucceed(vetted.noteProbe(LOCAL, projectId, path, fingerprint), () => undefined));
          return f === undefined ? undefined : locationOf(f.root);
        },
        log,
      });
      // #1148: the poster's frames are planned over `whileOpen`, so a poster run opens no project (made at the first run).
      let posterFrames: PreviewFramesService | undefined;
      const framesWhileOpen = (): PreviewFramesService => {
        const open = projects.whileOpen;
        return (posterFrames ??= makePreviewFramesService({ registry: { ensure: () => Effect.void, resolveBranch: (_id, branch) => Effect.succeed(branch), snapshot: open.snapshot }, evalFrame: evalFrameVia(open.onBranch), host: WHILE_OPEN, engine, capabilities, cache: () => mediaCache.cache, ...(previewRetry === undefined ? {} : { retry: previewRetry }) }));
      };
      posters = makePosters({ registry: projects, previewFrames: { request: (owner, req) => framesWhileOpen().request(owner, req) }, owner: MEDIA_SYSTEM_OWNER, now: clock });
      for (const id of opened) (posters.opened(id), void fileWorkOnce(id));
      opened.clear();
      matteSweep = makeMatteSweep({ projects, log });
      for (const id of unswept) void matteSweep.atOpen(id);
      unswept.clear();
      // 6B-2 Task 16: frame feeds; a cached answer without a driver identity is probed again by a
      // capability job of its own (the cache keeps its answer for the run; the frames service keeps
      // the probe's).
      refreshRegistry = projects;
      aftermathRegistry = projects;
      makeRefresh();
      frames = makeFramesService({ registry: projects, engine, capabilities, reprobe: capabilityReprobe(engine), cache: () => mediaCache.cache });
      return { hashFill, legacyRelink, capabilities, proxies, ...(fontUrls === undefined ? {} : { fontUrls }), ...(assetUrls === undefined ? {} : { assetUrls }), thumbs: makeThumbsService({ engine, capabilities, proxies, cache: () => mediaCache.cache }), pcm, wave, ...(mattes === undefined ? {} : { mattes }), previewFrames, frames, ...(vetted === undefined ? {} : { vetted }), ...(folders === undefined ? {} : { folders }), rootDirs, refresh: () => autoRefresh, bindRefresh, ...(declined === undefined ? {} : { declined }), refreshed: (projectId) => aftermath.list(projectId), settled: (projectId) => aftermath.settle(projectId) };
    },
  };
}
