// What `Runtime.start` asks `openSession` for (plan 7A Decision 15, steps 2–5; extracted from
// `runtime.ts` by 8J Task 5): the session record from the planner's plan, a child's place in its
// tree and carve, the base the starter named (a child's is its parent's), the reviewed branch a
// critic's root goes under, the trigger, an eval session's tag and what the session records of
// its role (its qualified id, content hash and `critic` flag: agent 0022).
import type { Principal, Session } from "@finisher/contracts";
import type { Carve } from "./carve.ts";
import type { OpenSession } from "./credentials.ts";
import type { SessionPlan, StartRequest } from "./runtime-deps.ts";
import type { PromptRecord } from "./store-rows.ts";
import type { ChildOpen } from "./subagents.ts";

export interface StartParts {
  readonly req: StartRequest;
  readonly plan: SessionPlan;
  readonly by: Principal;
  readonly parent: Session | undefined;
  readonly child: ChildOpen | undefined;
  readonly carved: { readonly budget: SessionPlan["budget"]; readonly carve: Carve } | undefined;
  /** The reviewed branch a critic's root is made under (`review-link.ts` `criticUnder`). */
  readonly under: string | undefined;
  readonly trigger: "savedPrompt" | undefined;
  /** The saved prompt's id and content hash when started from one (agent 0025, 8J Task 12). */
  readonly promptRecord?: PromptRecord | undefined;
}

/** The `openSession` request of a start. */
export function openRequest(p: StartParts): OpenSession {
  const { req, plan, by, parent, child, carved, under, trigger, promptRecord } = p;
  // An eval session's child is an eval session, of its tag when it has one (Decision 12; spec 7 §14 as built).
  const tag = req.eval ?? parent?.eval;
  return {
    projectId: req.projectId,
    harness: plan.harness,
    provider: plan.provider,
    model: plan.model,
    weights: plan.weights,
    role: plan.role,
    mode: plan.mode,
    budget: carved?.budget ?? plan.budget,
    ...(carved === undefined ? {} : { carve: carved.carve }),
    createdBy: { principal: { kind: by.kind, id: by.id } },
    ...(child === undefined ? {} : child),
    ...(req.base === undefined || child !== undefined ? {} : { base: req.base }),
    ...(under === undefined ? {} : { under }),
    ...(req.title === undefined ? {} : { title: req.title }),
    ...(trigger === undefined ? {} : { trigger }),
    ...(tag === undefined && parent?.trigger !== "eval" ? {} : { trigger: "eval" as const, ...(tag === undefined ? {} : { eval: { runId: tag.runId, taskId: tag.taskId, variant: tag.variant } }) }),
    ...(plan.tools === undefined ? {} : { tools: plan.tools }),
    ...(plan.roleRecord === undefined ? {} : { roleRecord: plan.roleRecord }),
    ...(plan.roleSnapshot === undefined ? {} : { roleSnapshot: plan.roleSnapshot }),
    ...(promptRecord === undefined ? {} : { promptRecord }),
  };
}
