// `workspace.watch` (plan 7G Task 12, Decision 14): the drafts bin, the unregistered files under
// the project's `workspace/`, as a snapshot and then `added|changed|removed|registered`.
//
// - **What is listed:** exactly `workspace.list`'s scan (`workspaceList`, the confined one:
//   fin-node's `workspaceScan` from the folder the registry opened, no link followed), taken
//   whole (`all`) and kept to the files that are not `registered`. A refresh re-runs it and
//   reports the difference against what the stream last sent; an event is a hint, never a path.
// - **What triggers a refresh:** `watch-triggers.ts` (the watcher's bursts, 2 s quiet and at
//   most 4 s, links ignored; a removed or missing `workspace/` polled until it is back; the poll
//   of a network or sync root; the main branch's commits, 250 ms apart at most). The watcher and
//   the commit subscription are armed before the first scan, so nothing between is lost.
// - **Hashing:** a stream keeps the BLAKE3s it took (`HashCache`): an unchanged file is not
//   read again.
// - **Past `WORKSPACE_LIST_MAX`:** the snapshot says `truncated`, and a truncated refresh reports
//   no `removed` (a file past the window is not known to be gone); it keeps what it did not see,
//   at most `KNOWN_MAX` files in all.
// - **More than the reader can take:** a refresh with more changes than `SNAPSHOT_PAST` or the
//   room left in the reader's buffer sends one fresh `snapshot` instead (it replaces the bin).
// - **Refreshes** run as a fiber of the stream: closing it interrupts a scan in progress, and no
//   timer refreshes a closed stream.
// - **Ends:** with the commit stream: `ENGINE_CLOSED` when the project closes or is evicted
//   (the client watches again); `WATCH_LAGGING` for a reader `WORKSPACE_WATCH_BUFFER` behind (even
//   a snapshot does not fit); a refresh that fails or dies, with its cause.
import { join } from "node:path";
import { type FinError, type Principal, WORKSPACE_DIR, WORKSPACE_LIST_MAX, WORKSPACE_WATCH_BUFFER, type WorkspaceFile, type WorkspaceListSuccess, type WorkspaceWatchEvent } from "@finisher/contracts";
import { Cause, Effect, Exit, type Fiber, Queue, Stream } from "effect";
import { attempt, finError } from "../../errors.ts";
import { WATCH_QUIET_MS } from "../../library/watch.ts";
import { HashCache } from "./hash-cache.ts";
import { rootFor, type WorkspaceDeps, workspaceList } from "./list.ts";
import { armTriggers, type WatchFn } from "./watch-triggers.ts";

export const WATCH_POLL_MS = 10_000;
/** A burst of watcher events refreshes at the latest this long after its first event. */
export const WATCH_MAX_WAIT_MS = 2 * WATCH_QUIET_MS;
/** Commits on main within this long of the first are one refresh. */
export const WATCH_COMMIT_MS = 250;
/** How often a watched `workspace/` is checked to still be the folder watched (`mv` and `mkdir` silence the watcher). */
export const WATCH_ROOT_CHECK_MS = 5_000;
/** Watchers that may fail before a stream stays on the poll. */
export const WATCH_ARM_TRIES = 3;
/** A refresh with more changes than this sends a snapshot instead. */
export const SNAPSHOT_PAST = WORKSPACE_WATCH_BUFFER / 2;
/** The most files a truncated stream keeps (those it saw last, then those it did not see since). */
export const KNOWN_MAX = 2 * WORKSPACE_LIST_MAX;

/** Timers a test moves by hand. */
export interface WatchTimers {
  after(ms: number, f: () => void): () => void;
  every(ms: number, f: () => void): () => void;
}

const realTimers: WatchTimers = {
  after: (ms, f) => {
    const t = setTimeout(f, ms);
    t.unref?.();
    return () => clearTimeout(t);
  },
  every: (ms, f) => {
    const t = setInterval(f, ms);
    t.unref?.();
    return () => clearInterval(t);
  },
};

export interface WatchDeps extends WorkspaceDeps {
  /** The project's recorded storage kind (`ProjectStatus.storage`): anything but `local` is polled. */
  readonly storageOf: (projectId: string) => Effect.Effect<string, FinError>;
  /** Commits on the project's main branch from now on; fails `ENGINE_CLOSED` when the project closes. */
  readonly commits: (projectId: string) => Stream.Stream<unknown, FinError>;
  /** Timers, the watcher and hooks (tests). */
  readonly watchTiming?: {
    readonly quietMs?: number;
    readonly maxWaitMs?: number;
    readonly pollMs?: number;
    readonly commitMs?: number;
    readonly rootCheckMs?: number;
    /** `HashCache`'s racy window. */
    readonly racyMs?: number;
    readonly timers?: WatchTimers;
    readonly native?: boolean;
    readonly watch?: WatchFn;
    /** After each refresh's events are sent. */
    readonly onRefresh?: () => void;
  };
}

const drafts = (files: ReadonlyArray<WorkspaceFile>): Map<string, WorkspaceFile> => new Map(files.filter((f) => !f.registered).map((f) => [f.path, f]));

/**
 * A refresh's events against `known` (what the stream sent), what it knows next, and the drafts
 * it saw (`now`). A truncated scan reports no removal and keeps the files it did not see, the
 * most recently known first, `max` files in all with those it saw.
 */
export function diffDrafts(
  known: ReadonlyMap<string, WorkspaceFile>,
  scan: { readonly files: ReadonlyArray<WorkspaceFile>; readonly truncated: boolean },
  max = KNOWN_MAX,
): { events: WorkspaceWatchEvent[]; next: Map<string, WorkspaceFile>; now: Map<string, WorkspaceFile> } {
  const now = drafts(scan.files);
  const byPath = new Map(scan.files.map((f) => [f.path, f]));
  const events: WorkspaceWatchEvent[] = [];
  for (const [path, file] of now) {
    const was = known.get(path);
    if (was === undefined) events.push({ type: "added", file });
    else if (was.size !== file.size || was.mtime !== file.mtime) events.push({ type: "changed", file });
  }
  const unseen: Array<[string, WorkspaceFile]> = [];
  for (const [path, was] of known) {
    if (now.has(path)) continue;
    const nowFile = byPath.get(path);
    if (nowFile !== undefined) events.push({ type: "registered", file: nowFile });
    else if (!scan.truncated) events.push({ type: "removed", file: was });
    else unseen.push([path, was]);
  }
  const room = Math.max(0, max - now.size);
  const next = scan.truncated ? new Map([...unseen.slice(Math.max(0, unseen.length - room)), ...now]) : now;
  return { events, next, now };
}

/** `workspace.watch` for the session driver `p` (the chain has refused agents and MCP). */
export function workspaceWatch(deps: WatchDeps, p: Principal, projectId: string): Stream.Stream<WorkspaceWatchEvent, FinError> {
  const timing = deps.watchTiming ?? {};
  const timers = timing.timers ?? realTimers;
  const cache = new HashCache(timing.racyMs);
  const scan = workspaceList(deps, p, { projectId, all: true }, cache);
  const lagging = () => finError("WATCH_LAGGING", `this watcher fell ${WORKSPACE_WATCH_BUFFER} events behind and was ended`, { buffer: WORKSPACE_WATCH_BUFFER }, "list the drafts again, then watch again");
  return Stream.unwrap(
    Effect.gen(function* () {
      const root = yield* attempt(() => rootFor(deps, projectId));
      const storage = yield* deps.storageOf(projectId);

      return Stream.callback<WorkspaceWatchEvent, FinError>(
        (queue) =>
          Effect.gen(function* () {
            let ended = false;
            const end = (cause: Cause.Cause<FinError>): void => {
              if (ended) return;
              ended = true;
              Queue.failCauseUnsafe(queue, cause);
            };
            const send = (e: WorkspaceWatchEvent): void => {
              if (!ended && !Queue.offerUnsafe(queue, e)) end(Cause.fail(lagging()));
            };
            let known = new Map<string, WorkspaceFile>();

            // The first scan runs below: a refresh asked for meanwhile runs after it.
            let running = true;
            let again = false;
            let scanning: Fiber.Fiber<unknown, unknown> | undefined;
            const refresh = (): void => {
              if (ended) return;
              if (running) {
                again = true;
                return;
              }
              running = true;
              triggers.checkRoot();
              // A fiber the finalizer interrupts; any failure or defect ends the stream.
              scanning = Effect.runFork(
                scan.pipe(
                  Effect.onExit((exit) =>
                    Effect.sync(() => {
                      scanning = undefined;
                      running = false;
                      if (ended) return;
                      if (Exit.isFailure(exit)) return end(exit.cause);
                      refreshed(exit.value);
                    }),
                  ),
                ),
              );
            };
            const refreshed = (r: WorkspaceListSuccess): void => {
              const { events, next, now } = diffDrafts(known, r);
              if (events.length > Math.min(SNAPSHOT_PAST, WORKSPACE_WATCH_BUFFER - Queue.sizeUnsafe(queue))) {
                known = now;
                send({ type: "snapshot", files: [...now.values()], truncated: r.truncated });
              } else {
                known = next;
                for (const e of events) send(e);
              }
              timing.onRefresh?.();
              if (again) {
                again = false;
                refresh();
              }
            };

            const triggers = armTriggers({
              dir: join(root.real, WORKSPACE_DIR),
              watchable: storage === "local" && timing.native !== false,
              quietMs: timing.quietMs ?? WATCH_QUIET_MS,
              maxWaitMs: timing.maxWaitMs ?? WATCH_MAX_WAIT_MS,
              pollMs: timing.pollMs ?? WATCH_POLL_MS,
              commitMs: timing.commitMs ?? WATCH_COMMIT_MS,
              rootCheckMs: timing.rootCheckMs ?? WATCH_ROOT_CHECK_MS,
              armTries: WATCH_ARM_TRIES,
              // A link where the bin knows a file, or a folder of files: a draft was replaced.
              known: (rel) => {
                const path = `${WORKSPACE_DIR}/${rel}`;
                if (known.has(path)) return true;
                for (const k of known.keys()) if (k.startsWith(`${path}/`)) return true;
                return false;
              },
              timers,
              ...(timing.watch === undefined ? {} : { watch: timing.watch }),
              refresh,
            });
            // A commit may register a draft; the stream ends with the project's commits.
            const fiber = Effect.runFork(
              Stream.runForEach(deps.commits(projectId), () => Effect.sync(() => triggers.commit())).pipe(
                Effect.matchCause({
                  onFailure: end,
                  onSuccess: () => {
                    if (ended) return;
                    ended = true;
                    Queue.endUnsafe(queue);
                  },
                }),
              ),
            );
            yield* Effect.addFinalizer(() =>
              Effect.sync(() => {
                ended = true;
                triggers.close();
                scanning?.interruptUnsafe();
                fiber.interruptUnsafe();
              }),
            );

            const first = yield* scan;
            known = drafts(first.files);
            send({ type: "snapshot", files: [...known.values()], truncated: first.truncated });
            running = false;
            if (again) {
              again = false;
              refresh();
            }
          }),
        { bufferSize: WORKSPACE_WATCH_BUFFER, strategy: "dropping" },
      );
    }),
  );
}
