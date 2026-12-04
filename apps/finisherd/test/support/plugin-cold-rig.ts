// A real plugin host and job engine for cold plugin kinds (8C Task 15): the 8B probe
// (`fixtures/plugins/probe`, which serves cold `test.echo` ops and `plugin.analyze` jobs) installed
// by hand, its manifest extended per test (analyzers, models), the `plugin.analyze` kind over a
// real analysis cache, a fake model store and a fake ONNX Runtime folder. Every process here is
// one this rig's engine started; nothing else is signalled.
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { type FinError, type JobOwner, type JobView, SCOPES } from "@finisher/contracts";
import type { AnalyzeRun, ModelPath, Permission, Recipe } from "@finisher/core-types";
import { AnalysisCache, analysisArtifactRef, blake3Hex } from "@finisher/fin-node";
import { type Clock, Effect, Layer } from "effect";
import { analysesOver } from "../../src/analysis/api.ts";
import { ControlStoreTag, type ControlStore, openControlStore } from "../../src/control/db.ts";
import { crashJobEngineForTest, type JobEngine } from "../../src/jobs/engine.ts";
import { JobEventSinkTag, memorySink } from "../../src/jobs/events.ts";
import type { KindRegistry, KindSpec } from "../../src/jobs/kinds.ts";
import { buildJobEngine } from "../../src/jobs/layer.ts";
import { type AnalyzeKindDeps, analyzeKind } from "../../src/jobs/kinds/analyze.ts";
import { coldPluginKind } from "../../src/plugins/host/cold.ts";
import { keyTmpDir, pluginWarmKey, principalClass, sessionRoots } from "../../src/plugins/host/keys.ts";
import { makePluginHost, type PluginHost } from "../../src/plugins/host/processes.ts";
import { rightsFor } from "../../src/plugins/host/rights.ts";
import { finError } from "../../src/errors.ts";
import { PluginTables } from "../../src/plugins/tables.ts";
import { guardMs } from "./hang-guard.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "..", "fixtures", "plugins", "probe");
export const ID = "@test/probe";
export const VERSION = "1.0.0";
export const PERSON: JobOwner = { kind: "local", id: "local" };
export const SYSTEM: JobOwner = { kind: "system", id: "analysis" };
export const GRANTS: Permission[] = [{ perm: "project:read" }, { perm: "media:read" }];
export const SHA_A = "a".repeat(64);

/** A valid transcript of 10 s. */
export const TRANSCRIPT = JSON.stringify({
  language: "en",
  models: { asr: "parakeet", aligner: "wav2vec2", corrector: "boundary-start" },
  words: [
    { text: "hello", startMs: 0, endMs: 400, conf: 0.9, timing: "aligned", filler: false },
    { text: "world", startMs: 500, endMs: 900, conf: 0.8, timing: "aligned", filler: false },
  ],
  segments: [{ startMs: 0, endMs: 900, words: [0, 2] }],
  silences: [],
});

/** The analyzer contribution the probe's manifest gets (the shape of Task 21's). */
export const ANALYZER = {
  id: "transcribe",
  version: "1.0.0",
  kv: 1,
  artifact: "transcript",
  inputs: { pcm: "pcm16m" },
  appliesTo: { media: ["audio", "video"] },
  params: { type: "object", additionalProperties: false, properties: {} },
  resources: { memoryMiB: 3072, threads: 2 },
};

export const MODEL = { id: "vad", url: "https://models.example.org/vad.onnx", sha256: SHA_A, bytes: 4, license: "MIT" };

export interface RigOptions {
  /** Manifest fields over the probe's (`contributes.analyzers`, `models`). */
  readonly manifest?: Record<string, unknown>;
  /** The analyze kind's model store and runtime, over the rig's fakes. */
  readonly analyze?: Partial<AnalyzeKindDeps>;
  /** Extra kinds (a generic cold `test.echo`). */
  readonly register?: (r: KindRegistry, host: PluginHost, serverData: string) => void;
  /** The engine's clock (a `TestClock` drives its timers and hook bounds); the real one by default. */
  readonly clock?: Clock.Clock;
}

export interface ColdRig {
  readonly serverData: string;
  readonly control: ControlStore;
  readonly engine: JobEngine;
  readonly host: PluginHost;
  readonly tables: PluginTables;
  readonly cache: AnalysisCache;
  /** The fake ONNX Runtime folder and the model folders (`plugins/models/<sha256>/`). */
  readonly ortDir: string;
  modelDir(sha: string): string;
  /** Rights as the host computes them for `owner` (invoker ∩ grants). */
  rightsOf(owner: JobOwner, grants?: ReadonlyArray<Permission>): JobView["rights"];
  submit(kind: string, params: unknown, o?: { owner?: JobOwner; project?: string; grants?: ReadonlyArray<Permission>; priority?: "interactive" | "normal" | "background" }): Promise<JobView>;
  wait(id: string, ms?: number): Promise<JobView>;
  /** What the probe wrote of job `job` into its key's temp (the `observe` op). */
  observed(job: JobView): Record<string, unknown>;
  /** An analyze run of `probe` (its artifact's recipe made from `n`). */
  run(probe: Record<string, unknown>, o?: { n?: number; models?: ModelPath[]; fingerprint?: string; language?: string }): AnalyzeRun;
}

export function recipe(fingerprint: string, params: Record<string, unknown>, models: ReadonlyArray<string> = []): Recipe {
  return {
    // The host qualifies the analyzer by its plugin (17-run, owner decision 2026-11-27).
    spec: { analyzer: `${ID}:transcribe`, analyzerVersion: "1.0.0", models: [...models], params: params as Recipe["spec"]["params"] },
    input: { fingerprint, stream: 0, feed: { recipe: "pcm16m", recipeVersion: 1, renderVersion: 1, audioVersion: 1, decoderClass: "software" } },
    runtime: { ort: "1.31.0", provider: "cpu" },
  };
}

/** The probe's `write` of `text` declaring its true size and hash. */
export const writes = (text = TRANSCRIPT, extra: Record<string, unknown> = {}) => ({ text, blake3: blake3Hex(Buffer.from(text)), ...extra });

const cleanups: Array<() => Promise<void> | void> = [];
/** Closes every rig, each even when one before it fails (none is stranded for a later test); then throws the first failure. */
export async function closeColdRigs(): Promise<void> {
  const failures: unknown[] = [];
  for (const c of cleanups.splice(0).reverse()) await Promise.resolve().then(c).catch((e: unknown) => failures.push(e));
  if (failures.length > 0) throw failures[0];
}

export async function coldRig(opts: RigOptions = {}): Promise<ColdRig> {
  const serverData = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-cold-")));
  const control = openControlStore(serverData, { serverId: "sid-test", checkpoint: false });
  const tables = new PluginTables(control);
  const host = makePluginHost({ serverData, control, tables });
  const cache = await AnalysisCache.open(serverData);
  const analyses = analysesOver(cache, serverData, () => {});
  // A fake ONNX Runtime as `fetch-onnxruntime.mjs` places one.
  // Outside server data, as a packaged runtime is (the `plugin` profile refuses any other read there).
  const ortDir = join(realpathSync(mkdtempSync(join(tmpdir(), "fin-fake-ort-"))), `${process.platform}-${process.arch}`);
  mkdirSync(ortDir, { recursive: true });
  writeFileSync(join(ortDir, "libonnxruntime.so"), "not a library");
  const modelDir = (sha: string) => join(serverData, "plugins", "models", sha);
  const deps: AnalyzeKindDeps = {
    serverData,
    host,
    tables,
    analyses: () => analyses,
    ort: () => ({ dir: ortDir, version: "1.31.0" }),
    modelDirs: (models) =>
      Effect.suspend(() => {
        const missing = models.filter((m) => !existsSync(modelDir(m.sha256)));
        return missing.length > 0 ? Effect.fail(finError("MODEL_MISSING", "a model is not ready", { models: missing.map((m) => m.id) })) : Effect.succeed(models.map((m) => ({ id: m.id, dir: modelDir(m.sha256) })));
      }),
    // Every model is chosen unless a test says otherwise (8C Task 29).
    chosen: () => true,
    ...opts.analyze,
  };
  const engine = await Effect.runPromise(
    buildJobEngine(serverData, {
      testKinds: false,
      cgroups: "off",
      cores: 4,
      timing: { killWaitMs: 2000 },
      ...(opts.clock === undefined ? {} : { clock: opts.clock }),
      register: (r) => {
        host.register(r);
        r.registerKind(analyzeKind(deps) as unknown as KindSpec);
        opts.register?.(r, host, serverData);
      },
    }).pipe(Effect.provide(Layer.mergeAll(Layer.succeed(ControlStoreTag, control), Layer.succeed(JobEventSinkTag, memorySink())))),
  );
  host.bind(engine);
  cleanups.push(async () => {
    if (!crashed.has(engine)) await Effect.runPromise(engine.close());
    await Effect.runPromise(host.close());
    await cache.close();
    await control.close();
    rmSync(serverData, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    rmSync(dirname(ortDir), { recursive: true, force: true });
  });
  installProbe(serverData, tables, opts.manifest);
  const roots = sessionRoots(control);
  const rightsOf = (owner: JobOwner, grants: ReadonlyArray<Permission> = GRANTS) => {
    const cls = principalClass(owner, roots);
    return rightsFor({ invoker: { ...owner, scopes: [...SCOPES] as never, projects: "*" }, grants: [...grants], class: cls, generation: host.generations.of(cls) });
  };
  const rig: ColdRig = {
    serverData,
    control,
    engine,
    host,
    tables,
    cache,
    ortDir,
    modelDir,
    rightsOf,
    submit: (kind, params, o = {}) =>
      Effect.runPromise(
        engine.submit(o.owner ?? PERSON, {
          kind,
          params,
          via: { plugin: `${ID}@${VERSION}` },
          rights: rightsOf(o.owner ?? PERSON, o.grants),
          ...(o.project === undefined ? {} : { project: o.project }),
          ...(o.priority === undefined ? {} : { priority: o.priority }),
        }),
      ),
    async wait(id, ms = 30_000) {
      const [v] = await Effect.runPromise(engine.wait([id], { timeoutMs: guardMs(ms) }));
      return v as JobView;
    },
    observed(job) {
      const key = pluginWarmKey(job, roots, host.generations);
      return JSON.parse(readFileSync(join(keyTmpDir(serverData, key), `observed-${job.id}.json`), "utf8")) as Record<string, unknown>;
    },
    run(probe, o = {}) {
      const models = o.models ?? [];
      // The recipe is the run's own: its params (the probe's script and `n`), models and input.
      const params = { n: o.n ?? 1, probe };
      const base = recipe(o.fingerprint ?? "fp1", params, models.map((m) => m.sha256));
      const r = o.language === undefined ? base : { ...base, input: { ...base.input, language: o.language } };
      const language = o.language === undefined ? {} : { language: o.language };
      return { analyzer: "transcribe", artifact: analysisArtifactRef(r, "transcript"), recipe: r, input: { fingerprint: o.fingerprint ?? "fp1", durationMs: 10_000, ...language }, params, models };
    },
  };
  return rig;
}

/** Engines a test crashed (`crashColdRig`): never closed, as a killed server's is not. */
const crashed = new WeakSet<JobEngine>();

/** `r`'s engine stopped as a killed server's stops (nothing ends, the rows stay as they are). */
export async function crashColdRig(r: ColdRig): Promise<void> {
  crashed.add(r.engine);
  await crashJobEngineForTest(r.engine);
}

/** The next server over a crashed rig's data (`crashColdRig`): its own control store, plugin host and engine with `register`'s kinds, whose start recovers what the crash left. */
export interface Restarted {
  readonly control: ControlStore;
  readonly host: PluginHost;
  readonly tables: PluginTables;
  readonly engine: JobEngine;
  wait(id: string, ms?: number): Promise<JobView>;
}

export async function restartColdRig(r: ColdRig, register: (reg: KindRegistry, host: PluginHost, serverData: string) => void): Promise<Restarted> {
  const { serverData } = r;
  const control = openControlStore(serverData, { serverId: "sid-test", checkpoint: false });
  const tables = new PluginTables(control);
  const host = makePluginHost({ serverData, control, tables });
  const engine = await Effect.runPromise(
    buildJobEngine(serverData, {
      testKinds: false,
      cgroups: "off",
      cores: 4,
      timing: { killWaitMs: 2000 },
      register: (reg) => {
        host.register(reg);
        register(reg, host, serverData);
      },
    }).pipe(Effect.provide(Layer.mergeAll(Layer.succeed(ControlStoreTag, control), Layer.succeed(JobEventSinkTag, memorySink())))),
  );
  host.bind(engine);
  // Run in reverse: closed before the first rig's cleanup removes the data.
  cleanups.push(async () => {
    await Effect.runPromise(engine.close());
    await Effect.runPromise(host.close());
    await control.close();
  });
  return {
    control,
    host,
    tables,
    engine,
    async wait(id, ms = 30_000) {
      const [v] = await Effect.runPromise(engine.wait([id], { timeoutMs: guardMs(ms) }));
      return v as JobView;
    },
  };
}

/** The probe, installed by hand into `serverData`, naming the cold kinds it serves; `manifest` over its own fields. */
const PROBE_DIR = `store/@test/probe/${VERSION}-t`;
/** The installed probe's package folder (what `installProbe` copied the fixture to). */
export const probeDir = (serverData: string): string => join(serverData, "plugins", ...PROBE_DIR.split("/"));

export function installProbe(serverData: string, tables: PluginTables, manifest: Record<string, unknown> = {}): void {
  const dir = PROBE_DIR;
  const full = probeDir(serverData);
  mkdirSync(dirname(full), { recursive: true });
  cpSync(FIXTURE, full, { recursive: true });
  const own = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
  writeFileSync(join(full, "finisher-plugin.json"), JSON.stringify({ ...own, version: VERSION, contributes: { analyzers: [ANALYZER] }, ...manifest }));
  writeFileSync(join(full, "kinds.json"), JSON.stringify([{ kind: "test.echo", version: 1 }, { kind: "plugin.analyze", version: 1 }]));
  tables.addPlugin({ id: ID, version: VERSION, source: "registry", treeHash: "t", dir, kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 });
}

/** A generic cold kind of the `plugin` family over `test.echo` (its params type is the test kinds'). */
export const coldEcho = (r: KindRegistry, host: PluginHost, serverData: string): void =>
  r.registerKind(coldEchoKind(host, serverData));

const coldEchoKind = (host: PluginHost, serverData: string): KindSpec =>
  coldPluginKind({
    kind: "test.echo",
    version: 1,
    timeoutS: 60,
    maxAttempts: 1,
    defaultPriority: "normal",
    jobsRoot: join(serverData, "jobs"),
    contextOf: (job, o) => host.contextOf(job, o),
    onOutput: ({ result }) => Effect.succeed(result),
  }) as unknown as KindSpec;

/**
 * Whether process `pid` has exited: no such process, or a zombie not yet reaped. The job host
 * reaps a group's leader only once the group is released (`closeGroup`, after the attempt's end;
 * `fin-jobhost` `reap_leader`), so a job can be done while its exited worker is still a zombie,
 * which `kill(pid, 0)` alone counts as alive (#997).
 */
export function gone(pid: number): boolean {
  try {
    process.kill(pid, 0);
  } catch (e) {
    return (e as NodeJS.ErrnoException).code === "ESRCH";
  }
  return zombie(pid);
}

/** Whether `pid` is a zombie (exited, its parent has not reaped it); `true` once it has no entry. */
function zombie(pid: number): boolean {
  if (process.platform === "linux") {
    let stat: string;
    try {
      stat = readFileSync(`/proc/${pid}/stat`, "utf8");
    } catch (e) {
      return (e as NodeJS.ErrnoException).code === "ENOENT";
    }
    // `pid (comm) S …`: the state follows the last `)` (a command name may hold one).
    return stat.slice(stat.lastIndexOf(")") + 2).startsWith("Z");
  }
  if (process.platform === "darwin") {
    const ps = spawnSync("ps", ["-o", "stat=", "-p", String(pid)], { encoding: "utf8" });
    return ps.status !== 0 || ps.stdout.trim().startsWith("Z");
  }
  // Windows: a process that exited fails `kill(pid, 0)` (`ESRCH`) above.
  return false;
}

export const sha256 = (s: string) => createHash("sha256").update(s).digest("hex");
export type { FinError };
