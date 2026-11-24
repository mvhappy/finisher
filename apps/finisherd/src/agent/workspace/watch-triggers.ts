// What makes a `workspace.watch` refresh (plan 7G Task 12, Decision 14, and its review): its
// watcher, its poll and the main branch's commits. Each is a hint; `refresh` re-runs the scan.
//
// - **Watcher:** Node's recursive `fs.watch` on `workspace/` (inotify on Linux, one watch per
//   folder and file). Events collect in a burst: the refresh comes `quietMs` after the last
//   event (the quiet timer is re-armed by each), and at the latest `maxWaitMs` after the first,
//   so a file written all the time (a log) cannot hold back the others.
// - **Links:** the scan never lists or enters a link, but Node's watcher watches what a link in
//   the tree names (one level of it: a folder link's own entries, not its subfolders). An event
//   whose path passes through a link is dropped here, so a link to a busy folder outside costs a
//   few `lstat`s per event, never a refresh. The watch it holds on the link's target stays.
// - **Removed or late folder:** a watcher whose `workspace/` is gone or replaced (Linux reports
//   `rename`, never `error`) is closed at the next refresh and the poll stands in, as it does for
//   a failing watcher (`ENOSPC`) and a folder not there yet (before the project's first
//   session); on a local root each poll tick tries to watch again and, once it does, stops.
// - **Poll:** a network or sync root (any recorded storage kind but `local`) is never watched:
//   a refresh every `pollMs`.
// - **Commits:** a commit on main may register a draft; commits within `commitMs` of the first
//   are one refresh.
import { type BigIntStats, lstatSync, watch as fsWatch } from "node:fs";
import { join } from "node:path";
import type { WatchTimers } from "./watch.ts";

/** What a watcher must offer (`fs.FSWatcher`; tests pass a fake). */
export interface Watcher {
  close(): void;
  on(event: "error", f: (e: Error) => void): unknown;
}
/** Watches `dir` recursively; `hint` gets each event's path relative to `dir` (`null` or `""`: `dir` itself). */
export type WatchFn = (dir: string, hint: (name: string | null) => void) => Watcher;

const nodeWatch: WatchFn = (dir, hint) => fsWatch(dir, { recursive: true, persistent: false }, (_type, name) => hint(name));

export interface TriggerOptions {
  /** `workspace/` under the project's real folder. */
  readonly dir: string;
  /** Whether a watcher may be armed (a local root, the native watcher not switched off). */
  readonly watchable: boolean;
  readonly quietMs: number;
  readonly maxWaitMs: number;
  readonly pollMs: number;
  readonly commitMs: number;
  readonly timers: WatchTimers;
  readonly watch?: WatchFn;
  readonly refresh: () => void;
}

export interface Triggers {
  /** A commit on main. */
  commit(): void;
  /** Before a refresh: a watcher whose folder is gone or replaced is closed, and the poll starts. */
  checkRoot(): void;
  close(): void;
}

/** Whether `name` (relative to `dir`) passes through a link: a gone path does not. */
function throughLink(dir: string, name: string): boolean {
  let at = dir;
  for (const part of name.split(/[\\/]/)) {
    if (part === "") continue;
    at = join(at, part);
    const st = lstatSync(at, { throwIfNoEntry: false });
    if (st === undefined) return false;
    if (st.isSymbolicLink()) return true;
  }
  return false;
}

const sameFolder = (a: BigIntStats | undefined, b: BigIntStats | undefined): boolean => a !== undefined && b !== undefined && a.isDirectory() && a.dev === b.dev && a.ino === b.ino;

export function armTriggers(o: TriggerOptions): Triggers {
  const { timers } = o;
  const watchFn = o.watch ?? nodeWatch;
  let closed = false;

  let cancelQuiet: (() => void) | undefined;
  let cancelMax: (() => void) | undefined;
  const burstEnds = (): void => {
    cancelQuiet?.();
    cancelMax?.();
    cancelQuiet = cancelMax = undefined;
    o.refresh();
  };
  const hint = (): void => {
    cancelQuiet?.();
    cancelQuiet = timers.after(o.quietMs, burstEnds);
    cancelMax ??= timers.after(o.maxWaitMs, burstEnds);
  };

  let watcher: Watcher | undefined;
  let watched: BigIntStats | undefined;
  const disarm = (): void => {
    watcher?.close();
    watcher = watched = undefined;
  };
  const arm = (): boolean => {
    try {
      const st = lstatSync(o.dir, { bigint: true, throwIfNoEntry: false });
      // A link is never watched (the scan would not follow it either).
      if (st?.isDirectory() !== true) return false;
      const w = watchFn(o.dir, (name) => {
        if (closed || watcher !== w) return;
        if (name !== null && name !== "" && throughLink(o.dir, name)) return;
        hint();
      });
      watcher = w;
      watched = st;
      w.on("error", () => {
        if (watcher !== w) return;
        disarm();
        poll();
      });
      return true;
    } catch {
      return false;
    }
  };

  let cancelPoll: (() => void) | undefined;
  const tick = (): void => {
    if (o.watchable && watcher === undefined && arm()) {
      cancelPoll?.();
      cancelPoll = undefined;
    }
    o.refresh();
  };
  const poll = (): void => {
    if (!closed) cancelPoll ??= timers.every(o.pollMs, tick);
  };

  let cancelCommit: (() => void) | undefined;

  if (!o.watchable || !arm()) poll();
  return {
    commit: () => {
      cancelCommit ??= timers.after(o.commitMs, () => {
        cancelCommit = undefined;
        o.refresh();
      });
    },
    checkRoot: () => {
      if (watcher === undefined) return;
      let now: BigIntStats | undefined;
      try {
        now = lstatSync(o.dir, { bigint: true, throwIfNoEntry: false });
      } catch {
        now = undefined;
      }
      if (sameFolder(now, watched)) return;
      disarm();
      poll();
    },
    close: () => {
      closed = true;
      cancelQuiet?.();
      cancelMax?.();
      cancelPoll?.();
      cancelCommit?.();
      disarm();
    },
  };
}
