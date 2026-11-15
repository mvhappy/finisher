// The `media.svgCheck` kind (6D Decision 13, owner decision 2026-11-15): an SVG parsed and
// sanitised (the pre-pass: fin-node parses no SVG), converted by usvg, its font families scanned
// and its largest raster drawn in `fin-workers media`, **cold**: a cold spawn runs one job and
// exits, and the worker refuses the kind when warm, so every check has a process of its own that
// nothing else ever reuses (the throwaway worker of spec §11.1). The worker's sandbox profile
// applies as to every cold media job (its grant is the job's `in/svg.svg`, nothing else).
// - `prepare` copies the bytes `asset.probe` staged (`media/svg-check.ts`: the bytes its sniff
//   copied) into `in/svg.svg`; a check whose staging is gone fails `JOB_INPUT_INVALID` (the caller
//   answers the joined verdict, or checks once more).
// - Limits, set from measurements at the 4096² raster in release (plan 6D Decision 13): **10 s**
//   (`timeoutS`; the heaviest benign files measured took 2.4 s of CPU (a full-frame blur) and
//   3.5 s (a full-frame drop shadow) on a loaded 12-core machine; a hang costs one CPU for 10 s,
//   and looks back off for 10 min) and **512 MiB** resident (`fixedMiB`, enforced by the job host:
//   cgroup `memory.max` where it has cgroups, a Windows job object, else its RSS sampler; the
//   worst accepted inputs measured peaked at 313 MB (a 64 Mpx embedded PNG), 266 MB (a full-frame
//   blur) and 254 MB (240,000 paths)). On Linux the worker also caps its own address space at
//   1 GiB (`RLIMIT_AS`; an idle cold worker maps 164 MiB, and resvg maps untouched layers), which
//   a burst between samples cannot outrun. One attempt: a crash is the verdict, not a reason to retry.
// - Identity (`dedupe`): the fingerprint, so concurrent probes of one file share one check.
import { open } from "node:fs/promises";
import type { SvgCheckParams, SvgCheckResult } from "@finisher/core-types";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { KindSpec, MemoryRule } from "../kinds.ts";
import { mediaJournal } from "./media.journal.ts";

export const MEDIA_SVG_CHECK = "media.svgCheck";
/** The kind's version: part of a verdict's key (`media/svg-check.ts`). */
export const MEDIA_SVG_CHECK_VERSION = 1;
/** The check's time limit (s). */
export const SVG_CHECK_TIMEOUT_S = 10;
/** The check's resident-memory limit. */
export const SVG_CHECK_MEMORY: MemoryRule = { fixedMiB: 512 };
/** The largest SVG staged (the probe's whole-file limit). */
const MAX_BYTES = 256 * 1024 * 1024;

export interface SvgCheckKindDeps {
  /** The staged bytes of a check of `fingerprint` (`SvgChecks.staged`). */
  readonly staged: (fingerprint: string) => string | undefined;
  /** Tests shorten the limits. */
  readonly timeoutS?: number;
  readonly memory?: MemoryRule;
}

/** `media.svgCheck` v1. */
export function mediaSvgCheckKind(deps: SvgCheckKindDeps): KindSpec<SvgCheckParams, SvgCheckResult> {
  return {
    kind: MEDIA_SVG_CHECK,
    version: MEDIA_SVG_CHECK_VERSION,
    family: "media",
    scopes: ["project.read"],
    resources: ["cpu"],
    warm: false,
    defaultPriority: "normal",
    qos: "normal",
    timeoutS: deps.timeoutS ?? SVG_CHECK_TIMEOUT_S,
    maxAttempts: 1,
    files: [{ name: "in/svg.svg", mode: "read" }],
    memory: deps.memory ?? SVG_CHECK_MEMORY,
    dedupe: (p) => JSON.stringify([MEDIA_SVG_CHECK, p.fingerprint]),
    journal: mediaJournal,
    prepare: (ctx) =>
      Effect.tryPromise({
        try: async () => {
          const from = deps.staged(ctx.job.params.fingerprint);
          if (from === undefined) {
            throw finError("JOB_INPUT_INVALID", "the SVG to check is no longer staged", { file: "in/svg.svg" }, "probe the SVG again");
          }
          const src = await open(from, "r");
          try {
            const size = (await src.stat()).size;
            if (size > MAX_BYTES) throw finError("JOB_INPUT_INVALID", "the staged SVG is too large", { file: "in/svg.svg", size });
            const dst = await ctx.open("in/svg.svg", "w");
            try {
              const buf = Buffer.alloc(Math.min(size, 1 << 20) || 1);
              for (let at = 0; at < size; ) {
                const { bytesRead } = await src.read(buf, 0, Math.min(buf.length, size - at), at);
                if (bytesRead === 0) break;
                await dst.write(buf, 0, bytesRead);
                at += bytesRead;
              }
            } finally {
              await dst.close();
            }
          } finally {
            await src.close();
          }
        },
        catch: toFinError,
      }),
  };
}
