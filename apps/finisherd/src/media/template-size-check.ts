// Template checks by size class (#238, spec §11.1): the base `media.templateCheck` draws at 256 px,
// but a look may draw a template up to 8192 px a side. A look's raster above 256 px is drawn only
// with a kept pass of `media.templateSizeCheck` at its class (the smallest of
// `TEMPLATE_SIZE_CLASSES` holding its longer side; fin-media's `template_size_class`). The look
// asks the host for a class with no verdict and waits for its check within its budget
// (`template-size-wait.ts`); only if that does not pass in time does the worker skip the layer
// `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side}`, and the look's end asks for the check
// again (`noteTemplateSizeSkips`, joining the one still running). Coverage is monotone: a
// pass at C covers every class up to C, a kept refusal at C every class from C, so a look's
// `in/template-checks.json` lists, per fingerprint, the largest class passed (`side`) and the
// smallest refused (`refused`). The verdicts share the base check's store under their own key
// (`templateCheckKey` with a side); the base key is unchanged, so no verdict kept before moves.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { TEMPLATE_SIZE_CLASSES as CONTRACT_SIZE_CLASSES } from "@finisher/contracts";
import type { RenderManifest } from "@finisher/core-types";
import type { MemoryRule } from "../jobs/kinds.ts";
import { readBinding } from "../jobs/materialiser.ts";
import { MEDIA_TEMPLATE_CHECK, MEDIA_TEMPLATE_CHECK_VERSION, TEMPLATE_CHECK_RULES } from "../jobs/kinds/media.templateCheck.ts";

/** The base check's side: a raster whose longer side fits it needs only the base pass. */
export const TEMPLATE_BASE_SIDE = 256;
/** The size classes (fin-media's `TEMPLATE_SIZE_CLASSES`; contracts' copy, which `media.templateVerdict`'s `side` takes). */
export const TEMPLATE_SIZE_CLASSES: readonly number[] = CONTRACT_SIZE_CLASSES;
export const MEDIA_TEMPLATE_SIZE_CHECK = "media.templateSizeCheck";
export const MEDIA_TEMPLATE_SIZE_CHECK_VERSION = 1;

export function isSizeClass(side: unknown): side is number {
  return typeof side === "number" && TEMPLATE_SIZE_CLASSES.includes(side);
}

/**
 * A sized check's memory by class (fin-media's `template_size_limits`, whose address space the
 * worker sets): resident where the kernel enforces it, the sampler's backstop, and the commit
 * charge under a Windows job object (as the base check's, #462: twice the resident limit, the
 * class's address space).
 */
const MEMORY_MIB: Readonly<Record<number, { readonly enforced: number; readonly sampled: number; readonly commit: number }>> = {
  1024: { enforced: 512, sampled: 1024, commit: 1024 },
  2048: { enforced: 512, sampled: 1024, commit: 1024 },
  4096: { enforced: 1024, sampled: 1536, commit: 2048 },
  8192: { enforced: 2048, sampled: 3072, commit: 4096 },
};

/** The memory rule of a check at `side`: the class's where the kernel enforces it, else the sampler's backstop. */
export function templateSizeMemory(side: number): MemoryRule {
  const m = MEMORY_MIB[side] ?? (MEMORY_MIB[8192] as { enforced: number; sampled: number; commit: number });
  return { fixedMiB: m.enforced, sampledMiB: m.sampled, commitMiB: m.commit };
}

/** Under the `sampled` memory policy, the highest worker peak whose pass at `side` is kept: half the class's sampler limit. */
export function templateSizeKeepPeakBytes(side: number): number {
  return ((templateSizeMemory(side).sampledMiB ?? 0) * 1024 * 1024) / 2;
}

/**
 * A verdict's key: the bytes' BLAKE3, the render version, the thorvg linked, the kind and its
 * version, the check rules and the memory policy; a sized check's names its kind and its side.
 * Without `side` it is the base check's key as kept since 6D (byte for byte).
 */
export function templateCheckKey(blake3: string, versions: { readonly renderVersion: number | string; readonly templateStack: string }, policy: string, side?: number): string {
  if (side === undefined) return JSON.stringify([blake3, versions.renderVersion, versions.templateStack, MEDIA_TEMPLATE_CHECK, MEDIA_TEMPLATE_CHECK_VERSION, TEMPLATE_CHECK_RULES, policy]);
  return JSON.stringify([blake3, versions.renderVersion, versions.templateStack, MEDIA_TEMPLATE_SIZE_CHECK, MEDIA_TEMPLATE_SIZE_CHECK_VERSION, TEMPLATE_CHECK_RULES, policy, side]);
}

/** What the kept sized verdicts of one file's bytes cover. */
export interface SizeCoverage {
  /** The largest class with a kept pass (`TEMPLATE_BASE_SIDE`: none). */
  readonly side: number;
  /** The smallest class with a kept refusal, and its reason. */
  readonly refused?: { readonly side: number; readonly reason: string };
}

/** The coverage of the kept verdicts `verdictAt(side)` gives for each class (monotone: module docs). */
export async function sizeCoverage(verdictAt: (side: number) => Promise<{ readonly ok: boolean; readonly reason?: string } | undefined>): Promise<SizeCoverage> {
  let side = TEMPLATE_BASE_SIDE;
  let refused: SizeCoverage["refused"];
  for (const c of TEMPLATE_SIZE_CLASSES) {
    const v = await verdictAt(c);
    if (v?.ok === true) side = c;
    else if (v !== undefined && refused === undefined) refused = { side: c, reason: v.reason ?? "failed" };
  }
  // A refusal below a pass is stale for the classes the pass covers.
  return refused === undefined || refused.side <= side ? { side } : { side, refused };
}

/** A worker's skip of one layer, as a look's or a preview's result lists it. */
interface Skip {
  readonly code?: unknown;
  readonly details?: unknown;
}

/**
 * Starts the sized checks a look's skips ask for (`media.look` and `media.previewFrames`'
 * `onSucceeded`): each `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side, fingerprint}` whose side
 * is a class and whose fingerprint is a template asset of the look's own `in/manifest.json`, its
 * original where the look's binding placed it (#327: the host's path, never the worker's), once
 * per (fingerprint, side). The look does not wait.
 */
export async function noteTemplateSizeSkips(
  inDir: string,
  skipped: ReadonlyArray<Skip> | undefined,
  checks: { readonly ensure: (fingerprint: string, path: string, side?: number) => Promise<void> } | undefined,
): Promise<void> {
  if (checks === undefined || skipped === undefined) return;
  const wanted = new Map<string, { fingerprint: string; side: number }>();
  for (const s of skipped) {
    const d = (s.details ?? {}) as { reason?: unknown; side?: unknown; fingerprint?: unknown };
    if (s.code !== "TEMPLATE_UNCHECKED" || d.reason !== "sizeUnchecked" || !isSizeClass(d.side) || typeof d.fingerprint !== "string") continue;
    wanted.set(JSON.stringify([d.fingerprint, d.side]), { fingerprint: d.fingerprint, side: d.side });
  }
  if (wanted.size === 0) return;
  const manifest = JSON.parse(await readFile(join(inDir, "manifest.json"), "utf8")) as RenderManifest;
  const bound = await readBinding(inDir);
  for (const { fingerprint, side } of wanted.values()) {
    const a = manifest.assets.find((x) => x.kind === "lottieTemplate" && x.fingerprint === fingerprint);
    const original = a === undefined ? undefined : bound.file(a.input);
    if (original !== undefined) void checks.ensure(fingerprint, original.path, side);
  }
}
