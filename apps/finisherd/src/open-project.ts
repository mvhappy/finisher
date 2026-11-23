// One project the registry has open (`projects.ts`), the libraries it holds in use and where its
// asset locations lead (arch D40).
import { realpathSync } from "node:fs";
import type { Engine } from "@finisher/fin-node";
import type { Semaphore } from "effect";
import { projectIdIn } from "./chain/resolve.ts";
import { asLocation, projectRoots, type RootDirs, type Roots } from "./media/roots.ts";

/** One open project: its engine and a commit lock. */
export interface OpenProject {
  readonly engine: Engine;
  /** The registry's number for this engine, rising with each one registered (`project.events`' `source`). */
  readonly epoch: number;
  readonly dir: string;
  /** Serializes commit + publish so hubs see revs in commit order. */
  readonly commitLock: Semaphore.Semaphore;
  /** Releases the libraries its assets live in (5D Decision 28). */
  release?: () => void;
  /** Calls in flight on it, a commit or history write waiting for the lock among them. */
  active: number;
  /** When it was last used (`Date.now()`): a call ended or a subscriber left. */
  lastUsed: number;
  /** Set once the registry closed it (idle, `project.close`, moved; not an eviction): a call that raced it reopens. */
  retired: boolean;
}

const MAIN = "main";

/** What `prepareMediaJob` resolves to: the rev written, the plan's BLAKE3 at each time and the files the worker opens. */
export interface MediaJobPrepared {
  readonly rev: number;
  readonly planSamples: ReadonlyArray<{ readonly at: string; readonly blake3: string }>;
  readonly sources?: ReadonlyArray<string>;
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

/** Tells `p`'s engine where its locations lead (`Engine.setRoots`: its font assets' files); a closed engine's refusal is dropped. */
export function pushRoots(p: Pick<OpenProject, "engine" | "dir">, dirs: (() => RootDirs) | undefined): void {
  void p.engine.setRoots(JSON.stringify(rootsFor(p.dir, dirs))).catch(() => undefined);
}

/** The ids of the libraries the locations of `assets` (a model's `assets`) name, once each. */
export function libraryIdsOf(assets: unknown): string[] {
  const ids = new Set<string>();
  for (const a of Object.values(typeof assets === "object" && assets !== null ? assets : {})) {
    const root = asLocation((a as { location?: unknown } | null)?.location)?.root;
    if (root?.kind === "library") ids.add(root.id);
  }
  return [...ids];
}

/**
 * Holds the libraries the project's assets (on `main`, at open) live in, until it closes: the
 * ids their locations name (arch D40), never a path matched against a library's root.
 */
export function holdLibraries(
  p: OpenProject,
  use: (libraryIds: ReadonlyArray<string>, projectId: string) => { release(): void },
): void {
  void p.engine.snapshot(MAIN).then(
    (json) => {
      const held = use(libraryIdsOf((JSON.parse(json) as { project?: { assets?: unknown } }).project?.assets), p.engine.projectId);
      if (p.release === undefined) p.release = () => held.release();
      else held.release();
    },
    () => undefined,
  );
}

/** `dir` with every link resolved; `undefined` when it does not exist (any more). */
function realDir(dir: string): string | undefined {
  try {
    return realpathSync(dir);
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
