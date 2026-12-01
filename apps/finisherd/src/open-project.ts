// One project the registry has open (`projects.ts`), the libraries it holds in use and where its
// asset locations lead (arch D40).
import { resolve } from "node:path";
import type { Engine } from "@finisher/fin-node";
import type { BranchLocks } from "./branch-locks.ts";
import { projectIdIn } from "./chain/resolve.ts";
import { asLocation, mayHold, projectRoots, type RootDirs, type Roots } from "./media/roots.ts";
import { realPathNative } from "./real-path.ts";

/** One open project: its engine and its commit locks. */
export interface OpenProject {
  readonly engine: Engine;
  /** The registry's number for this engine, rising with each one registered (`project.events`' `source`). */
  readonly epoch: number;
  readonly dir: string;
  /**
   * Serializes commit + publish per branch, so each hub sees its revs in commit order; writes to
   * different branches run together (`branch-locks.ts`, U2 stage 3 Task 10).
   */
  readonly locks: BranchLocks;
  /** Releases the libraries its assets live in (5D Decision 28). */
  release?: () => void;
  /** Calls in flight on it, a commit or history write waiting for the lock among them. */
  active: number;
  /** When it was last used (`Date.now()`): a call ended or a subscriber left. */
  lastUsed: number;
  /** Set once the registry closed it (idle, `project.close`, moved; not an eviction): a call that raced it reopens. */
  retired: boolean;
  /**
   * The registry's own long call on it (`locked`: the matte sweep at open, #363) while it runs,
   * and how many have started: another call waits it out instead of meeting its `ENGINE_BUSY`.
   */
  ownLong?: Promise<void> | undefined;
  ownLongs?: number;
}

/**
 * `run` on `p`'s engine after the registry's own long call on it (`ownLong`: the matte sweep at
 * open, #363), and run again once that call is over whenever it met its `ENGINE_BUSY` (sent
 * just before the long call took the store; the engine refuses it before doing anything, so
 * running it again is safe): the promise counterpart of the registry's `afterOwnLong`, for the
 * engine calls made at open outside `call` (`pushRoots`, `holdLibraries`). A promise awaited,
 * never a parked thread (NODE-3); a client's own long call's `ENGINE_BUSY` stays its answer.
 */
export async function pastOwnLong<T>(p: Pick<OpenProject, "ownLong" | "ownLongs">, run: () => Promise<T>): Promise<T> {
  for (;;) {
    const seen = p.ownLongs ?? 0;
    if (p.ownLong !== undefined) await p.ownLong;
    try {
      return await run();
    } catch (e) {
      const busy = (e as { code?: unknown } | null | undefined)?.code === "ENGINE_BUSY";
      if (!busy || (p.ownLong === undefined && (p.ownLongs ?? 0) === seen)) throw e;
    }
  }
}

const MAIN = "main";

/** What `prepareMediaJob` resolves to: the rev written, the plan's BLAKE3 at each time and the `legacy` assets' stored strings (the materialiser's, #327). */
export interface MediaJobPrepared {
  readonly rev: number;
  readonly planSamples: ReadonlyArray<{ readonly at: string; readonly blake3: string }>;
  readonly legacy?: Readonly<Record<string, string>>;
  /** The registry's `Roots` JSON at the prepare's call (arch D40), for the materialiser (#327, #654). */
  readonly roots?: string;
}

export interface ProjectRef {
  readonly projectId: string;
  readonly rev: number;
}

export interface OpenExpect {
  readonly projectId?: string | undefined;
  readonly attachOnly?: boolean;
}

/** The roots of the project at `dir` (arch D40): its folder and the server's libraries and linked folders now. */
export const rootsFor = (dir: string, dirs: (() => RootDirs) | undefined): Roots => projectRoots(dir, dirs?.());

/**
 * Tells `p`'s engine where its locations lead (`Engine.setRoots`: its font assets' files). It
 * runs on the engine's worker, in order with the long calls there (the matte sweep's included),
 * and through `pastOwnLong` all the same; a closed engine's refusal is dropped, any other
 * failure logged.
 */
export function pushRoots(p: Pick<OpenProject, "engine" | "dir" | "ownLong" | "ownLongs">, dirs: (() => RootDirs) | undefined): void {
  void pastOwnLong(p, () => p.engine.setRoots(JSON.stringify(rootsFor(p.dir, dirs)))).catch((e: unknown) => {
    const { code, message } = (e ?? {}) as { code?: unknown; message?: unknown };
    if (code !== "ENGINE_CLOSED") process.stderr.write(`finisherd: the roots of project ${p.engine.projectId} were not updated: ${String(message ?? e)}\n`);
  });
}

/**
 * The ids of the libraries the locations of `assets` (a model's `assets`) name, once each, and,
 * given the server's `libraries` (id to root) and the project folder `dir`, of each library a
 * `legacy` path (schema 8's, from `dir`) lies strictly below (`mayHold`: over-inclusive in case
 * and normalisation, which only holds a library longer).
 */
export function libraryIdsOf(assets: unknown, libraries: Readonly<Record<string, string>> = {}, dir?: string): string[] {
  const ids = new Set<string>();
  const roots = Object.entries(libraries);
  for (const a of Object.values(typeof assets === "object" && assets !== null ? assets : {})) {
    const loc = asLocation((a as { location?: unknown } | null)?.location);
    if (loc?.root.kind === "library") ids.add(loc.root.id);
    else if (loc?.root.kind === "legacy" && loc.path !== "" && dir !== undefined) {
      const abs = resolve(dir, loc.path);
      for (const [id, root] of roots) if (mayHold(root, abs)) ids.add(id);
    }
  }
  return [...ids];
}

/**
 * Holds the libraries the project's assets (on `main`, at open) live in, until it closes: the
 * ids their locations name (arch D40), and those a `legacy` path lies in (`libraryIdsOf`).
 */
export function holdLibraries(
  p: OpenProject,
  use: (libraryIds: ReadonlyArray<string>, projectId: string) => { release(): void },
  dirs?: () => RootDirs,
): void {
  void pastOwnLong(p, () => p.engine.snapshot(MAIN)).then(
    (json) => {
      const assets = (JSON.parse(json) as { project?: { assets?: unknown } }).project?.assets;
      const held = use(libraryIdsOf(assets, dirs?.().libraries, p.dir), p.engine.projectId);
      if (p.release === undefined) p.release = () => held.release();
      else held.release();
    },
    () => undefined,
  );
}

/** `dir` with every link resolved; `undefined` when it does not exist (any more). */
function realDir(dir: string): string | undefined {
  try {
    return realPathNative(dir);
  } catch {
    return undefined;
  }
}

/**
 * Whether the project open here at `oldDir` was moved to `dir` (review #32): another folder, and
 * the old one no longer holds the project (gone, or something else is there now). A link to the
 * same folder, or a copy whose original is still there, keeps the open engine.
 */
export async function movedFrom(oldDir: string, dir: string, projectId: string): Promise<boolean> {
  return realDir(oldDir) !== realDir(dir) && (await projectIdIn(oldDir)) !== projectId;
}
