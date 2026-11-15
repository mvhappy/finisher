// The `media.svgCheck` kind (6D Decision 13, owner decision 2026-11-15): an SVG converted by usvg,
// its font families scanned and its largest raster drawn in `fin-workers media`, **cold**: a cold
// spawn runs one job and exits, and the worker refuses the kind when warm, so every check has a
// process of its own that nothing else ever reuses (the throwaway worker of spec §11.1). The
// worker's sandbox profile applies as to every cold media job (its grant is the job's `in/svg.svg`,
// nothing else).
// - `prepare` copies the bytes `asset.probe` staged (`media/svg-check.ts`: the bytes its
//   pre-pass read) into `in/svg.svg`; a check whose staging is gone fails `JOB_INPUT_INVALID`
//   (the caller answers `SVG_UNCHECKED`).
// - Limits: **5 s** (`timeoutS`; the heaviest benign file measured, a blur filter at the 4096²
//   raster, took 0.29 s in release, 17× under it; a hang costs one CPU for 5 s) and **1 GiB**
//   resident (`fixedMiB`, enforced by the job host: cgroup `memory.max` where it has cgroups, a
//   Windows job object, else its RSS sampler; 5× the 193 MB that file peaked at). On Linux the
//   worker also caps its own address space at 1.5 GiB (`RLIMIT_AS`; an idle cold worker maps 164 MiB),
//   which a burst between samples cannot outrun. One attempt: a crash is the verdict, not a reason to retry.
// - Identity (`dedupe`): the fingerprint, so concurrent probes of one file share one check.
import { open } from "node:fs/promises";
import type { SvgCheckParams, SvgCheckResult } from "@finisher/core-types";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { KindSpec, MemoryRule } from "../kinds.ts";
import { mediaJournal } from "./media.journal.ts";

export const MEDIA_SVG_CHECK = "media.svgCheck";
/** The check's time limit (s). */
export const SVG_CHECK_TIMEOUT_S = 5;
/** The check's resident-memory limit. */
export const SVG_CHECK_MEMORY: MemoryRule = { fixedMiB: 1024 };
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
    version: 1,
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
