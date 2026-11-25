// What a finished `media.svgCheck` job's end is (`verdictOf`), and the host's memory policy a
// verdict's key carries (split out of `svg-check.ts`, #277).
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
import type { FinError, FinErrorData, JobView } from "@finisher/contracts";
import type { SvgCheckResult, SvgFace } from "@finisher/core-types";
import { finError, finErrorRaw } from "../errors.ts";
import { SVG_CHECK_MEMORY } from "../jobs/kinds/media.svgCheck.ts";
import { sameFaces } from "./svg-faces.ts";
import { crashOf } from "./verdict-store.ts";

/** Under the `sampled` memory policy, the highest worker peak whose pass is kept: half the sampler's limit. */
export const SAMPLED_KEEP_PEAK_BYTES = ((SVG_CHECK_MEMORY.sampledMiB ?? 1024) * 1024 * 1024) / 2;

/** A verdict: a passing check's answer, or the error a failed one is. */
export type SvgVerdict = { readonly ok: true; readonly result: SvgCheckResult } | { readonly ok: false; readonly error: FinErrorData };

/** `changed`: a look's faced check met bytes other than its fingerprint's pass, or a font file other than its SHA-256 (`ensure` answers `changed`). */
export type UncheckedReason = "workerUnavailable" | "cancelled" | "timeout" | "failed" | "interrupted" | "changed";

const FIX_INVALID = "export the SVG again from its editor (plain SVG, sizes in px)";
const FIX_UNSAFE =
  "simplify the SVG (fewer nested patterns, masks, filters and text) or export it again from its editor";

export function unchecked(fingerprint: string, reason: UncheckedReason, cause?: FinErrorData): FinError {
  return finError(
    "SVG_UNCHECKED",
    `the SVG could not be checked (${reason})`,
    { fingerprint, reason, ...(cause === undefined ? {} : { cause: cause.code }) },
    "add the SVG again when media workers are available (fin status)",
  );
}

export const asError = (e: FinErrorData): FinError => finErrorRaw(e.code, e.message, e.details, e.fix);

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

/**
 * The host's memory policy, part of a verdict's key (follow-up review of 6b3cffbb): a store
 * written under one policy is not reused under another, since what passes depends on it.
 * `cgroup` (Linux with delegated cgroups: 512 MiB resident and the 1 GiB address space),
 * `jobObjectCommit` (Windows: 1 GiB of commit charge; `jobObject` was its 512 MiB, whose
 * refusals are not reused, #462), `addressSpace` (Linux without cgroups: the 1 GiB address space)
 * or `sampled` (macOS: the job host's 1 GiB sampler only).
 */
export function memoryPolicy(caps: { readonly cgroupMemory: boolean }, platform: NodeJS.Platform = process.platform): string {
  if (caps.cgroupMemory) return platform === "win32" ? "jobObjectCommit" : "cgroup";
  return platform === "linux" ? "addressSpace" : "sampled";
}
