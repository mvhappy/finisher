// The `media.exportCheck` kind (#778): `checkExportOutput`'s check of an export whose sample
// tables are over the in-process limit (`fin_probe::IN_PROCESS_MAX_SAMPLES`, 1,048,576 a track),
// in `fin-workers media`, **cold**, as `media.probe` reads such a file (its sibling: the same
// pools, memory rule, address-space limit and binding). `finisherd` never expands more than the
// in-process limit of a render worker's export: `checkExportOutput` refuses a file over it with
// `MEDIA_LIMIT {inProcessLimit: true, fingerprint}` before its tables are expanded, and the
// render's commit hands it here (`media/probe-worker.ts` `exportCheck`). The worker checks it at
// its sample limit (16 Mi a track, `fin_probe::WORKER_MAX_SAMPLES`, every decoder's too, #224):
// its answer is `null`, or the check's `PLAN_MISMATCH {reason: exportReport}`.
// - **The export is granted alone**: bound as the input `asset:probe` to the canonical path of
//   the render job's `out/<outName>` (`host.path`, never in the params), whose content the
//   materialiser checks against `params.fingerprint`; the worker refuses another (`FILE_CHANGED`).
// - **On a finished render's commit path** (#778 review): it takes a `probe` slot only (that pool
//   of [`PROBE_POOL`] already bounds it, with `media.probe`), never a `cpu` one a queued render may
//   hold for hours, and runs at `interactive` priority, so it goes before queued `asset.probe`s.
//   One attempt; no `dedupe` (one commit asks for one check).
import type { ExportCheckParams } from "@finisher/core-types";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { KindSpec, MemoryRule } from "../kinds.ts";
import type { MediaKindRegister } from "./media.look.ts";
import { bindInputs, INPUT_FILES } from "../materialiser.ts";
import { isHost, MEDIA_PROBE_MEMORY, MEDIA_PROBE_TIMEOUT_S, pathRequest } from "./media.probe.ts";
import { mediaJournal } from "./media.journal.ts";

export const MEDIA_EXPORT_CHECK = "media.exportCheck";

/** `media.exportCheck` v1. */
export function mediaExportCheckKind(over: { readonly timeoutS?: number; readonly memory?: MemoryRule } = {}): KindSpec<ExportCheckParams, null> {
  return {
    kind: MEDIA_EXPORT_CHECK,
    version: 1,
    family: "media",
    scopes: ["project.read"],
    resources: ["probe"],
    warm: false,
    defaultPriority: "interactive",
    qos: "normal",
    timeoutS: over.timeoutS ?? MEDIA_PROBE_TIMEOUT_S,
    maxAttempts: 1,
    files: [...INPUT_FILES],
    memory: over.memory ?? MEDIA_PROBE_MEMORY,
    journal: mediaJournal,
    prepare: (ctx) =>
      Effect.flatMap(
        Effect.try({
          try: () => {
            if (!isHost(ctx.host)) throw finError("JOB_FAILED", "a media.exportCheck job carries no export to check", { reason: "noHost" });
            return pathRequest(ctx.job.params.fingerprint, ctx.host.path);
          },
          catch: toFinError,
        }),
        (request) => Effect.asVoid(bindInputs(ctx, request)),
      ),
  };
}

/** Registers the kind: a render's export over the in-process sample limit, checked cold (#778; #230 plan Task 8). */
export const register: MediaKindRegister = (registry) => registry.registerKind(mediaExportCheckKind());
