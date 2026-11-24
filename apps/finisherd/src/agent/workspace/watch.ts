// `workspace.watch` (plan 7G Task 12, Decision 14): the drafts bin, the unregistered files under
// the project's `workspace/`, as a snapshot and then `added|changed|removed|registered`.
//
// - **What is listed:** exactly `workspace.list`'s scan (`workspaceList`, the confined one:
//   fin-node's `workspaceScan` from the folder the registry opened, no link followed), taken
//   whole (`all`) and kept to the files that are not `registered`. A refresh re-runs it and
//   reports the difference against what the stream last sent; an event is a hint, never a path.
// - **What triggers a refresh** (as `library/watch.ts`): `fs.watch` on `workspace/` (inotify on
//   Linux), a refresh after `WATCH_QUIET_MS` without another event (so ten writes in a second
//   are one `changed`); a commit on the main branch (a file may now be `registered`); on a
//   network or sync root (4A's recorded storage kind, which does not deliver events reliably) no
//   watcher at all, a refresh every `WATCH_POLL_MS`. A watcher that fails (`ENOSPC`, a removed
//   folder) falls back to the poll.
// - **Past `WORKSPACE_LIST_MAX`:** the snapshot says `truncated`, and a truncated refresh reports
//   no `removed` (a file past the window is not known to be gone).
// - **Ends:** with the commit stream: `ENGINE_CLOSED` when the project closes or is evicted
//   (the client watches again); `WATCH_LAGGING` for a reader `WORKSPACE_WATCH_BUFFER` behind.
import { type FSWatcher, lstatSync, watch as fsWatch } from "node:fs";
import { join } from "node:path";
import { type FinError, type Principal, WORKSPACE_DIR, WORKSPACE_WATCH_BUFFER, type WorkspaceFile, type WorkspaceWatchEvent } from "@finisher/contracts";
import { Cause, Effect, Queue, Stream } from "effect";
import { finError } from "../../errors.ts";
import { WATCH_QUIET_MS } from "../../library/watch.ts";
import { rootFor, type WorkspaceDeps, workspaceList } from "./list.ts";

export const WATCH_POLL_MS = 10_000;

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
  readonly watchTiming?: { readonly quietMs?: number; readonly pollMs?: number; readonly timers?: WatchTimers; readonly native?: boolean };
}

const drafts = (files: ReadonlyArray<WorkspaceFile>): Map<string, WorkspaceFile> => new Map(files.filter((f) => !f.registered).map((f) => [f.path, f]));

/** `workspace.watch` for the people principal `p` (the chain has refused the others). */
export function workspaceWatch(deps: WatchDeps, p: Principal, projectId: string): Stream.Stream<WorkspaceWatchEvent, FinError> {
  const timing = deps.watchTiming ?? {};
  const timers = timing.timers ?? realTimers;
  const quietMs = timing.quietMs ?? WATCH_QUIET_MS;
  const pollMs = timing.pollMs ?? WATCH_POLL_MS;
  const scan = workspaceList(deps, p, { projectId, all: true });
  return Stream.unwrap(
    Effect.gen(function* () {
      const root = yield* Effect.tryPromise({ try: () => rootFor(deps, projectId), catch: (e) => e as FinError });
      const storage = yield* deps.storageOf(projectId);
      const first = yield* scan;
      let known = drafts(first.files);
      const lagging = () => finError("WATCH_LAGGING", `this watcher fell ${WORKSPACE_WATCH_BUFFER} events behind and was ended`, { buffer: WORKSPACE_WATCH_BUFFER }, "list the drafts again, then watch again");

      return Stream.callback<WorkspaceWatchEvent, FinError>(
        (queue) =>
          Effect.gen(function* () {
            let ended = false;
            const send = (e: WorkspaceWatchEvent): void => {
              if (ended || Queue.offerUnsafe(queue, e)) return;
              ended = true;
              Queue.failCauseUnsafe(queue, Cause.fail(lagging()));
            };
            send({ type: "snapshot", files: [...known.values()], truncated: first.truncated });

            let running = false;
            let again = false;
            const refresh = (): void => {
              if (ended) return;
              if (running) {
                again = true;
                return;
              }
              running = true;
              void Effect.runPromise(Effect.result(scan)).then((r) => {
                running = false;
                if (ended) return;
                if (r._tag === "Success") {
                  const now = drafts(r.success.files);
                  const byPath = new Map(r.success.files.map((f) => [f.path, f]));
                  for (const [path, file] of now) {
                    const was = known.get(path);
                    if (was === undefined) send({ type: "added", file });
                    else if (was.size !== file.size || was.mtime !== file.mtime) send({ type: "changed", file });
                  }
                  for (const [path, was] of known) {
                    if (now.has(path)) continue;
                    const nowFile = byPath.get(path);
                    if (nowFile !== undefined) send({ type: "registered", file: nowFile });
                    else if (!r.success.truncated) send({ type: "removed", file: was });
                  }
                  known = r.success.truncated ? new Map([...known].filter(([path]) => !now.has(path) && !byPath.has(path)).concat([...now])) : now;
                }
                if (again) {
                  again = false;
                  refresh();
                }
              });
            };

            // Events collect for the quiet period, then one refresh.
            let cancelQuiet: (() => void) | undefined;
            const hint = (): void => {
              cancelQuiet?.();
              cancelQuiet = timers.after(quietMs, () => {
                cancelQuiet = undefined;
                refresh();
              });
            };
            let cancelPoll: (() => void) | undefined;
            const poll = (): void => {
              cancelPoll ??= timers.every(pollMs, refresh);
            };
            let watcher: FSWatcher | undefined;
            if (storage !== "local" || timing.native === false) poll();
            else {
              try {
                const dir = join(root.real, WORKSPACE_DIR);
                // A link is never watched (the scan would not follow it either).
                if (!lstatSync(dir).isDirectory()) throw new Error("not a folder");
                watcher = fsWatch(dir, { recursive: true, persistent: false }, hint);
                watcher.on("error", () => {
                  watcher?.close();
                  watcher = undefined;
                  poll();
                });
              } catch {
                poll();
              }
            }

            // A commit may register a draft; the stream ends with the project's commits.
            const fiber = Effect.runFork(
              Stream.runForEach(deps.commits(projectId), () => Effect.sync(refresh)).pipe(
                Effect.matchCause({
                  onFailure: (cause) => {
                    ended = true;
                    Queue.failCauseUnsafe(queue, cause);
                  },
                  onSuccess: () => {
                    ended = true;
                    Queue.endUnsafe(queue);
                  },
                }),
              ),
            );
            yield* Effect.addFinalizer(() =>
              Effect.sync(() => {
                ended = true;
                cancelQuiet?.();
                cancelPoll?.();
                watcher?.close();
                fiber.interruptUnsafe();
              }),
            );
          }),
        { bufferSize: WORKSPACE_WATCH_BUFFER, strategy: "dropping" },
      );
    }),
  );
}
