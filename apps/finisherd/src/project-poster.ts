// The poster and duration `project.list` shows (sub-project 9 §5.1, #1148). The list must stay
// cheap, so neither is worked out there: while a project is open the server records them in the
// `app.db` index (`project-index.ts`). The duration is the extent of the project's first
// timeline on `main`, in rational seconds. The poster is that timeline's first frame, drawn
// through a `media.previewFrames` service: a `preview` cache entry, which the list turns into a
// capability URL (`posterUrl`). An empty timeline has no poster. A host without a GPU adapter is
// asked for no frame (the capability answer says so before any job is submitted); a frame that
// could not be drawn is logged. Both leave the poster recorded before.
//
// Cost: a project is recorded once `main` has been quiet for `POSTER_QUIET_MS`, not per commit.
// Its open and each record on `main` start the period again, so a stream of agent commits
// draws one poster at its end; the server's stop (`stop`) ends every period with nothing drawn.
// Runs go one at a time, server-wide, in the order their periods ended.
//
// A run never opens a project: it reads through the registry's `whileOpen` (and so must the
// `previewFrames` service it is given, whose jobs are prepared `WHILE_OPEN`), which refuses a
// project that is not open; the run then gives up, and the project is recorded when it next
// opens. So a period still pending when its project closes needs no cancelling.
import type { FinError, JobOwner, Principal } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import type { MediaCache } from "@finisher/fin-node";
import { Effect } from "effect";
import { isBusy, retryBusy } from "./busy-retry.ts";
import type { Timers } from "./jobs/timers.ts";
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
/** The id of `main`, which no other branch has. */
const MAIN = "main";

export interface PosterDeps {
  readonly registry: Pick<ProjectRegistryShape, "listing" | "whileOpen">;
  /** Draws the frame; over `whileOpen` too, so that it opens no project either. */
  readonly previewFrames: Pick<PreviewFramesService, "request">;
  /** The host's capability answer (kept for the run once given): without a `gpu` no frame is asked for. */
  readonly capabilities: (owner: JobOwner) => Effect.Effect<{ readonly gpu?: unknown }, FinError>;
  /** Whose the frame's job is: the server's own. */
  readonly owner: JobOwner;
  /** The quiet periods' timers: the system's, or the clock a test moves. */
  readonly timers: Timers;
  /** The server's log, for a poster that was not drawn. */
  readonly log: (message: string) => void;
}

export interface Posters {
  /** The registry's `onOpened`. */
  readonly opened: (projectId: string) => void;
  /** The registry's `onCommitted`: a record on `main` starts the project's quiet period again. */
  readonly committed: (projectId: string, committed: CommittedTx) => void;
  /** The server stops: every pending period ends, and none starts. */
  readonly stop: () => void;
}

type Snapshot = { readonly timelines?: ReadonlyArray<TimelineJson> } | null;

/** What a failed run is logged as: a catalogue error's code and message. */
const told = (e: unknown): string => {
  const { code, message } = (e ?? {}) as { readonly code?: unknown; readonly message?: unknown };
  return typeof code === "string" ? `${code}: ${String(message)}` : String(e);
};

export function makePosters({ registry, previewFrames, capabilities, owner, timers, log }: PosterDeps): Posters {
  /** Each project's pending quiet period: what cancels its timer. */
  const pending = new Map<string, () => void>();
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
      const tl = (snap.project as Snapshot)?.timelines?.[0];
      if (tl === undefined) return;
      const end = extent(tl);
      indexOf(projectId)?.setDuration(projectId, show(end));
      if (end.n === 0n) return void indexOf(projectId)?.setPoster(projectId, undefined);
      // No GPU adapter: a frame's job could only fail, once a quiet period, in the project's job list.
      if ((yield* capabilities(owner)).gpu == null) return;
      const frame = { projectId, branch: MAIN, timeline: tl.id, at: [POSTER_AT], maxSide: POSTER_MAX_SIDE };
      const drawn = (yield* previewFrames.request(owner, frame)).frames[0];
      if (drawn !== undefined) indexOf(projectId)?.setPoster(projectId, { key: drawn.key, file: drawn.file });
    });
  /**
   * One run. A project a long call still has (`ENGINE_BUSY` after the brief retries) waits a
   * period more. One closed meanwhile (`ENGINE_CLOSED`, from the read or from the frame's job) is
   * left as recorded, and is recorded when it next opens. Any other failure (the frame's job
   * failed or outlasted the wait for it, the capability answer or the cache failed) is logged and
   * keeps what was recorded before: it is tried again at the project's next open or record on
   * `main`, not before.
   */
  const run = (projectId: string): Promise<void> =>
    Effect.runPromise(record(projectId)).catch((e: unknown) => {
      if (isBusy(e)) return wait(projectId);
      if ((e as { readonly code?: unknown } | null)?.code === "ENGINE_CLOSED") return;
      log(`project.list: the poster of project ${projectId} was not drawn (${told(e)})`);
    });

  const wait = (projectId: string): void => {
    if (stopped) return;
    pending.get(projectId)?.();
    const quiet = (): void => {
      pending.delete(projectId);
      runs = runs.then(() => (stopped ? undefined : run(projectId)));
    };
    pending.set(projectId, timers.after(POSTER_QUIET_MS, quiet));
  };
  return {
    opened: wait,
    committed: (projectId, committed) => {
      if (committed.tx.branch === MAIN) wait(projectId);
    },
    stop: () => {
      stopped = true;
      for (const cancel of pending.values()) cancel();
      pending.clear();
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
export async function posterUrl(deps: PosterUrlDeps, principal: Principal, poster: IndexedPoster): Promise<string | undefined> {
  const { tokens, cache } = deps;
  const meta = await cache()
    ?.lookup(poster.key)
    .catch(() => null);
  if (meta == null || !meta.files.some((f) => f.name === poster.file)) return undefined;
  const { token } = tokens.urlFor(principal, { kind: "entry", key: poster.key, file: poster.file }, { poster: true });
  return `/media/cap/${token}/${encodeURIComponent(poster.file)}`;
}
