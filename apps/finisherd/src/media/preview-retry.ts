// Preview frames drawn with a template skipped for want of a check (#238 review B1, F3, F5): a
// `preview` cache entry's key covers the plan, the selection, the size and the plan's assets'
// fingerprints, not the state of their checks, so a frame whose template was skipped
// `TEMPLATE_UNCHECKED {noVerdict | sizeUnchecked}` (retryable) would be served as it is for as long
// as the entry lives, after its check had passed.
// - `media.previewFrames` commits every frame (the request that drew it serves it), then marks
//   the entry of each such frame with the checks it waits for (fingerprint, and the class of a
//   `sizeUnchecked`) and its skips, and clears the mark of an entry drawn without one. The mark is
//   kept under server data (`<server-data>/media/preview-retry/`), so a restart keeps it.
// - A request for a marked entry serves it as it is, its skips reported again, until every check
//   it waits for is decided (`passing`: a pass for the base check; for a class, a pass or a kept
//   refusal covering it). Then the entry is removed (`MediaCache.discard`) and drawn again; the
//   mark is cleared only when the entry was removed. An entry a job or a response holds is served
//   as it is this time; one already gone is simply drawn, and that draw marks it again or clears
//   the mark.
// SVG skips are not marked (they keep the cache's rule).
import { join } from "node:path";
import type { MediaCache } from "@finisher/fin-node";
import type { TemplateChecked } from "@finisher/core-types";
import { makeVerdictStore } from "./verdict-store.ts";

/** Markers kept on disk (one small file each). */
export const PREVIEW_RETRY_KEPT = 20_000;

/** What a marked entry waits for: each template's check (`side`: a size class; absent: the base check). */
export interface PreviewWait {
  readonly fingerprint: string;
  readonly side?: number;
}

/** A marked entry: the checks it waits for, and its frame's skips (reported while it is served). */
export interface PreviewMark {
  readonly waits: ReadonlyArray<PreviewWait>;
  readonly skipped: ReadonlyArray<unknown>;
}

/** What a request does with an entry: draw it again, or serve it (with its mark's skips, if marked). */
export type Redraw = { readonly redraw: true } | { readonly redraw: false; readonly skipped?: ReadonlyArray<unknown> };

export interface PreviewRetry {
  /** After its commit: marks the entry `key`, or clears its mark when `mark` is undefined. */
  settle(key: string, mark: PreviewMark | undefined): Promise<void>;
  /** What to do with the entry `key` (module docs); `passing` tells the checks decided now. */
  redraw(cache: Pick<MediaCache, "discard">, key: string, passing: (fingerprint: string) => Promise<TemplateChecked | undefined>): Promise<Redraw>;
}

interface Skip {
  readonly at?: unknown;
  readonly code?: unknown;
  readonly details?: { readonly retryable?: unknown; readonly fingerprint?: unknown; readonly side?: unknown; readonly reason?: unknown };
}

/** The marks of a preview job's frames, by their `at` (JSON): each frame's retryable template skips. */
export function marksByAt(skipped: ReadonlyArray<unknown> | undefined): Map<string, PreviewMark> {
  const by = new Map<string, { waits: PreviewWait[]; skipped: unknown[] }>();
  for (const s of (skipped ?? []) as ReadonlyArray<Skip>) {
    const d = s.details;
    if (s.code !== "TEMPLATE_UNCHECKED" || d?.retryable !== true || typeof d.fingerprint !== "string" || s.at === undefined) continue;
    const at = JSON.stringify(s.at);
    const m = by.get(at) ?? { waits: [], skipped: [] };
    m.waits.push({ fingerprint: d.fingerprint, ...(d.reason === "sizeUnchecked" && typeof d.side === "number" ? { side: d.side } : {}) });
    m.skipped.push(s);
    by.set(at, m);
  }
  return by;
}

/** Whether `pass` decides the check `w` waits for. */
function decided(pass: TemplateChecked | undefined, w: PreviewWait): boolean {
  if (pass === undefined) return false;
  if (w.side === undefined) return true;
  return (pass.side ?? 0) >= w.side || (pass.refused != null && pass.refused.side <= w.side);
}

export function makePreviewRetry(serverData: string, log?: (message: string) => void): PreviewRetry {
  const marks = makeVerdictStore<PreviewMark | false>(join(serverData, "media", "preview-retry"), PREVIEW_RETRY_KEPT, log, "preview retry");
  return {
    settle: async (key, mark) => {
      if (mark !== undefined) await marks.store(key, mark);
      else if ((await marks.lookup(key)) !== undefined) await marks.store(key, false);
    },
    redraw: async (cache, key, passing) => {
      const mark = await marks.lookup(key);
      if (mark === undefined || mark === false) return { redraw: false };
      for (const w of mark.waits) if (!decided(await passing(w.fingerprint), w)) return { redraw: false, skipped: mark.skipped };
      const gone = await cache.discard(key);
      if (gone === "held") return { redraw: false, skipped: mark.skipped };
      if (gone === "removed") await marks.store(key, false);
      return { redraw: true };
    },
  };
}
