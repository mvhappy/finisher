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
//   few `lstat`s per event (remembered until the burst ends or the next root check), never a
//   refresh, unless the link stands where the bin knows a file (`known`: a draft replaced by a
//   link, whose `rename` arrives only as `<draft>/<entry>`). The watch on the link's target stays.
// - **Removed, swapped or late folder:** a watcher whose `workspace/` is gone or replaced (Linux
//   reports `rename`, never `error`; after `mv workspace x && mkdir workspace` it says nothing at
//   all) is found by its `dev`/`ino`, before each refresh and every `rootCheckMs`: it is closed,
//   the new folder watched (else the poll stands in) and the bin refreshed. The poll also stands
//   in for a failing watcher (`ENOSPC`) and a folder not there yet (before the project's first
//   session); on a local root each poll tick tries to watch again and, once it does, stops. After
//   `armTries` failures the stream stays on the poll (sparing the shared inotify budget).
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

/** Node's recursive `fs.watch` (FSEvents on macOS, which also reports writes made just before it armed: #699). */
export const nodeWatch: WatchFn = (dir, hint) => fsWatch(dir, { recursive: true, persistent: false }, (_type, name) => hint(name));

export interface TriggerOptions {
  /** `workspace/` under the project's real folder. */
  readonly dir: string;
  /** Whether a watcher may be armed (a local root, the native watcher not switched off). */
  readonly watchable: boolean;
  readonly quietMs: number;
  readonly maxWaitMs: number;
  readonly pollMs: number;
  readonly commitMs: number;
  readonly rootCheckMs: number;
  readonly armTries: number;
  readonly timers: WatchTimers;
  /** Whether the bin knows a file at, or under, `path` (relative to `dir`, `/`-separated). */
  readonly known?: (path: string) => boolean;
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

type Seen = "link" | "gone" | "other";

/** The first link `name` (relative to `dir`) passes through, as a relative path; a gone path has none. */
function linkOn(dir: string, name: string, seen: Map<string, Seen>): string | undefined {
  const parts: string[] = [];
  for (const part of name.split(/[\\/]/)) {
    if (part === "") continue;
    parts.push(part);
    const rel = parts.join("/");
    let kind = seen.get(rel);
    if (kind === undefined) {
      const st = lstatSync(join(dir, rel), { throwIfNoEntry: false });
      kind = st === undefined ? "gone" : st.isSymbolicLink() ? "link" : "other";
      if (seen.size < 4096) seen.set(rel, kind);
    }
    if (kind === "gone") return undefined;
    if (kind === "link") return rel;
  }
  return undefined;
}

const sameFolder = (a: BigIntStats | undefined, b: BigIntStats | undefined): boolean => a !== undefined && b !== undefined && a.isDirectory() && a.dev === b.dev && a.ino === b.ino;

export function armTriggers(o: TriggerOptions): Triggers {
  const { timers } = o;
  const watchFn = o.watch ?? nodeWatch;
  let closed = false;

  // What the hints' paths are (`linkOn`), until the burst ends or the next root check.
  const seen = new Map<string, Seen>();
  let cancelQuiet: (() => void) | undefined;
  let cancelMax: (() => void) | undefined;
  const burstEnds = (): void => {
    cancelQuiet?.();
    cancelMax?.();
    cancelQuiet = cancelMax = undefined;
    seen.clear();
    o.refresh();
  };
  const hint = (): void => {
    cancelQuiet?.();
    cancelQuiet = timers.after(o.quietMs, burstEnds);
    cancelMax ??= timers.after(o.maxWaitMs, burstEnds);
  };

  let watcher: Watcher | undefined;
  let watched: BigIntStats | undefined;
  let cancelCheck: (() => void) | undefined;
  let failures = 0;
  const disarm = (): void => {
    cancelCheck?.();
    watcher?.close();
    watcher = watched = cancelCheck = undefined;
  };
  const arm = (): boolean => {
    if (failures >= o.armTries) return false;
    try {
      const st = lstatSync(o.dir, { bigint: true, throwIfNoEntry: false });
      // A link is never watched (the scan would not follow it either).
      if (st?.isDirectory() !== true) return false;
      const w = watchFn(o.dir, (name) => {
        if (closed || watcher !== w) return;
        if (name !== null && name !== "") {
          const link = linkOn(o.dir, name, seen);
          if (link !== undefined && o.known?.(link) !== true) return;
        }
        hint();
      });
      watcher = w;
      watched = st;
      w.on("error", () => {
        if (watcher !== w) return;
        failures++;
        disarm();
        poll();
      });
      cancelCheck = timers.every(o.rootCheckMs, () => {
        seen.clear();
        if (moved()) o.refresh();
      });
      return true;
    } catch {
      failures++;
      return false;
    }
  };
  /** Whether the watched folder is gone or replaced: then it is watched again, or polled. */
  const moved = (): boolean => {
    if (watcher === undefined) return false;
    let now: BigIntStats | undefined;
    try {
      now = lstatSync(o.dir, { bigint: true, throwIfNoEntry: false });
    } catch {
      now = undefined;
    }
    if (sameFolder(now, watched)) return false;
    disarm();
    if (!o.watchable || !arm()) poll();
    return true;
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
    checkRoot: () => void moved(),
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
