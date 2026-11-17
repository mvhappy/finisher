// `media.svgCheck` verdicts (6D Decision 13, owner decision 2026-11-15): an SVG is parsed, sanitised,
// converted and drawn only in a cold, single-use `fin-workers media` job, never in finisherd: fin-node
// parses no SVG at all, its probe only sniffs a leading `<` and stages the bytes. `asset.probe`
// submits a check over the staged bytes on a cache miss and waits; the check's answer gives the
// size and font families. The verdict is kept by (fingerprint, `RENDER_VERSION`, the SVG stack, the
// kind's version, the pre-pass's version: `mediaVersions()`, and the host's memory policy), in memory and in
// `<server-data>/media/svg-checks/` (pruned to `SVG_VERDICTS_KEPT` files, least recently used
// first), so a re-add is instant; `media.look`'s `prepare` lists the passing ones in
// `in/svg-checks.json` and starts checks for the SVGs it meets without one (their layers are
// skipped `LAYER_UNAVAILABLE {reason: svgUnchecked}` until a retry finds the verdict).
//
// A job's end becomes a verdict (`verdictOf`):
// - the worker's own `SVG_UNSAFE`/`SVG_INVALID` (the pre-pass or the conversion refused it): as is;
// - `WORKER_CRASHED` by `abrt` or `segv`, or on Windows (no signals) by the NTSTATUS of a
//   fast-fail abort (0xC0000409: Rust's `abort`, a failed allocation), a stack overflow
//   (0xC00000FD) or an access violation (0xC0000005): what a file can make the worker die of:
//   `SVG_INVALID {reason: crashed}`, unless its stderr says an allocation failed (the worker's
//   address-space limit): `SVG_UNSAFE {reason: memory}`;
// - any other `WORKER_CRASHED` (a kill from outside, a disk fault, an abandoned process, a protocol
//   break): `SVG_UNCHECKED {reason: interrupted}`, not kept (Task 14 review of 34c18953 S1), and
//   looks back off (re-review of fd583fd4 S3);
// - `WORKER_OOM`: `SVG_UNSAFE {reason: memory}`, kept when the kernel enforced the limit (cgroup
//   `memory.max`, a job object), not kept and backed off when it was the job host's sampler
//   (`details.sampled`: when it looked decides it; re-review of fd583fd4 S2);
// - `WORKER_HUNG`, `JOB_TIMEOUT`, `JOB_STALLED`: `SVG_INVALID {reason: hung}`, not kept (a loaded
//   machine may be to blame, so a re-add checks again), but looks back off for `hungBackoffMs`;
// - anything else (no media worker, the queue full, cancelled, the wait running out):
//   `SVG_UNCHECKED {reason: workerUnavailable|cancelled|timeout|failed}`, exit 5, retryable, not kept.
// A pass is kept, except where memory is only sampled (the `sampled` policy, macOS: no exact
// bound): there a brief peak past the limit between two samples would pass and be kept for good,
// so a pass is kept only when the worker's own high-water mark (`peakRssBytes`, `ru_maxrss`: it
// sees every peak) is at most half the sampler's limit (`SAMPLED_KEEP_PEAK_BYTES`); otherwise it
// answers this check but is not kept, and looks back off it (second review of 455bb558, B).
import { createHash, randomUUID } from "node:crypto";
import { mkdirSync, rmSync } from "node:fs";
import { mkdir, readdir, readFile, rename, rm, stat, utimes, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { FinError, FinErrorData, JobOwner, JobView } from "@finisher/contracts";
import type { RenderManifest, SvgCheckResult, SvgChecked, SvgChecks as SvgChecksFile } from "@finisher/core-types";
import { mediaVersions, probe } from "@finisher/fin-node";
import { Cause, Context, Effect, Exit } from "effect";
import { finError, toFinError } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_SVG_CHECK, MEDIA_SVG_CHECK_VERSION, SVG_CHECK_MEMORY } from "../jobs/kinds/media.svgCheck.ts";
import { type Deadline, deadlineIn, waitLeft } from "./deadline.ts";
import { BUDGETS } from "@finisher/contracts/budgets";

/** How long `asset.probe` waits for a check: its queue time and its own few seconds, a second
 * run after a lost staging included (one deadline, `deadline.ts`; D4). */
export const SVG_CHECK_WAIT_MS = BUDGETS.serverWaitMs.svgCheck;
/** How long looks wait before they check a hung SVG again (`asset.probe` always checks again). */
export const SVG_HUNG_BACKOFF_MS = 10 * 60_000;
/** Verdict files kept on disk (about 400 B each): past it the least recently used go. */
export const SVG_VERDICTS_KEPT = 20_000;
/** Verdicts kept in memory (the rest are read from disk when asked). */
const KEPT = 4096;
/** Verdicts stored between prunes of the directory. */
const PRUNE_EVERY = 256;
/** Back-offs kept (past it the oldest go; expired ones go as they are met). */
const BACKOFFS_KEPT = 4096;
/** Under the `sampled` memory policy, the highest worker peak whose pass is kept: half the sampler's limit. */
export const SAMPLED_KEEP_PEAK_BYTES = ((SVG_CHECK_MEMORY.sampledMiB ?? 1024) * 1024 * 1024) / 2;

/** A verdict: a passing check's answer, or the error a failed one is. */
export type SvgVerdict = { readonly ok: true; readonly result: SvgCheckResult } | { readonly ok: false; readonly error: FinErrorData };

interface StoredVerdict {
  readonly key: string;
  readonly verdict: SvgVerdict;
}

type UncheckedReason = "workerUnavailable" | "cancelled" | "timeout" | "failed" | "interrupted";

const FIX_INVALID = "export the SVG again from its editor (plain SVG, sizes in px)";
const FIX_UNSAFE =
  "simplify the SVG (fewer nested patterns, masks, filters and text) or export it again from its editor";

function unchecked(fingerprint: string, reason: UncheckedReason, cause?: FinErrorData): FinError {
  return finError(
    "SVG_UNCHECKED",
    `the SVG could not be checked (${reason})`,
    { fingerprint, reason, ...(cause === undefined ? {} : { cause: cause.code }) },
    "add the SVG again when media workers are available (fin status)",
  );
}

const asError = (e: FinErrorData): FinError => finError(e.code, e.message, e.details, e.fix);

/** What a file can make the worker die of: an abort (Rust's, or a failed allocation) and a stack overflow. */
const CONTENT_SIGNALS = new Set(["abrt", "segv"]);
/**
 * The same on Windows, where an exit has no signal, only its NTSTATUS: `STATUS_STACK_BUFFER_OVERRUN`
 * (0xC0000409, a `__fastfail`: Rust's `abort`, its failed-allocation handler and `panic = abort`
 * end there), `STATUS_STACK_OVERFLOW` (0xC00000FD) and `STATUS_ACCESS_VIOLATION` (0xC0000005,
 * the Unix `segv`). A kill from outside ends with the code its killer chose (the job host's 137,
 * 1, `STATUS_CONTROL_C_EXIT`), never these.
 */
const CONTENT_NTSTATUS = new Set([0xc0000409, 0xc00000fd, 0xc0000005]);

/**
 * The verdict a finished `media.svgCheck` job is, and whether it is kept (`keep: false` for a hang,
 * a sampler's kill, or under the `sampled` `policy` a pass whose peak passed
 * `SAMPLED_KEEP_PEAK_BYTES` or is unknown); `backoff`: looks wait `hungBackoffMs` before they check it again.
 */
export function verdictOf(
  job: JobView,
  fingerprint: string,
  policy?: string,
): { readonly verdict: SvgVerdict; readonly keep: boolean; readonly backoff?: boolean } | { readonly unchecked: FinError; readonly backoff?: boolean } {
  if (job.state === "succeeded") {
    const result = job.result as SvgCheckResult;
    const peak = result.peakRssBytes;
    const keep = policy !== "sampled" || (typeof peak === "number" && peak <= SAMPLED_KEEP_PEAK_BYTES);
    return { verdict: { ok: true, result }, keep, ...(keep ? {} : { backoff: true }) };
  }
  if (job.state === "cancelled") return { unchecked: unchecked(fingerprint, "cancelled") };
  const e = job.error;
  if (e === undefined) return { unchecked: unchecked(fingerprint, "failed") };
  const fail = (code: "SVG_UNSAFE" | "SVG_INVALID", reason: string, message: string, keep = true) => ({
    verdict: { ok: false as const, error: { code, message, details: { reason, fingerprint, job: job.id, cause: e.code }, fix: code === "SVG_UNSAFE" ? FIX_UNSAFE : FIX_INVALID } },
    keep,
    ...(keep ? {} : { backoff: true }),
  });
  switch (e.code) {
    case "SVG_UNSAFE":
    case "SVG_INVALID":
      return { verdict: { ok: false, error: { ...e, details: { ...((e.details as object | undefined) ?? {}), fingerprint } } }, keep: true };
    case "WORKER_OOM": {
      const sampled = (e.details as { sampled?: unknown } | undefined)?.sampled === true;
      return fail("SVG_UNSAFE", "memory", "the SVG needs more memory than Finisher gives one SVG", !sampled);
    }
    case "WORKER_CRASHED": {
      const d = (e.details ?? {}) as { stderrTail?: unknown; signal?: unknown; exitCode?: unknown; resourceFault?: unknown; abandoned?: unknown; killed?: unknown; protocol?: unknown };
      const outside = d.resourceFault === true || d.abandoned === true || d.killed !== undefined || d.protocol !== undefined;
      const content = CONTENT_SIGNALS.has(String(d.signal)) || (typeof d.exitCode === "number" && CONTENT_NTSTATUS.has(d.exitCode >>> 0));
      if (outside || !content) return { unchecked: unchecked(fingerprint, "interrupted", e), backoff: true };
      return /memory allocation of \d+ bytes failed/.test(String(d.stderrTail ?? ""))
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

/** What the checks need of the job engine: submitting and waiting, and its host's caps when it has them. */
export type CheckEngine = Pick<JobEngine, "submit" | "wait"> & Partial<Pick<JobEngine, "workers">>;

/**
 * The host's memory policy, part of a verdict's key (follow-up review of 6b3cffbb): a store
 * written under one policy is not reused under another, since what passes depends on it.
 * `cgroup` (Linux with delegated cgroups: 512 MiB resident and the 1 GiB address space),
 * `jobObject` (Windows: 512 MiB), `addressSpace` (Linux without cgroups: the 1 GiB address space)
 * or `sampled` (macOS: the job host's 1 GiB sampler only).
 */
export function memoryPolicy(caps: { readonly cgroupMemory: boolean }, platform: NodeJS.Platform = process.platform): string {
  if (caps.cgroupMemory) return platform === "win32" ? "jobObject" : "cgroup";
  return platform === "linux" ? "addressSpace" : "sampled";
}

export interface SvgCheckDeps {
  /** Where verdicts and staged bytes live; absent (tests): nothing is staged or kept, every SVG is `SVG_UNCHECKED`. */
  readonly serverData?: string;
  /** The job engine, once it runs (else `bind` gives it; without one every check is `SVG_UNCHECKED {reason: workerUnavailable}`). */
  readonly engine?: () => CheckEngine | undefined;
  readonly owner?: JobOwner;
  readonly log?: (message: string) => void;
  /** Tests shorten the looks' back-off (`SVG_HUNG_BACKOFF_MS`) and the store's bound (`SVG_VERDICTS_KEPT`). */
  readonly hungBackoffMs?: number;
  readonly keep?: number;
  /** A look's staging probe (fin-node's `probe(path, stage)`; tests watch it). */
  readonly stage?: (path: string, stage: string) => Promise<string>;
  /** The check's deadline (tests); default [`SVG_CHECK_WAIT_MS`]. */
  readonly waitMs?: number;
}

/**
 * How a background check (`ensure`) ended (6F Task 10 review S2, for `media.svgVerdict`): `verdict`
 * (one is kept, or `verdict` is the check's answer when it was not kept), `changed` (the file's
 * fingerprint is not the one asked for), `backedOff` (it hung or was interrupted lately, so it is
 * not checked again yet), or `unchecked` (the check could not run or ended without a verdict).
 */
export type EnsureOutcome =
  | { readonly kind: "verdict"; readonly verdict?: SvgVerdict }
  | { readonly kind: "changed" }
  | { readonly kind: "backedOff" }
  | { readonly kind: "unchecked"; readonly error: FinError };

export interface SvgChecks {
  /** Gives the checks the job engine once it runs (`main.ts`). */
  bind(engine: CheckEngine): void;
  /** A fresh path for a probe to stage an SVG's bytes at (`probe(path, stage)`), or none without server data; `discard` removes it. */
  stagePath(): string | undefined;
  discard(stage: string): Promise<void>;
  /** The staged bytes of a queued check of `fingerprint` (the kind's `prepare`). */
  staged(fingerprint: string): string | undefined;
  /** The verdict for `fingerprint`, whose bytes are staged at `stage`: kept, else checked now. Fails with a failed verdict's error or `SVG_UNCHECKED`. */
  check(fingerprint: string, stage: string): Effect.Effect<SvgCheckResult, FinError>;
  /** The kept passing verdict of `fingerprint`, as a look lists it (never runs a check). */
  passing(fingerprint: string): Promise<SvgChecked | undefined>;
  /** The kept verdict of `fingerprint`, passing or failed, as `media.svgVerdict` answers it (never runs a check; 6F Task 10). */
  verdict(fingerprint: string): Promise<SvgVerdict | undefined>;
  /** Checks the file at `path` (a project's asset) in the background unless a verdict is kept, one is running or it hung lately; never fails. Resolves when done. */
  ensure(fingerprint: string, path: string): Promise<EnsureOutcome>;
  /** Resolves when the store's prunes so far are done (tests). */
  settled(): Promise<void>;
}

/** The server's checks, for `asset.probe` (absent: an SVG probe is `SVG_UNCHECKED {reason: workerUnavailable}`). */
export class SvgChecksTag extends Context.Service<SvgChecksTag, SvgChecks>()("finisherd/SvgChecks") {}

export function makeSvgChecks(deps: SvgCheckDeps): SvgChecks {
  const serverData = deps.serverData;
  if (serverData === undefined) return noChecks();
  const dir = join(serverData, "media", "svg-checks");
  const stageDir = join(serverData, "tmp", "svg-check");
  // Stages a crashed server left behind (nothing else writes here: the server lock is held).
  rmSync(stageDir, { recursive: true, force: true });
  const owner: JobOwner = deps.owner ?? { kind: "system", id: "media" };
  const hungBackoffMs = deps.hungBackoffMs ?? SVG_HUNG_BACKOFF_MS;
  const keepFiles = deps.keep ?? SVG_VERDICTS_KEPT;
  const kept = new Map<string, SvgVerdict>();
  /** Each fingerprint's staged copies, one per waiting check: any of them is the job's input. */
  const stagedBy = new Map<string, Set<string>>();
  const ensuring = new Map<string, Promise<EnsureOutcome>>();
  /** Looks' back-off after a hang, a sampler's kill or an interruption, by key: until when (oldest first). */
  const backoffUntil = new Map<string, number>();
  const stageProbe = deps.stage ?? probe;
  /** Looks' stagings, one at a time: each copies a whole file on the libuv pool. */
  let staging: Promise<unknown> = Promise.resolve();
  let versions: ReturnType<typeof mediaVersions> | undefined;
  let bound: CheckEngine | undefined;
  let stores = 0;
  let pruning: Promise<void> = Promise.resolve();

  let policy: string | undefined;
  /** The host's memory policy, once an engine with caps is known (`unknown` before: nothing is checked then). */
  const policyNow = (): string => {
    if (policy !== undefined) return policy;
    const engine = deps.engine?.() ?? bound;
    if (engine?.workers === undefined) return "unknown";
    policy = memoryPolicy(engine.workers().caps);
    return policy;
  };
  const keyOf = (fingerprint: string): string => {
    versions ??= mediaVersions();
    return JSON.stringify([fingerprint, versions.renderVersion, versions.svgStack, MEDIA_SVG_CHECK, MEDIA_SVG_CHECK_VERSION, versions.svgPrepass, policyNow()]);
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
      const file = fileOf(key);
      const stored = JSON.parse(await readFile(file, "utf8")) as StoredVerdict;
      if (stored.key !== key) return undefined;
      remember(key, stored.verdict);
      // Used now: the prune keeps the most recently used.
      const now = new Date();
      await utimes(file, now, now).catch(() => undefined);
      return stored.verdict;
    } catch {
      return undefined;
    }
  }

  /** Keeps the `keepFiles` most recently used verdicts on disk. */
  async function prune(): Promise<void> {
    const names = (await readdir(dir).catch(() => [] as string[])).filter((n) => n.endsWith(".json"));
    if (names.length <= keepFiles) return;
    const aged = await Promise.all(names.map(async (n) => ({ n, t: await stat(join(dir, n)).then((s) => s.mtimeMs, () => 0) })));
    aged.sort((a, b) => a.t - b.t);
    for (const { n } of aged.slice(0, aged.length - keepFiles)) await rm(join(dir, n), { force: true });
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
      stores += 1;
      if (stores % PRUNE_EVERY === 1 || keepFiles < PRUNE_EVERY) pruning = pruning.then(prune, prune).catch(() => undefined);
    } catch (e) {
      deps.log?.(`svg check: the verdict for ${fingerprint} was not kept on disk: ${toFinError(e).message}`);
    }
  }

  const settle = (v: SvgVerdict): Effect.Effect<SvgCheckResult, FinError> => (v.ok ? Effect.succeed(v.result) : Effect.fail(asError(v.error)));
  const backOff = (fingerprint: string) => {
    const key = keyOf(fingerprint);
    const now = Date.now();
    for (const [k, until] of backoffUntil) if (until <= now || backoffUntil.size >= BACKOFFS_KEPT) backoffUntil.delete(k);
    backoffUntil.delete(key);
    backoffUntil.set(key, now + hungBackoffMs);
  };
  const backedOff = (fingerprint: string): boolean => {
    const key = keyOf(fingerprint);
    const until = backoffUntil.get(key);
    if (until !== undefined && Date.now() >= until) backoffUntil.delete(key);
    return until !== undefined && Date.now() < until;
  };
  const hold = (fingerprint: string, stage: string) => {
    const s = stagedBy.get(fingerprint) ?? new Set<string>();
    s.add(stage);
    stagedBy.set(fingerprint, s);
  };
  const letGo = (fingerprint: string, stage: string) => {
    const s = stagedBy.get(fingerprint);
    s?.delete(stage);
    if (s?.size === 0) stagedBy.delete(fingerprint);
  };

  /** One job's end, waited for while `stage` is held for it. */
  const run = (engine: CheckEngine, fingerprint: string, stage: string, deadline: Deadline): Effect.Effect<JobView, FinError> =>
    Effect.gen(function* () {
      hold(fingerprint, stage);
      const job = yield* engine.submit(owner, { kind: MEDIA_SVG_CHECK, params: { fingerprint }, maxAttempts: 1 });
      const [done] = yield* engine.wait([job.id], { timeoutMs: waitLeft(deadline) });
      return done as JobView;
    }).pipe(
      Effect.catch((e: FinError) =>
        Effect.fail(unchecked(fingerprint, e.code === "WAIT_TIMEOUT" ? "timeout" : "workerUnavailable", { code: e.code, message: e.message, details: e.details })),
      ),
      Effect.ensuring(Effect.sync(() => letGo(fingerprint, stage))),
    );

  const check = (fingerprint: string, stage: string): Effect.Effect<SvgCheckResult, FinError> =>
    Effect.gen(function* () {
      const known = yield* Effect.promise(() => lookup(fingerprint));
      if (known !== undefined) return yield* settle(known);
      const engine = deps.engine?.() ?? bound;
      if (engine === undefined) return yield* Effect.fail(unchecked(fingerprint, "workerUnavailable"));
      // One deadline for both runs (D4): `asset.probe` is held at most the table's wait.
      const deadline = deadlineIn(deps.waitMs ?? SVG_CHECK_WAIT_MS);
      let done = yield* run(engine, fingerprint, stage, deadline);
      // A deduped job that started after every owner's staging was gone: the joined result, when
      // another owner's job kept one, else once more with these bytes.
      if (done.state === "failed" && done.error?.code === "JOB_INPUT_INVALID") {
        const joined = yield* Effect.promise(() => lookup(fingerprint));
        if (joined !== undefined) return yield* settle(joined);
        done = yield* run(engine, fingerprint, stage, deadline);
      }
      const v = verdictOf(done, fingerprint, policyNow());
      if (v.backoff === true) backOff(fingerprint);
      if ("unchecked" in v) return yield* Effect.fail(v.unchecked);
      if (v.keep) yield* Effect.promise(() => store(fingerprint, v.verdict));
      return yield* settle(v.verdict);
    });

  const ensure = (fingerprint: string, path: string): Promise<EnsureOutcome> => {
    // By file too (6F Task 10 review N5): one content at two paths is two stagings, so the drift
    // of one file is never the other's answer; the job engine still runs one check per fingerprint.
    const at = `${fingerprint}\0${path}`;
    const running = ensuring.get(at);
    if (running !== undefined) return running;
    if (backedOff(fingerprint)) return Promise.resolve({ kind: "backedOff" });
    const stage = join(stageDir, `${randomUUID()}.svg`);
    const p = (async (): Promise<EnsureOutcome> => {
      try {
        if ((await lookup(fingerprint)) !== undefined) return { kind: "verdict" };
        await mkdir(stageDir, { recursive: true, mode: 0o700 });
        // A sniff and a copy (fin-node parses no SVG): the check reads these bytes. One look's
        // staging at a time (re-review of fd583fd4: a look meeting several large unchecked SVGs
        // would otherwise copy them all at once on the libuv pool); the checks themselves queue in
        // the job engine.
        const copied = staging.then(() => stageProbe(path, stage));
        staging = copied.catch(() => undefined);
        const probed = JSON.parse(await copied) as { kind?: string; fingerprint?: string };
        // The file changed since the manifest was written: the next look meets the new one.
        if (probed.kind !== "svg" || probed.fingerprint !== fingerprint) return { kind: "changed" };
        const exit = await Effect.runPromiseExit(check(fingerprint, stage));
        if (Exit.isSuccess(exit)) return { kind: "verdict", verdict: { ok: true, result: exit.value } };
        const e = Cause.squash(exit.cause) as FinError;
        if (e.code === "SVG_UNSAFE" || e.code === "SVG_INVALID") return { kind: "verdict", verdict: { ok: false, error: { code: e.code, message: e.message, details: e.details, ...(e.fix === undefined ? {} : { fix: e.fix }) } } };
        return { kind: "unchecked", error: e.code === "SVG_UNCHECKED" ? e : unchecked(fingerprint, "failed", { code: e.code, message: e.message, details: e.details }) };
      } catch (e) {
        deps.log?.(`svg check: ${fingerprint} was not checked: ${toFinError(e).message}`);
        return { kind: "unchecked", error: unchecked(fingerprint, "failed") };
      } finally {
        ensuring.delete(at);
        await rm(stage, { force: true }).catch(() => undefined);
      }
    })();
    ensuring.set(at, p);
    return p;
  };

  return {
    bind: (engine) => {
      bound = engine;
    },
    stagePath: () => {
      mkdirSync(stageDir, { recursive: true, mode: 0o700 });
      return join(stageDir, `${randomUUID()}.svg`);
    },
    discard: (stage) => rm(stage, { force: true }).catch(() => undefined),
    staged: (fingerprint) => stagedBy.get(fingerprint)?.values().next().value,
    check,
    passing: async (fingerprint) => {
      const v = await lookup(fingerprint);
      return v?.ok === true ? { fingerprint, blake3: v.result.blake3, raster: v.result.raster } : undefined;
    },
    verdict: lookup,
    ensure,
    settled: () => pruning,
  };
}

/** Checks for a host without server data: nothing staged or kept, every SVG `SVG_UNCHECKED {reason: workerUnavailable}`. */
function noChecks(): SvgChecks {
  return {
    bind: () => {},
    stagePath: () => undefined,
    discard: async () => {},
    staged: () => undefined,
    check: (fingerprint) => Effect.fail(unchecked(fingerprint, "workerUnavailable")),
    passing: async () => undefined,
    verdict: async () => undefined,
    ensure: async (fingerprint) => ({ kind: "unchecked", error: unchecked(fingerprint, "workerUnavailable") }),
    settled: async () => {},
  };
}

/**
 * A look's `in/svg-checks.json` (`prepare`, after the manifest is written into `inDir`): the
 * passing verdicts of the manifest's SVG assets. Each one without a verdict gets a check started
 * from its original (`ensure`); its layer is skipped `svgUnchecked` this time. Without `checks`
 * (a host with no media checks) the list is empty and no SVG is drawn.
 */
export async function writeLookSvgChecks(inDir: string, checks: (Pick<SvgChecks, "passing"> & { readonly ensure: (fingerprint: string, path: string) => Promise<unknown> }) | undefined): Promise<void> {
  const listed: SvgChecked[] = [];
  if (checks !== undefined) {
    const manifest = JSON.parse(await readFile(join(inDir, "manifest.json"), "utf8")) as RenderManifest;
    const seen = new Set<string>();
    for (const a of manifest.assets) {
      if (a.kind !== "svg" || seen.has(a.fingerprint)) continue;
      seen.add(a.fingerprint);
      const pass = await checks.passing(a.fingerprint);
      if (pass !== undefined) listed.push(pass);
      else if (a.original != null) void checks.ensure(a.fingerprint, a.original.path);
    }
  }
  const file: SvgChecksFile = { version: 1, checks: listed };
  await writeFile(join(inDir, "svg-checks.json"), JSON.stringify(file), { mode: 0o600 });
}
