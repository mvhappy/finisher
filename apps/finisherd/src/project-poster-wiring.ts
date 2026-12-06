// The poster recorder's place in the server (#1148; `project-poster.ts`), kept out of `server.ts`
// and `media/wiring.ts`. The registry's hooks reach it from the first open (`registry-hooks.ts`);
// the recorder itself is made by `start`, once the job engine and the media services run, and the
// projects opened before that are recorded then. Its frames are drawn by a `media.previewFrames`
// service of its own, over the registry's `whileOpen` and with jobs prepared `WHILE_OPEN`: neither
// a run's read, nor its plan, nor its job opens a project.
import type { CommittedTx } from "@finisher/core-types";
import type { MediaCache } from "@finisher/fin-node";
import { Effect } from "effect";
import type { JobEngine } from "./jobs/api.ts";
import { WHILE_OPEN } from "./jobs/kinds/media.previewFrames.ts";
import type { Timers } from "./jobs/timers.ts";
import type { CapabilitiesCache } from "./media/caps.ts";
import { evalFrameVia, makePreviewFramesService } from "./media/preview-frames.ts";
import type { PreviewRetry } from "./media/preview-retry.ts";
import { MEDIA_SYSTEM_OWNER } from "./media/proxy.ts";
import { makePosters, type Posters } from "./project-poster.ts";
import type { ProjectRegistryShape } from "./projects.ts";

/** The system's timers: a delay never keeps the process alive. */
export const systemTimers: Timers = {
  after: (ms, f) => {
    const timer = setTimeout(f, ms);
    timer.unref?.();
    return () => clearTimeout(timer);
  },
};

export interface PosterWiringOptions {
  /** The quiet periods' timers (`ServeOptions.timers`; default the system's). */
  readonly timers?: Timers | undefined;
  /** The server's log. */
  readonly log: (message: string) => void;
}

/** What `start` needs: made once the job engine and the media services run. */
export interface PosterWiringParts {
  readonly engine: JobEngine;
  readonly projects: Pick<ProjectRegistryShape, "listing" | "whileOpen">;
  readonly capabilities: CapabilitiesCache;
  readonly cache: () => MediaCache | undefined;
  readonly retry?: PreviewRetry | undefined;
}

export interface PosterWiring extends Pick<Posters, "opened" | "committed" | "stop"> {
  readonly start: (parts: PosterWiringParts) => void;
}

export function posterWiring({ timers = systemTimers, log }: PosterWiringOptions): PosterWiring {
  let posters: Posters | undefined;
  /** Projects opened before `start`. */
  const early = new Set<string>();
  return {
    opened: (projectId) => (posters === undefined ? void early.add(projectId) : posters.opened(projectId)),
    committed: (projectId, committed: CommittedTx) => posters?.committed(projectId, committed),
    start: ({ engine, projects, capabilities, cache, retry }) => {
      const open = projects.whileOpen;
      const previewFrames = makePreviewFramesService({
        registry: { ensure: () => Effect.void, resolveBranch: (_id, branch) => Effect.succeed(branch), snapshot: open.snapshot },
        evalFrame: evalFrameVia(open.onBranch),
        host: WHILE_OPEN,
        engine,
        capabilities,
        cache,
        ...(retry === undefined ? {} : { retry }),
      });
      posters = makePosters({ registry: projects, previewFrames, capabilities, owner: MEDIA_SYSTEM_OWNER, timers, log });
      for (const projectId of early) posters.opened(projectId);
      early.clear();
    },
    stop: () => posters?.stop(),
  };
}
