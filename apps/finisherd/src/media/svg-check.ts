// `media.svgCheck` verdicts (6D Decision 13, owner decision 2026-11-15): an SVG is parsed, sanitised,
// converted and drawn only in a cold, single-use `fin-workers media` job, never in finisherd: fin-node
// parses no SVG at all, its probe only sniffs a leading `<` and stages the bytes. `asset.probe`
// submits a check over the staged bytes on a cache miss and waits; the check's answer gives the
// size and font families. The verdict is kept by (the staged bytes' BLAKE3, `RENDER_VERSION`, the SVG
// stack, the kind's version, the pre-pass's version: `mediaVersions()`, and the host's memory policy), in memory and in
// `<server-data>/media/svg-checks/` (pruned to `SVG_VERDICTS_KEPT` files, least recently used
// first), so a re-add is instant; `media.look`'s `prepare` lists the passing ones in
// `in/svg-checks.json` and starts checks for the SVGs it meets without one (their layers are
// skipped `LAYER_UNAVAILABLE {reason: svgUnchecked}` until a retry finds the verdict).
//
// The key is the BLAKE3 of the whole file as the probe staged it (fin-node's `stagedBlake3`; 6D
// Decision 29, owner 2026-11-17), never the probe's fingerprint, which samples a file of 192 KiB
// or more: two SVGs sharing a fingerprint are each checked. The job's params carry it, its
// `dedupe` is it, the worker refuses an input of another BLAKE3, and a pass answering another
// BLAKE3 is `SVG_UNCHECKED {reason: failed}`. Looks know an SVG only by its manifest fingerprint:
// an index (`<server-data>/media/svg-check-index/`, the same bound) keeps, per fingerprint, the
// BLAKE3 a check last passed for it (a refusal never moves it: re-review of 13c4f520 O1), and a
// look lists that pass; the worker draws only bytes of the listed BLAKE3 (`otherBytes` otherwise).
// A look's `ensure` starts nothing while that pass is kept; without one, it hashes the original in
// place and starts nothing when those bytes have a kept refusal, else it stages and checks them.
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
//
// **Faces** (#275, `svg-faces.ts`): a check may name the faces its text is converted with (the
// project's pins of the families the SVG's faceless pass answered), each font file held for the
// kind's `prepare` to copy into `in/fonts/<sha256>`. Its verdict is kept by (BLAKE3, faces); a
// faceless verdict's key is the one it always was, so verdicts kept before faces still answer, and
// only a faceless pass moves the fingerprint index (it is the one that names the families). A pass
// answering other faces than asked is no verdict (`SVG_UNCHECKED {reason: failed}`). A look lists,
// per SVG, the pass for the faces its project pins when one is kept (`lookPass`), else the
// faceless pass, and then starts the faced check (the look draws the SVG meanwhile, its pinned text
// a part skip `otherFaces`); a faced refusal is kept and lists the faceless pass with the refusal
// (`facesRefused`: the part skip says so, not retryable), and starts nothing. A faced check starts
// only for the bytes the fingerprint's pass names: a file changed under its fingerprint (hashed in
// place, or staged) is `changed`, never checked, and backed off for that file and pass only (#275).
import { randomUUID } from "node:crypto";
import { mkdirSync, rmSync } from "node:fs";
import { lstat, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { FinError, FinErrorData, JobOwner, JobView } from "@finisher/contracts";
import type { RenderManifest, SvgCheckResult, SvgChecked, SvgChecks as SvgChecksFile, SvgFace } from "@finisher/core-types";
import { mediaVersions, probe, stagedBlake3 } from "@finisher/fin-node";
import { Cause, Context, Effect, Exit } from "effect";
import { finError, toFinError } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_SVG_CHECK, MEDIA_SVG_CHECK_VERSION, SVG_CHECK_MAX_BYTES, SVG_CHECK_MEMORY } from "../jobs/kinds/media.svgCheck.ts";
import { crashOf, makeVerdictStore } from "./verdict-store.ts";
import { type Deadline, deadlineIn, waitLeft } from "./deadline.ts";
import { type FaceSource, facesFor, facesKey, facesRefused, faceSources, sameFaces, sortedFaces } from "./svg-faces.ts";
import { BUDGETS } from "@finisher/contracts/budgets";

/** How long `asset.probe` waits for a check: its queue time and its own few seconds, a second
 * run after a lost staging included (one deadline, `deadline.ts`; D4). */
export const SVG_CHECK_WAIT_MS = BUDGETS.serverWaitMs.svgCheck;
/** How long looks wait before they check a hung SVG again (`asset.probe` always checks again). */
export const SVG_HUNG_BACKOFF_MS = 10 * 60_000;
/** Verdict files kept on disk (about 400 B each): past it the least recently used go. */
export const SVG_VERDICTS_KEPT = 20_000;
/** Back-offs kept (past it the oldest go; expired ones go as they are met). */
const BACKOFFS_KEPT = 4096;
/** Under the `sampled` memory policy, the highest worker peak whose pass is kept: half the sampler's limit. */
export const SAMPLED_KEEP_PEAK_BYTES = ((SVG_CHECK_MEMORY.sampledMiB ?? 1024) * 1024 * 1024) / 2;

/** A verdict: a passing check's answer, or the error a failed one is. */
export type SvgVerdict = { readonly ok: true; readonly result: SvgCheckResult } | { readonly ok: false; readonly error: FinErrorData };

/** `changed`: a look's faced check met bytes other than its fingerprint's pass, or a font file other than its SHA-256 (`ensure` answers `changed`). */
type UncheckedReason = "workerUnavailable" | "cancelled" | "timeout" | "failed" | "interrupted" | "changed";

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

/**
 * The verdict a finished `media.svgCheck` job is, and whether it is kept (`keep: false` for a hang,
 * a sampler's kill, or under the `sampled` `policy` a pass whose peak passed
 * `SAMPLED_KEEP_PEAK_BYTES` or is unknown); `backoff`: looks wait `hungBackoffMs` before they check it again.
 */
export function verdictOf(
  job: JobView,
  fingerprint: string,
  policy?: string,
  blake3?: string,
  faces?: ReadonlyArray<SvgFace>,
): { readonly verdict: SvgVerdict; readonly keep: boolean; readonly backoff?: boolean } | { readonly unchecked: FinError; readonly backoff?: boolean } {
  if (job.state === "succeeded") {
    const result = job.result as SvgCheckResult;
    // A pass of other bytes than the key's (`blake3`, when given) is no verdict of these.
    if (blake3 !== undefined && result.blake3 !== blake3) return { unchecked: unchecked(fingerprint, "failed") };
    // Nor is one converted with other faces than asked (#275).
    if (faces !== undefined && !sameFaces(result.faces, faces)) return { unchecked: unchecked(fingerprint, "failed") };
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
      // What a file can make the worker die of (`crashOf`: an abort, a stack overflow, and on
      // Windows their NTSTATUS), else an interruption.
      const crash = crashOf(e.details);
      if (crash === "outside") return { unchecked: unchecked(fingerprint, "interrupted", e), backoff: true };
      return crash === "memory"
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
 * (the kept one that made it start nothing, or the check's answer, kept or not), `changed` (the
 * file's fingerprint is not the one asked for, or a look's faced check met bytes other than the
 * fingerprint's pass: backed off), `backedOff` (it hung or was interrupted lately, so
 * it is not checked again yet), or `unchecked` (the check could not run or ended without a verdict).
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
  /** The staged bytes of a queued check of the bytes whose BLAKE3 is `blake3` (the kind's `prepare`). */
  staged(blake3: string): string | undefined;
  /** The file of a queued check's font whose SHA-256 is `sha256` (the kind's `prepare`; #275). */
  font(sha256: string): string | undefined;
  /**
   * The verdict for the bytes staged at `stage` (the probe of a file whose fingerprint is
   * `fingerprint`), by their BLAKE3 (and `faces`, converted with: #275): kept, else checked now.
   * Fails with a failed verdict's error or `SVG_UNCHECKED`.
   */
  check(fingerprint: string, stage: string, faces?: ReadonlyArray<FaceSource>): Effect.Effect<SvgCheckResult, FinError>;
  /** The kept pass of the bytes a check last passed for `fingerprint`, as a look lists it (never runs a check). */
  passing(fingerprint: string): Promise<SvgChecked | undefined>;
  /**
   * The kept verdict of the bytes whose BLAKE3 is `blake3` converted with `faces` (none: the
   * faceless one, which `media.svgVerdict` answers: its client converts with no faces), passing or
   * failed (never runs a check; 6F Task 10).
   */
  verdict(blake3: string, faces?: ReadonlyArray<SvgFace>): Promise<SvgVerdict | undefined>;
  /**
   * What a look lists for `fingerprint` (#275): the pass for the faces `resolve` gives the
   * families its faceless pass answered, when kept; else the faceless pass, and `wants` those
   * faces when no verdict of them is kept (the look starts that check). None without a faceless pass.
   */
  lookPass(fingerprint: string, resolve: (families: ReadonlyArray<string>) => ReadonlyArray<FaceSource> | Promise<ReadonlyArray<FaceSource>>): Promise<LookPass | undefined>;
  /**
   * Checks the file at `path` (a project's asset) in the background unless `fingerprint` has a kept
   * pass, its bytes a kept refusal, one is running or it hung lately; never fails. Resolves when
   * done, with how it ended. `blake3` (`media.svgVerdict`, which hashed the file itself): the bytes
   * the caller holds; only their own kept verdict starts nothing, never a pass of other bytes
   * sharing the fingerprint, and the file is not hashed again here. `faces` (a look's `wants`):
   * the check of those faces, unless a verdict of them is kept for the bytes the fingerprint's
   * pass names.
   */
  ensure(fingerprint: string, path: string, blake3?: string, faces?: ReadonlyArray<FaceSource>): Promise<EnsureOutcome>;
  /** Resolves when the store's prunes so far are done (tests). */
  settled(): Promise<void>;
}

/** A look's listing of one SVG ([`SvgChecks.lookPass`]). */
export interface LookPass {
  readonly checked: SvgChecked;
  readonly wants?: ReadonlyArray<FaceSource>;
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
  const verdicts = makeVerdictStore<SvgVerdict>(dir, keepFiles, deps.log, "svg check");
  /** Per fingerprint, the BLAKE3 a check last passed for it (looks' way in; a refusal never moves it). */
  const index = makeVerdictStore<string>(join(serverData, "media", "svg-check-index"), keepFiles, deps.log, "svg check index");
  /** Each BLAKE3's staged copies, one per waiting check: any of them is the job's input. */
  const stagedBy = new Map<string, Set<string>>();
  /** Each font's files (by SHA-256), held while a check naming it waits: any of them is its input. */
  const fontsBy = new Map<string, Map<string, number>>();
  const ensuring = new Map<string, Promise<EnsureOutcome>>();
  /** Looks' back-off after a hang, a sampler's kill or an interruption, by key: until when (oldest first). */
  const backoffUntil = new Map<string, number>();
  const stageProbe = deps.stage ?? probe;
  /** Looks' stagings, one at a time: each copies a whole file on the libuv pool. */
  let staging: Promise<unknown> = Promise.resolve();
  let versions: ReturnType<typeof mediaVersions> | undefined;
  let bound: CheckEngine | undefined;

  let policy: string | undefined;
  /** The host's memory policy, once an engine with caps is known (`unknown` before: nothing is checked then). */
  const policyNow = (): string => {
    if (policy !== undefined) return policy;
    const engine = deps.engine?.() ?? bound;
    if (engine?.workers === undefined) return "unknown";
    policy = memoryPolicy(engine.workers().caps);
    return policy;
  };
  /**
   * A verdict's key, by the bytes' BLAKE3 and the faces converted with; the index's and the looks'
   * back-off's, by a fingerprint (and faces). No faces: the key as it was before faces (#275).
   */
  const keyOf = (id: string, faces: ReadonlyArray<SvgFace> = []): string => {
    versions ??= mediaVersions();
    const key = [id, versions.renderVersion, versions.svgStack, MEDIA_SVG_CHECK, MEDIA_SVG_CHECK_VERSION, versions.svgPrepass, policyNow()];
    return JSON.stringify(faces.length === 0 ? key : [...key, facesKey(faces)]);
  };
  const lookup = (blake3: string, faces?: ReadonlyArray<SvgFace>): Promise<SvgVerdict | undefined> => verdicts.lookup(keyOf(blake3, faces));
  /** The kept pass of the bytes a check last passed for `fingerprint`. */
  const passed = async (fingerprint: string): Promise<SvgCheckResult | undefined> => {
    const blake3 = await index.lookup(keyOf(fingerprint));
    const verdict = blake3 === undefined ? undefined : await lookup(blake3);
    return verdict?.ok === true ? verdict.result : undefined;
  };
  /** `fingerprint`'s bytes `blake3` have the kept verdict `v`: a pass is what looks list from now on. */
  const point = async (fingerprint: string, blake3: string, v: SvgVerdict): Promise<void> => {
    if (v.ok && (await index.lookup(keyOf(fingerprint))) !== blake3) await index.store(keyOf(fingerprint), blake3);
  };

  const settle = (v: SvgVerdict): Effect.Effect<SvgCheckResult, FinError> => (v.ok ? Effect.succeed(v.result) : Effect.fail(asError(v.error)));
  const backOff = (fingerprint: string, faces?: ReadonlyArray<SvgFace>) => {
    const key = keyOf(fingerprint, faces);
    const now = Date.now();
    for (const [k, until] of backoffUntil) if (until <= now || backoffUntil.size >= BACKOFFS_KEPT) backoffUntil.delete(k);
    backoffUntil.delete(key);
    backoffUntil.set(key, now + hungBackoffMs);
  };
  const backedOff = (fingerprint: string, faces?: ReadonlyArray<SvgFace>): boolean => {
    const key = keyOf(fingerprint, faces);
    const until = backoffUntil.get(key);
    if (until !== undefined && Date.now() >= until) backoffUntil.delete(key);
    return until !== undefined && Date.now() < until;
  };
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
  const holdFonts = (faces: ReadonlyArray<FaceSource>, by: number) => {
    for (const f of faces) {
      const files = fontsBy.get(f.sha256) ?? new Map<string, number>();
      const count = (files.get(f.path) ?? 0) + by;
      if (count > 0) files.set(f.path, count);
      else files.delete(f.path);
      if (files.size > 0) fontsBy.set(f.sha256, files);
      else fontsBy.delete(f.sha256);
    }
  };

  /** One job's end, waited for while `stage` (and the font files of `faces`) is held for it. */
  const run = (engine: CheckEngine, fingerprint: string, blake3: string, stage: string, deadline: Deadline, faces: ReadonlyArray<FaceSource>): Effect.Effect<JobView, FinError> =>
    Effect.gen(function* () {
      hold(blake3, stage);
      holdFonts(faces, 1);
      const named = faces.map((f) => ({ sha256: f.sha256, face: f.face }));
      const params = { fingerprint, blake3, ...(named.length === 0 ? {} : { faces: named }) };
      const job = yield* engine.submit(owner, { kind: MEDIA_SVG_CHECK, params, maxAttempts: 1 });
      const [done] = yield* engine.wait([job.id], { timeoutMs: waitLeft(deadline) });
      return done as JobView;
    }).pipe(
      Effect.catch((e: FinError) =>
        Effect.fail(unchecked(fingerprint, e.code === "WAIT_TIMEOUT" ? "timeout" : "workerUnavailable", { code: e.code, message: e.message, details: e.details })),
      ),
      Effect.ensuring(
        Effect.sync(() => {
          letGo(blake3, stage);
          holdFonts(faces, -1);
        }),
      ),
    );

  /** `expect` (a look's faced check): the BLAKE3 the staged bytes must have, else `SVG_UNCHECKED {reason: changed}`, nothing submitted. */
  const check = (fingerprint: string, stage: string, sources: ReadonlyArray<FaceSource> = [], expect?: string): Effect.Effect<SvgCheckResult, FinError> =>
    Effect.gen(function* () {
      // The faces, sorted and once each (a pin's face named under two keys is one face).
      const faces = sortedFaces(sources);
      const named = faces.length === 0 ? undefined : faces.map((f) => ({ sha256: f.sha256, face: f.face }));
      // Only a faceless verdict names the fingerprint's pass: it is the one that answers the families.
      const pointAt = (blake3: string, v: SvgVerdict) => (named === undefined ? point(fingerprint, blake3, v) : Promise.resolve());
      // The key: the whole staged file's BLAKE3 (module docs). A stage that cannot be read is no verdict.
      const blake3 = yield* Effect.tryPromise({ try: () => stagedBlake3(stage), catch: toFinError }).pipe(
        Effect.mapError((e) => unchecked(fingerprint, "failed", { code: e.code, message: e.message, details: e.details })),
      );
      if (expect !== undefined && blake3 !== expect) return yield* Effect.fail(unchecked(fingerprint, "changed"));
      const known = yield* Effect.promise(() => lookup(blake3, named));
      if (known !== undefined) {
        yield* Effect.promise(() => pointAt(blake3, known));
        return yield* settle(known);
      }
      const engine = deps.engine?.() ?? bound;
      if (engine === undefined) return yield* Effect.fail(unchecked(fingerprint, "workerUnavailable"));
      // One deadline for both runs (D4): `asset.probe` is held at most the table's wait.
      const deadline = deadlineIn(deps.waitMs ?? SVG_CHECK_WAIT_MS);
      let done = yield* run(engine, fingerprint, blake3, stage, deadline, faces);
      // A deduped job that started after every owner's staging was gone: the joined result, when
      // another owner's job kept one, else once more with these bytes.
      if (done.state === "failed" && done.error?.code === "JOB_INPUT_INVALID") {
        const joined = yield* Effect.promise(() => lookup(blake3, named));
        if (joined !== undefined) {
          yield* Effect.promise(() => pointAt(blake3, joined));
          return yield* settle(joined);
        }
        done = yield* run(engine, fingerprint, blake3, stage, deadline, faces);
        // A font file that is still other bytes than its SHA-256 (replaced since it was hashed): changed.
        const file = (done.error?.details as { file?: unknown } | undefined)?.file;
        if (done.state === "failed" && done.error?.code === "JOB_INPUT_INVALID" && typeof file === "string" && file.startsWith("in/fonts/")) return yield* Effect.fail(unchecked(fingerprint, "changed", done.error));
      }
      const v = verdictOf(done, fingerprint, policyNow(), blake3, named ?? []);
      if (v.backoff === true) backOff(fingerprint, named);
      if ("unchecked" in v) return yield* Effect.fail(v.unchecked);
      if (v.keep) {
        yield* Effect.promise(() => verdicts.store(keyOf(blake3, named), v.verdict));
        yield* Effect.promise(() => pointAt(blake3, v.verdict));
      }
      return yield* settle(v.verdict);
    });

  /**
   * The BLAKE3 of the file at `path`, hashed in place (only a read, of no more than a check takes),
   * one look's read or staging at a time (re-review of fd583fd4: a look meeting several large
   * unchecked SVGs would otherwise copy them all at once on the libuv pool; the checks themselves
   * queue in the job engine). Only a regular file is hashed (`lstat`: a link, a FIFO or a device is
   * never opened here, so its read cannot hold a pool thread and this queue; the hash refuses one
   * too). None when it is not one, is too large or cannot be read.
   */
  const hashInPlace = (path: string): Promise<string | undefined> => {
    const hashed = staging.then(async () => {
      const st = await lstat(path);
      return st.isFile() && st.size <= SVG_CHECK_MAX_BYTES ? stagedBlake3(path) : undefined;
    });
    staging = hashed.catch(() => undefined);
    return hashed.catch(() => undefined);
  };

  const ensure = (fingerprint: string, path: string, blake3?: string, sources: ReadonlyArray<FaceSource> = []): Promise<EnsureOutcome> => {
    const faces = sortedFaces(sources);
    const named = faces.length === 0 ? undefined : faces;
    // By file too (6F Task 10 review N5): one content at two paths is two stagings, so the drift
    // of one file is never the other's answer; the job engine still runs one check per BLAKE3
    // (and faces).
    const at = `${fingerprint}\0${path}\0${blake3 ?? ""}\0${facesKey(faces)}`;
    const running = ensuring.get(at);
    if (running !== undefined) return running;
    if (backedOff(fingerprint, named)) return Promise.resolve({ kind: "backedOff" });
    const stage = join(stageDir, `${randomUUID()}.svg`);
    /** A look's faced check of this file when it is not the pass's bytes `pass`: backed off (this file, those bytes only), never checked. */
    const drift = (pass: string) => `${fingerprint}\0${path}\0${pass}`;
    const changed = (pass: string): EnsureOutcome => (backOff(drift(pass), named), { kind: "changed" });
    let expect: string | undefined;
    const p = (async (): Promise<EnsureOutcome> => {
      try {
        if (named !== undefined && blake3 === undefined) {
          // A look's faces (#275): the kept verdict of them for the bytes the fingerprint's pass
          // names starts nothing; else the faced check of those bytes, when the file still is them
          // (hashed in place: a file changed under its fingerprint is never staged; the look lists
          // the pass of the old bytes, `otherBytes`, until the fingerprint moves).
          const pass = await passed(fingerprint);
          const own = pass === undefined ? undefined : await lookup(pass.blake3, named);
          if (own !== undefined) return { kind: "verdict", verdict: own };
          if (pass !== undefined) {
            if (backedOff(drift(pass.blake3), named)) return { kind: "backedOff" };
            if ((await hashInPlace(path)) !== pass.blake3) return changed(pass.blake3);
            expect = pass.blake3;
          }
        } else if (blake3 !== undefined) {
          // The caller's bytes (`media.svgVerdict`): their own kept verdict, else a check of them.
          const own = await lookup(blake3);
          if (own !== undefined) return { kind: "verdict", verdict: own };
        } else {
          // A pass kept for this fingerprint: what the look lists, nothing to stage.
          const pass = await passed(fingerprint);
          if (pass !== undefined) return { kind: "verdict", verdict: { ok: true, result: pass } };
          // Else bytes with a kept refusal start nothing (re-review of 13c4f520 O1: a refused file
          // sharing the fingerprint never stops another's check). The hash in place decides nothing
          // but this skip: the check keys the bytes it stages.
          const now = await hashInPlace(path);
          const known = now === undefined ? undefined : await lookup(now);
          if (known !== undefined && !known.ok) return { kind: "verdict", verdict: known };
        }
        await mkdir(stageDir, { recursive: true, mode: 0o700 });
        // A sniff and a copy (fin-node parses no SVG): the check reads these bytes.
        const copied = staging.then(() => stageProbe(path, stage));
        staging = copied.catch(() => undefined);
        const probed = JSON.parse(await copied) as { kind?: string; fingerprint?: string };
        // The file changed since the manifest was written: the next look meets the new one (a faced check backs off).
        if (probed.kind !== "svg" || probed.fingerprint !== fingerprint) return expect === undefined ? { kind: "changed" } : changed(expect);
        const exit = await Effect.runPromiseExit(check(fingerprint, stage, faces, expect));
        if (Exit.isSuccess(exit)) return { kind: "verdict", verdict: { ok: true, result: exit.value } };
        const e = Cause.squash(exit.cause) as FinError;
        // The staged bytes are not the pass's (the file changed after it was hashed), or a font file is not its SHA-256.
        if (expect !== undefined && e.code === "SVG_UNCHECKED" && (e.details as { reason?: unknown } | undefined)?.reason === "changed") return changed(expect);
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
    staged: (blake3) => stagedBy.get(blake3)?.values().next().value,
    font: (sha256) => fontsBy.get(sha256)?.keys().next().value,
    check,
    passing: async (fingerprint) => {
      const pass = await passed(fingerprint);
      return pass === undefined ? undefined : { fingerprint, blake3: pass.blake3, raster: pass.raster };
    },
    lookPass: async (fingerprint, resolve) => {
      const pass = await passed(fingerprint);
      if (pass === undefined) return undefined;
      const plain: SvgChecked = { fingerprint, blake3: pass.blake3, raster: pass.raster };
      const wants = sortedFaces(await resolve(pass.fonts));
      if (wants.length === 0) return { checked: plain };
      const v = await lookup(pass.blake3, wants);
      if (v === undefined) return { checked: plain, wants };
      // A faced refusal is kept: the faceless pass is listed with it, its pinned text undrawn and
      // not retryable (the worker's part skip `facesRefused`); no check starts.
      if (!v.ok) return { checked: { ...plain, facesRefused: facesRefused(wants, v.error) } };
      const faces = wants.map((f) => ({ sha256: f.sha256, face: f.face }));
      return { checked: { fingerprint, blake3: pass.blake3, raster: v.result.raster, faces } };
    },
    verdict: lookup,
    ensure,
    settled: async () => {
      await verdicts.settled();
      await index.settled();
    },
  };
}

/** Checks for a host without server data: nothing staged or kept, every SVG `SVG_UNCHECKED {reason: workerUnavailable}`. */
function noChecks(): SvgChecks {
  return {
    bind: () => {},
    stagePath: () => undefined,
    discard: async () => {},
    staged: () => undefined,
    font: () => undefined,
    check: (fingerprint) => Effect.fail(unchecked(fingerprint, "workerUnavailable")),
    passing: async () => undefined,
    lookPass: async () => undefined,
    verdict: async () => undefined,
    ensure: async (fingerprint) => ({ kind: "unchecked", error: unchecked(fingerprint, "workerUnavailable") }),
    settled: async () => {},
  };
}

/**
 * A look's `in/svg-checks.json` (`prepare`, after the manifest and the snapshot are written into
 * `inDir`): per SVG asset of the manifest, its pass for the faces the snapshot's project pins for
 * its families (`lookPass`, #275), starting the faced check it lacks with those faces' font files
 * (the manifest's font sources, `svg-faces.ts`); each one without a pass gets a check started from
 * its original (`ensure`), and its layer is skipped `svgUnchecked` this time. Each fingerprint is
 * listed and checked once, from the first of its assets' files not `changed` or backed off. Without `checks` (a
 * host with no media checks) the list is empty and no SVG is drawn.
 */
export async function writeLookSvgChecks(inDir: string, checks: Pick<SvgChecks, "lookPass" | "ensure"> | undefined): Promise<void> {
  const listed: SvgChecked[] = [];
  if (checks !== undefined) {
    const manifest = JSON.parse(await readFile(join(inDir, "manifest.json"), "utf8")) as RenderManifest;
    const pins = await readFile(join(inDir, "snapshot.json"), "utf8").then(
      (text) => (JSON.parse(text) as { project?: { fonts?: { pins?: Record<string, object> } } }).project?.fonts?.pins,
      () => undefined,
    );
    const resolve = (families: ReadonlyArray<string>) => faceSources(facesFor(families, pins), manifest);
    // Each fingerprint once, with its assets' files in order: a check moves to the next file when
    // one is changed or backed off (a drifted file never starves a healthy twin).
    const files = new Map<string, string[]>();
    for (const a of manifest.assets) if (a.kind === "svg") files.set(a.fingerprint, [...(files.get(a.fingerprint) ?? []), ...(a.original == null ? [] : [a.original.path])]);
    for (const [fingerprint, paths] of files) {
      const pass = await checks.lookPass(fingerprint, resolve);
      if (pass !== undefined) listed.push(pass.checked);
      const wants = pass === undefined ? undefined : pass.wants;
      if (pass !== undefined && wants === undefined) continue;
      void (async () => {
        for (const path of paths) if (!["changed", "backedOff"].includes((await checks.ensure(fingerprint, path, undefined, wants)).kind)) return;
      })();
    }
  }
  const file: SvgChecksFile = { version: 1, checks: listed };
  await writeFile(join(inDir, "svg-checks.json"), JSON.stringify(file), { mode: 0o600 });
}
