// The agent RPCs' handlers (sub-project 7 §3.5; plan 7A Tasks 2, 7 and 12) over the runtime
// `main.ts` builds (`wiring.ts`). The chain has checked scopes, kinds (`agent.session.*` driving
// calls are a person's in 7A) and the human-only challenge code before any of these runs.
//
// - **Reach:** a payload that names a session or an approval names no project, so every session
//   and approval handler (`approvals-rpc.ts`) resolves it through `sessionInReach`/`approvalInReach` (out of reach
//   answers exactly what a missing one does: `SESSION_NOT_FOUND`, `APPROVAL_NOT_FOUND`); lists
//   filter by the caller's projects (`projectsFilter`).
// - **Start** passes the call's actor and the chain's guard (`{...actorFor(by, headers), guard}`),
//   so the root branch is created exactly as the starter's own `branch.create` would be. From a
//   session it spawns a child of that session (7B Task 6; a `base` is refused: a child starts
//   from its parent's branch; `coWriter` joins the parent's root, arch D42, and from a person is
//   `INVALID_REQUEST {field: coWriter, reason: noParent}`); `agent.session.list` from a session
//   lists its own children.
// - **Watch** takes `fromNode` (a node id) as the seq after it, and a `WATCH_LAGGING` names the
//   last node delivered (`lastNode`) beside its seq, so the client watches again from it.
// - `agent.self` and `agent.self.try` (Task 7, Decision 14a): the calling session's own default
//   branch and tries, which `fin` reads and writes in place of `fin-config.json`.
// - The owner's settings (`agent.key.*`, `agent.local.*`, `training.closedTargets.*`) are
//   `admin.ts`'s; no answer holds a key.
import { type AgentWarning, type ClientContext, type ErrorDetails, type FinError, isAgentSession, type Principal, type Session, type WorkspaceGcSuccess } from "@finisher/contracts";
import { Effect, Stream } from "effect";
import { chainOf } from "../chain/chain.ts";
import { protectedOutcome } from "../chain/protected.ts";
import { actorFor, type CallMeta } from "../diagnostics.ts";
import { finError, toFinError } from "../errors.ts";
import type { PolicyGate } from "../reviews/gate.ts";
import { approvalHandlers } from "./approvals-rpc.ts";
import { invalidateClaudeDetection } from "./claude/detect.ts";
import { invalidateCodexDetection } from "./codex/detect.ts";
import { agentContext, type ContextProjects } from "./context.ts";
import { evalTagRefusal } from "./eval-tag.ts";
import { agentNote } from "./notes.ts";
import { guideTopics } from "./definitions/skills.ts";
import { BUNDLED_TOPICS, guide } from "./guide.ts";
import { isAgentCaller } from "../plugins/host/command-data.ts";
import type { BranchReach } from "./reach.ts";
import { type ReadAt, readAtFor } from "./read-at.ts";
import { rollbackGuard } from "./rollback.ts";
import { projectsFilter, sessionInReach } from "./session-access.ts";
import type { AgentStore } from "./store.ts";
import { sessionWorkspaceGc } from "./workspace/gc.ts";
import { clientItem } from "./tool-call.ts";
import { agentWarnings } from "./warnings.ts";
import type { AgentRuntimeParts } from "./wiring.ts";
import type { HandlerCtx } from "../handler-ctx.ts";
import { BUNDLED_DEFAULT_ROLE } from "../plugins/bundled-packs.ts";
import { stripPaths } from "../plugins/scrub.ts";
import { personPresent } from "../principal.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;
type Options = { readonly headers: unknown; readonly client: { readonly id: number } };

/** A provider line for anyone but a present person (`agent.providers`): no binary, no absolute path. */
export function unplaced<P extends { readonly path?: string; readonly problem?: { readonly code: string; readonly message: string; readonly fix?: string }; readonly warnings?: readonly AgentWarning[] }>(p: P): Omit<P, "path"> {
  const { path: _, ...rest } = p;
  const words = <T extends { readonly message: string; readonly fix?: string }>(x: T): T => ({ ...x, message: stripPaths(x.message), ...(x.fix === undefined ? {} : { fix: stripPaths(x.fix) }) });
  return { ...rest, ...(p.problem === undefined ? {} : { problem: words(p.problem) }), ...(p.warnings === undefined ? {} : { warnings: p.warnings.map(words) }) };
}

export interface AgentRpcDeps {
  /** `handlers.ts`' `guard`: defects become `INTERNAL`, the call is timed into `rpc.stats`. */
  readonly guard: Guard;
  readonly store: AgentStore;
  readonly reach: BranchReach;
  readonly agents: AgentRuntimeParts;
  /** The principal the chain bound to the call. */
  readonly principalOf: (options: object) => Principal;
  /**
   * Protected branches and the policy gate (5E, Task 6 review S3) for `agent.session.rollback`,
   * whose writes the chain cannot see (its payload names a session, not a branch). None: no
   * protection beyond the caller's guard.
   */
  readonly protect?: { readonly gate: PolicyGate; readonly protectedBranches: (projectId: string) => ReadonlyArray<string> };
  /** What `agent.context` reads of the projects (7G Task 6). */
  readonly projects: ContextProjects;
  /** The agent clock (`agent.context`'s lapsed cards). */
  readonly now: () => number;
  /** The read check of a caller for a `ClientContext`'s branch head (#319, `read-at.ts`); none: no head is read. */
  readonly readAt?: (p: Principal) => ReadAt;
  /** `agent.session.delete {gcWorkspace}` (#731): the deleted session's folder collected (`sessionWorkspaceGc`); none: refused. */
  readonly sessionGc?: (p: Principal, projectId: string, sessionId: string) => Effect.Effect<WorkspaceGcSuccess, FinError>;
}

/** The session the calling credential is (its id); `SESSION_NOT_FOUND` for any other. */
function selfOf(store: AgentStore, options: object): Effect.Effect<Session, FinError> {
  const p = chainOf(options)?.principal;
  const s = p != null && isAgentSession(p) ? store.get(p.id) : undefined;
  return s === undefined
    ? Effect.fail(finError("SESSION_NOT_FOUND", "this credential is not an agent session's", {}, "Run this from inside an agent session."))
    : Effect.succeed(s);
}

function selfView(store: AgentStore, s: Session) {
  const st = store.state(s.id);
  return {
    session: s.id,
    projectId: s.projectId,
    ...(s.rootBranch === undefined ? {} : { rootBranch: s.rootBranch }),
    defaultBranch: st.defaultBranch,
    tries: st.tries.map((t) => ({ branch: t.branch, previousDefault: t.previousDefault })),
  };
}

const sync = <A>(f: () => A) => Effect.try({ try: f, catch: toFinError });
const promised = <A>(f: () => Promise<A>) => Effect.tryPromise({ try: f, catch: toFinError });

const inReachOf = (p: Principal) => (projectId: string) => p.projects === "*" || p.projects.includes(projectId);

/** `WATCH_LAGGING` with the last delivered node's id beside its seq (`fromNode` for the next watch). */
function lagging(deps: AgentRpcDeps, sessionId: string, e: FinError): FinError {
  if (e.code !== "WATCH_LAGGING") return e;
  const details = (e.details ?? {}) as ErrorDetails["WATCH_LAGGING"];
  const lastNode = typeof details.lastSeq === "number" && details.lastSeq > 0 ? deps.agents.lookup.nodeIdAt(sessionId, details.lastSeq) : undefined;
  return finError(e.code, e.message, { ...details, ...(lastNode === undefined ? {} : { lastNode }) }, "watch again with fromNode set to details.lastNode");
}

export function agentHandlers(deps: AgentRpcDeps) {
  const { guard, store, agents } = deps;
  const { runtime, admin } = agents;
  const by = deps.principalOf;
  const readAt = (p: Principal) => deps.readAt?.(p);
  /** `f` on the session `sessionId` when it is in the caller's reach. */
  const onSession = <A>(tag: string, options: object, sessionId: string, f: (s: Session, p: Principal) => Effect.Effect<A, FinError>) =>
    guard(tag, Effect.suspend(() => {
      const p = by(options);
      return Effect.flatMap(sessionInReach(store, p, sessionId), (s) => f(s, p));
    }));
  /** A project hooks file that does not apply is a warning on the start (7F Task 2, Owner question 8). */
  const withHookWarnings = <A extends { warnings: AgentWarning[] }>(projectId: string, start: Effect.Effect<A, FinError>) => agents.hooks.withWarnings(projectId, start);
  const metaOf = (options: Options): CallMeta => {
    const c = chainOf(options);
    return { ...actorFor(by(options), options.headers), ...(c === undefined ? {} : { guard: c.guard }) };
  };

  return {
    "agent.session.start": (req: Parameters<typeof runtime.start>[0], options: Options) =>
      guard("agent.session.start", Effect.suspend(() => {
        const p = by(options);
        const refused = req.eval === undefined ? undefined : evalTagRefusal(p);
        if (refused !== undefined) return Effect.fail(refused);
        const parent = isAgentSession(p) ? store.get(p.id) : undefined;
        if (parent === undefined) {
          // A co-writer is a running session's child (arch D42): a person has no branch to share.
          if (req.coWriter === true) return Effect.fail(finError("INVALID_REQUEST", "only a running session adds a co-writer of its own branch", { field: "coWriter", reason: "noParent" }, "start it without coWriter"));
          // The caller's view of the roles is the chain's (an agent's process with a person's key sees as an agent).
          return withHookWarnings(req.projectId, runtime.start(req, p, metaOf(options), undefined, undefined, readAt(p), isAgentCaller(options)));
        }
        if (req.base !== undefined) return Effect.fail(finError("INVALID_REQUEST", "a child starts from its parent's branch", { field: "base", reason: "subagent" }, "spawn it without base"));
        if (req.prompt === undefined || req.prompt.trim() === "") return Effect.fail(finError("INVALID_REQUEST", "a child starts with a brief", { field: "prompt", reason: "subagent" }, "spawn it with a brief (`fin agent spawn --brief`)"));
        // Reach keeps a session to its project; a child is of its parent's in any case.
        if (req.projectId !== parent.projectId) return Effect.fail(finError("PROJECT_NOT_FOUND", "no such project", { projectId: req.projectId }, "spawn children in your own project"));
        return withHookWarnings(req.projectId, runtime.spawnChild(parent, req, p, metaOf(options), readAt(p)));
      })),
    "agent.session.wait": ({ ids, any, timeoutMs }: { ids: ReadonlyArray<string>; any?: boolean; timeoutMs: number }, options: Options) =>
      guard("agent.session.wait", Effect.map(runtime.waitChildren(by(options), ids, any === true, timeoutMs), (children) => ({ children }))),
    "agent.session.prompt": ({ sessionId, text, attachments, context }: { sessionId: string; text: string; attachments?: ReadonlyArray<unknown>; context?: ClientContext }, options: Options) =>
      onSession("agent.session.prompt", options, sessionId, (s, p) => Effect.map(runtime.prompt(s.id, text, p, attachments, context, readAt(p)), (run) => ({ run }))),
    "agent.session.steer": ({ sessionId, text, context }: { sessionId: string; text: string; context?: ClientContext }, options: Options) =>
      onSession("agent.session.steer", options, sessionId, (s, p) => runtime.steer(s.id, text, p, context, readAt(p))),
    "agent.session.interrupt": ({ sessionId }: { sessionId: string }, options: Options) =>
      onSession("agent.session.interrupt", options, sessionId, (s, p) => Effect.map(runtime.interrupt(s.id, p), (session) => ({ session }))),
    "agent.session.resume": ({ sessionId, prompt, resendReturned, context }: { sessionId: string; prompt?: string; resendReturned?: boolean; context?: ClientContext }, options: Options) =>
      onSession("agent.session.resume", options, sessionId, (s, p) => runtime.resume(s.id, p, prompt, resendReturned === true, context, readAt(p))),
    "agent.session.end": ({ sessionId }: { sessionId: string }, options: Options) =>
      onSession("agent.session.end", options, sessionId, (s, p) => Effect.map(runtime.end(s.id, p), (session) => ({ session }))),
    // 7B Decision 23: the guard is the session's reach (its subtree less its live children's) with the caller's credential.
    // 5E: a caller without `branch.protected` touches no protected branch of the reach (refused
    // before any write, and denied in each write's transaction), under the project's policy gate.
    "agent.session.rollback": ({ sessionId, toRun }: { sessionId: string; toRun: number }, options: Options) =>
      onSession("agent.session.rollback", options, sessionId, (s, p) =>
        Effect.flatMap(deps.reach.subtreeOf(s), (reach) => {
          const caller = chainOf(options)?.guard;
          const write = (deny: ReadonlyArray<string>) =>
            runtime.rollback(s.id, toRun, p, { actor: metaOf(options).actor, guard: rollbackGuard(reach, { ...caller, denyBranches: [...new Set([...(caller?.denyBranches ?? []), ...deny])] }) });
          const protect = deps.protect;
          if (protect === undefined) return write([]);
          return protect.gate.shared(
            s.projectId,
            Effect.suspend(() => {
              const outcome = protectedOutcome("agent.session.rollback", p, protect.protectedBranches(s.projectId), reach);
              return "deny" in outcome ? Effect.fail(outcome.deny) : write("allow" in outcome ? (outcome.guard.denyBranches ?? []) : []);
            }),
          );
        }),
      ),
    "agent.session.list": (q: { projectId?: string; status?: Session["status"]; cursor?: string; limit?: number }, options: Options) =>
      guard("agent.session.list", sync(() => {
        const p = by(options);
        const projects = projectsFilter(p);
        // A session sees its own children only (7B Task 6: `fin agent ls`).
        const own = isAgentSession(p) && store.get(p.id) !== undefined ? { parent: p.id } : {};
        return store.list({ ...q, ...(projects === undefined ? {} : { projects }), ...own });
      })),
    "agent.session.get": ({ sessionId }: { sessionId: string }, options: Options) =>
      onSession("agent.session.get", options, sessionId, (s) =>
        // The project's files read off the event loop first (#530 re-check).
        Effect.flatMap(Effect.promise(() => agents.rules.prefetch({ projectIds: [s.projectId] }, { untrusted: "read" })), (files) => sync(() => {
          // A CLI session's processes run in the `agent` profile: while it is not enforced, its
          // warning is on every read of the session (F2, spec §8.9). `projectRules`: whether the
          // project's `finisher.rules.json` applies (7B Task 2: ignored while untrusted or changed).
          const warnings = s.harness === "builtin" ? [] : agentWarnings();
          return {
            session: s,
            runs: store.runs(s.id),
            approvals: store.approvals(s.id).filter((a) => a.status === "open"),
            projectRules: agents.rules.project(s.projectId, files).status,
            ...(warnings.length === 0 ? {} : { warnings }),
          };
        })),
      ),
    // The owner's (`agent.admin`, challenge code): ends it, abandons its unmerged transactions (Task 11), removes it;
    // `gcWorkspace` (#731) then collects its folder, now tombstoned: the delete stands whatever the gc answers.
    "agent.session.delete": ({ sessionId, gcWorkspace }: { sessionId: string; gcWorkspace?: boolean }, options: Options) =>
      onSession("agent.session.delete", options, sessionId, (s, p) =>
        Effect.flatMap(runtime.delete(s.id, p), () => {
          const gc = deps.sessionGc;
          if (gcWorkspace !== true) return Effect.succeed({ deleted: true as const });
          if (gc === undefined) return Effect.succeed({ deleted: true as const, gcError: { code: "INTERNAL", message: "workspace gc is not wired on this server" } });
          return Effect.match(gc(p, s.projectId, s.id), {
            onSuccess: (r) => ({ deleted: true as const, gc: r }),
            onFailure: (e) => ({ deleted: true as const, gcError: { code: e.code, message: e.message, ...(e.fix === undefined ? {} : { fix: e.fix }) } }),
          });
        }),
      ),
    "agent.watch": ({ sessionId, fromNode }: { sessionId: string; fromNode?: string }, options: Options) =>
      Stream.unwrap(
        Effect.map(
          Effect.flatMap(sessionInReach(store, by(options), sessionId), (s) => {
            if (fromNode === undefined) return Effect.succeed({ s, fromSeq: 1 });
            const seq = agents.lookup.nodeSeq(s.id, fromNode);
            return seq === undefined
              ? Effect.fail(finError("NOT_FOUND", "the session has no such node", { sessionId, fromNode }, "watch from a node id this session's watch gave you, or from the start"))
              : Effect.succeed({ s, fromSeq: seq + 1 });
          }),
          // Nodes leave in their result form: a tool call as v2, upcast if stored as v1 (#322).
          ({ s, fromSeq }) => runtime.watch(s.id, fromSeq).pipe(Stream.mapEffect((i) => Effect.promise(() => clientItem(i, (n) => store.toolCall(n)))), Stream.mapError((e) => lagging(deps, s.id, e))),
        ),
      ).pipe(Stream.catchDefect((defect) => Stream.fail(toFinError(defect)))),
    // `agent.approval.list|wait|answer` (7B Task 5: waits, answers by kind, `remember`).
    ...approvalHandlers({ guard, store, lookup: agents.lookup, runtime, approvals: agents.approvals, principalOf: by }),
    // `fresh` (#474) and the CLI binaries' paths (#874) are a present person's (`personPresent`,
    // with its process-origin check; review of e1c555581): anyone else (an agent, an MCP client,
    // `fin`'s `local` key, a person's key used from an agent's process) reads detection's cache, so
    // cannot make the server run the CLIs at will, and gets no binary path and no absolute path in
    // a problem.
    "agent.providers": (req: { fresh?: boolean }, options: Options) =>
      guard(
        "agent.providers",
        Effect.suspend(() => {
          const c = chainOf(options);
          // No chain origin (a call outside the chain): not present, fail closed (#242 review).
          const present = c?.origin !== undefined && personPresent(by(options), c.origin);
          if (req.fresh === true && present) {
            invalidateClaudeDetection();
            invalidateCodexDetection();
          }
          return admin.providers(agents.adapters, inReachOf(by(options))).pipe(Effect.map((r) => (present ? r : { ...r, providers: r.providers.map(unplaced) })));
        }),
      ),
    // 7G Task 6: where the caller is (`context.ts`); a session sees its own.
    "agent.context": (req: { projectId: string; only?: "budget" }, options: Options) =>
      guard("agent.context", agentContext({ store, projects: deps.projects, budget: (s) => runtime.budgetOf(s).readings(), now: deps.now }, by(options), req)),
    // 7G Task 7: a session's own note (`notes.ts`).
    "agent.note": (req: { projectId: string; text: string }, options: Options) =>
      guard("agent.note", agentNote({ store, rootOf: deps.projects.rootOf, append: (n) => runtime.appendNote(n) }, by(options), req)),
    "agent.self": (_: unknown, options: Options) => guard("agent.self", Effect.flatMap(selfOf(store, options), (s) => sync(() => selfView(store, s)))),
    /**
     * `record` a try (its branch must be in the session's subtree), make one (or the root) the
     * default, or `clear` one (restoring the default it replaced). Branches are kept by id.
     */
    "agent.self.try": ({ action, branch }: { readonly action: "record" | "setDefault" | "clear"; readonly branch: string }, options: Options) =>
      guard(
        "agent.self.try",
        Effect.gen(function* () {
          const s = yield* selfOf(store, options);
          const id = yield* deps.reach.inSubtree(s, branch);
          yield* sync(() => {
            if (action === "record") store.recordTry(s.id, id);
            else if (action === "setDefault") store.setDefaultBranch(s.id, id);
            else store.clearTry(s.id, id);
          });
          return yield* sync(() => selfView(store, s));
        }),
      ),
    // 7G Task 8: a session's role's topics, a person's every topic (`guide.ts`); the packs' topics are read now, an agent's without a developer pack's (8J Task 11).
    "agent.guide": ({ topic }: { readonly projectId: string; readonly topic?: string }, options: Options) =>
      guard("agent.guide", Effect.suspend(() => {
        const p = by(options);
        const s = isAgentSession(p) ? store.get(p.id) : undefined;
        return guide(guideTopics(BUNDLED_TOPICS, agents.packContent, { agent: isAgentCaller(options) }), s === undefined ? undefined : (agents.roleCatalogue.ofSession(s).role ?? agents.roles.get(BUNDLED_DEFAULT_ROLE)), topic);
      })),
    // The owner's settings (`admin.ts`).
    "agent.key.set": (req: { provider: string; key: string; label?: string; projectId?: string }, options: Options) =>
      guard("agent.key.set", promised(async () => ({ key: await admin.keySet(by(options), req) }))),
    "agent.key.list": (_req: unknown, options: Options) => guard("agent.key.list", sync(() => ({ keys: admin.keyList(by(options)) }))),
    "agent.key.remove": ({ id }: { id: string }, options: Options) =>
      guard("agent.key.remove", promised(async () => ({ removed: await admin.keyRemove(by(options), id) }))),
    "agent.local.set": ({ endpoint }: { endpoint: string }, options: Options) =>
      guard("agent.local.set", sync(() => {
        const { preset, warnings } = admin.localSet(by(options), endpoint);
        return { preset, ...(warnings.length === 0 ? {} : { warnings }) };
      })),
    "agent.local.show": () => guard("agent.local.show", sync(() => admin.localShow())),
    "agent.local.test": () => guard("agent.local.test", promised(() => admin.localTest())),
    "agent.local.remove": (_: unknown, options: Options) => guard("agent.local.remove", sync(() => ({ removed: admin.localRemove(by(options)) }))),
    "agent.account.confirm": (req: { harness: "claudeCode" | "codex"; next?: boolean; accountHash?: string }, options: Options) => guard("agent.account.confirm", sync(() => admin.accountConfirm(by(options), req))),
    "training.closedTargets.get": () => guard("training.closedTargets.get", sync(() => ({ state: admin.closedTargets() }))),
    "training.closedTargets.set": ({ state }: { state: "pendingCounsel" | "cleared" | "excluded" }, options: Options) =>
      guard("training.closedTargets.set", sync(() => ({ state: admin.setClosedTargets(by(options), state) }))),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { registry } = ctx;
  // #319: a `ClientContext`'s head only for a branch the caller (the chain's `snapshot.get` checks) and the session may read.
  const readAt = (p: Principal) => readAtFor({ projects: ctx.projects, hooks: ctx.hooks, inReach: (s, id) => ctx.reach.reads(s, id) }, p);
  return agentHandlers({ readAt, guard: ctx.guard, store: ctx.agents.store, reach: ctx.reach, agents: ctx.agentRuntime, principalOf: ctx.principalOf, protect: { gate: ctx.reviews.gate, protectedBranches: ctx.reviews.chain.protectedBranches }, projects: { branches: ctx.projects.branches, snapshot: registry.snapshot, dirOf: (id) => registry.dirOf(id) ?? registry.indexedDirOf(id), rootOf: (id) => Effect.runPromise(registry.rootOf(id)) }, now: ctx.agents.clock.now, sessionGc: (p, projectId, sessionId) => sessionWorkspaceGc(ctx.workspace, p, projectId, sessionId) });
};
