// Proxies of project assets (6B-1 plan Task 14; sub-project 6 spec §7.1): the `media.proxy`
// and `media.proxy.status` RPCs, `PROXY_UNAVAILABLE` for a consumer that needs a proxy being
// made (Tasks 15, 16 and 6F), and the background `1080` proxy of an asset's first use in a
// project here.
// - **The key** (Decision 11) is planned before anything is submitted: the source's video codec
//   (fin-node's `probe` of the asset's file, kept per path and fingerprint), the capability
//   report's decoders for it and `mediaProxyPlan` (fin-media's `plan_key`). The worker computes
//   it again from the decoder it opens.
// - **The codec** (Decision 5): `codec` when asked for, else H.264 where the report names a
//   hardware H.264 encoder, else AV1. An asked-for codec the report has no encoder for (none,
//   or the probe left it out) is refused before any job: `CODEC_UNAVAILABLE {direction:
//   encode}` with the codec rows' guidance (`encodeRefusal`).
// - **A cache hit** answers at once (`serve` records that the entry serves the project and pins
//   it while the project is open); otherwise a job is submitted (dedupe: the key) and, unless
//   `wait: false`, waited for. An explicit request, and a consumer's `ensure`, run at `normal`
//   priority; first-use proxies at the kind's `background`. A request or `ensure` for a key a
//   first-use job is making joins that job (`join.ts`).
// - **A failed proxy** (review of Task 14): a job that already ended (the poisoned job dedupe
//   answers) is answered with its error, never `PROXY_UNAVAILABLE`. A content failure
//   (`CONTENT_FAILURES`) is remembered per key this run: `ensure` and first use answer it without
//   submitting again (a new fingerprint is a new key); an explicit `media.proxy` tries again.
// - **First use** scans `main` only: every video asset when a project opens here (or was open
//   before the service started), the assets a commit adds otherwise. An asset counts as asked
//   for once its proxy was submitted or found, or it failed for good; a transient failure is
//   tried again at the next open or commit.
import { type FinError, type JobOwner, type JobView, type WireKeys, itemResultToWire } from "@finisher/contracts";
import type { EntryMeta, ProxyParams, ProxyResult, ProxyStatus, ProxyTierStatus } from "@finisher/core-types";
import { type MediaCache, mediaProxyPlan } from "@finisher/fin-node";
import { mediaProbeWorker, workerBackedProbe } from "./probe-worker.ts";
import { BUDGETS } from "@finisher/contracts/budgets";
import { Context, Effect } from "effect";
import { retryBusy } from "../busy-retry.ts";
import { attempt, finError, finErrorRaw } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_PROXY, decodersOf, encodeRefusal, intraOk, proxyCodec, withGuidance } from "../jobs/kinds/media.proxy.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import type { CapabilitiesCache } from "./caps.ts";
import { isMaking, joinedView, systemJobs } from "./join.ts";
import type { PcmService } from "./pcm.ts";
import type { ThumbsService } from "./thumbs.ts";
import type { WaveService } from "./wave.ts";
import { assetFile } from "./roots.ts";
import { hostOf, type SourceTables, sourceTables } from "./table-memory.ts";

/** The stored `ProxyResult` as the answer names its keys (#571 item 18; contracts' `itemResultToWire`). */
type ProxyResultWire = WireKeys<ProxyResult, { readonly decoder: "decoderName"; readonly size: "dimensions" }>;

/** How long `media.proxy` waits for its job (and `media.thumbs` and `media.frames`): the budget table's `serverLongWaitMs.proxy`. */
export const PROXY_WAIT_MS = BUDGETS.serverLongWaitMs.proxy;
/** The owner of the proxies the server makes on its own (first use). */
export const MEDIA_SYSTEM_OWNER: JobOwner = { kind: "system", id: "media" };

export type ProxyTier = "540" | "1080";
export type ProxyCodec = "h264" | "av1";
const TIERS: ReadonlyArray<ProxyTier> = ["540", "1080"];

export interface ProxyRequest {
  readonly projectId: string;
  readonly asset: string;
  readonly branch?: string | undefined;
  readonly tier?: ProxyTier | undefined;
  readonly codec?: ProxyCodec | undefined;
  /** Default true: wait up to `PROXY_WAIT_MS` for the job. */
  readonly wait?: boolean | undefined;
}

/** What `media.proxy` answers. */
export interface ProxyAnswer {
  readonly asset: string;
  readonly tier: ProxyTier;
  readonly codec: ProxyCodec;
  readonly key: string;
  /** `ready`: in the cache (`cached`: it was before this call); `making`: `job` makes it. */
  readonly state: "ready" | "making";
  /** Whether it was in the cache before this call (#571 item 19). */
  readonly cached: boolean;
  /** The job making it, `null` when none (a cache hit) or the server's own job does. */
  readonly job: string | null;
  readonly result?: ProxyResultWire;
}

export interface ProxyServiceDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "snapshot" | "resolveBranch" | "dirOf" | "rootsOf">;
  readonly engine: Pick<JobEngine, "submit" | "wait" | "get" | "failQueued" | "promote">;
  /** The cached `media.capabilities` answer (`media/caps.ts`). */
  readonly capabilities: (owner: JobOwner) => Effect.Effect<unknown, FinError>;
  readonly cache: () => MediaCache | undefined;
  /** The file's probe (`Probe` JSON) for `projectId`: by default fin-node's in-process probe, a file over its sample limit probed by a `media.probe` job (`media/probe-worker.ts`, MEDIAIO-2 part 2). */
  readonly probe?: (path: string, projectId?: string) => Promise<string>;
  readonly log?: (message: string) => void;
  /** Test-hooks builds only (`FIN_TEST_PROXY_DELAY_MS`): holds a waiting `media.proxy` answer this long. */
  readonly testDelayMs?: number;
}

export interface ProxyService {
  readonly request: (owner: JobOwner, req: ProxyRequest) => Effect.Effect<ProxyAnswer, FinError>;
  readonly status: (owner: JobOwner, req: Pick<ProxyRequest, "projectId" | "asset" | "branch">) => Effect.Effect<ProxyStatus, FinError>;
  /**
   * The entry of `asset`'s proxy at `tier` (served for the project and pinned while it is open),
   * or `PROXY_UNAVAILABLE {asset, tier, job}` with the job now making it (one is submitted when
   * none runs). For consumers that read proxies (Tasks 15, 16; 6F).
   */
  readonly ensure: (owner: JobOwner, req: Pick<ProxyRequest, "projectId" | "asset" | "branch" | "tier">) => Effect.Effect<EntryMeta, FinError>;
  /**
   * The planner's view of a project's video asset: its content, codec, duration and display size
   * (`ASSET_NOT_FOUND`, `ASSET_TYPE_UNSUPPORTED`). For consumers that plan cache keys (Task 15).
   */
  readonly source: (projectId: string, asset: string, branch?: string | undefined) => Effect.Effect<AssetSource, FinError>;
  /**
   * `source` without reading the asset's file: its content and display size from the branch's
   * snapshot alone (`ASSET_NOT_FOUND`, `ASSET_TYPE_UNSUPPORTED`). For a consumer that can answer
   * from the cache while the original is offline (Task 15's review).
   */
  readonly asset: (projectId: string, asset: string, branch?: string | undefined) => Effect.Effect<AssetFacts, FinError>;
  /**
   * A project opened (or, with `assets`, a commit on `branch` added those assets) here: a
   * background `1080` proxy of each video asset of `branch` (default `main`) not asked for yet
   * this run. Resolves when all were asked. Assets already asked for are skipped before any
   * snapshot is read (NODE-4).
   */
  readonly used: (projectId: string, assets?: ReadonlyArray<string>, branch?: string) => Promise<void>;
  /** A commit on `branch` moved `assets` to new content (an `asset.update`, 6E Task 29): as `used`, each asked for again by its new fingerprint. */
  readonly changed: (projectId: string, assets: ReadonlyArray<string>, branch?: string) => Promise<void>;
}

interface AssetJson {
  readonly kind?: string;
  readonly location?: unknown;
  readonly fingerprint?: string;
  readonly video?: { readonly width?: number; readonly height?: number; readonly display?: { readonly width?: number; readonly height?: number } } | null;
}

/** A source's audio track as the key needs it. */
type SourceAudio = { readonly container: string; readonly codec: string };

/** The probe's `media` → its audio track's container and codec, when it has one. */
export function sourceAudioOf(media: unknown): SourceAudio | undefined {
  if (typeof media !== "object" || media === null) return undefined;
  const m = media as { container?: unknown; audio?: { codec?: unknown } | null };
  return typeof m.container === "string" && typeof m.audio?.codec === "string" ? { container: m.container, codec: m.audio.codec } : undefined;
}

/** One asset as the planner needs it. */
interface Source {
  readonly projectId: string;
  readonly branch: string;
  readonly asset: string;
  readonly fingerprint: string;
  readonly sourceCodec: string;
  /** The probe's container and audio codec, when the file has an audio track (part of the key, 6C Task 20). */
  readonly sourceAudio?: SourceAudio;
  /** `MediaInfo.duration` as the probe wrote it (a rational string), when it gave one. */
  readonly duration?: string;
  readonly display?: { readonly width: number; readonly height: number };
  /** Its sample counts from the asset's probe facts, for the job's memory preflight (#224). */
  readonly tables?: SourceTables;
}

export type AssetSource = Source;
/** A video asset as its snapshot gives it: no probe of its file. */
export type AssetFacts = Omit<Source, "sourceCodec" | "sourceAudio" | "duration">;

interface Planned {
  readonly params: ProxyParams;
  readonly codec: ProxyCodec;
  readonly key: string;
  /** The source's sample counts: the job's `host` (#224). */
  readonly tables?: SourceTables;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** `PROXY_UNAVAILABLE`: the proxy is being made (exit 5). */
export function proxyUnavailable(asset: string, tier: ProxyTier, job?: string): FinError {
  return job === undefined
    ? finError("PROXY_UNAVAILABLE", `the ${tier} proxy of asset ${asset} is being made`, { asset, tier }, "the server is making it: ask again shortly")
    : finError("PROXY_UNAVAILABLE", `the ${tier} proxy of asset ${asset} is being made`, { asset, tier, job }, "wait for the job, then ask again (fin wait <job>)");
}

function errorOf(job: JobView): FinError {
  const e = job.error;
  return e === undefined || e === null ? finError("JOB_FAILED", `the proxy job ended ${job.state}`, { job: job.id, state: job.state }) : finErrorRaw(e.code, e.message, e.details, e.fix);
}

/** The item's `ProxyResult` of a succeeded job. */
function resultOf(job: JobView, fingerprint: string): ProxyResultWire | undefined {
  const items = isObj(job.result) && isObj(job.result.items) ? job.result.items : {};
  const r = items[fingerprint];
  return isObj(r) ? (itemResultToWire(MEDIA_PROXY, r) as ProxyResultWire) : undefined;
}

const MAKING = new Set(["queued", "running", "paused"]);

/**
 * Failures of the content (or of what this machine can do with it), not of the moment: the same
 * key fails the same way again, so it is answered from memory rather than submitted again.
 */
export const CONTENT_FAILURES: ReadonlySet<string> = new Set([
  "POISON_ITEM",
  "MEDIA_CORRUPT",
  "PLAN_MISMATCH",
  "CODEC_UNAVAILABLE",
  "ASSET_TYPE_UNSUPPORTED",
  "ASSET_CHANGED",
  // A source past the workers' sample cap, or whose tables need more memory than this machine
  // gives the job (#224's preflight, `{limit: memory}`): the same again until the file changes.
  // Remembered until finisherd restarts, even if the host's memory limit changes meanwhile.
  "MEDIA_LIMIT",
]);

/** A job that ended without its proxy (failed, cancelled; a poisoned job included). */
const endedWithout = (job: JobView): boolean => !MAKING.has(job.state) && job.state !== "succeeded";

/** The server's capability cache and proxy service, for the handlers (absent in handler tests built without them). */
export class MediaProxyTag extends Context.Service<MediaProxyTag, { readonly capabilities: CapabilitiesCache; readonly proxies: ProxyService; readonly thumbs?: ThumbsService; readonly frames?: import("./frames.ts").FramesService; readonly pcm?: PcmService; readonly wave?: WaveService; readonly mattes?: import("./matte-staging.ts").MatteStagings; readonly assetUrls?: import("./cap-tokens.ts").AssetUrlService; readonly fontUrls?: import("./font-url.ts").FontUrlService; readonly previewFrames?: import("./preview-frames.ts").PreviewFramesService; readonly vetted?: import("./vetted.ts").VettedOriginals; readonly folders?: import("./linked-folders.ts").LinkedFolders; readonly rootDirs?: () => import("./roots.ts").RootDirs; readonly hashFill?: import("./hash-fill.ts").HashFill; readonly legacyRelink?: import("./legacy-relink.ts").LegacyRelink; readonly refresh?: () => import("./refresh.ts").AutoRefresh | undefined; readonly bindRefresh?: (policy: import("./refresh-wiring.ts").RefreshPolicy) => void; readonly declined?: import("./declined.ts").DeclinedFiles; readonly refreshed?: (projectId: string) => import("./refresh-after.ts").Refreshed[]; readonly settled?: (projectId: string) => Promise<void> }>()("finisherd/MediaProxy") {}

/**
 * `e` with the absolute `path` of asset `asset`'s file kept out of it (Task 15's review): fin-node's
 * probe names the file it could not read, which no answer passes on; `details.asset` says which.
 * The limiter's `mount` (#218, a prefix of the path) goes the same way; the server log keeps both.
 */
export function scrubPath(e: FinError, path: string, asset: string): FinError {
  const mount = isObj(e.details) && typeof e.details.mount === "string" && e.details.mount !== "" ? e.details.mount : undefined;
  const hide = (v: string): string => {
    const out = v.split(path).join(`asset ${asset}'s file`);
    return mount === undefined ? out : out.split(mount).join(`the volume of asset ${asset}'s file`);
  };
  const details = isObj(e.details) ? Object.fromEntries(Object.entries(e.details).filter(([k]) => k !== "path" && k !== "mount").map(([k, v]) => [k, typeof v === "string" ? hide(v) : v])) : {};
  return finErrorRaw(e.code, hide(e.message), { ...details, asset }, e.fix === undefined ? undefined : hide(e.fix));
}

export function makeProxyService(deps: ProxyServiceDeps): ProxyService {
  const probe = deps.probe ?? workerBackedProbe(mediaProbeWorker({ engine: () => deps.engine }));
  const log = deps.log ?? (() => {});
  /** The source codec and duration of a file, by path and fingerprint (a new fingerprint probes again). */
  const codecs = new Map<string, { readonly codec: string; readonly audio?: SourceAudio; readonly duration?: string }>();
  /** The last job of each key this run (status, ensure). */
  const jobs = new Map<string, string>();
  /** `<project>\0<fingerprint>` already asked for at first use this run. */
  const used = new Set<string>();
  /** `<project>\0<asset id>` of the assets `used` holds, so a commit's ids are checked before a snapshot (NODE-4). */
  const usedIds = new Set<string>();
  /** `<project>\0<fingerprint>` being asked for now (two scans at once ask once). */
  const asking = new Set<string>();
  /** The content failure of each key this run (`CONTENT_FAILURES`). */
  const failed = new Map<string, FinError>();
  /** The first-use jobs, which a request or `ensure` joins. */
  const system = systemJobs(deps.engine);
  const inCache = (key: string, projectId: string): Effect.Effect<boolean, FinError> => Effect.map(hit(key, projectId), (m) => m !== undefined);

  const sourceCodec = (path: string, fingerprint: string, asset: string, projectId: string): Effect.Effect<{ readonly codec: string; readonly audio?: SourceAudio; readonly duration?: string }, FinError> => {
    const id = `${path}\0${fingerprint}`;
    const known = codecs.get(id);
    if (known !== undefined) return Effect.succeed(known);
    return Effect.flatMap(
      attempt(() => probe(path, projectId)).pipe(Effect.mapError((e) => scrubPath(e, path, asset))),
      (json) => {
        const media = (JSON.parse(json) as { media?: { duration?: unknown; video?: { codec?: unknown } } }).media;
        const codec = media?.video?.codec;
        if (typeof codec !== "string") return Effect.fail(finError("ASSET_TYPE_UNSUPPORTED", "the asset's file has no video track", { reason: "noVideo" }, "make proxies of video assets"));
        const audio = sourceAudioOf(media);
        const found = { codec, ...(audio === undefined ? {} : { audio }), ...(typeof media?.duration === "string" ? { duration: media.duration } : {}) };
        codecs.set(id, found);
        return Effect.succeed(found);
      },
    );
  };

  const assetsOf = (projectId: string, branch: string): Effect.Effect<Record<string, AssetJson>, FinError> =>
    Effect.map(deps.registry.snapshot(projectId, branch), (snap) => ((snap.project as { assets?: Record<string, AssetJson> } | null)?.assets ?? {}) as Record<string, AssetJson>);

  const source = (projectId: string, asset: string, requested: string | undefined): Effect.Effect<Source, FinError> =>
    Effect.gen(function* () {
      yield* deps.registry.ensure(projectId);
      const branch = yield* deps.registry.resolveBranch(projectId, requested ?? "main");
      const assets = yield* assetsOf(projectId, branch);
      const a = Object.hasOwn(assets, asset) ? assets[asset] : undefined;
      if (a === undefined) return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${asset} on ${branch}`, { asset, branch }, "use the id of an existing asset"));
      return yield* sourceOf(projectId, branch, asset, a);
    });

  /** Asset `asset` of a snapshot of `branch` (its JSON `a`), with its file's path: nothing is read. */
  const factsOf = (projectId: string, branch: string, asset: string, a: AssetJson): Effect.Effect<AssetFacts & { readonly path: string }, FinError> => {
    if (a.kind !== "media" || typeof a.fingerprint !== "string" || !isObj(a.video)) {
      return Effect.fail(finError("ASSET_TYPE_UNSUPPORTED", `asset ${asset} is not a video asset`, { asset, kind: a.kind ?? null }, "make proxies of video assets"));
    }
    const fingerprint = a.fingerprint;
    const d = a.video.display ?? a.video;
    const display = typeof d.width === "number" && typeof d.height === "number" ? { width: d.width, height: d.height } : undefined;
    const tables = sourceTables(a, asset);
    return Effect.map(assetFile(deps.registry, projectId, asset, a), (path) => ({ projectId, branch, asset, fingerprint, path, ...(display === undefined ? {} : { display }), ...(tables === undefined ? {} : { tables }) }));
  };

  /** The planner's view of asset `asset` (its JSON `a`, from a snapshot of `branch`). */
  const sourceOf = (projectId: string, branch: string, asset: string, a: AssetJson): Effect.Effect<Source, FinError> =>
    Effect.gen(function* () {
      const { path, ...facts } = yield* factsOf(projectId, branch, asset, a);
      const { codec, audio, duration } = yield* sourceCodec(path, facts.fingerprint, asset, projectId);
      return { ...facts, sourceCodec: codec, ...(audio === undefined ? {} : { sourceAudio: audio }), ...(duration === undefined ? {} : { duration }) };
    });

  const assetFacts = (projectId: string, asset: string, requested: string | undefined): Effect.Effect<AssetFacts, FinError> =>
    Effect.gen(function* () {
      yield* deps.registry.ensure(projectId);
      const branch = yield* deps.registry.resolveBranch(projectId, requested ?? "main");
      const assets = yield* assetsOf(projectId, branch);
      const a = Object.hasOwn(assets, asset) ? assets[asset] : undefined;
      if (a === undefined) return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${asset} on ${branch}`, { asset, branch }, "use the id of an existing asset"));
      const { path: _, ...facts } = yield* factsOf(projectId, branch, asset, a);
      return facts;
    });

  const plan = (report: unknown, src: Source, tier: ProxyTier, asked: ProxyCodec | undefined): Effect.Effect<Planned, FinError> =>
    Effect.map(
      Effect.mapError(
        attempt(async () => {
          const codec = asked ?? proxyCodec(report);
          const p = mediaProxyPlan({ fingerprint: src.fingerprint, tier, codec, sourceCodec: src.sourceCodec, decoders: decodersOf(report, src.sourceCodec), ...(src.sourceAudio === undefined ? {} : { sourceAudio: src.sourceAudio }) });
          return { codec, p };
        }),
        (e) => withGuidance(e, report, src.sourceCodec),
      ),
      ({ codec, p }): Planned => ({
        codec,
        key: p.key,
        ...(src.tables === undefined ? {} : { tables: src.tables }),
        params: {
          fingerprint: src.fingerprint,
          tier,
          codec,
          decoderClass: p.decoderClass,
          audio: p.audio,
          key: p.key,
          asset: src.asset,
          projectId: src.projectId,
          branch: src.branch,
          ...(src.display === undefined ? {} : { display: src.display }),
          ...(tier === "540" && intraOk(report, codec) ? { intraOk: true } : {}),
        },
      }),
    );

  /** The entry of `key`, served for `projectId` (recorded and pinned while it is open). */
  const hit = (key: string, projectId: string): Effect.Effect<EntryMeta | undefined, FinError> =>
    Effect.gen(function* () {
      const cache = deps.cache();
      if (cache === undefined) return undefined;
      const meta = yield* attempt(() => cache.lookup(key));
      if (meta === null) return undefined;
      yield* attempt(() => cache.serve(key, [projectId]));
      return meta;
    });

  /** Remembers a content failure of `key` (`CONTENT_FAILURES`). */
  const remember = (key: string, e: FinError): FinError => {
    if (CONTENT_FAILURES.has(e.code)) failed.set(key, e);
    return e;
  };

  /** The content failure of `key` this run, when its last job (or planning) ended with one. */
  const rememberedFailure = (key: string): Effect.Effect<FinError | undefined, FinError> =>
    Effect.gen(function* () {
      const known = failed.get(key);
      if (known !== undefined) return known;
      const id = jobs.get(key);
      if (id === undefined) return undefined;
      const view = yield* Effect.result(deps.engine.get(id));
      if (view._tag === "Failure" || !endedWithout(view.success)) return undefined;
      const e = remember(key, errorOf(view.success));
      return CONTENT_FAILURES.has(e.code) ? e : undefined;
    });

  /** Submits `planned` (dedupe: its key); a job that already ended (a poisoned one) fails with its error. */
  const submit = (owner: JobOwner, planned: Planned, priority?: "normal"): Effect.Effect<JobView, FinError> =>
    Effect.flatMap(deps.engine.submit(owner, { kind: MEDIA_PROXY, params: planned.params, project: planned.params.projectId!, ...(priority === undefined ? {} : { priority }), ...hostOf(planned.tables) }), (job) => {
      jobs.set(planned.key, job.id);
      return endedWithout(job) ? Effect.fail(remember(planned.key, errorOf(job))) : Effect.succeed(job);
    });

  const request = (owner: JobOwner, req: ProxyRequest): Effect.Effect<ProxyAnswer, FinError> =>
    Effect.gen(function* () {
      if (req.wait !== false && deps.testDelayMs !== undefined && deps.testDelayMs > 0) yield* Effect.sleep(deps.testDelayMs);
      const src = yield* source(req.projectId, req.asset, req.branch);
      const report = yield* deps.capabilities(owner);
      const tier = req.tier ?? "540";
      const planned = yield* plan(report, src, tier, req.codec);
      const refused = req.codec === undefined ? undefined : encodeRefusal(report, req.codec);
      if (refused !== undefined) return yield* Effect.fail(refused);
      const base = { asset: req.asset, tier, codec: planned.codec, key: planned.key };
      if ((yield* hit(planned.key, req.projectId)) !== undefined) return { ...base, state: "ready", cached: true, job: null };
      const joined = yield* system.join(planned.key, { wait: req.wait !== false, timeoutMs: PROXY_WAIT_MS, fix: "the proxy is still being made: fin media status <asset>", inCache: inCache(planned.key, req.projectId) });
      if (isMaking(joined)) return { ...base, state: "making", cached: false, job: null };
      const ready = joinedView(joined);
      if (ready !== undefined) {
        const result = resultOf(ready, src.fingerprint);
        return { ...base, state: "ready", cached: false, job: null, ...(result === undefined ? {} : { result }) };
      }
      const job = yield* submit(owner, planned, "normal");
      if (req.wait === false) return { ...base, state: "making", cached: false, job: job.id };
      const [done] = yield* deps.engine.wait([job.id], { timeoutMs: PROXY_WAIT_MS }).pipe(
        Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? finError(e.code, e.message, { ...(e.details as object), job: job.id }, "the proxy is still being made: fin media status <asset>") : e)),
      );
      const view = done as JobView;
      if (view.state !== "succeeded") return yield* Effect.fail(remember(planned.key, errorOf(view)));
      const result = resultOf(view, src.fingerprint);
      return { ...base, state: "ready", cached: false, job: job.id, ...(result === undefined ? {} : { result }) };
    });

  /** One tier's state: an entry in either codec, else the job of the preferred codec. */
  const tierStatus = (report: unknown, src: Source, tier: ProxyTier): Effect.Effect<ProxyTierStatus, FinError> =>
    Effect.gen(function* () {
      const preferred = proxyCodec(report);
      const order: ProxyCodec[] = preferred === "h264" ? ["h264", "av1"] : ["av1", "h264"];
      const planned: Planned[] = [];
      for (const codec of order) planned.push(yield* plan(report, src, tier, codec));
      for (const p of planned) {
        const cache = deps.cache();
        const meta = cache === undefined ? null : yield* attempt(() => cache.lookup(p.key));
        if (meta !== null) return { tier, state: "ready", key: p.key, codec: p.codec };
      }
      for (const p of planned) {
        const id = jobs.get(p.key);
        if (id === undefined) continue;
        const view = yield* Effect.result(deps.engine.get(id));
        if (view._tag === "Failure") continue;
        const j = view.success;
        if (MAKING.has(j.state)) return { tier, state: "making", key: p.key, codec: p.codec, job: id };
        if (j.state === "failed") return { tier, state: "failed", key: p.key, codec: p.codec, job: id, code: j.error?.code ?? "JOB_FAILED" };
      }
      return { tier, state: "none", key: planned[0]!.key, codec: planned[0]!.codec };
    });

  const status = (owner: JobOwner, req: Pick<ProxyRequest, "projectId" | "asset" | "branch">): Effect.Effect<ProxyStatus, FinError> =>
    Effect.gen(function* () {
      const src = yield* source(req.projectId, req.asset, req.branch);
      const report = yield* deps.capabilities(owner);
      const tiers: ProxyTierStatus[] = [];
      for (const tier of TIERS) tiers.push(yield* tierStatus(report, src, tier));
      return { asset: req.asset, fingerprint: src.fingerprint, tiers };
    });

  const ensure = (owner: JobOwner, req: Pick<ProxyRequest, "projectId" | "asset" | "branch" | "tier">): Effect.Effect<EntryMeta, FinError> =>
    Effect.gen(function* () {
      const tier = req.tier ?? "1080";
      const src = yield* source(req.projectId, req.asset, req.branch);
      const report = yield* deps.capabilities(owner);
      const planned = yield* plan(report, src, tier, undefined);
      const meta = yield* hit(planned.key, req.projectId);
      if (meta !== undefined) return meta;
      const known = yield* rememberedFailure(planned.key);
      if (known !== undefined) return yield* Effect.fail(known);
      // The job making it: a running first-use one (named by no id: the caller cannot see it), else
      // the caller's (dedupe answers the running one; an ended one fails with its error).
      const joined = yield* system.join(planned.key, { wait: false, timeoutMs: 0, fix: "", inCache: inCache(planned.key, req.projectId) });
      if (isMaking(joined)) return yield* Effect.fail(proxyUnavailable(req.asset, tier));
      if (joinedView(joined) !== undefined) {
        const meta = yield* hit(planned.key, req.projectId);
        if (meta !== undefined) return meta;
      }
      const job = yield* submit(owner, planned, "normal");
      return yield* Effect.fail(proxyUnavailable(req.asset, tier, job.id));
    });

  /** Asks for the first-use `1080` proxy of one asset; whether it counts as asked for. */
  const askFirstUse = (projectId: string, branch: string, id: string, a: AssetJson): Effect.Effect<void, FinError> =>
    Effect.gen(function* () {
      const src = yield* sourceOf(projectId, branch, id, a);
      const report = yield* deps.capabilities(MEDIA_SYSTEM_OWNER);
      const planned = yield* plan(report, src, "1080", undefined);
      if ((yield* hit(planned.key, projectId)) !== undefined) return;
      const known = yield* rememberedFailure(planned.key);
      if (known !== undefined) return yield* Effect.fail(known);
      system.note(planned.key, (yield* submit(MEDIA_SYSTEM_OWNER, planned)).id);
    });

  const usedHere = (projectId: string, only?: ReadonlyArray<string>, branch = "main"): Promise<void> =>
    Effect.runPromise(
      Effect.gen(function* () {
        // Dedupe first (NODE-4): a commit's assets all asked for already read no snapshot.
        if (only !== undefined && only.every((id) => usedIds.has(`${projectId}\0${id}`))) return;
        // The branch the commit wrote on: an asset added on a branch is found there. A brief
        // ENGINE_BUSY is retried; a longer one fails the run, whose ids are kept (`coalesce.ts`).
        const assets = yield* retryBusy(assetsOf(projectId, branch));
        const ids = only === undefined ? Object.keys(assets) : only.filter((id) => Object.hasOwn(assets, id));
        for (const id of ids) {
          const a = assets[id]!;
          if (a.kind !== "media" || !isObj(a.video) || typeof a.fingerprint !== "string") continue;
          const seen = `${projectId}\0${a.fingerprint}`;
          if (used.has(seen) || asking.has(seen)) continue;
          asking.add(seen);
          const asked = yield* Effect.result(askFirstUse(projectId, branch, id, a));
          asking.delete(seen);
          // Asked for, or failed for good: not again this run. A transient failure is tried again.
          if (asked._tag === "Success" || CONTENT_FAILURES.has(asked.failure.code)) {
            used.add(seen);
            usedIds.add(`${projectId}\0${id}`);
          }
          if (asked._tag === "Failure") log(`finisherd: media proxy: no 1080 proxy of ${id} in ${projectId} (${asked.failure.code})`);
        }
      }),
    ).catch(() => undefined);

  const changedHere = (projectId: string, assets: ReadonlyArray<string>, branch?: string): Promise<void> => {
    for (const id of assets) usedIds.delete(`${projectId}\0${id}`);
    return usedHere(projectId, assets, branch);
  };

  return { request, status, ensure, source, asset: assetFacts, used: usedHere, changed: changedHere };
}
