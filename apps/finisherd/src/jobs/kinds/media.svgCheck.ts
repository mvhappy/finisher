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
//   and looks back off for 10 min). Memory: **1 GiB of address space, hard, on Linux** (the
//   worker's own `RLIMIT_AS`, set before it reads its input: deterministic, an allocation past it
//   aborts, `SVG_UNSAFE {reason: memory}`, kept), and **512 MiB where cgroups exist**
//   (`fixedMiB`; exact, kept): resident (charged) memory under cgroup `memory.max`. A
//   Windows job object (`JOB_OBJECT_LIMIT_JOB_MEMORY`) limits **commit charge** instead, which
//   counts resvg's zero-filled layers when they are allocated, touched or not (on Linux 8 nested
//   full-frame opacity groups map 665 MB for 133 MB resident, 8 nested masks 829 MB), so there
//   the limit is **1 GiB of commit** (`commitMiB`, #462): measured on Windows 11 at 4096², 8
//   nested full-frame masks, 8 nested opacity groups and a full-frame drop shadow are refused at
//   512 MiB and pass at 768 MiB, as do full-frame blurs; 1 GiB matches Linux's address-space
//   limit (plan 6D Decision 13). Where the job host only
//   samples memory once a second (no delegated cgroups, macOS) its limit is a **1 GiB backstop**
//   (`sampledMiB`): above the worst accepted mapping measured (829 MB of address space for 8
//   nested full-frame masks at 4096², 705–730 MB for full-frame filter chains), and on Linux
//   equal to the address-space limit, which a resident figure can never pass, so there the
//   sampler never decides; its kill (macOS) is not kept but backed off like a
//   hang (`media/svg-check.ts`; Task 14 re-review of fd583fd4, S2: 8 identical files near 512 MiB
//   got 7 passes and 1 refusal). **On macOS a pass can depend on sampling:** with no address-space
//   limit there, a file whose brief peak the sampler misses passes, so a pass is kept only when
//   the worker's own high-water mark (`peakRssBytes`) is at most half the sampler's limit
//   (`media/svg-check-verdict.ts` `SAMPLED_KEEP_PEAK_BYTES`; second review of 455bb558, B); validation
//   owed: a counting allocator in check mode would make it exact. The verdict key
//   names the host's memory policy, so no verdict crosses hosts or policies. One attempt: a crash
//   is the verdict, not a reason to retry.
// - Identity (`dedupe`): the staged bytes' BLAKE3 (`params.blake3`, 6D Decision 29, owner 2026-11-17:
//   never the probe's sampled fingerprint), so concurrent probes of the same bytes share one check
//   and two files that only share a fingerprint do not. The worker refuses an input whose BLAKE3 is
//   not `params.blake3` (`JOB_INPUT_INVALID`). v2: v1's params had no `blake3`.
// - Faces (#275): `params.faces` (optional, so v2 still) names the pinned faces the text is
//   converted with; each font file is granted as `in/fonts/<sha256>` and `prepare` copies it from
//   the file the checks hold for it (`SvgChecks.font`: the font cache's, or a font asset's; a
//   regular file, opened without blocking, at most `MAX_FONT_FILE_BYTES`); the worker refuses
//   bytes not of that SHA-256. A faced check's identity adds its faces, so it never joins a
//   faceless one of the same bytes (whose identity is unchanged).
import { constants } from "node:fs";
import { type FileHandle, open } from "node:fs/promises";
import type { SvgCheckParams, SvgCheckResult } from "@finisher/core-types";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { KindSpec, MemoryRule } from "../kinds.ts";
import type { MediaKindRegister } from "./media.look.ts";
import { mediaJournal } from "./media.journal.ts";
import { MAX_FONT_FILE_BYTES } from "../../media/font-stage.ts";
import { facesKey } from "../../media/svg-faces.ts";

export const MEDIA_SVG_CHECK = "media.svgCheck";
/** The kind's version: part of a verdict's key (`media/svg-check.ts`). 2: params carry `blake3` (6D Decision 29). */
export const MEDIA_SVG_CHECK_VERSION = 2;
/** The check's time limit (s). */
export const SVG_CHECK_TIMEOUT_S = 10;
/**
 * The check's memory limit: 512 MiB resident under cgroups, 1 GiB of commit charge under a
 * Windows job object (#462), else the sampler's 1 GiB backstop.
 */
export const SVG_CHECK_MEMORY: MemoryRule = { fixedMiB: 512, sampledMiB: 1024, commitMiB: 1024 };
/**
 * The font copy's open: not waiting on a FIFO, never making a terminal the daemon's controlling one
 * (as fin-probe's `open.rs` for a user-supplied path; Windows has neither flag: 0). The handle's own
 * stat refuses anything but a regular file.
 */
export const FONT_COPY_FLAGS = constants.O_RDONLY | (constants.O_NONBLOCK ?? 0) | (constants.O_NOCTTY ?? 0);
/** The largest SVG staged (the probe's whole-file limit). */
export const SVG_CHECK_MAX_BYTES = 256 * 1024 * 1024;

export interface SvgCheckKindDeps {
  /** The staged bytes of a check of the bytes whose BLAKE3 is `blake3` (`SvgChecks.staged`). */
  readonly staged: (blake3: string) => string | undefined;
  /** The file of a queued check's font whose SHA-256 is `sha256` (`SvgChecks.font`); absent: none (a faced check fails `JOB_INPUT_INVALID`). */
  readonly font?: (sha256: string) => string | undefined;
  /** Tests shorten the limits. */
  readonly timeoutS?: number;
  readonly memory?: MemoryRule;
}

/** `media.svgCheck` v2. */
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
    files: (p) => [{ name: "in/svg.svg", mode: "read" as const }, ...[...new Set((p.faces ?? []).map((f) => f.sha256))].sort().map((sha) => ({ name: `in/fonts/${sha}`, mode: "read" as const }))],
    memory: deps.memory ?? SVG_CHECK_MEMORY,
    dedupe: (p) => JSON.stringify(p.faces === undefined || p.faces.length === 0 ? [MEDIA_SVG_CHECK, p.blake3] : [MEDIA_SVG_CHECK, p.blake3, facesKey(p.faces)]),
    journal: mediaJournal,
    prepare: (ctx) =>
      Effect.tryPromise({
        try: async () => {
          const from = deps.staged(ctx.job.params.blake3);
          if (from === undefined) {
            throw finError("JOB_INPUT_INVALID", "the SVG to check is no longer staged", { file: "in/svg.svg" }, "probe the SVG again");
          }
          await copyInto(await open(from, "r"), "in/svg.svg", SVG_CHECK_MAX_BYTES, (name) => ctx.open(name, "w"));
          for (const sha of new Set((ctx.job.params.faces ?? []).map((f) => f.sha256))) {
            const name = `in/fonts/${sha}`;
            const font = deps.font?.(sha);
            if (font === undefined) throw finError("JOB_INPUT_INVALID", "a font file the check names is not held for it", { file: name }, "look again");
            const src = await open(font, FONT_COPY_FLAGS);
            await copyInto(src, name, MAX_FONT_FILE_BYTES, (n) => ctx.open(n, "w"));
          }
        },
        catch: toFinError,
      }),
  };
}

/** Copies the regular file `src` (closed after) of at most `max` bytes into the job file `name`. */
async function copyInto(src: FileHandle, name: string, max: number, create: (name: string) => Promise<FileHandle>): Promise<void> {
  try {
    const st = await src.stat();
    if (!st.isFile()) throw finError("JOB_INPUT_INVALID", "an input to check is not a regular file", { file: name });
    const size = st.size;
    if (size > max) throw finError("JOB_INPUT_INVALID", "an input to check is too large", { file: name, size });
    const dst = await create(name);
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
}

/** Registers the kind given `svgChecks` (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry, deps) => {
  if (deps.svgChecks !== undefined) registry.registerKind(mediaSvgCheckKind({ staged: deps.svgChecks.staged, font: deps.svgChecks.font, ...deps.svgCheckLimits }));
};
