// The library stage per analyzer (plan 8C Task 18, Decision 21): an analyzer contribution with
// `stage: {library: true, default?, dependsOn?}` is one 5D stage, registered only while the
// analyzer's plugin is enabled and the models of at least one of its languages are chosen and
// `ready` (8C Task 29, `model-choice.ts` `stageSelection`; a missing model never marks a file
// `skipped`, which `prioritize` reads as lost for good), and unregistered when the plugin goes
// (disabled, revoked, crash-looped, removed) or a model turns `failed`. Its rows stay; registering
// it again, at any version, resumes them.
// - **Name** `analyze:<scope>.<name>:<analyzer>` (a plugin id `@scope/name` in 5D's stage-name
//   grammar), else `analyze:` and 16 hex digits of BLAKE3 over `<plugin>:<analyzer>` when longer.
// - **Version**: 16 hex digits of BLAKE3 over the canonical `{spec, feed, runtime, language?}`:
//   the recipe's spec with the resolved default params and the chosen subset's models, the
//   `pcm16m` feed's recipe and versions (not the decoder class: a file's own), the runtime class
//   and the language it forces when one alone is chosen; any change re-queues the stage.
// - **The chosen subset** (Task 29): one language's models chosen and ready forces that language
//   in every file's recipe; two or more detect on their union.
// - **Jobs**: `plugin.analyze`, one file each, one in flight per library, `background`, deduped
//   by artifact id. The pump submits them as `system`; `job` gives the plugin (`via`) and rights
//   `system` ∩ the plugin's grants with that library's reach alone (`libraryOnlyRights`: no
//   project, no branch), so the job reaches its input by its catalogue row (no `admit`). The
//   params are the recipe of the file's current `pcm16m` entry (the one `media.pcm` reads).
// - **Libraries**: `default` is the manifest's (absent: false), so a library whose `stages` list
//   is empty runs only default stages; one that names stages runs those (`runsStage`).
// - **A feed gone** (the media cache evicted a file's `pcm16m` entry, its row still `done`):
//   `inputsGone` names `pcm16m`, so the pump sets that row `stale` and the feed is made again,
//   while the stage goes on with other files.
// - **Done** when an artifact of the file's recipe exists (`isDone`): no job.
// - **Models**: nothing is fetched until a person chooses it (Task 29, replacing Task 18's fetch
//   of every model). A stage whose analyzer lists a language (`appliesTo.languages` absent or
//   non-empty) asks for its **chosen** models that are not ready (one a fetch failed for, or
//   removed) in the background (`need`; `autoFetch` off: nothing) when an attached library runs
//   it (`runsStage`): at start, when a library is attached, when its plugin is enabled, on a
//   choice, and on the periodic sync (so `autoFetch` switched on is seen).
// - **The model set**: every enabled plugin's models are registered as all its analyzers name
//   them, staged or not (registering replaces the plugin's set), so the picker lists them.
// - **The offer** (8I Task 11c review): a plugin the server-wide offer refuses (`managed`'s
//   `forbid.plugins`, or `forbid.kinds` naming `analyzers`) has no stage, and a stage registered
//   before the refusal submits no job (`params` asks again); the periodic sync unregisters it.
// - **A stage refused** by `registerStage` (a cycle, too many dependencies) is logged once per
//   version and left out; the others register.
// - **The `transcripts` catalog extension** (`catalog-ext.ts`), registered here: a transcript
//   stage's done row (a job's or a cached one) writes the file's transcript text, in ops of at
//   most 2,000 rows (`catalog-write.ts`); a file gone or changed drops it.
import type { FinError, ModelWatchEvent } from "@finisher/contracts";
import type { EntryMeta, JobRights, ModelInfo, ModelRef, Permission } from "@finisher/core-types";
import { blake3Hex, type TranscriptPage } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import { ANALYZE_KIND } from "../jobs/kinds/analyze.ts";
import type { FileEvent, Libraries, StageFile, StageSpec } from "../library/api.ts";
import type { IndexerClient, ReaderClient } from "../library/catalog/client.ts";
import { registerCatalogExtension } from "../library/catalog/extensions.ts";
import { runsStage } from "../library/stages.ts";
import { SYSTEM_OWNER } from "../library/states.ts";
import { PCM16M_STAGE } from "../media/pcm.ts";
import { pcm16mEntryFor } from "../plugins/host/calls-analysis.ts";
import { type Invoker, libraryOnlyRights, systemInvoker } from "../plugins/host/rights.ts";
import { installedBy } from "../plugins/provenance.ts";
import type { AnalysesService } from "./api.ts";
import { TRANSCRIPTS_EXTENSION, TRANSCRIPTS_MODULE, transcriptSpans } from "./catalog-ext.ts";
import { dropTranscripts, recoverTranscripts, writeTranscript } from "./catalog-write.ts";
import { type AnalyzerRow, analyzerRefusal, analyzersFor } from "./choose.ts";
import type { OrtRuntime } from "./ort.ts";
import { stageSelection } from "./model-choice.ts";
import { resolveAnalyzerParams } from "./params.ts";
import { analyzeRunOf, feedOf, recipeOf, runtimeClassOf } from "./recipe.ts";

registerCatalogExtension({ name: TRANSCRIPTS_EXTENSION, module: TRANSCRIPTS_MODULE });

import { stageNameOf } from "./stage-name.ts";
export { STAGE_PREFIX, stageNameOf } from "./stage-name.ts";
/** The periodic sync (`autoFetch` switched on, missed triggers). */
export const STAGE_SYNC_MS = 60_000;
/** A transcript page read for the catalog (the RPC's most). */
const PAGE_BYTES = 768_000;

/** The model manager as the stages use it (`ModelManager`). */
export interface StageModels {
  register(plugin: string, source: string, refs: ReadonlyArray<ModelRef>): void;
  list(): ReadonlyArray<ModelInfo>;
  need(plugin: string, ids: ReadonlyArray<string>): Effect.Effect<unknown, FinError>;
  onFailed(f: (sha256: string) => void): () => void;
  watch(f: (e: ModelWatchEvent) => void): () => void;
  /** The choice (Task 29). */
  isChosen(plugin: string, sha256: string): boolean;
  isReady(sha256: string): boolean;
  onChosen(f: (plugin: string, sha256: string, chosen: boolean) => void): () => void;
}

export interface AnalysisStageDeps {
  readonly libraries: Pick<Libraries, "list" | "registerStage" | "unregisterStage" | "onFile">;
  readonly indexer: Pick<IndexerClient, "exec">;
  /** The catalogs' reader (the `transcripts` extension's `incomplete` marks). */
  readonly reader: Pick<ReaderClient, "query">;
  readonly analyses: Pick<AnalysesService, "get" | "page">;
  /** The plugin host's rights (invoker ∩ grants, at the class's generation now). */
  readonly rightsOf: (invoker: Invoker, grants: ReadonlyArray<Permission>) => JobRights;
  /** The media cache's entries of a fingerprint. */
  readonly entriesFor: (fingerprint: string) => Promise<ReadonlyArray<EntryMeta>>;
  readonly ort: () => OrtRuntime | FinError;
  /** The server's model manager (opened only when an analyzer with a stage names models). */
  readonly models: () => StageModels | undefined;
  /** Installed plugins' changes (`PluginTables.onChange`). */
  readonly plugins: { readonly onChange: (f: () => void) => () => void };
  /** The analyzers (default: `analyzersFor(undefined)`, a library file's). */
  readonly analyzers?: () => ReadonlyArray<AnalyzerRow>;
  /** Why a plugin's analyzer may not run without a project now (default: `analyzerRefusal(undefined)`). */
  readonly refused?: () => Effect.Effect<(pluginId: string) => FinError | undefined, FinError>;
  /** The periodic sync, ms (0: none; default `STAGE_SYNC_MS`). */
  readonly syncEveryMs?: number;
  readonly log?: (message: string) => void;
}

export interface AnalysisStages {
  /** Subscribes to the triggers and syncs once. */
  start(): Promise<void>;
  /** Registers, re-registers and unregisters the stages as the analyzers and models are now. */
  sync(): Promise<void>;
  /** The registered stage whose analyzer needs model `sha256` (`models.rm`'s `MODEL_IN_USE`). */
  stageOf(sha256: string): string | undefined;
  registered(): string[];
  close(): void;
}


function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (v !== null && typeof v === "object") {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o)
      .filter((k) => o[k] !== undefined)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canonical(o[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(v);
}

/** The stage version of `row` (its chosen subset) forcing `language` (module docs), or why it has none here (no runtime, bad defaults). */
export function stageVersionOf(row: AnalyzerRow, ort: () => OrtRuntime | FinError, language?: string): Effect.Effect<string, FinError> {
  return Effect.gen(function* () {
    const params = yield* resolveAnalyzerParams(row, undefined);
    const runtime = runtimeClassOf(row, ort);
    if (!("ort" in runtime)) return yield* Effect.fail(runtime);
    const { decoderClass: _perFile, ...feed } = feedOf("");
    const spec = { analyzer: row.id, analyzerVersion: row.contribution.version, models: row.models.map((m) => m.sha256).sort(), params };
    return blake3Hex(Buffer.from(canonical({ spec, feed, runtime, language }))).slice(0, 16);
  });
}

/** Whether `row` may fetch models unasked: it lists a language (absent: any; empty: none, Decision 24). */
const listsLanguage = (row: AnalyzerRow): boolean => row.contribution.appliesTo.languages === undefined || row.contribution.appliesTo.languages.length > 0;

interface Live {
  readonly spec: StageSpec;
  readonly row: AnalyzerRow;
  readonly key: string;
  /** The file's recipe and run, from its current `pcm16m` entry (undefined: none yet). */
  readonly runOf: (fp: string) => Promise<{ readonly artifact: string; readonly params: unknown } | undefined>;
}

export function makeAnalysisStages(d: AnalysisStageDeps): AnalysisStages {
  const log = d.log ?? (() => {});
  const analyzers = d.analyzers ?? (() => analyzersFor(undefined));
  const refusedNow = d.refused ?? (() => analyzerRefusal(undefined));
  const live = new Map<string, Live>();
  /** Stages whose models were asked for since their last trigger. */
  const asked = new Set<string>();
  /** Stages `registerStage` refused, by the key it refused (logged once). */
  const refused = new Map<string, string>();
  let libraries = new Set<string>();
  let running: Promise<void> | undefined;
  let again = false;
  let closed = false;
  const subs: Array<() => void> = [];

  /** Logs why `name` is not registered, once per `key`. */
  const refuse = (name: string, key: string, e: unknown): void => {
    if (refused.get(name) === key) return;
    refused.set(name, key);
    log(`finisherd: analysis: stage ${name} is not registered: ${(e as Error).message}`);
  };

  const unregister = async (name: string): Promise<void> => {
    if (!live.delete(name)) return;
    await Effect.runPromise(d.libraries.unregisterStage(name));
  };

  const specOf = (row: AnalyzerRow, name: string, version: string, language: string | undefined): Live => {
    const runOf = async (fp: string) => {
      const entry = pcm16mEntryFor(await d.entriesFor(fp));
      if (entry === undefined) return undefined;
      return Effect.runPromise(
        Effect.gen(function* () {
          const params = yield* resolveAnalyzerParams(row, undefined);
          const runtime = runtimeClassOf(row, d.ort);
          if (!("ort" in runtime)) return yield* Effect.fail(runtime);
          const made = yield* recipeOf({ row, params, fingerprint: fp, language, feed: feedOf(entry.decoderClass), runtime });
          const frames = entry.files.reduce((n, f) => n + f.bytes, 0) / 4;
          return { artifact: made.artifact, params: analyzeRunOf(row, made, Math.ceil((frames * 1000) / 16_000)) };
        }),
      );
    };
    const decl = row.contribution.stage!;
    const feedDeps = (decl.dependsOn ?? []).filter((x) => x === PCM16M_STAGE);
    const spec: StageSpec = {
      name,
      version,
      default: decl.default === true,
      appInstalled: installedBy.appAnalyzer(row.plugin),
      plugin: row.plugin.id,
      appliesTo: (f: StageFile) => f.kind === "media",
      dependsOn: decl.dependsOn ?? [],
      jobKind: ANALYZE_KIND,
      batch: 1,
      maxInFlight: 1,
      priority: "background",
      params: async (files) => {
        // Forbidden since it was registered (`managed`): no job, until the next sync unregisters it.
        const why = (await Effect.runPromise(refusedNow()))(row.plugin.id);
        if (why !== undefined) throw why;
        const made = await runOf(files[0]!.fp);
        if (made === undefined) throw finError("ANALYSIS_FAILED", "the file has no current pcm16m feed", { stage: "feed", reason: "feedMissing" });
        return made.params;
      },
      // A cache that cannot be read now is not a feed gone: nothing is made again for it.
      inputsGone: (fp) =>
        Effect.promise(async () => {
          if (feedDeps.length === 0) return [];
          const entries = await d.entriesFor(fp).catch(() => undefined);
          return entries !== undefined && pcm16mEntryFor(entries) === undefined ? feedDeps : [];
        }),
      job: (_files, ctx) => ({
        via: { plugin: `${row.plugin.id}@${row.plugin.version}` },
        rights: libraryOnlyRights(d.rightsOf(systemInvoker(SYSTEM_OWNER.id), row.grants), [ctx.library]),
      }),
      isDone: (fp) =>
        Effect.promise(async () => {
          const made = await runOf(fp).catch(() => undefined);
          if (made === undefined) return false;
          return (await Effect.runPromise(Effect.orElseSucceed(d.analyses.get(made.artifact), () => undefined))) !== undefined;
        }),
    };
    return { spec, row, key: JSON.stringify([version, row.plugin.version, row.grants]), runOf };
  };

  /** Asks for `row`'s chosen models that are not ready when an attached library runs its stage (module docs). */
  const fetchFor = async (row: AnalyzerRow, name: string, m: StageModels): Promise<void> => {
    if (asked.has(name) || !listsLanguage(row)) return;
    const spec = { name, default: row.contribution.stage?.default === true };
    if (!d.libraries.list().some((l) => runsStage(l, spec))) return;
    const ids = row.models.filter((x) => m.isChosen(row.plugin.id, x.sha256) && !m.isReady(x.sha256)).map((x) => x.id);
    if (ids.length === 0) return;
    const got = await Effect.runPromise(Effect.result(m.need(row.plugin.id, ids)));
    // `autoFetch` off (`MODEL_MISSING`): asked again on a later sync, so switching it on is seen.
    if (got._tag === "Success") asked.add(name);
  };

  const once = async (): Promise<void> => {
    const all = analyzers();
    // The server-wide offer (`managed`'s `forbid.plugins` and `forbid.kinds: analyzers`): a refused
    // plugin's analyzer has no stage. An offer that cannot be read changes nothing this sync.
    const offer = await Effect.runPromise(Effect.result(refusedNow()));
    if (offer._tag === "Failure") {
      log(`finisherd: analysis: stages not synced: the offer is unreadable: ${offer.failure.code}`);
      return;
    }
    const rows = all.filter((r) => r.contribution.stage?.library === true && offer.success(r.plugin.id) === undefined);
    const wanted = new Map(rows.map((r) => [stageNameOf(r.plugin.id, r.contribution.id), r] as const));
    // A library attached since the last sync is a fetch trigger.
    const now = new Set(d.libraries.list().map((l) => l.id));
    for (const id of now) if (!libraries.has(id)) recover(id);
    if ([...now].some((id) => !libraries.has(id))) asked.clear();
    libraries = now;
    for (const name of [...live.keys()]) if (!wanted.has(name)) await unregister(name);
    // A plugin gone (or never there) is a fetch trigger once it is back.
    for (const name of [...asked]) if (!wanted.has(name)) asked.delete(name);
    for (const name of [...refused.keys()]) if (!wanted.has(name)) refused.delete(name);
    const m = all.some((r) => r.models.length > 0) ? d.models() : undefined;
    // Every enabled plugin's models, as all its analyzers name them, staged or not (registering
    // replaces its set): the picker lists them. A set the store refuses waits; the others go on.
    const badSets = new Map<string, unknown>();
    for (const plugin of new Set(all.filter((r) => r.models.length > 0).map((r) => r.plugin.id))) {
      const of = all.filter((r) => r.plugin.id === plugin);
      const refs = new Map(of.flatMap((r) => r.models.map((x) => [x.sha256, x] as const)));
      try {
        m?.register(plugin, of[0]!.plugin.source, [...refs.values()]);
      } catch (e) {
        badSets.set(plugin, [e, `models:${of[0]!.plugin.version}:${[...refs.keys()].sort().join(",")}`]);
      }
    }
    for (const [name, full] of wanted) {
      let row = full;
      let language: string | undefined;
      // No language passed the analyzer's gate yet (Decision 24): no stage, whatever is chosen (review B1).
      if (!listsLanguage(full)) {
        await unregister(name);
        continue;
      }
      if (full.models.length > 0) {
        if (m === undefined) {
          await unregister(name);
          continue;
        }
        const bad = badSets.get(full.plugin.id) as [unknown, string] | undefined;
        if (bad !== undefined) {
          // A model ref the store refuses (`ModelStore.specOf`): this stage waits, the others go on.
          await unregister(name);
          refuse(name, bad[1], bad[0]);
          continue;
        }
        // The chosen subset of a language chosen and ready (Task 29); none: no stage yet.
        const picked = stageSelection(full, { chosen: (p, sha) => m.isChosen(p, sha), ready: (sha) => m.isReady(sha) });
        if (picked === undefined) {
          await unregister(name);
          await fetchFor(full, name, m);
          continue;
        }
        row = picked.row;
        language = picked.language;
        // Another chosen language still downloading (or failed) is asked for too.
        await fetchFor(full, name, m);
      }
      const version = await Effect.runPromise(Effect.result(stageVersionOf(row, d.ort, language)));
      if (version._tag === "Failure") {
        log(`finisherd: analysis: stage ${name} is not registered: ${version.failure.code}`);
        await unregister(name);
        continue;
      }
      const next = specOf(row, name, version.success, language);
      if (live.get(name)?.key === next.key || refused.get(name) === next.key) continue;
      await unregister(name);
      try {
        d.libraries.registerStage(next.spec);
      } catch (e) {
        refuse(name, next.key, e);
        continue;
      }
      refused.delete(name);
      live.set(name, next);
    }
  };

  const sync = (): Promise<void> => {
    if (closed) return Promise.resolve();
    if (running !== undefined) {
      again = true;
      return running;
    }
    running = (async () => {
      try {
        do {
          again = false;
          await once().catch((e: unknown) => log(`finisherd: analysis: library stages: ${toFinError(e).code}`));
        } while (again && !closed);
      } finally {
        running = undefined;
      }
    })();
    return running;
  };

  /** The whole transcript of `artifact`, read page by page (`undefined`: the cache holds it no more). */
  const readTranscript = (artifact: string) =>
    Effect.tryPromise({
      try: async () => {
        const words: Array<{ text: string }> = [];
        const segments: Array<{ words: readonly [number, number] }> = [];
        let language = "und";
        for (let cursor: number | null = 0; cursor !== null; ) {
          const page: TranscriptPage = await Effect.runPromise(d.analyses.page(artifact, cursor, PAGE_BYTES));
          const t = page.transcript as unknown as { language?: string; words?: Array<{ text: string }>; segments?: Array<{ words: [number, number] }> };
          language = t.language ?? language;
          words.push(...(t.words ?? []));
          segments.push(...(t.segments ?? []));
          cursor = page.nextCursor;
        }
        return { language, words, segments };
      },
      catch: toFinError,
    }).pipe(Effect.catchIf((e) => e.code === "ARTIFACT_NOT_FOUND", () => Effect.succeed(undefined)));

  /** One library's transcript writes, one after another (a write, a drop and a recovery of one file never interleave). */
  const queues = new Map<string, Promise<void>>();
  const queued = (library: string, f: () => Promise<unknown>): void => {
    const next = (queues.get(library) ?? Promise.resolve())
      .then(f)
      .then(
        () => {},
        (err: unknown) => log(`finisherd: analysis: transcripts catalog of library ${library}: ${toFinError(err).code}`),
      );
    queues.set(library, next);
    void next.finally(() => queues.get(library) === next && queues.delete(library));
  };

  /** Writes the file's transcript into the `transcripts` extension (a transcript stage's done row). */
  const index = async (e: FileEvent, s: Live): Promise<void> => {
    if (s.row.contribution.artifact !== "transcript" || e.fp === undefined) return;
    const made = await s.runOf(e.fp);
    if (made === undefined) return;
    const t = await Effect.runPromise(readTranscript(made.artifact));
    if (t === undefined) return;
    await Effect.runPromise(writeTranscript(d.indexer, e.library, { fileId: e.fileId, artifact: made.artifact, language: t.language, spans: transcriptSpans(t) }));
  };

  /** A library first seen (at start, an attach): the writes and drops left incomplete there are finished. */
  const recover = (library: string): void =>
    queued(library, () => Effect.runPromise(recoverTranscripts({ indexer: d.indexer, reader: d.reader, read: readTranscript }, library)));

  const onFile = (e: FileEvent): void => {
    if (closed) return;
    if (!libraries.has(e.library)) void sync();
    const s = e.type === "stage" && e.stage !== undefined ? live.get(e.stage) : undefined;
    if (s !== undefined) queued(e.library, () => index(e, s));
    else if (e.type === "missing" || e.type === "changed") queued(e.library, () => Effect.runPromise(dropTranscripts(d.indexer, e.library, [e.fileId])));
  };

  let timer: ReturnType<typeof setInterval> | undefined;
  let modelsWatched = false;
  return {
    async start() {
      subs.push(d.plugins.onChange(() => void sync()));
      subs.push(d.libraries.onFile(onFile));
      const every = d.syncEveryMs ?? STAGE_SYNC_MS;
      if (every > 0) {
        timer = setInterval(() => void sync(), every);
        timer.unref();
      }
      // The model manager is watched once it is open (a server whose analyzers name none never opens it).
      const watchModels = () => {
        if (modelsWatched || closed) return;
        const m = analyzers().some((r) => r.models.length > 0) ? d.models() : undefined;
        if (m === undefined) return;
        modelsWatched = true;
        subs.push(
          m.watch((e) => void ("state" in e && e.state === "ready" && sync())),
          m.onFailed(() => void sync()),
          // A choice made or taken back: the stage's subset moves, a new chosen model is asked for.
          m.onChosen(() => {
            asked.clear();
            void sync();
          }),
        );
      };
      watchModels();
      subs.push(d.plugins.onChange(watchModels));
      await sync();
    },
    sync,
    stageOf: (sha256) => [...live].find(([, s]) => s.row.models.some((m) => m.sha256 === sha256))?.[0],
    registered: () => [...live.keys()],
    close() {
      closed = true;
      if (timer !== undefined) clearInterval(timer);
      for (const s of subs.splice(0)) s();
    },
  };
}
