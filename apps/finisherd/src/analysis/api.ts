// The analysis cache in finisherd (plan 8C Task 14; pl §8.1): fin-node's `AnalysisCache` at
// `<server-data>/cache/analysis/`, opened once per server run, and the in-process `Analyses`
// service every analysis caller uses (the cold `analyze` kind's commit, the host calls
// `analysis.get|find`, the RPCs, the library stage; Tasks 15–18 wire it):
// - `commit(args)`: the checked commit of an exited job's output (Decision 14; fin-node);
// - `get(ref, projectId?)` / `find(fingerprint, kind, {runtime?, projectId?})`: with a project,
//   only an artifact that serves it (reach); without, the host's own read;
// - `serve(projectId, ref)`: the artifact now serves the project (a hit the project reached);
// - `pin(holder, refs)`: `job:<id>` for a running job's inputs, `project:<id>` for the artifacts
//   an open project's captions cite (only those that serve it, #728 O3); the hold's `release`
//   drops them. Holds of one holder are
//   counted per ref, so a release never drops what another live hold still needs. Pins never
//   outlive a run (after a restart, or an index rebuilt at open, callers pin and `serve` again);
// - `page`, `marks`, `listing`: the read side (8C Task 17, `rpc.ts`), on an entry the caller
//   found by reach first; nothing touched;
// - `status()`, `gc(toGiB?)`, and the cap `analysis.cacheMaxGiB` in `settings.json` (default
//   2 GiB), re-read every 10 minutes when eviction also runs (fin-node evicts after each commit).
// A cache that cannot open does not stop the server: it is logged and every call answers that
// open's `CACHE_IO` until the next start (artifacts are regenerable).
import { readFileSync } from "node:fs";
import type { FinError } from "@finisher/contracts";
import {
  AnalysisCache,
  type AnalysisCacheStatus,
  type AnalysisCommitArgs,
  type AnalysisCommitted,
  type AnalysisEntry,
  type AnalysisGcResult,
  type TranscriptMarks,
  type TranscriptPage,
} from "@finisher/fin-node";
import type { ArtifactKind, RuntimeClass } from "@finisher/core-types";
import { Context, Effect, type Scope } from "effect";
import { settingsPath } from "../config.ts";
import { attempt, finError } from "../errors.ts";

export const GIB = 2 ** 30;

/** The cap without `analysis.cacheMaxGiB` (plan 8C Task 14). */
export const DEFAULT_CACHE_GIB = 2;

/** How often the cap is re-read and the cache evicted down to it. */
export const EVICT_EVERY_MS = 10 * 60_000;

/** A set of pins; `release` drops them (once). */
export interface AnalysisHold {
  release(): void;
}

export interface AnalysesService {
  /** Undefined when the cache did not open at start. */
  readonly cache: AnalysisCache | undefined;
  readonly commit: (args: AnalysisCommitArgs) => Effect.Effect<AnalysisCommitted, FinError>;
  readonly get: (ref: string, projectId?: string) => Effect.Effect<AnalysisEntry | undefined, FinError>;
  readonly find: (
    fingerprint: string,
    kind: ArtifactKind,
    options?: { readonly runtime?: RuntimeClass; readonly projectId?: string },
  ) => Effect.Effect<AnalysisEntry | undefined, FinError>;
  /** Whether there was such an artifact (it now serves `projectId`). */
  readonly serve: (projectId: string, ref: string) => Effect.Effect<boolean, FinError>;
  /** Pins each of `refs` that is cached for `holder` (`job:<id>`, `project:<id>`). */
  readonly pin: (holder: string, refs: ReadonlyArray<string>) => Effect.Effect<AnalysisHold, FinError>;
  readonly status: () => Effect.Effect<AnalysisCacheStatus, FinError>;
  /** The page of transcript `ref` from word `cursor` within `maxBytes`, `expect` checked (fin-node's `transcriptPage`). */
  readonly page: (ref: string, cursor: number, maxBytes: number, expect?: string) => Effect.Effect<TranscriptPage, FinError>;
  /** fin-core's marks of transcript `ref` (fin-node's `transcriptMarks`). */
  readonly marks: (ref: string, set: string, fromMs: number, toMs: number, maxMarks: number) => Effect.Effect<TranscriptMarks, FinError>;
  /** The newest entry of each kind of `fingerprints`, and the entries serving `projectId` (`served`), untouched. */
  readonly listing: (fingerprints: ReadonlyArray<string>, projectId?: string) => Effect.Effect<ReadonlyArray<AnalysisEntry & { served: boolean }>, FinError>;
  /** Evicts down to the cap, or to `toGiB` when lower. */
  readonly gc: (toGiB?: number) => Effect.Effect<AnalysisGcResult, FinError>;
  /** The timer's work: the cap from `settings.json` (kept when the file is unusable), then eviction. */
  readonly tick: () => Promise<void>;
}

export class AnalysesTag extends Context.Service<AnalysesTag, AnalysesService>()("finisherd/Analyses") {}

/**
 * `settings.json` `analysis.cacheMaxGiB`: the analysis cache's cap in GiB, a number above 0
 * (fractions allowed). Absent (or no file): undefined, and the cache uses 2 GiB. A present file
 * that cannot be used, or a value that is not a positive number, is `error`.
 */
export function readAnalysisSettings(serverData: string): { cacheMaxGiB?: number; error?: string } {
  let raw: unknown;
  try {
    raw = JSON.parse(readFileSync(settingsPath(serverData), "utf8"));
  } catch (e) {
    return (e as { code?: unknown }).code === "ENOENT" ? {} : { error: (e as Error).message ?? String(e) };
  }
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) return { error: "settings must be a JSON object" };
  const analysis = (raw as { analysis?: unknown }).analysis;
  if (analysis === undefined) return {};
  if (analysis === null || typeof analysis !== "object" || Array.isArray(analysis)) return { error: "analysis must be an object" };
  const gib = (analysis as { cacheMaxGiB?: unknown }).cacheMaxGiB;
  if (gib === undefined) return {};
  if (typeof gib !== "number" || !Number.isFinite(gib) || gib <= 0) return { error: "analysis.cacheMaxGiB must be a number of GiB above 0" };
  return { cacheMaxGiB: gib };
}

/** The cap in bytes; `null` for the default; `undefined` when the setting is unusable. */
export function analysisCapFromSettings(serverData: string): number | null | undefined {
  const read = readAnalysisSettings(serverData);
  if (read.error !== undefined) return undefined;
  if (read.cacheMaxGiB === undefined) return null;
  const bytes = Math.floor(read.cacheMaxGiB * GIB);
  return Number.isSafeInteger(bytes) ? bytes : undefined;
}

function unavailable(failure: FinError): AnalysesService {
  return {
    cache: undefined,
    tick: async () => {},
    commit: () => Effect.fail(failure),
    get: () => Effect.fail(failure),
    find: () => Effect.fail(failure),
    serve: () => Effect.fail(failure),
    pin: () => Effect.fail(failure),
    status: () => Effect.fail(failure),
    page: () => Effect.fail(failure),
    marks: () => Effect.fail(failure),
    listing: () => Effect.fail(failure),
    gc: () => Effect.fail(failure),
  };
}

/** The service over an open cache (no timer; `makeAnalyses` adds it). */
export function analysesOver(cache: AnalysisCache, serverData: string, log: (message: string) => void = () => {}): AnalysesService {
  // The cache keeps one pin row per (ref, holder), not a count, so holds of one holder are
  // counted here. Every take pins (idempotent: INSERT OR IGNORE), so a row dropped meanwhile
  // (an entry whose file went, then committed again) is pinned again; a take counts only once its
  // pin succeeded, and is `pending` until then. The last release unpins only when nothing is held
  // or pending, so it never removes the row an in-flight take is about to count. The cache thread
  // runs calls in order: an unpin queued after a pin undoes it, a pin queued after an unpin wins.
  const holds = new Map<string, { held: number; pending: number }>();
  const key = (holder: string, ref: string) => `${holder}\u0000${ref}`;
  const slot = (holder: string, ref: string) => {
    const k = key(holder, ref);
    let s = holds.get(k);
    if (s === undefined) {
      s = { held: 0, pending: 0 };
      holds.set(k, s);
    }
    return s;
  };
  const settle = (holder: string, ref: string, unpin: boolean) => {
    const s = slot(holder, ref);
    if (s.held + s.pending > 0) return;
    holds.delete(key(holder, ref));
    if (unpin) void cache.unpin(ref, holder).catch(() => undefined);
  };
  const drop = (holder: string, ref: string) => {
    const s = slot(holder, ref);
    s.held -= 1;
    settle(holder, ref, true);
  };
  const take = async (holder: string, ref: string): Promise<boolean> => {
    const s = slot(holder, ref);
    s.pending += 1;
    let pinned = false;
    try {
      pinned = await cache.pin(ref, holder);
    } finally {
      s.pending -= 1;
      if (pinned) s.held += 1;
      // Nothing held and nothing pending: no hold needs the row (if a pin made one, it goes).
      else settle(holder, ref, false);
    }
    return pinned;
  };
  const tick = async () => {
    const next = analysisCapFromSettings(serverData);
    try {
      if (next !== undefined) await cache.setCap(next ?? undefined);
      else await cache.gc();
    } catch (e) {
      log(`finisherd: analysis cache: eviction failed (${(e as { code?: string }).code ?? String(e)})`);
    }
  };
  return {
    cache,
    tick,
    commit: (args) => attempt(() => cache.commit(args)),
    get: (ref, projectId) => attempt(async () => (await cache.get(ref, projectId)) ?? undefined),
    find: (fingerprint, kind, options) => attempt(async () => (await cache.find(fingerprint, kind, options)) ?? undefined),
    serve: (projectId, ref) => attempt(() => cache.serve(projectId, ref)),
    pin: (holder, refs) =>
      attempt(async () => {
        const pinned: string[] = [];
        let held = true;
        const release = () => {
          if (!held) return;
          held = false;
          for (const ref of pinned) drop(holder, ref);
        };
        try {
          // A project's hold takes only what serves that project (#728 O3): a caption may cite any
          // well-formed ref, and an unreached one must not keep another project's artifact alive.
          const project = holder.startsWith("project:") ? holder.slice("project:".length) : undefined;
          for (const ref of new Set(refs)) {
            if (project !== undefined && (await cache.get(ref, project)) == null) continue;
            if (await take(holder, ref)) pinned.push(ref);
          }
        } catch (e) {
          release();
          throw e;
        }
        return { release };
      }),
    status: () => attempt(() => cache.status()),
    page: (ref, cursor, maxBytes, expect) => attempt(() => cache.transcriptPage(ref, cursor, maxBytes, expect)),
    marks: (ref, set, fromMs, toMs, maxMarks) => attempt(() => cache.transcriptMarks(ref, set, fromMs, toMs, maxMarks)),
    listing: (fingerprints, projectId) => attempt(() => cache.listing(fingerprints, projectId)),
    gc: (toGiB) =>
      toGiB !== undefined && !(Number.isFinite(toGiB) && toGiB >= 0)
        ? Effect.fail(finError("INVALID_REQUEST", "toGiB is a number of GiB, 0 or more", { field: "toGiB", reason: "analysisCache" }))
        : attempt(() => cache.gc(toGiB === undefined ? undefined : Math.floor(toGiB * GIB))),
  };
}

export interface AnalysesOptions {
  readonly everyMs?: number;
  readonly log?: (message: string) => void;
}

/**
 * Opens the cache with the cap of `settings.json` and starts the eviction timer (both closed with
 * the scope). A cache that does not open is logged and the service answers `CACHE_IO` (never fails).
 */
export function makeAnalyses(serverData: string, options: AnalysesOptions = {}): Effect.Effect<AnalysesService, never, Scope.Scope> {
  const log = options.log ?? (() => {});
  return Effect.gen(function* () {
    const cap = analysisCapFromSettings(serverData);
    if (cap === undefined) log("finisherd: analysis cache: settings.json analysis.cacheMaxGiB is unusable; using the default cap");
    const opened = yield* Effect.result(attempt(() => AnalysisCache.open(serverData, cap ?? undefined)));
    if (opened._tag === "Failure") {
      const e = opened.failure;
      log(`finisherd: analysis cache: unavailable (${e.code}: ${e.message}); analysis answers CACHE_IO until the next start`);
      return unavailable(
        e.code === "CACHE_IO"
          ? e
          : finError("CACHE_IO", `the analysis cache did not open at start: ${e.message}`, { reason: "io", cache: "analysis" }, "check the volume that holds the server data, then restart finisherd"),
      );
    }
    const cache = opened.success;
    yield* Effect.addFinalizer(() => Effect.promise(() => cache.close().catch(() => undefined)));
    const report = cache.openReport();
    for (const w of report.warnings) log(`finisherd: analysis cache: ${w}`);
    if (report.adopted + report.deleted + report.dropped > 0 || report.indexReplaced) {
      log(`finisherd: analysis cache: adopted ${report.adopted}, deleted ${report.deleted}, dropped ${report.dropped}${report.indexReplaced ? ", index rebuilt" : ""}`);
    }
    const service = analysesOver(cache, serverData, log);
    yield* Effect.acquireRelease(
      Effect.sync(() => {
        const timer = setInterval(() => void service.tick(), options.everyMs ?? EVICT_EVERY_MS);
        timer.unref();
        return timer;
      }),
      (timer) => Effect.sync(() => clearInterval(timer)),
    );
    return service;
  });
}
