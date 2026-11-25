// Preview frames drawn with a retryable skip (#238 review B1): a `preview` cache entry's key covers
// the plan, the selection, the size and the plan's assets' fingerprints, not the state of their
// checks, so a frame whose template (or SVG) was skipped `TEMPLATE_UNCHECKED {noVerdict |
// sizeUnchecked}` (any skip with `details.retryable`) would be served as it is for as long as the
// entry lives, after its check has passed. The entry is still committed (the call that drew it
// answers its URL), but its key is marked here (`<server-data>/media/preview-retry/`, so a marker
// survives a restart; pruned as the verdict stores are), and the next request for it removes the
// entry (`MediaCache.discard`, which a job's or a response's pin holds off) and draws it again.
import { join } from "node:path";
import type { MediaCache } from "@finisher/fin-node";
import { makeVerdictStore } from "./verdict-store.ts";

/** Markers kept on disk (one small file each). */
export const PREVIEW_RETRY_KEPT = 20_000;

export interface PreviewRetry {
  /** Marks the entries `keys`: drawn with a retryable skip. */
  mark(keys: ReadonlyArray<string>): Promise<void>;
  /**
   * Whether the entry `key` must be drawn again: marked, and now removed from `cache` (the
   * marker cleared). A marked entry something holds stays, and is served as it is this time.
   */
  redraw(cache: Pick<MediaCache, "discard">, key: string): Promise<boolean>;
}

/** The skips of a preview job's answer that a later draw may not repeat, by their frame's time. */
export function retryableAt(skipped: ReadonlyArray<unknown> | undefined): Set<string> {
  const at = new Set<string>();
  for (const s of skipped ?? []) {
    const k = s as { at?: unknown; details?: { retryable?: unknown } };
    if (k.details?.retryable === true && k.at !== undefined) at.add(JSON.stringify(k.at));
  }
  return at;
}

export function makePreviewRetry(serverData: string, log?: (message: string) => void): PreviewRetry {
  const marks = makeVerdictStore<boolean>(join(serverData, "media", "preview-retry"), PREVIEW_RETRY_KEPT, log, "preview retry");
  return {
    mark: async (keys) => {
      for (const k of keys) await marks.store(k, true);
    },
    redraw: async (cache, key) => {
      if ((await marks.lookup(key)) !== true) return false;
      if (!(await cache.discard(key))) return false;
      await marks.store(key, false);
      return true;
    },
  };
}
