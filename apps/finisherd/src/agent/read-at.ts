// Where a `ClientContext`'s ids were read (#319, arch D41; plan `2026-11-23-arch-client-additions.md`
// Task 2 and its review fixes). The "moved since" line names a branch's head, and the provider is
// who learns it, so the head is read only when **both** hold:
// - the calling principal passes the chain's checks for a read of `{projectId, branch}`: the
//   resolution and authorisation `snapshot.get` gets (`chain/resolve.ts`, `chain/authorize.ts`,
//   with the chain's hooks: a session's mode, a child check); the branch is resolved to its id
//   by the store, as `snapshot.get` resolves it;
// - the branch is inside the session's reach (`reach.ts` `BranchReach.reads`).
// Otherwise nothing is read and the `read at` line is rendered as given. `rpc.ts` builds the
// check for each call's caller (`readAtFor`); the runtime runs it where the head is read: at
// delivery for a prompt, a resume and a steer on an idle session, and when a live, queued or held
// steer is taken (`stampHead`), so a held steer keeps the head its own caller could read.
import { type FinError, type Principal, ruleOf, type Session } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { authorize } from "../chain/authorize.ts";
import type { ChainHooks } from "../chain/hooks.ts";
import { type ChainProjects, resolve } from "../chain/resolve.ts";
import { said, type Said } from "./client-context.ts";
import type { BranchRegistry } from "./credentials.ts";

/** `branch` (a reference) as its id, when the caller and the session may both read it; else undefined. */
export type ReadAt = (s: Session, branch: string) => Promise<string | undefined>;

export interface ReadAtDeps {
  readonly projects: ChainProjects;
  readonly hooks?: ChainHooks;
  /** Whether the branch (an id) is inside the session's reach (`BranchReach.reads`). */
  readonly inReach: (s: Session, branchId: string) => Effect.Effect<boolean, FinError>;
}

/** The read check of one caller (`by`), as the chain runs it for `snapshot.get`. */
export function readAtFor(deps: ReadAtDeps, by: Principal): ReadAt {
  return async (s, branch) => {
    const payload = { projectId: s.projectId, branch };
    const checked = Effect.gen(function* () {
      const resolved = yield* resolve(ruleOf("snapshot.get"), payload, deps.projects, { principal: by });
      yield* authorize("snapshot.get", by, payload, resolved, deps.projects, deps.hooks ?? {});
      const id = yield* deps.projects.resolveBranch(s.projectId, branch);
      return (yield* deps.inReach(s, id)) ? id : undefined;
    });
    const exit = await Effect.runPromiseExit(checked);
    return Exit.isSuccess(exit) ? exit.value : undefined;
  };
}

/**
 * `what` with the head of the branch its context names (`branch`, else the session's working
 * branch) when it names a `rev` and `readAt` lets the caller and the session read that branch;
 * else as it was. `head` reads a branch's head seq by id (undefined when it cannot).
 */
export async function stampHead(what: Said, s: Session, readAt: ReadAt | undefined, head: (projectId: string, branch: string) => Promise<number | undefined>): Promise<Said> {
  const ctx = what.context;
  if (ctx?.rev === undefined || readAt === undefined) return what;
  const id = await readAt(s, ctx.branch ?? s.rootBranch ?? s.base.branch).catch(() => undefined);
  const h = id === undefined ? undefined : await head(s.projectId, id);
  return h === undefined ? what : said(what.text, ctx, h);
}

/** A branch's head seq (by id) in the project registry; undefined when it cannot be read (moved out of `runtime.ts`). */
export async function branchHead(registry: Pick<BranchRegistry, "branches">, projectId: string, branch: string): Promise<number | undefined> {
  const exit = await Effect.runPromiseExit(registry.branches(projectId, false));
  return Exit.isSuccess(exit) ? exit.value.branches.find((b) => b.id === branch)?.head : undefined;
}
