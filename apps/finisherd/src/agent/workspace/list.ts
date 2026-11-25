// `workspace.list` (`fin workspace ls`, plan 7G Task 11, Decision 12): the files under the
// project's `workspace/`, each with its size, modification time, session and `registered`: its
// BLAKE3 equals a placement an asset on the project's main branch or the caller's branch
// references (so the agent knows the draft is in the edit and its copy is safe in `assets/`).
//
// - **Which:** an agent session sees its own folder and `shared/` by default, `all` the
//   project's whole workspace, `session` one session's folder (reach as today, spec 7 §5.6: the
//   session's project); a person sees the whole workspace unless `session` says otherwise.
// - **Nothing outside:** the listing is fin-node's `workspaceScan` from the project folder as
//   the registry opened it (`rootOf`, its identity checked on the handle, #620), and no link,
//   junction or other reparse point is listed or entered; `session` is one plain folder name.
// - **Unknown** (#731): a file in a folder `workspace/<s>/` that is neither a session of this
//   project on this server nor a tombstoned one (`tombstones.ts`) is `unknown: true`: another
//   server's through a sync folder, a person's own; gc never lists it.
// - Only files whose size equals a referenced placement's are hashed; with a `HashCache` (a
//   `workspace.watch`), only those whose identity changed since its last scan.
import { lstat } from "node:fs/promises";
import { join } from "node:path";
import { type FinError, isAgentSession, type Principal, type Session, WORKSPACE_DIR, WORKSPACE_LIST_MAX, type WorkspaceFile, type WorkspaceListPayload, type WorkspaceListSuccess } from "@finisher/contracts";
import { type TreeFile, workspaceScan } from "@finisher/fin-node";
import { Effect } from "effect";
import { attempt, finError } from "../../errors.ts";
import type { TrustedRoot } from "../../project-root.ts";
import type { HashCache } from "./hash-cache.ts";
import type { WorkspaceLock } from "./lock.ts";
import type { Placement } from "./placements.ts";
import type { Tombstones } from "./tombstones.ts";

/** What `workspace.list` and `workspace.gc` read and change. */
export interface WorkspaceDeps {
  /** The project's folder as the registry opened it (opened on demand); `undefined` when it cannot be. */
  readonly rootOf: (projectId: string) => Promise<TrustedRoot | undefined>;
  readonly session: (sessionId: string) => Session | undefined;
  /** The removed sessions' tombstones (#731); none: no folder is tombstoned. */
  readonly tombstones?: Pick<Tombstones, "get" | "list" | "drop">;
  /** A session's default branch (id). */
  readonly defaultBranchOf: (sessionId: string) => string | undefined;
  readonly placements: {
    list(projectId: string): Placement[];
    get(projectId: string, path: string): Placement | undefined;
    forget(projectId: string, path: string): void;
  };
  readonly lock: WorkspaceLock;
  /** The project-folder files the assets of the heads of `branches` reference (`history.ts`). */
  readonly headPaths: (projectId: string, branches: readonly string[]) => Effect.Effect<Set<string>>;
  /** Every project-folder file any commit on any branch named (`history.ts`). */
  readonly committedPaths: (projectId: string) => Effect.Effect<Set<string>, FinError>;
  readonly now: () => number;
  /** The most files a gc reads from one tree (`GC_SCAN_MAX`; tests lower it). */
  readonly scanMax?: number;
  /** A gc that deleted: its counts for the audit log (never a path). */
  readonly audited?: (p: Principal, e: { readonly projectId: string; readonly count: number; readonly bytes: number; readonly skipped: number; readonly folders: number }) => void;
}

export const notFound = (projectId: string) => finError("PROJECT_NOT_FOUND", "no such project", { projectId }, "list your own project's workspace: run it without --project");

/** The calling session (none for a person); another project than its own is `PROJECT_NOT_FOUND`. */
export function callerSession(deps: Pick<WorkspaceDeps, "session">, p: Principal, projectId: string): Session | undefined {
  const s = isAgentSession(p) ? deps.session(p.id) : undefined;
  if (s !== undefined && s.projectId !== projectId) throw notFound(projectId);
  return s;
}

/** The project's root, or `PROJECT_NOT_FOUND`. */
export async function rootFor(deps: Pick<WorkspaceDeps, "rootOf">, projectId: string): Promise<TrustedRoot> {
  const root = await deps.rootOf(projectId);
  if (root === undefined) throw finError("PROJECT_NOT_FOUND", "the project is not open on this server", { projectId }, "open the project, then run it again");
  return root;
}

/** One folder name under `workspace/`: never a path, `.`, `..` or empty. */
export function checkSession(session: string): string {
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(session) || session.includes("..")) {
    throw finError("INVALID_REQUEST", "a session is one folder name under workspace/", { field: "session", session, reason: "notAFolderName" }, "name a session by its id (fin agent ls)");
  }
  return session;
}

/** The session folder a workspace path is in (`workspace/<s>/…`), none under `shared/` or at the top. */
export function sessionOf(path: string): string | undefined {
  const parts = path.split("/");
  return parts.length > 2 && parts[1] !== "shared" ? parts[1] : undefined;
}

/**
 * What the folder `workspace/<name>/` of `projectId` is to gc (#731): a session of the project
 * `live` or `ended`; `tombstoned`, its row removed (ended, never resumable); else `unknown`.
 */
export type FolderState = "live" | "ended" | "tombstoned" | "unknown";

export function folderState(deps: Pick<WorkspaceDeps, "session" | "tombstones">, projectId: string, name: string): FolderState {
  const s = deps.session(name);
  if (s !== undefined) return s.projectId !== projectId ? "unknown" : s.status === "ended" ? "ended" : "live";
  return deps.tombstones?.get(projectId, name) !== undefined ? "tombstoned" : "unknown";
}

export const mtimeMs = (f: Pick<TreeFile, "mtimeNs">): number => Number(BigInt(f.mtimeNs) / 1_000_000n);

/** The BLAKE3s and sizes of the placements at `paths` (a placement whose file is gone counts for its hash only). */
export async function placementsAt(root: TrustedRoot, placements: readonly Placement[], paths: ReadonlySet<string>): Promise<{ hashes: Set<string>; sizes: number[] }> {
  const hashes = new Set<string>();
  const sizes = new Set<number>();
  for (const p of placements) {
    if (!paths.has(p.path)) continue;
    hashes.add(p.blake3);
    const st = await lstat(join(root.real, p.path)).catch(() => undefined);
    if (st?.isFile() === true) sizes.add(st.size);
  }
  return { hashes, sizes: [...sizes] };
}

/** `workspace.list` for `p` (module docs). */
export function workspaceList(deps: WorkspaceDeps, p: Principal, req: typeof WorkspaceListPayload.Type, cache?: HashCache): Effect.Effect<WorkspaceListSuccess, FinError> {
  return Effect.gen(function* () {
    const own = yield* attempt(async () => callerSession(deps, p, req.projectId));
    const root = yield* attempt(() => rootFor(deps, req.projectId));
    const dirs =
      req.session !== undefined
        ? [`${WORKSPACE_DIR}/${yield* attempt(async () => checkSession(req.session!))}`]
        : req.all === true || own === undefined
          ? [WORKSPACE_DIR]
          : [`${WORKSPACE_DIR}/${own.id}`, `${WORKSPACE_DIR}/shared`];
    const branches = ["main", ...(own === undefined ? [] : [deps.defaultBranchOf(own.id) ?? "main"])];
    const referenced = yield* deps.headPaths(req.projectId, branches);
    const { hashes, sizes } = yield* attempt(() => placementsAt(root, deps.placements.list(req.projectId), referenced));
    const files: WorkspaceFile[] = [];
    let truncated = false;
    const states = new Map<string, FolderState>();
    const unknown = (session: string) => {
      if (!states.has(session)) states.set(session, folderState(deps, req.projectId, session));
      return states.get(session) === "unknown";
    };
    for (const dir of dirs) {
      const left = WORKSPACE_LIST_MAX - files.length;
      const scan = yield* attempt(() => (cache === undefined ? workspaceScan(root.real, dir, sizes, left, { dev: root.dev, ino: root.ino }) : cache.scan(root, dir, sizes, left)));
      truncated ||= scan.truncated;
      for (const f of scan.files) {
        const registered = f.blake3 !== undefined && hashes.has(f.blake3);
        if (req.registered !== undefined && registered !== req.registered) continue;
        const session = sessionOf(f.path);
        files.push({ path: f.path, ...(session === undefined ? {} : { session }), size: f.size, mtime: mtimeMs(f), registered, ...(session !== undefined && unknown(session) ? { unknown: true as const } : {}) });
      }
    }
    return { files, truncated };
  });
}
