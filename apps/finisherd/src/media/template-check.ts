// `media.templateCheck` verdicts (6D Decisions 17 and 27, spec §11.1): a Lottie template is loaded
// by thorvg only in a cold, single-use `fin-workers media` job before anything commits it, never
// in finisherd (fin-node links no thorvg). `asset.probe` stages the bytes the probe read and
// submits a check on a cache miss, then waits; the commit gate (`template-gate.ts`) does the same
// for an `asset.add` of kind `lottieTemplate` from a client. The verdict is kept by (the staged
// bytes' BLAKE3, `RENDER_VERSION`, the thorvg linked: `mediaVersions().templateStack`, the kind's
// version, the worker's check rules (`TEMPLATE_CHECK_RULES`), and the host's memory policy), in memory and in `<server-data>/media/template-checks/`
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
// Looks never wait for a template's verdict, but **load a template only with a passing check of
// the same bytes** (landing review of b8cbee63, S1; as SVGs, `svg-check.ts`): finisherd keeps, per
// fingerprint, the BLAKE3 a check last passed for it (`<server-data>/media/template-check-index/`;
// a refusal never moves it), `media.look`'s `prepare` lists those passes in
// `in/template-checks.json` (`writeLookTemplateChecks`), and the worker loads only bytes of the
// listed BLAKE3, else skips the layer `TEMPLATE_UNCHECKED {reason: noVerdict|otherBytes}`. A look
// meeting a template with no listed pass starts its check in the background (`ensure`: from the
// original, after hashing it in place to skip bytes with a kept verdict), which is how a
// template that arrived by sync or import is checked when first rendered here (Decision 27).
// Looks' checks run whole, one at a time per server, in one queue with the SVG checks'
// (`look-check-queue.ts`, #253, #568; the wait: `look-check-wait.ts`): a fingerprint
// waiting there is joined by later looks and starts nothing more, its layers are skipped
// `{noVerdict}` meanwhile with no back-off; when it runs, a pass or a kept verdict of its bytes
// found by then (the gate's, a twin's) starts no job, and a job it submits keeps its slot and
// its staged input until the job has ended, past any wait (a queued job has no bound of its
// own). Past `LOOK_CHECKS_QUEUED` waiting, a look starts nothing and backs nothing off. A look's
// job still queued `TEMPLATE_LOOK_BACKOFF_MS` past its submit is failed (`failQueued`) unless a probe or the
// gate waits on it, and one a user paused is left paused, its stage held apart until it ends; the
// look moves on and backs the fingerprint off either way (the backstop, #569, `look-check-wait.ts`).
// `asset.probe` and the commit gate call `check` directly, never behind looks, and stop waiting
// at their deadline. A look that found no pass to list (a kept refusal, a file that is not the
// one the project names, a check that kept no pass such as a hang; never a job whose input went
// away) backs that fingerprint off for looks (`TEMPLATE_LOOK_BACKOFF_MS`). A listed pass
// whose bytes are no longer the file's (`otherBytes`) is not retried: the pass stays listed
// until the asset's fingerprint changes (re-added or reprobed), as for SVGs (plan 6D Decision 29).
import { randomUUID } from "node:crypto";
import { mkdirSync, rmSync } from "node:fs";
import { lstat, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { FinError, FinErrorData, JobOwner, JobView } from "@finisher/contracts";
import type { RenderManifest, TemplateCheckResult, TemplateChecked, TemplateChecks as TemplateChecksFile } from "@finisher/core-types";
import { BUDGETS } from "@finisher/contracts/budgets";
import { mediaVersions, probe, stagedBlake3 } from "@finisher/fin-node";
import { Context, Effect } from "effect";
import { finError, finErrorRaw, toFinError } from "../errors.ts";
import { MEDIA_TEMPLATE_CHECK, MEDIA_TEMPLATE_CHECK_VERSION, TEMPLATE_CHECK_MEMORY, TEMPLATE_CHECK_RULES } from "../jobs/kinds/media.templateCheck.ts";
import { type Deadline, deadlineIn, waitLeft } from "./deadline.ts";
import { LOOK_CHECKS_QUEUED, type LookCheckQueue, makeLookCheckQueue } from "./look-check-queue.ts";
import { type CheckEngine, type LookWait, makeWaiters, once, submitAndWait } from "./look-check-wait.ts";
import { memoryPolicy } from "./svg-check-verdict.ts";
import { crashOf, makeVerdictStore } from "./verdict-store.ts";
import { readBinding } from "../jobs/materialiser.ts";

/**
 * How long a probe or a commit waits for its checks, as one deadline over every run (a second
 * run after a lost staging, every template a commit adds; `deadline.ts`): the budget table's
 * `serverWaitMs.svgCheck`, the wait `fin` holds `asset.probe` and a `tx.commit` adding a template
 * for (`crates/fin/src/budget.rs`, `held`). A probe is of one kind, so never both checks.
 */
export const TEMPLATE_CHECK_WAIT_MS = BUDGETS.serverWaitMs.svgCheck;
/** Verdict files kept on disk (about 300 B each): past it the least recently used go. */
export const TEMPLATE_VERDICTS_KEPT = 20_000;
/** How long looks leave a template alone after a check that kept no verdict (a hang): as an SVG's. */
export const TEMPLATE_LOOK_BACKOFF_MS = 10 * 60_000;
/** The largest original a look hashes or stages (the probe's whole-file limit). */
const TEMPLATE_MAX_BYTES = 256 * 1024 * 1024;
const BACKOFFS_KEPT = 4096;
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
  return finErrorRaw(e.code, e.message, details, e.fix);
}

/**
 * The verdict a finished `media.templateCheck` job is, and whether it is kept (module docs).
 * `policy`: the host's memory policy (`memoryPolicy`); `blake3`: the key's bytes, which a pass
 * must answer (else `TEMPLATE_UNCHECKED {reason: failed}`, not kept).
 */
export function templateVerdictOf(
  job: JobView,
  fingerprint: string,
  policy?: string,
  blake3?: string,
): { readonly verdict: TemplateVerdict; readonly keep: boolean } | { readonly unchecked: FinError } {
  if (job.state === "succeeded") {
    const result = job.result as TemplateCheckResult;
    // A pass of other bytes than the key's (`blake3`, when given) is no verdict of these.
    if (blake3 !== undefined && result.blake3 !== blake3) return { unchecked: templateUnchecked(fingerprint, "failed") };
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
  /** Tests shorten the wait (`TEMPLATE_CHECK_WAIT_MS`) and the looks' back-off (`TEMPLATE_LOOK_BACKOFF_MS`, also the backstop's: #569). */
  readonly waitMs?: number;
  readonly backoffMs?: number;
  /** Tests watch a look's reads of an original: its in-place hash (`stagedBlake3`) and its staging probe (`probe`). */
  readonly hash?: (path: string) => Promise<string>;
  readonly stage?: (path: string, stage: string) => Promise<string>;
  /** The server's looks' queue, shared with the SVG checks (`wiring.ts`); else a queue of its own, of `queueMax` (tests; `LOOK_CHECKS_QUEUED`). */
  readonly looks?: LookCheckQueue;
  readonly queueMax?: number;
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
  /** The kept pass of the bytes a check last passed for `fingerprint` (what a look lists). */
  passing(fingerprint: string): Promise<TemplateChecked | undefined>;
  /** A look's background check of the template at `path` whose manifest fingerprint is `fingerprint` (module docs); never fails. */
  ensure(fingerprint: string, path: string): Promise<void>;
  /** Resolves when the looks' checks running and the stores' prunes so far are done (tests). */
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
  const keepFiles = deps.keep ?? TEMPLATE_VERDICTS_KEPT;
  const verdicts = makeVerdictStore<TemplateVerdict>(join(serverData, "media", "template-checks"), keepFiles, deps.log, "template check");
  /** Per fingerprint, the BLAKE3 a check last passed for it (looks' way in; a refusal never moves it). */
  const index = makeVerdictStore<string>(join(serverData, "media", "template-check-index"), keepFiles, deps.log, "template check index");
  const ensuring = new Map<string, Promise<void>>();
  /** Looks' back-off after a check that kept no verdict, by key: until when (oldest first). */
  const backoffUntil = new Map<string, number>();
  const hashOriginal = deps.hash ?? stagedBlake3;
  const stageProbe = deps.stage ?? probe;
  /** Looks' checks, whole and one at a time (module docs): each reads a whole file on the libuv pool. */
  const looks = deps.looks ?? makeLookCheckQueue(deps.queueMax ?? LOOK_CHECKS_QUEUED);
  /** Each BLAKE3's staged copies, one per waiting check: any of them is the job's input. */
  const stagedBy = new Map<string, Set<string>>();
  /** Probes' and the gate's waits per BLAKE3 (the job's dedupe): a look's backstop never fails a job they wait on. */
  const direct = makeWaiters();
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
    return JSON.stringify([blake3, versions.renderVersion, versions.templateStack, MEDIA_TEMPLATE_CHECK, MEDIA_TEMPLATE_CHECK_VERSION, TEMPLATE_CHECK_RULES, policyNow()]);
  };
  const known = (blake3: string) => verdicts.lookup(keyOf(blake3));
  /** `fingerprint`'s bytes `blake3` have the kept verdict `v`: a pass is what looks list from now on. */
  const point = async (fingerprint: string, blake3: string, v: TemplateVerdict): Promise<void> => {
    if (v.ok && (await index.lookup(keyOf(fingerprint))) !== blake3) await index.store(keyOf(fingerprint), blake3);
  };
  const passing = async (fingerprint: string): Promise<TemplateChecked | undefined> => {
    const blake3 = await index.lookup(keyOf(fingerprint));
    const v = blake3 === undefined ? undefined : await known(blake3);
    return v?.ok === true && blake3 !== undefined ? { fingerprint, blake3 } : undefined;
  };
  const backOff = (fingerprint: string) => {
    const key = keyOf(fingerprint);
    const now = Date.now();
    for (const [k, until] of backoffUntil) if (until <= now || backoffUntil.size >= BACKOFFS_KEPT) backoffUntil.delete(k);
    backoffUntil.delete(key);
    backoffUntil.set(key, now + (deps.backoffMs ?? TEMPLATE_LOOK_BACKOFF_MS));
  };
  const backedOff = (fingerprint: string): boolean => {
    const key = keyOf(fingerprint);
    const until = backoffUntil.get(key);
    if (until !== undefined && Date.now() >= until) backoffUntil.delete(key);
    return until !== undefined && Date.now() < until;
  };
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

  /**
   * One job's end, waited for while `stage` is held for it (`look`: until it ends or the backstop
   * stops the look, `look-check-wait.ts`: then `TEMPLATE_UNCHECKED {cancelled|timeout}`). A direct
   * wait is counted from before its submit, so a look's backstop sees a probe joining its job.
   */
  const run = (
    engine: CheckEngine,
    fingerprint: string,
    blake3: string,
    stage: string,
    deadline: Deadline,
    asset: string | undefined,
    look: LookWait | undefined,
  ): Effect.Effect<JobView, FinError> => {
    const release = once(() => letGo(blake3, stage));
    const waited = look === undefined ? direct.add(blake3) : undefined;
    return Effect.gen(function* () {
      hold(blake3, stage);
      const params = { ...(asset === undefined ? {} : { asset }), fingerprint, blake3 };
      const submit = () => engine.submit(owner, { kind: MEDIA_TEMPLATE_CHECK, params, maxAttempts: 1 });
      const end = yield* submitAndWait(engine, submit, waitLeft(deadline), look === undefined ? undefined : { look, release, direct: () => direct.has(blake3) });
      if ("job" in end) return end.job;
      return yield* Effect.fail(templateUnchecked(fingerprint, end.stalled === "cancelled" ? "cancelled" : "timeout", undefined, asset));
    }).pipe(
      Effect.catch((e: FinError) =>
        e.code === "TEMPLATE_UNCHECKED"
          ? Effect.fail(e)
          : Effect.fail(templateUnchecked(fingerprint, e.code === "WAIT_TIMEOUT" ? "timeout" : "workerUnavailable", { code: e.code, message: e.message, details: e.details }, asset)),
      ),
      Effect.ensuring(
        Effect.sync(() => {
          waited?.();
          // A paused job's stage is held apart until it ends (`look-check-wait.ts`).
          if (look?.detached !== true) release();
        }),
      ),
    );
  };

  /**
   * `check`; `look` (a look's, from the looks' queue): the stage stays held until the job has
   * ended, however long past the wait, so a job is never left queued with its input gone (Codex
   * review of 8ad121a7b) and the next look's check starts only after it.
   */
  const checkFor = (
    fingerprint: string,
    stage: string,
    asset: string | undefined,
    deadline: Deadline | undefined,
    look: LookWait | undefined,
    ended?: (job: JobView) => void,
  ): Effect.Effect<TemplateCheckResult, FinError> =>
    Effect.gen(function* () {
      const d = deadline ?? deadlineIn(deps.waitMs ?? TEMPLATE_CHECK_WAIT_MS);
      // The key: the whole staged file's BLAKE3 (module docs). A stage that cannot be read is no verdict.
      const blake3 = yield* Effect.tryPromise({ try: () => stagedBlake3(stage), catch: toFinError }).pipe(
        Effect.mapError((e) => templateUnchecked(fingerprint, "failed", { code: e.code, message: e.message, details: e.details }, asset)),
      );
      const kept = yield* Effect.promise(() => known(blake3));
      if (kept !== undefined) {
        yield* Effect.promise(() => point(fingerprint, blake3, kept));
        return yield* settle(kept, fingerprint, asset);
      }
      const engine = engineNow();
      if (engine === undefined) return yield* Effect.fail(templateUnchecked(fingerprint, "workerUnavailable", undefined, asset));
      let done = yield* run(engine, fingerprint, blake3, stage, d, asset, look);
      // A deduped job that started after every owner's staging was gone: the joined result, when
      // another owner's job kept one, else once more with these bytes.
      if (done.state === "failed" && done.error?.code === "JOB_INPUT_INVALID") {
        const joined = yield* Effect.promise(() => known(blake3));
        if (joined !== undefined) {
          yield* Effect.promise(() => point(fingerprint, blake3, joined));
          return yield* settle(joined, fingerprint, asset);
        }
        done = yield* run(engine, fingerprint, blake3, stage, d, asset, look);
      }
      ended?.(done);
      const v = templateVerdictOf(done, fingerprint, policyNow(), blake3);
      if ("unchecked" in v) return yield* Effect.fail(asset === undefined ? v.unchecked : naming(v.unchecked, fingerprint, asset));
      if (v.keep) {
        yield* Effect.promise(() => verdicts.store(keyOf(blake3), v.verdict));
        yield* Effect.promise(() => point(fingerprint, blake3, v.verdict));
      }
      return yield* settle(v.verdict, fingerprint, asset);
    });
  const check = (fingerprint: string, stage: string, asset?: string, deadline?: Deadline): Effect.Effect<TemplateCheckResult, FinError> =>
    checkFor(fingerprint, stage, asset, deadline, undefined);

  /** A look's read of the original; its own failure is `undefined`. */
  const quiet = <A>(f: () => Promise<A>): Promise<A | undefined> => f().catch(() => undefined);
  /** One look-started check, run from the looks' queue: a pass or kept verdict found by now starts nothing. */
  const ensureNow = async (fingerprint: string, path: string): Promise<void> => {
    const stage = join(stageDir, `${randomUUID()}.lottie`);
    const look: LookWait = {
      queue: looks,
      sliceMs: deps.waitMs ?? TEMPLATE_CHECK_WAIT_MS,
      backoffMs: deps.backoffMs ?? TEMPLATE_LOOK_BACKOFF_MS,
      cleanup: () => rm(stage, { force: true }).catch(() => undefined),
      detached: false,
    };
    try {
      if ((await passing(fingerprint)) !== undefined) return;
      // Bytes with a kept verdict start nothing: a pass is pointed to, a refusal stays out.
      // Only a regular file is read (`lstat`: a FIFO or a device is never opened here).
      const now = await quiet(async () => {
        const st = await lstat(path);
        return st.isFile() && st.size <= TEMPLATE_MAX_BYTES ? hashOriginal(path) : undefined;
      });
      if (now === undefined) return;
      const kept = await known(now);
      if (kept !== undefined) {
        await point(fingerprint, now, kept);
        // A kept refusal: the next looks leave these bytes alone too, not re-read them each time.
        if (!kept.ok) backOff(fingerprint);
        return;
      }
      await mkdir(stageDir, { recursive: true, mode: 0o700 });
      const probed = JSON.parse((await quiet(() => stageProbe(path, stage))) ?? "{}") as { kind?: string; fingerprint?: string };
      // The file is not the one the project names (it changed since it was added): every look
      // would meet it again under the same fingerprint, so they leave it alone for a while.
      if (probed.kind !== "lottieTemplate" || probed.fingerprint !== fingerprint) return backOff(fingerprint);
      let end: JobView | undefined;
      const failed = await Effect.runPromise(
        Effect.match(
          checkFor(fingerprint, stage, undefined, undefined, look, (job) => {
            end = job;
          }),
          { onFailure: (e) => e, onSuccess: () => undefined },
        ),
      );
      // A job that ended because its input went away is no verdict of these bytes: not held off
      // (only the job's end: a refused submit is a failed check like any other).
      if (failed !== undefined && end?.state === "failed" && end.error?.code === "JOB_INPUT_INVALID") return;
      // No pass to list (a refusal, a hang, a pass not kept): the next looks leave it alone.
      if (failed !== undefined || (await passing(fingerprint)) === undefined) backOff(fingerprint);
    } catch (e) {
      deps.log?.(`template check: ${fingerprint} was not checked: ${toFinError(e).message}`);
    } finally {
      if (!look.detached) await rm(stage, { force: true }).catch(() => undefined);
    }
  };
  const ensure = (fingerprint: string, path: string): Promise<void> => {
    const running = ensuring.get(fingerprint);
    if (running !== undefined) return running;
    if (backedOff(fingerprint)) return Promise.resolve();
    // Past the cap: nothing starts and nothing is backed off; a later look asks again.
    const queued = looks.offer(() => ensureNow(fingerprint, path));
    if (queued === undefined) return Promise.resolve();
    const p = queued.finally(() => ensuring.delete(fingerprint));
    ensuring.set(fingerprint, p);
    return p;
  };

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
    passing,
    ensure,
    settled: async () => {
      await Promise.all([...ensuring.values()]);
      await verdicts.settled();
      await index.settled();
    },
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
    passing: async () => undefined,
    ensure: async () => {},
    settled: async () => {},
  };
}

/**
 * A look's `in/template-checks.json` (`prepare`, after the manifest is written into `inDir`): the
 * passing verdicts of the manifest's template assets. Each one without a pass gets a check
 * started from its original (`ensure`); its layer is skipped `TEMPLATE_UNCHECKED {noVerdict}` this
 * time. A listed pass whose bytes the file no longer has is skipped `{otherBytes}` by the worker,
 * not retried: no check starts until the asset's fingerprint changes. Without `checks` the list is empty and no template is loaded.
 */
export async function writeLookTemplateChecks(inDir: string, checks: Pick<TemplateChecks, "passing" | "ensure"> | undefined): Promise<void> {
  const listed: TemplateChecked[] = [];
  if (checks !== undefined) {
    const manifest = JSON.parse(await readFile(join(inDir, "manifest.json"), "utf8")) as RenderManifest;
    // The manifest names each original; the binding places it (#327).
    const bound = await readBinding(inDir);
    const seen = new Set<string>();
    for (const a of manifest.assets) {
      if (a.kind !== "lottieTemplate" || seen.has(a.fingerprint)) continue;
      seen.add(a.fingerprint);
      const pass = await checks.passing(a.fingerprint);
      if (pass !== undefined) listed.push(pass);
      else {
        const original = bound.file(a.input);
        if (original !== undefined) void checks.ensure(a.fingerprint, original.path);
      }
    }
  }
  const file: TemplateChecksFile = { version: 1, checks: listed };
  await writeFile(join(inDir, "template-checks.json"), JSON.stringify(file), { mode: 0o600 });
}
