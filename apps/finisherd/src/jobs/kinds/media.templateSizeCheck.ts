// The `media.templateSizeCheck` kind (#238, spec §11.1): `media.templateCheck`'s check of the same
// staged bytes, drawn at a size class (`side`: 1024, 2048, 4096 or 8192; fin-media's
// `template_class_raster`) a look met first (`media/template-size-check.ts`), in a cold
// single-use worker as the base check is.
// - `prepare` is the base check's (`copyStaged`): the bytes staged for `params.blake3`.
// - Limits: **60 s** (`timeoutS`; a test-hooks build takes `FIN_TEST_TEMPLATE_CHECK_TIMEOUT_S`),
//   and memory by class (`templateSizeMemory`: 512 MiB enforced / 1 GiB sampled / 1 GiB of commit
//   charge under a Windows job object at 1024 and 2048, 1 GiB / 1.5 GiB / 2 GiB at 4096,
//   2 GiB / 3 GiB / 4 GiB at 8192), with the worker's own address space by class on Linux; the frame's own plan is the look's budget (768 MiB). One attempt.
// - Identity (`dedupe`): the bytes' BLAKE3 and the side.
import type { TemplateSizeCheckParams, TemplateSizeCheckResult } from "@finisher/core-types";
import { MEDIA_TEMPLATE_SIZE_CHECK, MEDIA_TEMPLATE_SIZE_CHECK_VERSION, templateSizeMemory } from "../../media/template-size-check.ts";
import type { KindSpec, MemoryRule } from "../kinds.ts";
import type { MediaKindRegister } from "./media.look.ts";
import { mediaJournal } from "./media.journal.ts";
import { copyStaged, templateCheckTimeoutS } from "./media.templateCheck.ts";
import { testHooks } from "@finisher/fin-node";

/** The check's time limit (s): a large class draws up to 64 Mpx a frame. */
export const TEMPLATE_SIZE_CHECK_TIMEOUT_S = 60;

export interface TemplateSizeCheckKindDeps {
  readonly staged: (blake3: string) => string | undefined;
  /** Tests shorten the limits. */
  readonly timeoutS?: number;
  readonly memory?: MemoryRule;
}

/** `media.templateSizeCheck` v1. */
export function mediaTemplateSizeCheckKind(deps: TemplateSizeCheckKindDeps): KindSpec<TemplateSizeCheckParams, TemplateSizeCheckResult> {
  return {
    kind: MEDIA_TEMPLATE_SIZE_CHECK,
    version: MEDIA_TEMPLATE_SIZE_CHECK_VERSION,
    family: "media",
    scopes: ["project.read"],
    resources: ["cpu"],
    warm: false,
    defaultPriority: "normal",
    qos: "normal",
    // A test-hooks build's `FIN_TEST_TEMPLATE_CHECK_TIMEOUT_S` holds for both checks.
    timeoutS: deps.timeoutS ?? templateCheckTimeoutS(process.env, testHooks !== undefined, TEMPLATE_SIZE_CHECK_TIMEOUT_S),
    maxAttempts: 1,
    files: [{ name: "in/template.lottie", mode: "read" }],
    memory: (p) => deps.memory ?? templateSizeMemory(p.side),
    dedupe: (p) => JSON.stringify([MEDIA_TEMPLATE_SIZE_CHECK, p.blake3, p.side]),
    journal: mediaJournal,
    prepare: copyStaged<TemplateSizeCheckParams>(deps.staged),
  };
}

/** Registers the kind given `templateChecks` (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry, deps) => {
  if (deps.templateChecks !== undefined) registry.registerKind(mediaTemplateSizeCheckKind({ staged: deps.templateChecks.staged, ...deps.templateCheckLimits }));
};
