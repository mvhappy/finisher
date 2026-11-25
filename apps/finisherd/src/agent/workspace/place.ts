// Linking and placing (plan 7G Decision 9, OD4; spec 7 §11.1). A file the user owns (the project
// folder outside `workspace/`, a library root) is **linked** where it lies: `asset.probe` probes
// it and the asset's path is the file's. Only a file from an agent workspace (`workspace/<s>/…`
// or `workspace/shared/…`) is **placed**: `asset.probe {place: true}` copies it into
// `assets/<stem>-<blake3:16>.<ext>`, by content and write-once, so retries, branches and
// rebases agree on one path. The workspace stays writable by the agent meanwhile, so the order is:
//
// 1. the source is opened confined, beneath the canonical `workspace/` folder with each component
//    opened without following a link (a symlink or reparse point anywhere: `PATH_NOT_ALLOWED`);
// 2. it is copied, bounded by its kind's limit (Decision 10), into the private staging file
//    `<project>/.finisher/tmp/place/<random>` while hashed, then synced (fin-probe's `stage`);
// 3. the staged copy is probed, sanitised and checked (never the workspace file again);
// 4. it is made read-only and placed (`assetPlace`: a hard link, else a no-replace rename, else a
//    check-then-rename; Windows: `MoveFileExW` without replace; fin-store's write-once chain), the staging file gone either way;
// 5. the placement is recorded (`asset_placements`) and the answer carries `placed`, its path
//    relative to the project folder (`assets/…`, the path the asset records).
//
// The placed name's extension is the content's (`ext.ts`), not only the agent's word for it.
// The workspace original is never moved or changed. Steps 1–3 run in the project's staging queue
// (one placing at a time per project, so scratch disk holds at most one staged copy, up to 2 GiB,
// per project; gc never lists the staged name meanwhile), outside the workspace lock (#668); steps
// 4–5 hold the project's workspace lock, which the commit handler also takes when a commit names
// a placement (to set its `committedAt`) and `workspace gc` takes to delete (Task 11). A commit whose `asset.add` or
// `asset.update` path lies under `workspace/` is refused (`PATH_NOT_ALLOWED {reason:
// workspaceAsset}`, exit 7): no asset may point at a file gc may delete.
import { randomBytes } from "node:crypto";
import { lstat, mkdir, realpath, rm } from "node:fs/promises";
import { basename, dirname, extname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { ASSETS_DIR, type AssetProbeAnswer, type FinError, type Probe, WORKSPACE_DIR } from "@finisher/contracts";
import { assetPlace, assetStage } from "@finisher/fin-node";
import { Effect } from "effect";
import { inside, opFilePath, opFiles, projectIdIn } from "../../chain/resolve.ts";
import { projectRoots } from "../../media/roots.ts";
import { attempt, finError, finErrorRaw } from "../../errors.ts";
import { mkdirSafe } from "../../jobs/fsafe.ts";
import { placedExt } from "./ext.ts";
import type { WorkspaceLock } from "./lock.ts";
import type { Placements } from "./placements.ts";

/** The staging folder, relative to the project folder (`.finisher/` is server-owned). */
export const STAGING_DIR = ".finisher/tmp/place";

export interface PlaceDeps {
  readonly placements: Pick<Placements, "record" | "committed"> & { readonly get?: Placements["get"] };
  /** Fails with `PROJECT_NOT_FOUND` unless the project is known, reopening it when it is not open (the registry's). */
  readonly ensure: (projectId: string) => Effect.Effect<void, FinError>;
  /** The folder of the project while it is open here (the registry's). */
  readonly dirOf: (projectId: string) => string | undefined;
  /** The folder the registry's index records for it, which counts only while it still names the project (`placeDir`). */
  readonly indexedDirOf?: (projectId: string) => string | undefined;
  /** Whether `sessionId` (a folder under `workspace/`) is one of the project's agent sessions. */
  readonly isSession: (projectId: string, sessionId: string) => boolean;
  readonly now: () => number;
  readonly lock: WorkspaceLock;
  /** Where a commit's failed placement mark is reported (the server's log). */
  readonly log?: (line: string) => void;
}

/** Where a workspace file lies: the canonical workspace folder, the file beneath it, its session. */
export interface WorkspaceTarget {
  readonly root: string;
  readonly path: string;
  readonly sessionId?: string;
}

const realOr = (p: string): Promise<string | undefined> => realpath(p).catch(() => undefined);

/** The spellings of the project's `workspace/` (as registered, through the canonical folder, canonical), and the canonical one. */
async function workspaceForms(dir: string): Promise<{ forms: string[]; root: string }> {
  const plain = join(dir, WORKSPACE_DIR);
  const viaReal = join((await realOr(dir)) ?? dir, WORKSPACE_DIR);
  const root = (await realOr(plain)) ?? viaReal;
  return { forms: [...new Set([plain, viaReal, root])], root };
}

/** The workspace file `path` (absolute, or relative to the project folder) names in `dir`'s workspace, if it lies there. */
export async function workspaceTarget(dir: string, path: string): Promise<WorkspaceTarget | undefined> {
  const abs = resolve(dir, path);
  const { forms, root } = await workspaceForms(dir);
  const real = await realOr(abs);
  for (const candidate of real === undefined ? [abs] : [abs, real]) {
    const form = forms.find((f) => candidate !== f && inside(candidate, f));
    if (form === undefined) continue;
    const rel = relative(form, candidate);
    const parts = rel.split(sep);
    const session = parts.length > 1 && parts[0] !== "shared" ? parts[0] : undefined;
    // Beneath the canonical folder, spelled as given below it: a link below is the stage's to refuse.
    return { root, path: join(root, rel), ...(session === undefined ? {} : { sessionId: session }) };
  }
  return undefined;
}

/** `PATH_NOT_ALLOWED {reason: workspaceAsset}`: a commit naming a workspace file as an asset's. */
export function workspaceAsset(path: string): FinError {
  return finError(
    "PATH_NOT_ALLOWED",
    `${path} is in the agent workspace, which the asset cannot point into`,
    { tag: "tx.commit", path, reason: "workspaceAsset" },
    `fin asset add ${path} (the server copies a workspace file into assets/ and the asset points at the copy)`,
  );
}

/** A plain stem for a placed name: the file's own, unsafe characters replaced, at most 64. */
export function stemOf(path: string): string {
  const name = basename(path, extname(path));
  const plain = name.replace(/[^A-Za-z0-9._-]+/g, "-").replace(/^[.-]+/, "").slice(0, 64);
  return plain === "" ? "asset" : plain;
}

/** `e` with the staging file's path in its details renamed to the workspace file's. */
function renamed(e: FinError, staged: string, path: string): FinError {
  const d = e.details as Record<string, unknown> | null;
  if (d === null || typeof d !== "object" || d.path !== staged) return e;
  return finErrorRaw(e.code, e.message.replaceAll(staged, path), { ...d, path }, e.fix);
}

/** `<dir>/assets`, made when missing; a link or file there is refused, never followed. */
async function assetsDir(dir: string): Promise<string> {
  const assets = join(dir, ASSETS_DIR);
  await mkdir(assets, { recursive: true });
  const st = await lstat(assets);
  if (!st.isDirectory()) throw finError("IO_ERROR", "the project's assets/ is not a folder", { path: assets }, "make the project's assets/ a plain folder (not a link), then add the file again");
  return assets;
}

/**
 * Places the workspace file `target` of `projectId` (steps 1–5 above): `probeStaged` probes and
 * checks the staged copy. The answer is the probe of the copy, with the placed file's
 * fingerprint and `placed {path, blake3, copied}`.
 */
export function placeWorkspaceFile(
  deps: PlaceDeps,
  projectId: string,
  dir: string,
  target: WorkspaceTarget,
  probeStaged: (staged: string) => Effect.Effect<Probe, FinError>,
): Effect.Effect<AssetProbeAnswer, FinError> {
  const name = randomBytes(16).toString("hex");
  return deps.lock.staging(
    projectId,
    name,
    Effect.gen(function* () {
      const project = (yield* Effect.promise(() => realOr(dir))) ?? dir;
      const stageDir = yield* attempt(() => mkdirSafe(project, STAGING_DIR));
      const staged = join(stageDir, name);
      const work = Effect.gen(function* () {
        const copied = yield* attempt(() => assetStage(target.root, target.path, staged));
        const probed = yield* Effect.mapError(probeStaged(staged), (e) => renamed(e, staged, target.path));
        const ext = yield* attempt(() => placedExt(staged, probed.kind, target.path));
        // Only the placing and its record hold the lock: gc and a commit's marks see both or neither.
        return yield* deps.lock.with(
          projectId,
          Effect.gen(function* () {
            const assets = yield* attempt(() => assetsDir(project));
            const placed = yield* attempt(() => assetPlace(staged, assets, stemOf(target.path), ext));
            const path = `${ASSETS_DIR}/${placed.name}`;
            // A folder under `workspace/` that is none of the project's sessions records none.
            const session = target.sessionId !== undefined && deps.isSession(projectId, target.sessionId) ? target.sessionId : undefined;
            deps.placements.record({ projectId, path, blake3: copied.blake3, ...(session === undefined ? {} : { sessionId: session }), at: deps.now() });
            return { ...probed, fingerprint: placed.fingerprint, placed: { path, blake3: copied.blake3, copied: placed.created } };
          }),
        );
      });
      // An interrupt while the native stage copies removes the staging file here, but the native
      // task runs on to its end (the copy is bounded by the kind's limit) and may leave the file
      // again: `.finisher/tmp/place/` is server-owned scratch for `workspace gc` (Task 11) to clear.
      return yield* Effect.ensuring(work, Effect.promise(() => rm(staged, { force: true }).catch(() => undefined)));
    }),
  );
}

/** What a tx's asset paths are: the first under `workspace/` (refused), and the `assets/…` paths it names (by any spelling, through links too). */
async function classify(dir: string, paths: readonly string[]): Promise<{ workspace?: string; placed: string[] }> {
  const placed = new Set<string>();
  const assetForms = [...new Set([join(dir, ASSETS_DIR), join((await realOr(dir)) ?? dir, ASSETS_DIR)])];
  for (const p of paths) {
    if ((await workspaceTarget(dir, p)) !== undefined) return { workspace: p, placed: [] };
    const abs = resolve(dir, p);
    // A file that is gone (gc deleted it) has no real path: its folder's, and its name (re-review 1).
    const parent = await realOr(dirname(abs));
    const real = (await realOr(abs)) ?? (parent === undefined ? undefined : join(parent, basename(abs)));
    for (const candidate of real === undefined || real === abs ? [abs] : [abs, real]) {
      const form = assetForms.find((f) => inside(candidate, f) && candidate !== f);
      if (form !== undefined) placed.add(`${ASSETS_DIR}/${relative(form, candidate).split(sep).join("/")}`);
    }
  }
  return { placed: [...placed] };
}

/** What a placed copy is named (`assetPlace`): `<stem>-<blake3:16>[.<ext>]`. */
export const PLACED_NAME = /^[A-Za-z0-9._-]{1,64}-([0-9a-f]{16})(?:\.[A-Za-z0-9]{1,16})?$/;

/** The first of `paths` that is a placed copy (a row names it, or its name is a copy's) with nothing at it now: a file, a link (a person's own, re-review 2) or anything else present is never refused. */
async function missingCopy(deps: Pick<PlaceDeps, "placements">, projectId: string, dir: string, paths: readonly string[]): Promise<string | undefined> {
  for (const p of paths) {
    const copy = deps.placements.get?.(projectId, p) !== undefined || PLACED_NAME.test(p.slice(ASSETS_DIR.length + 1));
    if (!copy) continue;
    if ((await lstat(join(dir, p)).catch(() => undefined)) === undefined) return p;
  }
  return undefined;
}

/** `ASSET_NOT_FOUND {reason: placementGone}`: a commit naming a placed copy `workspace gc` deleted. */
const placementGone = (path: string): FinError =>
  finError("ASSET_NOT_FOUND", `${path} is no longer in assets/ (workspace gc deleted a copy no commit had named)`, { path, reason: "placementGone" }, "fin asset add <the workspace file> again (it is placed anew), then commit");

const unknownFolder = (projectId: string): FinError =>
  finError("PROJECT_NOT_FOUND", `the folder of project ${projectId} is not known here`, { projectId }, "open the project by its folder, then commit again");

/**
 * The project's folder, once `ensure` has passed: the open project's, else the index's while its
 * `finisher.project.json` still names the project (#503: a folder since reused by another
 * project, or emptied, is none), else `undefined`.
 */
export async function placeDir(deps: Pick<PlaceDeps, "dirOf" | "indexedDirOf">, projectId: string): Promise<string | undefined> {
  const open = deps.dirOf(projectId);
  if (open !== undefined) return open;
  const indexed = deps.indexedDirOf?.(projectId);
  return indexed !== undefined && (await projectIdIn(indexed)) === projectId ? indexed : undefined;
}

/**
 * `commit` (a client's `tx.commit` of `tx` for `projectId`) behind the workspace rule: an
 * `asset.add` or `asset.update` naming a file under `workspace/` is refused before anything is
 * sent; one naming a placement runs under the workspace lock and marks the placement committed
 * once the commit lands (a failed mark is logged, never the commit's failure: it has landed).
 * A `plan` (`tx.commit {dryRun}`) is refused the same way but marks nothing: it keeps nothing.
 * The folder is read once the project is ensured (a project not open here, after a restart or
 * an eviction, is reopened as the commit would reopen it); one still unknown fails the commit:
 * the check is never skipped.
 *
 * The mark follows the commit: a crash between the two leaves a committed placement unmarked,
 * so `workspace gc` (Task 11) must also check the project's asset paths before deleting one.
 * (Marking first would leave a commit that then fails marked, and the copy kept for ever.)
 */
export function placingCommit<A, R>(deps: PlaceDeps, projectId: string, tx: unknown, commit: Effect.Effect<A, FinError, R>, { plan = false }: { readonly plan?: boolean } = {}): Effect.Effect<A, FinError, R> {
  const files = opFiles((tx as { ops?: unknown } | null)?.ops);
  if (files.length === 0) return commit;
  const log = deps.log ?? (() => {});
  return Effect.flatMap(Effect.andThen(deps.ensure(projectId), Effect.promise(() => placeDir(deps, projectId))), (dir) => {
    if (dir === undefined) return Effect.fail(unknownFolder(projectId));
    // A location under the project folder (arch D40); a library's or a linked folder's file is never a placement.
    const paths = files.flatMap((f) => opFilePath(f, projectRoots(dir)) ?? []);
    return Effect.flatMap(Effect.promise(() => classify(dir, paths)), ({ workspace, placed }) => {
      if (workspace !== undefined) return Effect.fail(workspaceAsset(workspace));
      if (placed.length === 0) return commit;
      // Under the lock, a placed copy gc deleted (gc first, then this commit) is refused before
      // anything is sent: no asset may land on a file that is gone (7G Task 11 review 1); a plan
      // answers the same, and marks nothing (re-review 6).
      const gone = Effect.flatMap(Effect.promise(() => missingCopy(deps, projectId, dir, placed)), (p) => (p === undefined ? Effect.void : Effect.fail(placementGone(p))));
      if (plan) return Effect.andThen(gone, commit);
      const mark = Effect.sync(() => {
        try {
          deps.placements.committed(projectId, placed, deps.now());
        } catch (e) {
          log(`workspace: a placement's committedAt was not set: ${e instanceof Error ? e.message : String(e)}`);
        }
      });
      return deps.lock.with(projectId, Effect.andThen(gone, Effect.tap(commit, () => mark)));
    });
  });
}
