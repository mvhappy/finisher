// The poster and duration `project.list` shows (sub-project 9 §5.1, #1148). The list must stay
// cheap, so neither is worked out there: while a project is open the server records them in the
// `app.db` index (`project-index.ts`). The duration is the extent of the project's first
// timeline on `main`, in rational seconds. The poster is that timeline's first frame, drawn
// through a `media.previewFrames` service: a `preview` cache entry, which the list turns into a
// capability URL (`posterUrl`). An empty timeline has no poster. A frame that cannot be drawn
// (no GPU adapter, a job that failed) leaves the poster recorded before.
//
// Cost: a project is recorded once `main` has been quiet for `POSTER_QUIET_MS`, not per commit.
// Its open and each record on `main` start the period again, so a stream of agent commits
// draws one poster at its end; a close (`closed`) or the server's stop (`stop`) ends a period
// with nothing drawn. Runs go one at a time, server-wide, in the order their periods ended.
//
// A run never opens a project: it reads through the registry's `whileOpen` (and so must the
// `previewFrames` service it is given), which refuses a project that is not open; the run then
// gives up, and the project is recorded when it next opens.
import type { JobOwner, Principal } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import type { MediaCache } from "@finisher/fin-node";
import { Effect } from "effect";
import { isBusy, retryBusy } from "./busy-retry.ts";
import type { CapTokens } from "./media/cap-tokens.ts";
import { extent, show, type TimelineJson } from "./media/look.ts";
import type { PreviewFramesService } from "./media/preview-frames.ts";
import type { IndexedPoster } from "./project-index.ts";
import type { ProjectRegistryShape } from "./projects.ts";

/** The longest side of a poster, in pixels: a card on the home screen at twice its size. */
export const POSTER_MAX_SIDE = 640;
/** The time of the poster's frame on its timeline. */
export const POSTER_AT = "0";
/** How long `main` must have been quiet before a project's card is recorded. */
export const POSTER_QUIET_MS = 2_000;
/** A clock handed in (`now`) wakes no timer: a pending period is checked against it this often. */
const CLOCK_POLL_MS = 20;
/** The id of `main`, which no other branch has. */
const MAIN = "main";

export interface PosterDeps {
  readonly registry: Pick<ProjectRegistryShape, "listing" | "whileOpen">;
  /** Draws the frame; over `whileOpen` too, so that it opens no project either. */
  readonly previewFrames: Pick<PreviewFramesService, "request">;
  /** Whose the frame's job is: the server's own. */
  readonly owner: JobOwner;
  /** The server's clock when it was handed one (tests); absent: the system's, with one timer per period. */
  readonly now?: (() => number) | undefined;
}

export interface Posters {
  /** The registry's `onOpened`. */
  readonly opened: (projectId: string) => void;
  /** The registry's `onCommitted`: a record on `main` starts the project's quiet period again. */
  readonly committed: (projectId: string, committed: CommittedTx) => void;
  /** The project's engine was let go (closed, evicted, moved): its pending period ends, nothing drawn. */
  readonly closed: (projectId: string) => void;
  /** The server stops: every pending period ends, and none starts. */
  readonly stop: () => void;
}

export function makePosters({ registry, previewFrames, owner, now: clock }: PosterDeps): Posters {
  const now = clock ?? Date.now;
  /** When each project's quiet period ends, the earliest first (a restart moves it to the end). */
  const due = new Map<string, number>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  let runs: Promise<void> = Promise.resolve();

  /** The index while the project's engine runs here (a closed project is left as recorded). */
  const indexOf = (projectId: string) => {
    const listing = registry.listing();
    return listing?.live(projectId) === true ? listing.index : undefined;
  };
  const record = (projectId: string): Effect.Effect<void, unknown> =>
    Effect.gen(function* () {
      const snap = yield* retryBusy(registry.whileOpen.snapshot(projectId, MAIN));
      const tl = (snap.project as { readonly timelines?: ReadonlyArray<TimelineJson> } | null)?.timelines?.[0];
      if (tl === undefined) return;
      const end = extent(tl);
      indexOf(projectId)?.setDuration(projectId, show(end));
      if (end.n === 0n) return void indexOf(projectId)?.setPoster(projectId, undefined);
      const answer = yield* previewFrames.request(owner, { projectId, branch: MAIN, timeline: tl.id, at: [POSTER_AT], maxSide: POSTER_MAX_SIDE });
      const frame = answer.frames[0];
      if (frame !== undefined) indexOf(projectId)?.setPoster(projectId, { key: frame.key, file: frame.file });
    });
  /** One run; a project a long call still has (`ENGINE_BUSY` after the brief retries) waits a period more. */
  const run = (projectId: string): Promise<void> =>
    Effect.runPromise(record(projectId)).catch((e: unknown) => {
      if (isBusy(e)) wait(projectId);
    });

  const arm = (): void => {
    if (timer !== undefined || stopped) return;
    const next = due.values().next();
    if (next.done === true) return;
    timer = setTimeout(fire, clock === undefined ? Math.max(0, next.value - now()) : CLOCK_POLL_MS);
    timer.unref?.();
  };
  const fire = (): void => {
    timer = undefined;
    const t = now();
    for (const [projectId, at] of due) {
      if (at > t) break;
      due.delete(projectId);
      runs = runs.then(() => (stopped ? undefined : run(projectId)));
    }
    arm();
  };
  const wait = (projectId: string): void => {
    if (stopped) return;
    due.delete(projectId);
    due.set(projectId, now() + POSTER_QUIET_MS);
    arm();
  };
  return {
    opened: wait,
    committed: (projectId, committed) => {
      if (committed.tx.branch === MAIN) wait(projectId);
    },
    closed: (projectId) => void due.delete(projectId),
    stop: () => {
      stopped = true;
      due.clear();
      clearTimeout(timer);
      timer = undefined;
    },
  };
}

export interface PosterUrlDeps {
  readonly tokens: CapTokens;
  /** The media cache (`undefined`: it did not open, no poster is served). */
  readonly cache: () => MediaCache | undefined;
}

/**
 * The capability URL of a recorded poster for `principal` (whose reach over the project the list
 * has checked): origin-relative, live for the tokens' ten minutes, from the posters' own budget
 * (the caller's other media URLs are not pushed out), the same URL again while more than half of
 * its life is left. `undefined` when the cache no longer holds the frame (evicted since): the
 * card falls back to the project's name.
 */
export async function posterUrl({ tokens, cache }: PosterUrlDeps, principal: Principal, poster: IndexedPoster): Promise<string | undefined> {
  const meta = await cache()
    ?.lookup(poster.key)
    .catch(() => null);
  if (meta == null || !meta.files.some((f) => f.name === poster.file)) return undefined;
  const { token } = tokens.urlFor(principal, { kind: "entry", key: poster.key, file: poster.file }, { poster: true });
  return `/media/cap/${token}/${encodeURIComponent(poster.file)}`;
}
