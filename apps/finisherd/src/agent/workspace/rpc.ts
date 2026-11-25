// `workspace.list` and `workspace.gc` (plan 7G Task 11): the handlers (`list.ts`, `gc.ts`) and
// their wiring over the project registry and the agent store. The chain has checked the project's
// reach and scopes (`workspace.gc`'s `project.write` an escalation, after a `plan` session's
// `MODE_FORBIDS`), and the command rules (the built-in `builtin.workspace-gc` asks every principal
// that is no person, `rules.ts`, #731) before either runs.
import type { BranchView } from "@finisher/core-types";
import type { FinError, Principal, WorkspaceGcSuccess, WorkspaceListPayload, WorkspaceListSuccess, WorkspaceWatchEvent } from "@finisher/contracts";
import { Effect, Stream } from "effect";
import type { Audit } from "../../control/audit.ts";
import { finError, toFinError } from "../../errors.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import type { AgentStore } from "../store.ts";
import { type WatchDeps, workspaceWatch } from "./watch.ts";
import { type GcDeps, GcLists, type GcRequest, workspaceGc } from "./gc.ts";
import { CommittedCache, committedPaths, headPaths, type HistorySource, type OpsPage } from "./history.ts";
import { workspaceList } from "./list.ts";
import type { HandlerCtx } from "../../handler-ctx.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

export interface WorkspaceWiring {
  readonly registry: Pick<ProjectRegistryShape, "rootOf" | "branches" | "snapshot" | "on" | "dirOf" | "indexedDirOf" | "status" | "subscribe">;
  readonly store: AgentStore;
  readonly now: () => number;
  readonly audit?: Pick<Audit, "append">;
  readonly transport?: string;
  /** Timers and the watcher switch of `workspace.watch` (tests). */
  readonly watchTiming?: WatchDeps["watchTiming"];
}

/** The deps of `workspace.list|gc` on a server. */
export function workspaceDeps(w: WorkspaceWiring): GcDeps & WatchDeps {
  const { registry, store } = w;
  const src: HistorySource = {
    branches: (projectId) => Effect.map(registry.branches(projectId, true), (r): ReadonlyArray<BranchView> => r.branches),
    snapshot: (projectId, branch) => registry.snapshot(projectId, branch) as Effect.Effect<{ readonly project: unknown }, FinError>,
    opsSinceAt: (projectId, branch, rev) => registry.on<OpsPage>(projectId, (e) => e.opsSinceAt(branch, rev)),
  };
  const committed = new CommittedCache();
  const dirOf = (projectId: string) => registry.dirOf(projectId) ?? registry.indexedDirOf(projectId);
  const unknown = (projectId: string) => finError("PROJECT_NOT_FOUND", "the project's folder is not known here", { projectId }, "open the project, then run it again");
  return {
    rootOf: (projectId) => Effect.runPromise(registry.rootOf(projectId)),
    session: (id) => store.get(id),
    tombstones: store.tombstones,
    defaultBranchOf: (id) => {
      try {
        return store.state(id).defaultBranch;
      } catch {
        return undefined;
      }
    },
    placements: store.placements,
    lock: store.placements.lock,
    headPaths: (projectId, branches) => {
      const dir = dirOf(projectId);
      return dir === undefined ? Effect.succeed(new Set<string>()) : headPaths(src, projectId, dir, branches);
    },
    committedPaths: (projectId) => {
      const dir = dirOf(projectId);
      return dir === undefined ? Effect.fail(unknown(projectId)) : committedPaths(src, projectId, dir, committed);
    },
    storageOf: (projectId) => Effect.map(registry.status(projectId), (s) => s.storage),
    // Main's commits from its head now; the subscription ends `ENGINE_CLOSED` with the project.
    commits: (projectId) =>
      Stream.unwrap(Effect.map(registry.snapshot(projectId, "main"), (snap) => registry.subscribe(projectId, "main", snap.rev))).pipe(Stream.catchDefect((defect) => Stream.fail(toFinError(defect)))),
    ...(w.watchTiming === undefined ? {} : { watchTiming: w.watchTiming }),
    now: w.now,
    lists: new GcLists(),
    audited: (p, e) =>
      w.audit?.append({
        kind: "workspace.gc",
        principal: { kind: p.kind, id: p.id },
        outcome: "ok",
        details: { projectId: e.projectId, count: e.count, bytes: e.bytes, skipped: e.skipped, folders: e.folders, ...(w.transport === undefined ? {} : { transport: w.transport }) },
      }),
  };
}

export function workspaceHandlers(deps: { readonly guard: Guard; readonly principalOf: (options: object) => Principal; readonly workspace: GcDeps & WatchDeps }) {
  const { guard, principalOf, workspace } = deps;
  return {
    "workspace.list": (req: typeof WorkspaceListPayload.Type, options: object): Effect.Effect<WorkspaceListSuccess, FinError> =>
      guard("workspace.list", workspaceList(workspace, principalOf(options), req)),
    "workspace.gc": (req: GcRequest, options: object): Effect.Effect<WorkspaceGcSuccess, FinError> => guard("workspace.gc", workspaceGc(workspace, principalOf(options), req)),
    // The stream's errors travel in its error channel (as `ops.subscribe`'s).
    "workspace.watch": ({ projectId }: { projectId: string }, options: object): Stream.Stream<WorkspaceWatchEvent, FinError> =>
      workspaceWatch(workspace, principalOf(options), projectId).pipe(Stream.catchDefect((defect) => Stream.fail(toFinError(defect)))),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => workspaceHandlers({ guard: ctx.guard, principalOf: ctx.principalOf, workspace: ctx.workspace }); // 7G Task 11
