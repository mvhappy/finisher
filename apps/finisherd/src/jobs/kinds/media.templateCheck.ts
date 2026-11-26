// The `media.templateCheck` kind (6D Decisions 17 and 27, spec §11.1): a Lottie template read,
// loaded by thorvg and drawn (first, middle and last frames, and one with every slot set) in
// `fin-workers media`, **cold**: a cold spawn runs one job and exits, and the worker refuses the
// kind when warm, so every check has a process of its own that nothing else ever reuses (the
// throwaway worker of spec §11.1). The worker's sandbox profile applies as to every cold media
// job (its grant is the job's `in/template.lottie`, nothing else).
// - `prepare` copies the bytes `asset.probe` or the commit gate staged (`media/template-check.ts`:
//   the bytes the probe read) into `in/template.lottie`; a check whose staging is gone fails
//   `JOB_INPUT_INVALID` (the caller answers the joined verdict, or checks once more).
// - Limits: **15 s** (`timeoutS`, spec §11.1: a check runs in about a second; a test-hooks build
//   takes `FIN_TEST_TEMPLATE_CHECK_TIMEOUT_S`), and the SVG check's memory rule (512 MiB resident under
//   cgroups, 1 GiB of commit charge under a Windows job object, else the sampler's 1 GiB backstop) with, on Linux, the worker's own 1 GiB
//   address space (`RLIMIT_AS`); the frame's own plan is Task 23's `lottie::budget`. One attempt:
//   a crash is the verdict, not a reason to retry.
// - Identity (`dedupe`): the staged bytes' BLAKE3 (`params.blake3`, 6D Decision 29, owner 2026-11-17:
//   never the probe's sampled fingerprint), so concurrent probes and commits of the same bytes share
//   one check and two files that only share a fingerprint do not. The worker refuses an input whose
//   BLAKE3 is not `params.blake3` (`JOB_INPUT_INVALID`). v2: v1's params had no `blake3`.
import { open } from "node:fs/promises";
import type { TemplateCheckParams, TemplateCheckResult } from "@finisher/core-types";
import { testHooks } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { KindSpec, MemoryRule } from "../kinds.ts";
import type { MediaKindRegister } from "./media.look.ts";
import { mediaJournal } from "./media.journal.ts";
import { SVG_CHECK_MEMORY } from "./media.svgCheck.ts";

export const MEDIA_TEMPLATE_CHECK = "media.templateCheck";
/** The kind's version: part of a verdict's key (`media/template-check.ts`). 2: params carry `blake3` (6D Decision 29). */
export const MEDIA_TEMPLATE_CHECK_VERSION = 2;
/**
 * The worker's check rules a verdict holds for: part of a verdict's key beside the kind's version,
 * which names the params too (fin-node's `validateJobParams` table) and so moves only with them.
 * Bumped whenever `fin-workers` (`src/media/template_check.rs`) passes or refuses other templates,
 * so every kept verdict and listed pass of the old rules is checked again. 1: the 6D check;
 * 2: each bound slot is checked alone (#239).
 */
export const TEMPLATE_CHECK_RULES = 2;
/** The check's time limit (s, spec §11.1). */
export const TEMPLATE_CHECK_TIMEOUT_S = 15;
/** The check's memory limit: the SVG check's (Task 24: "bound the check's memory like the SVG check"). */
export const TEMPLATE_CHECK_MEMORY: MemoryRule = SVG_CHECK_MEMORY;
/** The largest dotLottie staged (the probe's whole-file limit). */
const MAX_BYTES = 256 * 1024 * 1024;
const INPUT = "in/template.lottie";

/** The time limit (`fallback`, the base check's unless given) a test-hooks build takes from `FIN_TEST_TEMPLATE_CHECK_TIMEOUT_S` (release builds never). */
export function templateCheckTimeoutS(env: Readonly<Record<string, string | undefined>> = process.env, testBuild = testHooks !== undefined, fallback = TEMPLATE_CHECK_TIMEOUT_S): number {
  const set = Number(env.FIN_TEST_TEMPLATE_CHECK_TIMEOUT_S);
  return testBuild && Number.isFinite(set) && set > 0 ? set : fallback;
}

export interface TemplateCheckKindDeps {
  /** The staged bytes of a check of the bytes whose BLAKE3 is `blake3` (`TemplateChecks.staged`). */
  readonly staged: (blake3: string) => string | undefined;
  /** Tests shorten the limits. */
  readonly timeoutS?: number;
  readonly memory?: MemoryRule;
}

/** `media.templateCheck` v2. */
export function mediaTemplateCheckKind(deps: TemplateCheckKindDeps): KindSpec<TemplateCheckParams, TemplateCheckResult> {
  return {
    kind: MEDIA_TEMPLATE_CHECK,
    version: MEDIA_TEMPLATE_CHECK_VERSION,
    family: "media",
    scopes: ["project.read"],
    resources: ["cpu"],
    warm: false,
    defaultPriority: "normal",
    qos: "normal",
    timeoutS: deps.timeoutS ?? templateCheckTimeoutS(),
    maxAttempts: 1,
    files: [{ name: INPUT, mode: "read" }],
    memory: deps.memory ?? TEMPLATE_CHECK_MEMORY,
    dedupe: (p) => JSON.stringify([MEDIA_TEMPLATE_CHECK, p.blake3]),
    journal: mediaJournal,
    prepare: copyStaged(deps.staged),
  };
}

/** The `prepare` of a template check (base or sized, #238): the staged bytes of `params.blake3` into `in/template.lottie`. */
export function copyStaged<P extends { readonly blake3: string }>(staged: (blake3: string) => string | undefined): NonNullable<KindSpec<P, unknown>["prepare"]> {
  return (ctx) =>
      Effect.tryPromise({
        try: async () => {
          const from = staged(ctx.job.params.blake3);
          if (from === undefined) {
            throw finError("JOB_INPUT_INVALID", "the template to check is no longer staged", { file: INPUT }, "probe the template again");
          }
          const src = await open(from, "r");
          try {
            const size = (await src.stat()).size;
            if (size > MAX_BYTES) throw finError("JOB_INPUT_INVALID", "the staged template is too large", { file: INPUT, size });
            const dst = await ctx.open(INPUT, "w");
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
      });
}

/** Registers the kind given `templateChecks` (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry, deps) => {
  if (deps.templateChecks !== undefined) registry.registerKind(mediaTemplateCheckKind({ staged: deps.templateChecks.staged, ...deps.templateCheckLimits }));
};
