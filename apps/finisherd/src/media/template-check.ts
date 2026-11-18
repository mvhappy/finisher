// `media.templateCheck` verdicts (6D Decisions 17 and 27, spec §11.1): a Lottie template is loaded
// by thorvg only in a cold, single-use `fin-workers media` job before anything commits it, never
// in finisherd (fin-node links no thorvg). `asset.probe` stages the bytes the probe read and
// submits a check on a cache miss, then waits; the commit gate (`template-gate.ts`) does the same
// for an `asset.add` of kind `lottieTemplate` from a client. The verdict is kept by (the staged
// bytes' BLAKE3, `RENDER_VERSION`, the thorvg linked: `mediaVersions().templateStack`, the kind's
// version, and the host's memory policy), in memory and in `<server-data>/media/template-checks/`
// (`verdict-store.ts`, pruned to `TEMPLATE_VERDICTS_KEPT` files), so a re-add is instant.
// The BLAKE3 is of the whole file as the probe staged it (fin-node's `stagedBlake3`; 6D Decision
// 29, owner 2026-11-17), never the probe's fingerprint, which samples a file of 192 KiB or more:
// two templates sharing a fingerprint are each checked. The job's params carry it, its `dedupe`
// is it, and the worker refuses an input of another BLAKE3, so a verdict is of the bytes it names.
//
// A job's end becomes a verdict (`templateVerdictOf`), as `media.svgCheck`'s (`svg-check.ts`):
// - the worker's own `TEMPLATE_INVALID` (the reader, thorvg's load, its slots, a frame): as is;
//   its `MEDIA_LIMIT` (the frame's budget): `TEMPLATE_INVALID {reason: memory}`;
// - `WORKER_CRASHED` by what a file can make the worker die of (`crashOf`: `abrt`, `segv`, and
//   their NTSTATUS on Windows): `TEMPLATE_INVALID {reason: crashed}`, or `{reason: memory}` when
//   its stderr says an allocation failed (the worker's address-space limit); any other crash:
//   `TEMPLATE_UNCHECKED {reason: interrupted}`, not kept;
// - `WORKER_OOM`: `TEMPLATE_INVALID {reason: memory}`, kept unless the job host's sampler
//   decided it (`details.sampled`);
// - `WORKER_HUNG`, `JOB_TIMEOUT`, `JOB_STALLED`: `TEMPLATE_INVALID {reason: hung}`, not kept (a
//   loaded machine may be to blame, so a re-add checks again);
// - anything else (no media worker, the queue full, cancelled, the wait running out):
//   `TEMPLATE_UNCHECKED {reason: workerUnavailable|cancelled|timeout|failed}`, exit 5, retryable,
//   not kept.
// A pass is kept, except under the `sampled` memory policy (macOS) when the worker's own peak
// (`peakRssBytes`) passed half the sampler's limit, as the SVG check's.
// Unlike SVGs, looks never wait for a template's verdict: a template that crashes a render fails
// only that job (5C's poison handling), and records from sync are never re-checked (Decision 27).
import { randomUUID } from "node:crypto";
import { mkdirSync, rmSync } from "node:fs";
import { rm } from "node:fs/promises";
import { join } from "node:path";
import type { FinError, FinErrorData, JobOwner, JobView } from "@finisher/contracts";
import type { TemplateCheckResult } from "@finisher/core-types";
import { BUDGETS } from "@finisher/contracts/budgets";
import { mediaVersions, stagedBlake3 } from "@finisher/fin-node";
import { Context, Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import { MEDIA_TEMPLATE_CHECK, MEDIA_TEMPLATE_CHECK_VERSION, TEMPLATE_CHECK_MEMORY } from "../jobs/kinds/media.templateCheck.ts";
import { type Deadline, deadlineIn, waitLeft } from "./deadline.ts";
import { type CheckEngine, memoryPolicy } from "./svg-check.ts";
import { crashOf, makeVerdictStore } from "./verdict-store.ts";

/**
 * How long a probe or a commit waits for its checks, as one deadline over every run (a second
 * run after a lost staging, every template a commit adds; `deadline.ts`): the budget table's
 * `serverWaitMs.svgCheck`, the wait `fin` holds `asset.probe` and a `tx.commit` adding a template
 * for (`crates/fin/src/budget.rs`, `held`). A probe is of one kind, so never both checks.
 */
export const TEMPLATE_CHECK_WAIT_MS = BUDGETS.serverWaitMs.svgCheck;
/** Verdict files kept on disk (about 300 B each): past it the least recently used go. */
export const TEMPLATE_VERDICTS_KEPT = 20_000;
/** Under the `sampled` memory policy, the highest worker peak whose pass is kept: half the sampler's limit. */
export const TEMPLATE_SAMPLED_KEEP_PEAK_BYTES = ((TEMPLATE_CHECK_MEMORY.sampledMiB ?? 1024) * 1024 * 1024) / 2;

/** A verdict: a passing check's answer, or the error a failed one is. */
export type TemplateVerdict = { readonly ok: true; readonly result: TemplateCheckResult } | { readonly ok: false; readonly error: FinErrorData };

export type TemplateUncheckedReason = "workerUnavailable" | "cancelled" | "timeout" | "failed" | "interrupted";

export const FIX_TEMPLATE_INVALID = "re-export the template from its authoring tool (no expressions, valid glyphs) and add it again";

/** `TEMPLATE_UNCHECKED {asset?, fingerprint, reason}`: exit 5, retryable; nothing commits. */
export function templateUnchecked(fingerprint: string, reason: TemplateUncheckedReason, cause?: FinErrorData, asset?: string): FinError {
  return finError(
    "TEMPLATE_UNCHECKED",
    `the template could not be checked (${reason})`,
    { ...(asset === undefined ? {} : { asset }), fingerprint, reason, ...(cause === undefined ? {} : { cause: cause.code }) },
    "retry the commit when media workers are available (fin status)",
  );
}

/** `error` naming `asset` (the commit gate's) and the fingerprint checked. */
function naming(e: Pick<FinErrorData, "code" | "message" | "details"> & { readonly fix?: string | undefined }, fingerprint: string, asset: string | undefined): FinError {
  const details = { ...((e.details as object | undefined) ?? {}), ...(asset === undefined ? {} : { asset }), fingerprint };
  return finError(e.code, e.message, details, e.fix);
}

/**
 * The verdict a finished `media.templateCheck` job is, and whether it is kept (module docs).
 * `policy`: the host's memory policy (`memoryPolicy`).
 */
export function templateVerdictOf(
  job: JobView,
  fingerprint: string,
  policy?: string,
): { readonly verdict: TemplateVerdict; readonly keep: boolean } | { readonly unchecked: FinError } {
  if (job.state === "succeeded") {
    const result = job.result as TemplateCheckResult;
    const peak = result.peakRssBytes;
    const keep = policy !== "sampled" || (typeof peak === "number" && peak <= TEMPLATE_SAMPLED_KEEP_PEAK_BYTES);
    return { verdict: { ok: true, result }, keep };
  }
  if (job.state === "cancelled") return { unchecked: templateUnchecked(fingerprint, "cancelled") };
  const e = job.error;
  if (e === undefined) return { unchecked: templateUnchecked(fingerprint, "failed") };
  const fail = (reason: string, message: string, keep = true) => ({
    verdict: { ok: false as const, error: { code: "TEMPLATE_INVALID", message, details: { reason, fingerprint, job: job.id, cause: e.code }, fix: FIX_TEMPLATE_INVALID } },
    keep,
  });
  switch (e.code) {
    case "TEMPLATE_INVALID":
      return { verdict: { ok: false, error: { ...e, details: { ...((e.details as object | undefined) ?? {}), fingerprint }, fix: e.fix ?? FIX_TEMPLATE_INVALID } }, keep: true };
    case "MEDIA_LIMIT":
      return fail("memory", "the template needs more memory than Finisher gives one template");
    case "WORKER_OOM": {
      const sampled = (e.details as { sampled?: unknown } | undefined)?.sampled === true;
      return fail("memory", "the template needs more memory than Finisher gives one template", !sampled);
    }
    case "WORKER_CRASHED": {
      const crash = crashOf(e.details);
      if (crash === "outside") return { unchecked: templateUnchecked(fingerprint, "interrupted", e) };
      return crash === "memory"
        ? fail("memory", "the template needs more memory than Finisher gives one template")
        : fail("crashed", "the template crashed the worker that checked it");
    }
    case "WORKER_HUNG":
    case "JOB_TIMEOUT":
    case "JOB_STALLED":
      return fail("hung", "the template took too long to check", false);
    case "WORKER_UNAVAILABLE":
      return { unchecked: templateUnchecked(fingerprint, "workerUnavailable", e) };
    default:
      return { unchecked: templateUnchecked(fingerprint, "failed", e) };
  }
}

export interface TemplateCheckDeps {
  /** Where verdicts and staged bytes live; absent (tests): nothing is staged or kept, every template is `TEMPLATE_UNCHECKED`. */
  readonly serverData?: string;
  /** The job engine, once it runs (else `bind` gives it; without one every check is `TEMPLATE_UNCHECKED {reason: workerUnavailable}`). */
  readonly engine?: () => CheckEngine | undefined;
  readonly owner?: JobOwner;
  readonly log?: (message: string) => void;
  /** Tests shorten the store's bound (`TEMPLATE_VERDICTS_KEPT`). */
  readonly keep?: number;
  /** Tests shorten the wait (`TEMPLATE_CHECK_WAIT_MS`). */
  readonly waitMs?: number;
}

export interface TemplateChecks {
  /** Gives the checks the job engine once it runs (`wiring.ts`). */
  bind(engine: CheckEngine): void;
  /** A fresh path for a probe to stage a template's bytes at (`probe(path, stage)`), or none without server data; `discard` removes it. */
  stagePath(): string | undefined;
  discard(stage: string): Promise<void>;
  /** The staged bytes of a queued check of the bytes whose BLAKE3 is `blake3` (the kind's `prepare`). */
  staged(blake3: string): string | undefined;
  /**
   * The verdict for the bytes staged at `stage` (the probe of a file whose fingerprint is
   * `fingerprint`), by their BLAKE3: kept, else checked now. Fails with a failed verdict's error
   * or `TEMPLATE_UNCHECKED`, naming `asset` and `fingerprint`. Every run waits within `deadline`
   * (the commit gate's, shared by a commit's templates; else one of `TEMPLATE_CHECK_WAIT_MS`).
   */
  check(fingerprint: string, stage: string, asset?: string, deadline?: Deadline): Effect.Effect<TemplateCheckResult, FinError>;
  /** Resolves when the store's prunes so far are done (tests). */
  settled(): Promise<void>;
}

/** The server's template checks, for `asset.probe` (absent: a template probe is `TEMPLATE_UNCHECKED {reason: workerUnavailable}`). */
export class TemplateChecksTag extends Context.Service<TemplateChecksTag, TemplateChecks>()("finisherd/TemplateChecks") {}

export function makeTemplateChecks(deps: TemplateCheckDeps): TemplateChecks {
  const serverData = deps.serverData;
  if (serverData === undefined) return noTemplateChecks();
  const stageDir = join(serverData, "tmp", "template-check");
  // Stages a crashed server left behind (nothing else writes here: the server lock is held).
  rmSync(stageDir, { recursive: true, force: true });
  const owner: JobOwner = deps.owner ?? { kind: "system", id: "media" };
  const verdicts = makeVerdictStore<TemplateVerdict>(join(serverData, "media", "template-checks"), deps.keep ?? TEMPLATE_VERDICTS_KEPT, deps.log, "template check");
  /** Each BLAKE3's staged copies, one per waiting check: any of them is the job's input. */
  const stagedBy = new Map<string, Set<string>>();
  let versions: ReturnType<typeof mediaVersions> | undefined;
  let bound: CheckEngine | undefined;
  let policy: string | undefined;
  const engineNow = () => deps.engine?.() ?? bound;
  /** The host's memory policy, once an engine with caps is known (`unknown` before). */
  const policyNow = (): string => {
    if (policy !== undefined) return policy;
    const engine = engineNow();
    if (engine?.workers === undefined) return "unknown";
    policy = memoryPolicy(engine.workers().caps);
    return policy;
  };
  const keyOf = (blake3: string): string => {
    versions ??= mediaVersions();
    return JSON.stringify([blake3, versions.renderVersion, versions.templateStack, MEDIA_TEMPLATE_CHECK, MEDIA_TEMPLATE_CHECK_VERSION, policyNow()]);
  };
  const known = (blake3: string) => verdicts.lookup(keyOf(blake3));
  const settle = (v: TemplateVerdict, fingerprint: string, asset?: string): Effect.Effect<TemplateCheckResult, FinError> =>
    v.ok ? Effect.succeed(v.result) : Effect.fail(naming(v.error, fingerprint, asset));
  const hold = (blake3: string, stage: string) => {
    const s = stagedBy.get(blake3) ?? new Set<string>();
    s.add(stage);
    stagedBy.set(blake3, s);
  };
  const letGo = (blake3: string, stage: string) => {
    const s = stagedBy.get(blake3);
    s?.delete(stage);
    if (s?.size === 0) stagedBy.delete(blake3);
  };

  /** One job's end, waited for while `stage` is held for it. */
  const run = (engine: CheckEngine, fingerprint: string, blake3: string, stage: string, deadline: Deadline, asset?: string): Effect.Effect<JobView, FinError> =>
    Effect.gen(function* () {
      hold(blake3, stage);
      const params = { ...(asset === undefined ? {} : { asset }), fingerprint, blake3 };
      const job = yield* engine.submit(owner, { kind: MEDIA_TEMPLATE_CHECK, params, maxAttempts: 1 });
      const [done] = yield* engine.wait([job.id], { timeoutMs: waitLeft(deadline) });
      return done as JobView;
    }).pipe(
      Effect.catch((e: FinError) =>
        Effect.fail(templateUnchecked(fingerprint, e.code === "WAIT_TIMEOUT" ? "timeout" : "workerUnavailable", { code: e.code, message: e.message, details: e.details }, asset)),
      ),
      Effect.ensuring(Effect.sync(() => letGo(blake3, stage))),
    );

  const check = (fingerprint: string, stage: string, asset?: string, deadline?: Deadline): Effect.Effect<TemplateCheckResult, FinError> =>
    Effect.gen(function* () {
      const d = deadline ?? deadlineIn(deps.waitMs ?? TEMPLATE_CHECK_WAIT_MS);
      // The key: the whole staged file's BLAKE3 (module docs). A stage that cannot be read is no verdict.
      const blake3 = yield* Effect.tryPromise({ try: () => stagedBlake3(stage), catch: toFinError }).pipe(
        Effect.mapError((e) => templateUnchecked(fingerprint, "failed", { code: e.code, message: e.message, details: e.details }, asset)),
      );
      const kept = yield* Effect.promise(() => known(blake3));
      if (kept !== undefined) return yield* settle(kept, fingerprint, asset);
      const engine = engineNow();
      if (engine === undefined) return yield* Effect.fail(templateUnchecked(fingerprint, "workerUnavailable", undefined, asset));
      let done = yield* run(engine, fingerprint, blake3, stage, d, asset);
      // A deduped job that started after every owner's staging was gone: the joined result, when
      // another owner's job kept one, else once more with these bytes.
      if (done.state === "failed" && done.error?.code === "JOB_INPUT_INVALID") {
        const joined = yield* Effect.promise(() => known(blake3));
        if (joined !== undefined) return yield* settle(joined, fingerprint, asset);
        done = yield* run(engine, fingerprint, blake3, stage, d, asset);
      }
      const v = templateVerdictOf(done, fingerprint, policyNow());
      if ("unchecked" in v) return yield* Effect.fail(asset === undefined ? v.unchecked : naming(v.unchecked, fingerprint, asset));
      if (v.keep) yield* Effect.promise(() => verdicts.store(keyOf(blake3), v.verdict));
      return yield* settle(v.verdict, fingerprint, asset);
    });

  return {
    bind: (engine) => {
      bound = engine;
    },
    stagePath: () => {
      mkdirSync(stageDir, { recursive: true, mode: 0o700 });
      return join(stageDir, `${randomUUID()}.lottie`);
    },
    discard: (stage) => rm(stage, { force: true }).catch(() => undefined),
    staged: (blake3) => stagedBy.get(blake3)?.values().next().value,
    check,
    settled: () => verdicts.settled(),
  };
}

/** Checks for a host without server data: nothing staged or kept, every template `TEMPLATE_UNCHECKED {reason: workerUnavailable}`. */
function noTemplateChecks(): TemplateChecks {
  return {
    bind: () => {},
    stagePath: () => undefined,
    discard: async () => {},
    staged: () => undefined,
    check: (fingerprint, _stage, asset) => Effect.fail(templateUnchecked(fingerprint, "workerUnavailable", undefined, asset)),
    settled: async () => {},
  };
}
