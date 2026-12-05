// The poster and duration `project.list` shows (sub-project 9 §5.1, #1148). The list must stay
// cheap, so neither is worked out there: while a project is open the server records them in the
// `app.db` index (`project-index.ts`), once when the project opens and again whenever `main`
// changes. The duration is the extent of the project's first timeline on `main`, in rational
// seconds. The poster is that timeline's first frame, drawn through `media.previewFrames`' own
// service: a `preview` cache entry, which the list turns into a capability URL as `media.url`
// does (`posterUrl`). An empty timeline has no poster. A frame that cannot be drawn (no GPU
// adapter, a job that failed) leaves the poster recorded before, and the next change tries again.
//
// Runs are coalesced per project and branch (`media/coalesce.ts`): a burst of commits costs one
// snapshot, and a frame the cache already holds costs no job. A run never opens a project.
import type { JobOwner, Principal } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import type { MediaCache } from "@finisher/fin-node";
import { Effect } from "effect";
import { retryBusy } from "./busy-retry.ts";
import type { CapTokens } from "./media/cap-tokens.ts";
import { coalesced } from "./media/coalesce.ts";
import { extent, show, type TimelineJson } from "./media/look.ts";
import type { PreviewFramesService } from "./media/preview-frames.ts";
import type { IndexedPoster } from "./project-index.ts";
import type { ProjectRegistryShape } from "./projects.ts";

/** The longest side of a poster, in pixels: a card on the home screen at twice its size. */
export const POSTER_MAX_SIDE = 640;
/** The time of the poster's frame on its timeline. */
export const POSTER_AT = "0";

/** The run of a project that opened, on whatever branch `main` is. */
const OPENED = "";
const WHY = ["poster"];

export interface PosterDeps {
  readonly registry: Pick<ProjectRegistryShape, "listing" | "resolveBranch" | "snapshot">;
  readonly previewFrames: Pick<PreviewFramesService, "request">;
  /** Whose the frame's job is: the server's own. */
  readonly owner: JobOwner;
}

export interface Posters {
  /** The registry's `onOpened`. */
  readonly opened: (projectId: string) => void;
  /** The registry's `onCommitted`: a record on `main` records the project's card again. */
  readonly committed: (projectId: string, committed: CommittedTx) => void;
}

export function makePosters({ registry, previewFrames, owner }: PosterDeps): Posters {
  /** The index while the project's engine runs here (a closed project is left as recorded). */
  const indexOf = (projectId: string) => {
    const listing = registry.listing();
    return listing?.live(projectId) === true ? listing.index : undefined;
  };
  const record = (projectId: string, branch: string): Promise<void> =>
    Effect.runPromise(
      Effect.gen(function* () {
        if (indexOf(projectId) === undefined) return;
        const main = yield* retryBusy(registry.resolveBranch(projectId, "main"));
        if (branch !== OPENED && branch !== main) return;
        const snap = yield* retryBusy(registry.snapshot(projectId, main));
        const tl = (snap.project as { readonly timelines?: ReadonlyArray<TimelineJson> } | null)?.timelines?.[0];
        if (tl === undefined) return;
        const end = extent(tl);
        indexOf(projectId)?.setDuration(projectId, show(end));
        if (end.n === 0n) return void indexOf(projectId)?.setPoster(projectId, undefined);
        const answer = yield* previewFrames.request(owner, { projectId, branch: main, timeline: tl.id, at: [POSTER_AT], maxSide: POSTER_MAX_SIDE });
        const frame = answer.frames[0];
        if (frame !== undefined) indexOf(projectId)?.setPoster(projectId, { key: frame.key, file: frame.file });
      }),
    );
  const runs = coalesced((projectId, branch) => record(projectId, branch));
  return {
    opened: (projectId) => runs.add(projectId, OPENED, WHY),
    committed: (projectId, committed) => runs.add(projectId, committed.tx.branch, WHY),
  };
}

export interface PosterUrlDeps {
  readonly tokens: CapTokens;
  /** The media cache (`undefined`: it did not open, no poster is served). */
  readonly cache: () => MediaCache | undefined;
}

/**
 * The capability URL of a recorded poster for `principal` (whose reach over the project the list
 * has checked), as `media.url` answers one: origin-relative, live for the tokens' ten minutes,
 * the same URL again while more than half of that is left. `undefined` when the cache no longer
 * holds the frame (evicted since): the card falls back to the project's name.
 */
export async function posterUrl({ tokens, cache }: PosterUrlDeps, principal: Principal, poster: IndexedPoster): Promise<string | undefined> {
  const meta = await cache()
    ?.lookup(poster.key)
    .catch(() => null);
  if (meta == null || !meta.files.some((f) => f.name === poster.file)) return undefined;
  const { token } = tokens.urlFor(principal, { kind: "entry", key: poster.key, file: poster.file });
  return `/media/cap/${token}/${encodeURIComponent(poster.file)}`;
}
