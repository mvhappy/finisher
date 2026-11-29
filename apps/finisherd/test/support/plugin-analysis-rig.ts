// The 8C Task 16 host calls over a real plugin host, job engine, analysis cache and media cache
// (`plugin-cold-rig.ts`'s, plus a media cache and the calls' deps): a fake world of projects'
// assets on branches, a fake library catalogue and vetted record (`fingerprintReach`'s evidence
// 2 and 1), and direct calls through the host's `onCall` from any job view (a cold
// `plugin.analyze` job's directory holds an `in/` made here).
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import { SCOPES } from "@finisher/contracts";
import type { JobRights, Permission, Recipe } from "@finisher/core-types";
import { analysisArtifactRef, blake3Hex, MediaCache, mediaPcmPlan, mediaVersions } from "@finisher/fin-node";
import { Effect } from "effect";
import { analysesOver, type AnalysesService } from "../../src/analysis/api.ts";
import { branchNotAllowed } from "../../src/chain/fixes.ts";
import { finError } from "../../src/errors.ts";
import type { CallCtx } from "../../src/jobs/kinds.ts";
import { installedAnalyzers } from "../../src/jobs/kinds/analyze.ts";
import type { AnalysisCallDeps } from "../../src/plugins/host/calls-analysis.ts";
import type { CallDeps } from "../../src/plugins/host/calls.ts";
import { principalClass, sessionRoots } from "../../src/plugins/host/keys.ts";
import { type Invoker, rightsFor } from "../../src/plugins/host/rights.ts";
import { closeColdRigs, type ColdRig, coldRig, ID, PERSON, recipe, VERSION } from "./plugin-cold-rig.ts";

export const P1 = "01project0000000000000000a";
export const P2 = "01project0000000000000000b";
/** The one library of the fake catalogue. */
export const LIBRARY = "01libraryaaaaaaaaaaaaaaaaa";
export const AGENT: JobOwner = { kind: "agent", id: "01agent000000000000000000a" };
/** The 16 kHz mono frames of one 8 MiB chunk. */
export const CHUNK_FRAMES = (8 << 20) / 4;

export interface World {
  /** Assets by project and branch. */
  assets: Record<string, Record<string, Record<string, Record<string, unknown>>>>;
  /** Fingerprints library `LIBRARY`'s catalogue holds (a caller with `library.read` reaches them). */
  catalogue: Set<string>;
  /** `<project>\0<fingerprint>` of files that match their fingerprint now (the live check). */
  files: Set<string>;
  /** The library lists each catalogue check was limited to (`undefined`: every library). */
  asked: Array<ReadonlyArray<string> | undefined>;
  /** `<project>\0<asset>` → the fingerprint a server-side probe recorded. */
  vetted: Map<string, string>;
  /** The invoker now of each owner (absent: revoked). */
  live: (owner: JobOwner) => Invoker | undefined;
}

export interface JobOpts {
  readonly id?: string;
  readonly kind?: string;
  readonly owner?: JobOwner;
  readonly project?: string | null;
  readonly branch?: string;
  readonly grants?: ReadonlyArray<Permission>;
  readonly scopes?: ReadonlyArray<string>;
  readonly priority?: "interactive" | "normal" | "background";
  /** Rights as given, not computed (a hand-made reach). */
  readonly rights?: JobRights;
  /** More params (an analyze run's `recipe`, say). */
  readonly params?: Record<string, unknown>;
}

export type Answer = { ok: true; value: Record<string, unknown> } | { ok: false; error: { code: string; message: string; details: Record<string, unknown> } };

export interface AnalysisRig {
  readonly cold: ColdRig;
  readonly world: World;
  readonly media: MediaCache;
  readonly analyses: AnalysesService;
  /** The calls' deps as served (a test may swap a part with `serve`). */
  readonly deps: CallDeps;
  serve(patch: Partial<AnalysisCallDeps>): void;
  job(o?: JobOpts): JobView;
  /** The `in/` of a cold job (made). */
  inDir(job: JobView): string;
  call(job: JobView, method: string, params: unknown, workerKey?: string): Promise<Answer>;
  /** A committed `pcm16m` entry of `samples` for `fingerprint` (its source codec as given: another decoder class); its key and decoder class. */
  pcm(fingerprint: string, samples: Float32Array): Promise<string>;
  /** The decoder class of the last `pcm` entry made (this build's plan for 16 kHz mono). */
  lastDecoderClass(): string | undefined;
  /** A committed transcript of `fingerprint` (`text` its JSON), serving `projects`; its ref. */
  artifact(fingerprint: string, o?: { text?: string; projects?: string[]; params?: Record<string, unknown>; ort?: string }): Promise<string>;
}

/** A valid transcript of about `bytes` bytes of JSON (`n` words). */
export function bigTranscript(bytes: number): string {
  const words = [];
  const n = Math.ceil(bytes / 88);
  for (let i = 0; i < n; i++) words.push({ text: `w${i}`, startMs: i * 10, endMs: i * 10 + 5, conf: 0.5, timing: "aligned", filler: false });
  return JSON.stringify({ language: "en", models: { asr: "parakeet", aligner: "wav2vec2", corrector: "boundary-start" }, words, segments: [{ startMs: 0, endMs: n * 10, words: [0, n] }], silences: [] });
}

export const TEXT = JSON.stringify({
  language: "en",
  models: { asr: "parakeet", aligner: "wav2vec2", corrector: "boundary-start" },
  words: [{ text: "hello", startMs: 0, endMs: 400, conf: 0.9, timing: "aligned", filler: false }],
  segments: [{ startMs: 0, endMs: 400, words: [0, 1] }],
  silences: [],
});

const opened: MediaCache[] = [];
/** Closes the media caches, then the cold rigs. */
export async function closeAnalysisRigs(): Promise<void> {
  for (const m of opened.splice(0)) await m.close();
  await closeColdRigs();
}

const ALL: Permission[] = [{ perm: "project:read" }, { perm: "media:read" }, { perm: "jobs:submit" }];

export async function analysisRig(o: { manifest?: Record<string, unknown>; chosen?: (plugin: string, sha256: string) => boolean } = {}): Promise<AnalysisRig> {
  const cold = await coldRig(o.manifest === undefined ? {} : { manifest: o.manifest });
  const media = await MediaCache.open(cold.serverData);
  opened.push(media);
  const analyses = analysesOver(cold.cache, cold.serverData, () => {});
  const everyone = (owner: JobOwner): Invoker => ({ ...owner, scopes: [...SCOPES] as never, projects: "*" });
  const world: World = { assets: {}, catalogue: new Set(), files: new Set(), asked: [], vetted: new Map(), live: everyone };
  const analysis: AnalysisCallDeps = {
    analyses: () => analyses,
    media: () => media,
    evidence: {
      vetted: { get: (project, asset) => (world.vetted.has(`${project}\u0000${asset}`) ? ({ fingerprint: world.vetted.get(`${project}\u0000${asset}`) } as never) : undefined) },
      liveMatch: (project, _record, fingerprint) => Effect.succeed(world.files.has(`${project}\u0000${fingerprint}`)),
      catalogued: (principal, fps, only) => {
        world.asked.push(only);
        const reads = (principal.scopes as ReadonlyArray<string>).includes("library.read") && (only === undefined || only.includes(LIBRARY));
        return Effect.succeed(new Set(reads ? fps.filter((f) => world.catalogue.has(f)) : []));
      },
    },
    ort: () => ({ dir: cold.ortDir, version: "1.31.0" }),
    vettedHolds: (project, fingerprint) => [...world.vetted].some(([k, fp]) => k.startsWith(`${project}\u0000`) && fp === fingerprint),
  };
  const deps: { -readonly [K in keyof CallDeps]: CallDeps[K] } = {
    live: (owner) => world.live(owner),
    // An agent's subtree is `main` alone here.
    reach: { subtree: (_p, _root, _project, branch) => (branch === "main" ? Effect.succeed(branch) : Effect.fail(branchNotAllowed("t", branch))) },
    snapshot: (projectId, branch) => Effect.succeed({ rev: 1, project: { assets: world.assets[projectId]?.[branch] ?? {} } }),
    analysis,
    jobs: {
      submit: (owner, spec) => cold.engine.submit(owner, spec),
      analyzersOf: (via) => installedAnalyzers({ serverData: cold.serverData, tables: cold.tables }, via),
      generation: (cls) => cold.host.generations.of(cls),
      ...(o.chosen === undefined ? {} : { chosen: o.chosen }),
    },
  };
  cold.host.serve(deps);
  const roots = sessionRoots(cold.control);
  let ids = 0;
  let outs = 0;
  let lastDecoder: string | undefined;
  const rig: AnalysisRig = {
    cold,
    world,
    media,
    analyses,
    deps,
    serve(patch) {
      deps.analysis = { ...analysis, ...patch };
      cold.host.serve(deps);
    },
    job(j = {}) {
      const owner = j.owner ?? PERSON;
      const cls = principalClass(owner, roots);
      const rights =
        j.rights ??
        rightsFor({
          invoker: { ...owner, scopes: (j.scopes ?? SCOPES) as never, projects: "*" },
          grants: [...(j.grants ?? ALL)],
          class: cls,
          ...(owner.kind === "agent" ? { sessionRoot: "main" } : {}),
          generation: cold.host.generations.of(cls),
        });
      const project = j.project === undefined ? P1 : (j.project ?? undefined);
      return {
        id: j.id ?? `job${++ids}`,
        kind: j.kind ?? "plugin.analyze",
        owner,
        via: { plugin: `${ID}@${VERSION}` },
        rights,
        priority: j.priority ?? "normal",
        ...(project === undefined ? {} : { project }),
        params: { ...(j.branch === undefined ? {} : { branch: j.branch }), ...j.params },
      } as unknown as JobView;
    },
    inDir(job) {
      const dir = join(cold.serverData, "jobs", job.id, "in");
      mkdirSync(dir, { recursive: true });
      return dir;
    },
    async call(job, method, params, workerKey) {
      const ctx: CallCtx = {
        job,
        role: "worker",
        owner: job.owner,
        via: job.via!,
        rights: job.rights as NonNullable<CallCtx["rights"]>,
        workerKey: workerKey ?? cold.host.warmKeyOf(job),
        jobDir: join(cold.serverData, "jobs", job.id),
      };
      const r = await Effect.runPromise(Effect.result(cold.host.calls.onCall(ctx, method, params)));
      if (r._tag === "Success") return { ok: true, value: r.success as Record<string, unknown> };
      const e = r.failure as FinError;
      return { ok: false, error: { code: e.code, message: e.message, details: (e.details ?? {}) as Record<string, unknown> } };
    },
    lastDecoderClass: () => lastDecoder,
    async pcm(fingerprint, samples) {
      const plan = mediaPcmPlan({ fingerprint, recipe: "pcm16m", channels: 1 });
      lastDecoder = plan.decoderClass;
      const v = mediaVersions();
      const out = join(cold.serverData, "jobs", `pcm-out-${++outs}`, "out");
      const dir = join(out, plan.key);
      mkdirSync(dir, { recursive: true });
      const bytes = Buffer.from(samples.buffer, samples.byteOffset, samples.byteLength);
      const files = [];
      for (let i = 0, at = 0; at < bytes.length; i++, at += 8 << 20) {
        const chunk = bytes.subarray(at, at + (8 << 20));
        const name = `chunk-${String(i).padStart(6, "0")}.f32`;
        writeFileSync(join(dir, name), chunk);
        files.push({ name, bytes: chunk.length, blake3: blake3Hex(chunk) });
      }
      const meta = { key: plan.key, fingerprint, recipe: "pcm16m", recipeVersion: v.recipes["pcm16m"], params: { audioVersion: v.audioVersion, rate: 16000, layout: "mono" }, renderVersion: v.renderVersion, decoderClass: plan.decoderClass, files, createdAt: Date.now() };
      writeFileSync(join(dir, "meta.json"), JSON.stringify(meta));
      await media.commit(out, plan.key, []);
      return plan.key;
    },
    async artifact(fingerprint, a = {}) {
      const text = a.text ?? TEXT;
      const base = recipe(fingerprint, a.params ?? {});
      const r: Recipe = a.ort === undefined ? base : { ...base, runtime: { ort: a.ort, provider: "cpu" } };
      const ref = analysisArtifactRef(r, "transcript");
      const outDir = join(cold.serverData, "jobs", `art-out-${++outs}`, "out");
      mkdirSync(outDir, { recursive: true });
      writeFileSync(join(outDir, "artifact.json"), text);
      const bytes = Buffer.from(text);
      await Effect.runPromise(analyses.commit({ outDir, file: "artifact.json", bytes: bytes.length, contentBlake3: blake3Hex(bytes), artifact: ref, recipe: r, durationMs: 10_000_000, projects: a.projects ?? [] }));
      return ref;
    },
  };
  return rig;
}

/** A tone of `frames` 16 kHz samples, each one distinct enough to place. */
export function tone(frames: number): Float32Array {
  const s = new Float32Array(frames);
  for (let i = 0; i < frames; i++) s[i] = ((i * 7919) % 65_521) / 65_521;
  return s;
}

export const unavailable = (): FinError => finError("PLUGIN_RUNTIME_UNAVAILABLE", "no ONNX Runtime", { runtime: "onnxruntime", reason: "notBundled" });
