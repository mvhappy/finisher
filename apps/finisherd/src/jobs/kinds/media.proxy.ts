// The `media.proxy` kind (6B-1 plan Task 14; sub-project 6 spec §7.1, §3.3): a proxy of one
// source by `fin-workers media`, cold, committed into the media cache.
// - A batch of one item, the fingerprint, so the `proxy540` library stage (5D, whose kinds are
//   batches of fingerprints) and a project's `media.proxy` share it. The source is a project
//   asset (`asset`: `prepare` writes the one-asset manifest and fails `ASSET_CHANGED` when the
//   fingerprint moved) or a library file (`file`: the worker opens it through the catalogue's
//   raw chain and `Expect`). Either way the job reads that one file: a library file is granted as
//   itself, never its library's root (6B-1 Task 18; the opener resolves below an `O_PATH` root,
//   which the worker profile does not need to grant).
// - Priority `background`, `qos: background`; resources `["gpu", "hwenc"]` when the cached
//   capability report names a hardware encoder for the codec, else `["gpu", "cpu"]`
//   (`proxyResources`); memory by the source's display size (Decision 18).
// - Identity (`dedupe`): the cache key (Decision 11). `rememberPoison`: an item that crashes the
//   worker stays failed until its fingerprint or `RENDER_VERSION` changes, i.e. its key.
// - `onSucceeded`: the item's error fails the job with it (so a waiting caller sees the cause,
//   and a poisoned item fails the job `POISON_ITEM`, which `rememberPoison` keeps); otherwise the
//   entry `out/<key>/` is committed by `MediaCache.commit` (rename, then insert) for the project
//   that asked. Other projects with the same content reach it through `serve` on their lookup.
// - `prepare` hands the worker what the capability report left out (`extra.avoid`,
//   `media/avoid.ts`): it decodes and encodes with neither a dropped decoder nor an excluded
//   encoder (the host refuses a codec with no encoder left, `encodeRefusal`).
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { ProxyParams } from "@finisher/core-types";
import type { MediaCache } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, finErrorRaw, toFinError } from "../../errors.ts";
import { avoidExtra } from "../../media/avoid.ts";
import { ORIGINAL_FS } from "../../media/original-fs.ts";
import { mediaBatchMemory } from "../../media/memory.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { currentSandboxStatus } from "../../sandbox/status.ts";
import { jobDirs } from "../files.ts";
import { mkdirSafe } from "../fsafe.ts";
import type { MediaKindRegister } from "./media.look.ts";
import type { KindSpec, PoolName } from "../kinds.ts";
import { mediaCombine, mediaJournal } from "./media.journal.ts";
import { bindInputs, canonicalPaths, INPUT_FILES, libraryRequest, workerLibraryFile } from "../materialiser.ts";
import { memoryCheck } from "../../media/table-memory.ts";

export const MEDIA_PROXY = "media.proxy";

/** The longest a proxy may take: a long source on a slow machine, in software. */
export const PROXY_TIMEOUT_S = 12 * 3600;

export interface ProxyKindDeps {
  readonly serverData: string;
  readonly projects: Pick<ProjectRegistryShape, "onBranch">;
  /** The media cache (`undefined` when it did not open: the commit is then `CACHE_IO`). */
  readonly cache: () => MediaCache | undefined;
  /** The cached `media.capabilities` answer, when there is one. */
  readonly report: () => unknown;
  /** `<server-data>/jobs` (default: `join(serverData, "jobs")`). */
  readonly jobsRoot?: string;
  /** Whether the worker profile is enforced (default: the server's sandbox status). */
  readonly workerConfined?: () => boolean;
}

const workerConfined = (): boolean => currentSandboxStatus().worker.kind === "enforced";

interface EncoderRow {
  readonly codec?: unknown;
  readonly hw?: unknown;
  readonly intraOnly?: unknown;
  readonly intraFps?: unknown;
}

interface CodecRow {
  readonly codec?: unknown;
  readonly encode?: unknown;
  readonly backends?: ReadonlyArray<unknown>;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** The report's codec rows (v2 `codecs[]`; a v1 answer's `codecs.video[]` is still read). */
function codecRows(report: unknown): ReadonlyArray<CodecRow> {
  if (!isObj(report)) return [];
  const c = report.codecs;
  if (Array.isArray(c)) return c.filter(isObj);
  if (isObj(c) && Array.isArray(c.video)) return c.video.filter(isObj);
  return [];
}

/**
 * Whether the report names a hardware encoder for `codec`: v2's `encoders[]` (each passed the
 * probe's test clip, Decision 19), v1's `encode: "hardware"`.
 */
export function hardwareEncoder(report: unknown, codec: string): boolean {
  const encoders = isObj(report) && Array.isArray(report.encoders) ? (report.encoders as ReadonlyArray<EncoderRow>) : undefined;
  if (encoders !== undefined) return encoders.some((e) => isObj(e) && e.codec === codec && e.hw === true);
  return codecRows(report).some((r) => r.codec === codec && r.encode === "hardware");
}

/**
 * Decision 8: a `540` proxy may be all-intra when the hardware encoder it will use (the report's
 * first for the codec: `open_encoder` takes hardware first) encoded the probe's test clip
 * intra-only at ≥ 8× real time (the clip's 30 fps). Not part of the cache key (a follow-up):
 * the measurement is this machine's, so an entry made either way serves its frames alike.
 */
export const INTRA_MIN_FPS = 8 * 30;

export function intraOk(report: unknown, codec: string): boolean {
  const encoders = isObj(report) && Array.isArray(report.encoders) ? (report.encoders as ReadonlyArray<EncoderRow>) : [];
  const first = encoders.find((e) => isObj(e) && e.codec === codec && e.hw === true);
  return first !== undefined && first.intraOnly === true && typeof first.intraFps === "number" && first.intraFps >= INTRA_MIN_FPS;
}

/**
 * The guidance lines (`{code, batch?, fix}`) of the report's rows of `codec` about `direction`,
 * each once: a line names the direction its gap is about (absent: both, as in an answer from
 * before the field), so a decode refusal never shows an encode gap and the other way round.
 */
export function codecGuidance(report: unknown, codec: string, direction: "decode" | "encode"): ReadonlyArray<{ code: string; batch?: string; fix: string }> {
  const out: { code: string; batch?: string; fix: string }[] = [];
  for (const r of codecRows(report)) {
    if (r.codec !== codec || !Array.isArray((r as { guidance?: unknown }).guidance)) continue;
    for (const g of (r as { guidance: ReadonlyArray<unknown> }).guidance) {
      if (!isObj(g) || typeof g.code !== "string" || typeof g.fix !== "string") continue;
      if (g.direction !== undefined && g.direction !== direction) continue;
      if (out.some((o) => o.code === g.code && o.fix === g.fix)) continue;
      out.push({ code: g.code, ...(typeof g.batch === "string" ? { batch: g.batch } : {}), fix: g.fix });
    }
  }
  return out;
}

/**
 * A planning refusal with the report's guidance: `CODEC_UNAVAILABLE {direction: decode}` (no
 * decoder here for the source's codec) gains `details.guidance` (the codec's decode lines) and their
 * first fix (spec §6.2: gaps get guidance).
 */
export function withGuidance(e: FinError, report: unknown, codec: string): FinError {
  const details = isObj(e.details) ? e.details : {};
  if (e.code !== "CODEC_UNAVAILABLE" || details.direction !== "decode") return e;
  const guidance = codecGuidance(report, codec, "decode");
  if (guidance.length === 0) return e;
  return finError(e.code, e.message, { ...details, guidance }, guidance[0]!.fix);
}

/** This OS as the worker's errors name it (Rust's `std::env::consts::OS`: `macos`, `windows`, `linux`). */
export const WORKER_OS: string = ({ darwin: "macos", win32: "windows" } as Record<string, string>)[process.platform] ?? process.platform;

/**
 * An asked-for proxy codec the report has no encoder for (v2 `encoders[]`: those that passed
 * their test clip, and the software ones): `CODEC_UNAVAILABLE {codec, direction: encode, os}`
 * (spec §17, as the worker's own refusal; a proxy asks for no profile) with the codec rows'
 * encode guidance, before any job (6B-1 Task 8 review S1). `undefined` when it has one, or for a v1
 * answer. An encoder the probe left out beside another of the codec that passed is not refused
 * here: the job's `extra.avoid` keeps the worker from opening it (`media/avoid.ts`).
 */
export function encodeRefusal(report: unknown, codec: string): FinError | undefined {
  if (!isObj(report) || !Array.isArray(report.encoders)) return undefined;
  if (report.encoders.some((e: unknown) => isObj(e) && e.codec === codec)) return undefined;
  const guidance = codecGuidance(report, codec, "encode");
  const fix = guidance[0]?.fix ?? "see `fin media caps` for what this machine encodes; the codec plugin adds more";
  return finError("CODEC_UNAVAILABLE", `no ${codec} encoder on this machine`, { codec, direction: "encode", os: WORKER_OS, ...(guidance.length === 0 ? {} : { guidance }) }, fix);
}

/** Decision 5: H.264 where a hardware encoder makes it, else AV1 (SVT-AV1). */
export function proxyCodec(report: unknown): "h264" | "av1" {
  return hardwareEncoder(report, "h264") ? "h264" : "av1";
}

/** The kind's pools: `hwenc` for a hardware encoder of the codec, else `cpu`; the GPU scales either way. */
export function proxyResources(report: unknown, codec: string): ReadonlyArray<PoolName> {
  return hardwareEncoder(report, codec) ? ["gpu", "hwenc"] : ["gpu", "cpu"];
}

/** The backends the report lists for decoding `codec`, in the order they are tried (v2: decode rows; v1: the row's list). */
export function decodersOf(report: unknown, codec: string): string[] {
  const out: string[] = [];
  for (const r of codecRows(report)) {
    if (r.codec !== codec) continue;
    for (const b of r.backends ?? []) {
      const name = typeof b === "string" ? b : isObj(b) && b.direction === "decode" && typeof b.name === "string" ? b.name : undefined;
      if (name !== undefined && !out.includes(name)) out.push(name);
    }
  }
  return out;
}

/** `["media.proxy", key]`: one job per cache entry (per owner, 5C-2 Decision 7). */
export function proxyDedupe(p: ProxyParams): string {
  return JSON.stringify([MEDIA_PROXY, p.key]);
}

const invalid = (field: string, why: string): FinError =>
  finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "ask for a proxy through media.proxy or the proxy540 stage");


// `ignoreBOM`: a name may begin with U+FEFF; stripping it would name (and grant) a sibling.
const UTF8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

/**
 * One raw component as a path component; `undefined` when it is not UTF-8 (this process cannot
 * name it), `null` when it is no component at all (empty, `.`, `..`, a `/` or NUL).
 */
function component(b64: unknown): string | null | undefined {
  if (typeof b64 !== "string") return null;
  const bytes = Buffer.from(b64, "base64");
  if (bytes.includes(0) || bytes.includes(0x2f)) return null;
  let c: string;
  try {
    c = UTF8.decode(bytes);
  } catch {
    return undefined;
  }
  return c === "" || c === "." || c === ".." ? null : c;
}

/**
 * What a library file's proxy reads (6B-1 Task 18): the file at its raw chain below the
 * (canonical) root, when it is a regular file there now with no link on the way; else nothing
 * (the worker's open then fails and is reported). A chain this process cannot name (a component
 * that is not UTF-8) is granted nothing: grants are UTF-8 paths, and granting an ancestor
 * instead would let the job read its siblings (fail closed; the worker reports the open).
 */
export async function libraryFileReads(file: { readonly root: string; readonly rel: unknown }): Promise<string[]> {
  const [root] = await canonicalPaths([file.root]);
  if (root === undefined) return [];
  const raw = (file.rel as { components?: unknown } | null | undefined)?.components;
  if (!Array.isArray(raw) || raw.length === 0) return [];
  const names = raw.map(component);
  if (!names.every((n): n is string => typeof n === "string")) return [];
  const path = join(root, ...names);
  try {
    // No link anywhere below the root (the opener refuses one; a grant would follow it).
    const st = await ORIGINAL_FS.lstat(path);
    return st.isFile() && (await ORIGINAL_FS.realpath(path)) === path ? [path] : [];
  } catch (e) {
    // A stalled or busy mount (#218) is the job's failure, not a file to leave out.
    if (toFinError(e).code === "MEDIA_BUSY") throw e;
    return [];
  }
}

/**
 * Whether a library file's raw chain has a component this process cannot name (not UTF-8).
 * Under an enforced worker profile such a file cannot be granted, so its proxy fails up front.
 */
export function unnameable(rel: unknown): boolean {
  const raw = (rel as { components?: unknown } | null | undefined)?.components;
  return Array.isArray(raw) && raw.map(component).includes(undefined);
}

/** `INVALID_PATH` for a library file the worker sandbox cannot grant (deterministic: no retry helps). */
export const unnameableError = (): FinError =>
  finError(
    "INVALID_PATH",
    "the file's name is not UTF-8, so the confined media worker cannot be granted it",
    { reason: "notUtf8" },
    "rename the file (or a folder above it) to a UTF-8 name; the library picks the new name up",
  );


/**
 * The item's error, which fails the job, or `undefined` for its `ProxyResult`. A worker's error
 * carries its guidance in `details.fix` (fin-workers' `job_error`): it becomes the error's `fix`.
 */
export function outcomeOf(items: ReadonlyMap<string, { readonly value?: unknown } | { readonly error: FinError }>, fp: string): FinError | undefined {
  const o = items.get(fp);
  if (o === undefined) return finError("JOB_FAILED", "the worker answered nothing for the proxy", { item: fp });
  if (!("error" in o)) return undefined;
  const e = o.error;
  const details = e.details as { fix?: unknown } | null | undefined;
  if (e.fix !== undefined || typeof details?.fix !== "string") return e;
  const { fix, ...rest } = details as { fix: string };
  return finErrorRaw(e.code, e.message, rest, fix);
}

/** `media.proxy` v1. */
export function mediaProxyKind(deps: ProxyKindDeps): KindSpec<ProxyParams, unknown> {
  const root = deps.jobsRoot ?? join(deps.serverData, "jobs");
  return {
    kind: MEDIA_PROXY,
    version: 1,
    family: "media",
    scopes: ["project.read"],
    resources: (p) => proxyResources(deps.report(), p.codec),
    warm: false,
    defaultPriority: "background",
    qos: "background",
    timeoutS: PROXY_TIMEOUT_S,
    stallS: 600,
    maxAttempts: 2,
    batch: { items: (p) => [p.fingerprint], restrict: (p) => p, combine: mediaCombine },
    journal: mediaJournal,
    dedupe: proxyDedupe,
    rememberPoison: true,
    memory: (p) => mediaBatchMemory(p.display ?? undefined),
    // A frame reader, its table copied, then an audio reader of the original (`proxy.rs`).
    memoryCheck: memoryCheck("media.proxy", { frames: 1, audio: 1, copies: 1 }),
    files: (p) => [...(p.asset == null ? [] : [{ name: "in/manifest.json", mode: "read" as const }]), ...INPUT_FILES, { name: "out/", mode: "write" as const }],
    // A library file's root and catalogue facts are the host's (the materialiser binds them):
    // never the worker's (#327, #654).
    workerParams: (p) => (p.file == null ? p : { ...p, file: workerLibraryFile(p.file) }),
    prepare: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        if (p.file != null) {
          if (unnameable(p.file.rel) && (deps.workerConfined ?? workerConfined)()) return yield* Effect.fail(unnameableError());
          // The grant is the file alone, never its library's root (6B-1 Task 18).
          const file = p.file;
          yield* bindInputs(ctx, libraryRequest(file, (root) => libraryFileReads({ root, rel: file.rel })));
          return { extra: { ...avoidExtra(deps.report()) } };
        }
        if (p.projectId == null) return yield* Effect.fail(invalid("projectId", "required for an asset"));
        if (p.asset == null) return yield* Effect.fail(invalid("asset", "required"));
        const dirs = jobDirs(root, ctx.job.id);
        yield* Effect.tryPromise({ try: () => mkdirSafe(dirs.job, "in"), catch: toFinError });
        // The roots the prepare resolved under, for the materialiser (#327).
        let roots: string | undefined;
        const done = yield* deps.projects.onBranch<{ rev: number; fingerprint: string; legacy: Readonly<Record<string, string>> }>(p.projectId, p.branch ?? "main", (engine, branch, r) =>
          ((roots = r), engine.prepareAssetJob(branch, p.asset!, join(dirs.job, "in"))),
        );
        if (done.fingerprint !== p.fingerprint) {
          return yield* Effect.fail(finError("ASSET_CHANGED", `asset ${p.asset} changed since the proxy was asked for`, { asset: p.asset, reason: "fingerprint" }, "ask for the proxy again"));
        }
        yield* bindInputs(ctx, { projectId: p.projectId, ...(roots === undefined ? {} : { roots }), legacy: done.legacy });
        return { extra: { rev: done.rev, ...avoidExtra(deps.report()) } };
      }),
    onSucceeded: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        const failed = outcomeOf(ctx.items, p.fingerprint);
        if (failed !== undefined) return yield* Effect.fail(failed);
        const cache = deps.cache();
        if (cache === undefined) {
          return yield* Effect.fail(finError("CACHE_IO", "the media cache is not open", { reason: "io" }, "check the volume that holds the server data, then restart finisherd"));
        }
        const out = join(jobDirs(root, ctx.job.id).job, "out");
        yield* Effect.tryPromise({ try: () => cache.commit(out, p.key, p.projectId == null ? [] : [p.projectId]), catch: toFinError });
        return ctx.result;
      }),
  };
}

/** Registers the kind given `projects.onBranch` and `proxy` (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry, deps) => {
  const { onBranch } = deps.projects;
  if (onBranch !== undefined && deps.proxy !== undefined) registry.registerKind(mediaProxyKind({ ...deps, ...deps.proxy, projects: { onBranch } }));
};
