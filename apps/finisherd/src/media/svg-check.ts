// `media.svgCheck` verdicts (6D Decision 13, owner decision 2026-11-15): usvg's conversion of an SVG
// and its font-family scan run only in a cold, single-use `fin-workers media` job, never in
// finisherd. `asset.probe` runs the cheap pre-pass in-process (fin-node), staging the bytes it read;
// on a cache miss it submits a check over them and waits. The verdict is kept by (fingerprint,
// `RENDER_VERSION`, the SVG stack: `mediaVersions()`), in memory and in `<server-data>/media/svg-checks/`,
// so a re-add is instant; `media.look`'s `prepare` lists the passing ones in `in/svg-checks.json`
// and starts checks for the SVGs it meets without one (their layers are skipped
// `LAYER_UNAVAILABLE {reason: svgUnchecked}` until a retry finds the verdict).
//
// A job's end becomes a verdict (`verdictOf`):
// - the worker's own `SVG_UNSAFE`/`SVG_INVALID` (the pre-pass or the conversion refused it): as is;
// - `WORKER_CRASHED` (an abort, a stack overflow): `SVG_INVALID {reason: crashed}`, unless its
//   stderr says an allocation failed (the worker's address-space limit): `SVG_UNSAFE {reason: memory}`;
// - `WORKER_OOM` (the host's memory limit): `SVG_UNSAFE {reason: memory}`;
// - `WORKER_HUNG`, `JOB_TIMEOUT`, `JOB_STALLED`: `SVG_INVALID {reason: hung}` (not kept: a loaded
//   machine may be to blame, so a re-add checks again);
// - anything else (no media worker, the queue full, cancelled, the wait running out):
//   `SVG_UNCHECKED {reason: workerUnavailable|cancelled|timeout|failed}`, exit 5, retryable, not kept.
import { createHash, randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { FinError, FinErrorData, JobOwner, JobView } from "@finisher/contracts";
import type { RenderManifest, SvgCheckResult, SvgChecked, SvgChecks as SvgChecksFile } from "@finisher/core-types";
import { mediaVersions, probe } from "@finisher/fin-node";
import { Context, Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_SVG_CHECK } from "../jobs/kinds/media.svgCheck.ts";

/** How long `asset.probe` waits for a check: its queue time and its own few seconds. */
export const SVG_CHECK_WAIT_MS = 60_000;
/** Verdicts kept in memory (the rest are read from disk when asked). */
const KEPT = 4096;

/** A verdict: a passing check's answer, or the error a failed one is. */
export type SvgVerdict = { readonly ok: true; readonly result: SvgCheckResult } | { readonly ok: false; readonly error: FinErrorData };

interface StoredVerdict {
  readonly key: string;
  readonly verdict: SvgVerdict;
}

const FIX_INVALID = "export the SVG again from its editor (plain SVG, sizes in px)";
const FIX_UNSAFE =
  "simplify the SVG (fewer nested patterns, masks, filters and text) or export it again from its editor";

function unchecked(fingerprint: string, reason: "workerUnavailable" | "cancelled" | "timeout" | "failed", cause?: FinErrorData): FinError {
  return finError(
    "SVG_UNCHECKED",
    `the SVG could not be checked (${reason})`,
    { fingerprint, reason, ...(cause === undefined ? {} : { cause: cause.code }) },
    "add the SVG again when media workers are available (fin status)",
  );
}

const asError = (e: FinErrorData): FinError => finError(e.code, e.message, e.details, e.fix);

/** The verdict a finished `media.svgCheck` job is, and whether it is kept (`keep: false` for a hang). */
export function verdictOf(job: JobView, fingerprint: string): { readonly verdict: SvgVerdict; readonly keep: boolean } | { readonly unchecked: FinError } {
  if (job.state === "succeeded") return { verdict: { ok: true, result: job.result as SvgCheckResult }, keep: true };
  if (job.state === "cancelled") return { unchecked: unchecked(fingerprint, "cancelled") };
  const e = job.error;
  if (e === undefined) return { unchecked: unchecked(fingerprint, "failed") };
  const fail = (code: "SVG_UNSAFE" | "SVG_INVALID", reason: string, message: string, keep = true) => ({
    verdict: { ok: false as const, error: { code, message, details: { reason, fingerprint, job: job.id, cause: e.code }, fix: code === "SVG_UNSAFE" ? FIX_UNSAFE : FIX_INVALID } },
    keep,
  });
  switch (e.code) {
    case "SVG_UNSAFE":
    case "SVG_INVALID":
      return { verdict: { ok: false, error: { ...e, details: { ...((e.details as object | undefined) ?? {}), fingerprint } } }, keep: true };
    case "WORKER_OOM":
      return fail("SVG_UNSAFE", "memory", "the SVG needs more memory than Finisher gives one SVG");
    case "WORKER_CRASHED": {
      const tail = String((e.details as { stderrTail?: unknown } | undefined)?.stderrTail ?? "");
      return /memory allocation of \d+ bytes failed/.test(tail)
        ? fail("SVG_UNSAFE", "memory", "the SVG needs more memory than Finisher gives one SVG")
        : fail("SVG_INVALID", "crashed", "the SVG crashed the worker that checked it");
    }
    case "WORKER_HUNG":
    case "JOB_TIMEOUT":
    case "JOB_STALLED":
      return fail("SVG_INVALID", "hung", "the SVG took too long to check", false);
    case "WORKER_UNAVAILABLE":
      return { unchecked: unchecked(fingerprint, "workerUnavailable", e) };
    default:
      return { unchecked: unchecked(fingerprint, "failed", e) };
  }
}

export interface SvgCheckDeps {
  readonly serverData: string;
  /** The job engine, once it runs (else `bind` gives it; without one every check is `SVG_UNCHECKED {reason: workerUnavailable}`). */
  readonly engine?: () => Pick<JobEngine, "submit" | "wait"> | undefined;
  readonly owner?: JobOwner;
  readonly log?: (message: string) => void;
}

export interface SvgChecks {
  /** Gives the checks the job engine once it runs (`main.ts`). */
  bind(engine: Pick<JobEngine, "submit" | "wait">): void;
  /** A fresh path for a probe to stage an SVG's bytes at (`probe(path, stage)`); `discard` removes it. */
  stagePath(): string;
  discard(stage: string): Promise<void>;
  /** The staged bytes of a queued check of `fingerprint` (the kind's `prepare`). */
  staged(fingerprint: string): string | undefined;
  /** The verdict for `fingerprint`, whose bytes are staged at `stage`: kept, else checked now. Fails with a failed verdict's error or `SVG_UNCHECKED`. */
  check(fingerprint: string, stage: string): Effect.Effect<SvgCheckResult, FinError>;
  /** The kept passing verdict of `fingerprint`, as a look lists it (never runs a check). */
  passing(fingerprint: string): Promise<SvgChecked | undefined>;
  /** Starts a check of the file at `path` (a project's asset) unless one is kept or running; never fails. */
  ensure(fingerprint: string, path: string): void;
}

/** The server's checks, for `asset.probe` (absent: an SVG probe is `SVG_UNCHECKED {reason: workerUnavailable}`). */
export class SvgChecksTag extends Context.Service<SvgChecksTag, SvgChecks>()("finisherd/SvgChecks") {}

export function makeSvgChecks(deps: SvgCheckDeps): SvgChecks {
  const dir = join(deps.serverData, "media", "svg-checks");
  const stageDir = join(deps.serverData, "tmp", "svg-check");
  const owner: JobOwner = deps.owner ?? { kind: "system", id: "media" };
  const kept = new Map<string, SvgVerdict>();
  const stagedBy = new Map<string, string>();
  const ensuring = new Set<string>();
  let versions: { renderVersion: number; svgStack: string } | undefined;
  let bound: Pick<JobEngine, "submit" | "wait"> | undefined;

  const keyOf = (fingerprint: string): string => {
    versions ??= mediaVersions();
    return JSON.stringify([fingerprint, versions.renderVersion, versions.svgStack]);
  };
  const fileOf = (key: string) => join(dir, `${createHash("sha256").update(key).digest("hex")}.json`);
  const remember = (key: string, v: SvgVerdict) => {
    kept.delete(key);
    kept.set(key, v);
    if (kept.size > KEPT) kept.delete(kept.keys().next().value as string);
  };

  async function lookup(fingerprint: string): Promise<SvgVerdict | undefined> {
    const key = keyOf(fingerprint);
    const hit = kept.get(key);
    if (hit !== undefined) return hit;
    try {
      const stored = JSON.parse(await readFile(fileOf(key), "utf8")) as StoredVerdict;
      if (stored.key !== key) return undefined;
      remember(key, stored.verdict);
      return stored.verdict;
    } catch {
      return undefined;
    }
  }

  async function store(fingerprint: string, v: SvgVerdict): Promise<void> {
    const key = keyOf(fingerprint);
    remember(key, v);
    try {
      await mkdir(dir, { recursive: true, mode: 0o700 });
      const to = fileOf(key);
      const tmp = `${to}.${randomUUID()}.tmp`;
      await writeFile(tmp, JSON.stringify({ key, verdict: v } satisfies StoredVerdict), { mode: 0o600 });
      await rename(tmp, to);
    } catch (e) {
      deps.log?.(`svg check: the verdict for ${fingerprint} was not kept on disk: ${toFinError(e).message}`);
    }
  }

  const settle = (v: SvgVerdict): Effect.Effect<SvgCheckResult, FinError> => (v.ok ? Effect.succeed(v.result) : Effect.fail(asError(v.error)));

  const check = (fingerprint: string, stage: string): Effect.Effect<SvgCheckResult, FinError> =>
    Effect.gen(function* () {
      const known = yield* Effect.promise(() => lookup(fingerprint));
      if (known !== undefined) return yield* settle(known);
      const engine = deps.engine?.() ?? bound;
      if (engine === undefined) return yield* Effect.fail(unchecked(fingerprint, "workerUnavailable"));
      const mine = !stagedBy.has(fingerprint);
      if (mine) stagedBy.set(fingerprint, stage);
      const ran = Effect.gen(function* () {
        const job = yield* engine.submit(owner, { kind: MEDIA_SVG_CHECK, params: { fingerprint }, maxAttempts: 1 });
        const [done] = yield* engine.wait([job.id], { timeoutMs: SVG_CHECK_WAIT_MS });
        return done as JobView;
      }).pipe(
        Effect.catch((e: FinError) =>
          Effect.fail(unchecked(fingerprint, e.code === "WAIT_TIMEOUT" ? "timeout" : "workerUnavailable", { code: e.code, message: e.message, details: e.details })),
        ),
        Effect.ensuring(Effect.sync(() => mine && stagedBy.get(fingerprint) === stage && stagedBy.delete(fingerprint))),
      );
      const done = yield* ran;
      const v = verdictOf(done, fingerprint);
      if ("unchecked" in v) return yield* Effect.fail(v.unchecked);
      if (v.keep) yield* Effect.promise(() => store(fingerprint, v.verdict));
      return yield* settle(v.verdict);
    });

  return {
    bind: (engine) => {
      bound = engine;
    },
    stagePath: () => {
      mkdirSync(stageDir, { recursive: true, mode: 0o700 });
      return join(stageDir, `${randomUUID()}.svg`);
    },
    discard: (stage) => rm(stage, { force: true }).catch(() => undefined),
    staged: (fingerprint) => stagedBy.get(fingerprint),
    check,
    passing: async (fingerprint) => {
      const v = await lookup(fingerprint);
      return v?.ok === true ? { fingerprint, blake3: v.result.blake3, raster: v.result.raster } : undefined;
    },
    ensure: (fingerprint, path) => {
      if (ensuring.has(fingerprint)) return;
      ensuring.add(fingerprint);
      const stage = join(stageDir, `${randomUUID()}.svg`);
      void (async () => {
        try {
          if ((await lookup(fingerprint)) !== undefined) return;
          await mkdir(stageDir, { recursive: true, mode: 0o700 });
          const probed = JSON.parse(await probe(path, stage)) as { kind?: string; fingerprint?: string };
          // The file changed since the manifest was written: the next look meets the new one.
          if (probed.kind !== "svg" || probed.fingerprint !== fingerprint) return;
          await Effect.runPromise(Effect.ignore(check(fingerprint, stage)));
        } catch (e) {
          deps.log?.(`svg check: ${fingerprint} was not checked: ${toFinError(e).message}`);
        } finally {
          ensuring.delete(fingerprint);
          await rm(stage, { force: true }).catch(() => undefined);
        }
      })();
    },
  };
}

/**
 * A look's `in/svg-checks.json` (`prepare`, after the manifest is written into `inDir`): the
 * passing verdicts of the manifest's SVG assets. Each one without a verdict gets a check started
 * from its original (`ensure`); its layer is skipped `svgUnchecked` this time. Without `checks`
 * (a host with no media checks) the list is empty and no SVG is drawn.
 */
export async function writeLookSvgChecks(inDir: string, checks: Pick<SvgChecks, "passing" | "ensure"> | undefined): Promise<void> {
  const listed: SvgChecked[] = [];
  if (checks !== undefined) {
    const manifest = JSON.parse(await readFile(join(inDir, "manifest.json"), "utf8")) as RenderManifest;
    const seen = new Set<string>();
    for (const a of manifest.assets) {
      if (a.kind !== "svg" || seen.has(a.fingerprint)) continue;
      seen.add(a.fingerprint);
      const pass = await checks.passing(a.fingerprint);
      if (pass !== undefined) listed.push(pass);
      else if (a.original != null) checks.ensure(a.fingerprint, a.original.path);
    }
  }
  const file: SvgChecksFile = { version: 1, checks: listed };
  await writeFile(join(inDir, "svg-checks.json"), JSON.stringify(file), { mode: 0o600 });
}
