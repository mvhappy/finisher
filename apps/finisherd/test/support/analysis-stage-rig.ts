// The library stage rig (plan 8C Task 18): the library service over a real engine, the real
// stage pump and catalog threads (`library/support/live.ts`), with the plugin host, the
// `plugin.analyze` kind over a real analysis cache and the 8B probe installed as the analyzer's
// plugin. The `pcm16m` stage is the 5D `test.stage` kind under that name (its rows gate the
// analysis); the media cache's `pcm16m` entries and the model manager are faked. Every process
// here is one this rig's engine started; nothing else is signalled.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { JobView, ModelWatchEvent } from "@finisher/contracts";
import type { EntryMeta, ModelInfo, ModelRef } from "@finisher/core-types";
import { AnalysisCache, mediaVersions } from "@finisher/fin-node";
import { Effect } from "effect";
import { analysesOver } from "../../src/analysis/api.ts";
import { setAnalyzerSource } from "../../src/analysis/choose.ts";
import { analyzerSourceOf } from "../../src/analysis/run-wiring.ts";
import { type AnalysisStages, makeAnalysisStages, type StageModels } from "../../src/analysis/stage.ts";
import { finError } from "../../src/errors.ts";
import type { KindSpec } from "../../src/jobs/kinds.ts";
import { analyzeKind } from "../../src/jobs/kinds/analyze.ts";
import { addLibrary } from "../../src/library/admin.ts";
import type { StageFile, StageSpec } from "../../src/library/api.ts";
import { makePluginHost, type PluginHost } from "../../src/plugins/host/processes.ts";
import { PluginTables } from "../../src/plugins/tables.ts";
import { closeLiveRigs, type LiveRig, liveRig, liveRoots } from "../library/support/live.ts";
import { registerTestStageKind, type Seen, type TestStageKnobs, testStage } from "../library/support/stages.ts";
import { RUN_ANALYZER } from "./analysis-run-rig.ts";
import { ANALYZER, GRANTS, ID, installProbe, MODEL as COLD_MODEL, probeDir, TRANSCRIPT, VERSION, writes } from "./plugin-cold-rig.ts";
import { deadline, poll } from "./hang-guard.ts";

export const ACTOR = { kind: "local", id: "test" } as const;
export const WAIT = 60_000;
export const STAGE = "analyze:test.probe:transcribe";

/** The probe's analyzer as a library stage after `pcm16m`, its defaults writing the transcript. */
export const STAGE_ANALYZER = {
  ...ANALYZER,
  appliesTo: { media: ["audio", "video"], languages: ["en"] },
  // The run rig's: `probe` drives the probe (its script, `sleepMs`), `n` varies the recipe.
  params: RUN_ANALYZER.params,
  defaults: { n: 1, probe: writes() },
  stage: { library: true, default: true, dependsOn: ["pcm16m"] },
};

/**
 * The analyzer's defaults that make each job sleep `ms` first (a job to catch while it runs). With
 * `release`, the sleep ends early once the test called `rig.release(release)`: the job it caught
 * is over, and the next run need not wait.
 */
export const sleeping = (ms: number, release?: string) => ({ n: 1, probe: writes(TRANSCRIPT, { sleepMs: ms, ...(release === undefined ? {} : { release }) }) });

/** A whole `ModelRef` (fin-node's model store refuses one without `purpose`). */
export const MODEL = { ...COLD_MODEL, purpose: "model.vad" };
export const MODEL_B = { ...MODEL, id: "asr", purpose: "model.asr", url: "https://models.example.org/asr.onnx", sha256: "b".repeat(64) };

/** A 16-bit mono PCM WAV of a tone (`seed` changes the bytes, so the fingerprint). */
export function writeWav(path: string, seed: number, frames = 1600): void {
  const rate = 16_000;
  const data = Buffer.alloc(frames * 2);
  for (let i = 0; i < frames; i++) data.writeInt16LE(Math.round(0.5 * Math.sin((2 * Math.PI * (300 + seed * 37) * i) / rate) * 32767), i * 2);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVE", 8);
  h.write("fmt ", 12);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(1, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * 2, 28);
  h.writeUInt16LE(2, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  writeFileSync(path, Buffer.concat([h, data]));
}

/** A current `pcm16m` entry of `fingerprint` (10 s), as 6C's stage leaves one. */
export function pcmEntry(fingerprint: string, decoderClass = "software"): EntryMeta {
  const v = mediaVersions();
  return {
    key: `k-${fingerprint.slice(-8)}-${decoderClass}`,
    fingerprint,
    recipe: "pcm16m",
    recipeVersion: v.recipes["pcm16m"] ?? 0,
    params: { audioVersion: v.audioVersion, rate: 16_000, layout: "mono" },
    renderVersion: v.renderVersion,
    decoderClass: decoderClass as EntryMeta["decoderClass"],
    files: [{ name: "0.f32", bytes: 16_000 * 4 * 10, blake3: "0".repeat(64) } as EntryMeta["files"][number]],
    createdAt: 1,
  };
}

/** The model manager as the stages see it: models land, fail and are asked for on demand. */
export class FakeModels implements StageModels {
  readonly ready = new Set<string>();
  /** Every `need` (what an auto-fetch asks for). */
  readonly asked: Array<{ plugin: string; ids: string[] }> = [];
  readonly #refs = new Map<string, ModelRef>();
  readonly #watchers = new Set<(e: ModelWatchEvent) => void>();
  readonly #failed = new Set<(sha: string) => void>();
  autoFetch = true;
  /** Every model counts as chosen unless a test chooses (8C Task 29): `choose` turns this off. */
  chosenAll = true;
  readonly chosen = new Set<string>();
  readonly #choices = new Set<(plugin: string, sha: string, chosen: boolean) => void>();
  readonly #dir: (sha: string) => string;
  constructor(modelDir: (sha: string) => string) {
    this.#dir = modelDir;
  }
  register(_plugin: string, _source: string, refs: ReadonlyArray<ModelRef>): void {
    for (const r of refs) this.#refs.set(r.sha256, r);
  }
  list(): ModelInfo[] {
    return [...this.#refs.values()].map((r) => ({ id: r.id, sha256: r.sha256, bytes: r.bytes, licence: r.license, plugins: [ID], chosen: this.isChosen(ID, r.sha256), received: 0, ...(this.ready.has(r.sha256) ? { state: "ready" as const } : {}) }));
  }
  isChosen(_plugin: string, sha: string): boolean {
    return this.chosenAll || this.chosen.has(sha);
  }
  isReady(sha: string): boolean {
    return this.ready.has(sha);
  }
  onChosen(f: (plugin: string, sha: string, chosen: boolean) => void): () => void {
    this.#choices.add(f);
    return () => this.#choices.delete(f);
  }
  /** A person's choice (`models.choose`): from now on only chosen models count. */
  choose(sha: string, chosen: boolean): void {
    this.chosenAll = false;
    if (chosen) this.chosen.add(sha);
    else this.chosen.delete(sha);
    for (const f of this.#choices) f(ID, sha, chosen);
  }
  need(plugin: string, ids: ReadonlyArray<string>) {
    return Effect.suspend(() => {
      this.asked.push({ plugin, ids: [...ids] });
      const unchosen = ids.filter((id) => ![...this.#refs.values()].some((r) => r.id === id && this.isChosen(plugin, r.sha256)));
      if (unchosen.length > 0) return Effect.fail(finError("MODEL_MISSING", "not chosen", { models: unchosen }));
      if (!this.autoFetch) return Effect.fail(finError("MODEL_MISSING", "fetching is off", { models: [...ids] }));
      return Effect.succeed({ state: "making" as const, models: [] });
    });
  }
  onFailed(f: (sha: string) => void): () => void {
    this.#failed.add(f);
    return () => this.#failed.delete(f);
  }
  watch(f: (e: ModelWatchEvent) => void): () => void {
    this.#watchers.add(f);
    return () => this.#watchers.delete(f);
  }
  /** A fetch lands: `ready`, its folder made (the analyze kind's `modelDirs`). */
  land(sha: string): void {
    this.ready.add(sha);
    mkdirSync(this.#dir(sha), { recursive: true });
    const r = this.#refs.get(sha);
    for (const w of this.#watchers) w({ event: "state", sha256: sha, id: r?.id ?? sha, bytes: r?.bytes ?? 0, received: r?.bytes ?? 0, state: "ready" });
  }
  fail(sha: string): void {
    this.ready.delete(sha);
    for (const f of this.#failed) f(sha);
  }
}

export interface StageRigOptions {
  readonly analyzers?: ReadonlyArray<Record<string, unknown>>;
  /** The manifest's models (`ModelRef`s; the test ones leave out `purpose`). */
  readonly models?: ReadonlyArray<object>;
  /** Models ready at start (their SHA-256s). */
  readonly ready?: ReadonlyArray<string>;
  /** WAV files at the library root, by name (each its own bytes). */
  readonly files?: ReadonlyArray<string>;
  /** The `pcm16m` stage's knobs per job. */
  readonly pcm16m?: (files: ReadonlyArray<StageFile>) => TestStageKnobs;
  /** The ORT version the host reports. */
  readonly ort?: () => string;
  /** No library at start (`attach` adds one). */
  readonly noLibrary?: boolean;
  /** The media cache's entries of a fingerprint (default: one current `pcm16m` entry). */
  readonly entriesFor?: (fp: string) => ReadonlyArray<EntryMeta>;
  /** The stages' log lines. */
  readonly log?: (message: string) => void;
}

export interface StageRig {
  readonly live: LiveRig;
  readonly host: PluginHost;
  readonly tables: PluginTables;
  readonly models: FakeModels;
  stages: AnalysisStages;
  readonly cache: AnalysisCache;
  readonly serverData: string;
  /** Every spec the stages registered and every name unregistered, in order. */
  readonly registered: StageSpec[];
  readonly unregistered: string[];
  /** The `pcm16m` stage's files per job (fingerprints by name). */
  readonly seen: Seen;
  root: string;
  lib: string;
  /** Adds a library at a new root holding `files`; answers its id. */
  attach(files?: ReadonlyArray<string>, root?: string): Promise<string>;
  /** The fingerprint of `name`, once the `pcm16m` stage saw it. */
  fp(name: string): Promise<string>;
  /** The analyze jobs submitted so far. */
  jobs(): JobView[];
  row(fp: string, lib?: string): Promise<{ state: string; version: string; code?: string; attempts?: number } | undefined>;
  setEnabled(on: boolean): void;
  /** Closes the stages and starts new ones over the same deps (a server restart, as the stages see it). */
  restart(): Promise<AnalysisStages>;
  /** Ends the sleep of every `sleeping(ms, name)` job, running or to come. */
  release(name: string): void;
}

const roots: string[] = [];
const caches: AnalysisCache[] = [];
const undo: Array<() => void> = [];

export async function closeStageRigs(): Promise<void> {
  for (const u of undo.splice(0).reverse()) u();
  await closeLiveRigs();
  for (const c of caches.splice(0)) await c.close();
  for (const d of roots.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}

export async function eventually<A>(f: () => Promise<A | undefined | false> | A | undefined | false, ms = WAIT): Promise<A> {
  const end = deadline(ms);
  const previous = {};
  for (;;) {
    const v = await poll(f, previous);
    if (v !== undefined && v !== false) return v;
    if (Date.now() > end) throw new Error("condition not met in time");
    await new Promise((r) => setTimeout(r, 50));
  }
}

export async function stageRig(o: StageRigOptions = {}): Promise<StageRig> {
  const serverData = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-stage-data-")));
  roots.push(serverData);
  const cache = await AnalysisCache.open(serverData);
  caches.push(cache);
  const analyses = analysesOver(cache, serverData, () => {});
  const modelDir = (sha: string) => join(serverData, "plugins", "models", sha);
  const ortDir = join(realpathSync(mkdtempSync(join(tmpdir(), "fin-fake-ort-"))), `${process.platform}-${process.arch}`);
  roots.push(join(ortDir, ".."));
  mkdirSync(ortDir, { recursive: true });
  writeFileSync(join(ortDir, "libonnxruntime.so"), "not a library");
  const ort = () => ({ dir: ortDir, version: o.ort?.() ?? "1.31.0" });
  let host: PluginHost | undefined;
  let tables: PluginTables | undefined;
  const live = await liveRig({
    serverData,
    register: (k, ctx) => {
      tables = new PluginTables(ctx.control);
      host = makePluginHost({ serverData, control: ctx.control, tables });
      host.register(k);
      k.registerKind(
        analyzeKind({
          serverData,
          host,
          tables,
          analyses: () => analyses,
          ort,
          modelDirs: (models) => Effect.succeed(models.map((m) => ({ id: m.id, dir: modelDir(m.sha256) }))),
          chosen: (p, sha) => models.isChosen(p, sha),
        }) as unknown as KindSpec,
      );
      registerTestStageKind(k);
    },
  });
  host!.bind(live.t.engine);
  undo.push(() => void Effect.runPromise(host!.close()).catch(() => undefined));
  const models = new FakeModels(modelDir);
  for (const sha of o.ready ?? []) {
    models.ready.add(sha);
    mkdirSync(modelDir(sha), { recursive: true });
  }
  const manifest = { contributes: { analyzers: o.analyzers ?? [STAGE_ANALYZER] }, ...(o.models === undefined ? {} : { models: o.models }) };
  installProbe(serverData, tables!, manifest);
  // Its approved permissions: a stage job's rights are `system` ∩ these, library reach only.
  tables!.setGrants(ID, VERSION, [...GRANTS, { perm: "jobs:submit" }].map((g) => JSON.stringify(g)), "console:console", 0);
  undo.push(setAnalyzerSource(analyzerSourceOf({ serverData, tables: tables! })));
  const seen: Seen = [];
  live.svc.registerStage(testStage("pcm16m", { appliesTo: (f) => f.kind === "media", batch: 1, seen, ...(o.pcm16m === undefined ? {} : { knobs: o.pcm16m }) }));
  const registered: StageSpec[] = [];
  const unregistered: string[] = [];
  const libraries = {
    list: () => live.svc.list(),
    onFile: (l: Parameters<typeof live.svc.onFile>[0]) => live.svc.onFile(l),
    registerStage: (s: StageSpec) => {
      registered.push(s);
      live.svc.registerStage(s);
    },
    unregisterStage: (name: string) => {
      unregistered.push(name);
      return live.svc.unregisterStage(name);
    },
  };
  const stageDeps: Parameters<typeof makeAnalysisStages>[0] = {
    libraries,
    indexer: live.catalogs.indexer,
    reader: live.catalogs.reader,
    analyses,
    rightsOf: (invoker, grants) => host!.rightsOf(invoker, grants),
    entriesFor: (fp) => Promise.resolve(o.entriesFor?.(fp) ?? [pcmEntry(fp)]),
    ort,
    models: () => models,
    plugins: { onChange: (f) => tables!.onChange(f) },
    syncEveryMs: 0,
    ...(o.log === undefined ? {} : { log: o.log }),
  };
  const stages = makeAnalysisStages(stageDeps);
  undo.push(() => rig.stages.close());
  const attach = async (files: ReadonlyArray<string> = ["a.wav", "b.wav"], at?: string): Promise<string> => {
    const root = at ?? join(liveRoots(), "lib");
    mkdirSync(root, { recursive: true });
    files.forEach((n, i) => writeWav(join(root, n), i + root.length));
    const { library, job } = await addLibrary(live.svc, { root }, ACTOR);
    const done = await live.t.wait(job!.id, WAIT);
    if (done.state !== "succeeded") throw new Error(`the library scan ended ${done.state}`);
    return library.id;
  };
  const rig: StageRig = {
    live,
    host: host!,
    tables: tables!,
    models,
    stages,
    cache,
    serverData,
    registered,
    unregistered,
    seen,
    root: "",
    lib: "",
    attach,
    fp: (name) => eventually(() => seen.flat().find((f) => f.display === name)?.fp),
    jobs: () => live.t.engine.list({ kind: "plugin.analyze", limit: 500 }).jobs,
    row: async (fp, lib) => {
      const rows = await Effect.runPromise(live.svc.stageStates(fp));
      const r = rows.find((x) => x.stage === STAGE && (lib === undefined || x.library === lib));
      if (r === undefined) return undefined;
      const stored = await Effect.runPromise(live.catalogs.reader.stageRows(r.library, { fps: [fp], stage: STAGE }));
      const at = stored.rows.find((x) => x.version === r.version);
      return { state: r.state, version: r.version, ...(r.code === undefined ? {} : { code: r.code }), ...(at === undefined ? {} : { attempts: at.attempts }) };
    },
    setEnabled: (on) => void tables!.setState(ID, on, on ? "active" : "disabled", Date.now()),
    restart: async () => {
      rig.stages.close();
      rig.stages = makeAnalysisStages(stageDeps);
      await rig.stages.start();
      return rig.stages;
    },
    release: (name) => writeFileSync(join(probeDir(serverData), name), ""),
  };
  if (o.noLibrary !== true) {
    rig.root = join(liveRoots(), "lib");
    rig.lib = await attach(o.files ?? ["a.wav", "b.wav"], rig.root);
  }
  return rig;
}

export { ID, TRANSCRIPT, VERSION, writes };
