// Answering a card (sub-project 7B Decision 12; spec §7.3).
//
// - **Answers.** `answer` records a person's decision on a `rule`, `provider` or `plugin`
//   card through the runtime (`approve`: the journal, the watchers, a provider request's
//   `respond`), after a `remember` wrote its rule (`../remember.ts`); a refused answer takes the
//   rule back. A card whose subject says `remember: false` (a shell under the managed
//   `sandbox.notEnforced` rule, plan 7D/7E auto modes AM-2: no rule could lift it; a `plugin` card
//   whose opener said so, 8G OD3: publish and every paid call are each a person's yes) refuses an
//   answer with `remember` (`INVALID_REQUEST {reason: notRememberable}`) and writes nothing. A
//   card's subject lists the scopes it offers (`rememberScopes`, additive; `remember-scopes.ts`
//   `scopesOf`, judged from its command, so a card stored before is served the same): none under
//   `remember: false`; only `session` for a built-in workspace card (`subject.workspace`; owner
//   decision 2026-11-24, #592: its rule names `<project>/workspace/<session>/…`, which lifts
//   nothing in another session) and for a CLI card naming a host path in the session's workspace
//   (`/workspace/<session>/`); `session` and `projectLocal` for a shell text card (`tool:Bash(…)`:
//   its text may hold a host path) and for any other card naming a host-absolute path, or
//   any `tool:` card whose text holds a host-path token (`host-paths.ts`: posix, `C:/…`, UNC,
//   `file:`; owner decision 2026-11-24, #672: the shared rules
//   file never holds one machine's paths); every scope for any other card. An answer at a scope
//   not offered is refused (`INVALID_REQUEST {field: remember, reason: workspaceCard | hostPath |
//   shellCard}`). A `budget` card is the runtime's own (`Runtime.approve` with its `add`).
import type { ApprovalDecision, FinError, ListedRule, Principal, RememberScope } from "@finisher/contracts";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import { approvalNotFound } from "../session-access.ts";
import { notRememberable, REMEMBERED_KINDS, rememberable, scopeRefused, scopesOf } from "../remember-scopes.ts";
import type { Answered, ApprovalsDeps } from "./index.ts";

export { isWorkspaceCard, notRememberable, REMEMBER_SCOPES, rememberable, scopeRefused, scopesOf } from "../remember-scopes.ts";

/** What a `remember` wrote, how to take it back when the answer is refused, and how to audit it once the answer is recorded. */
export interface Remembered {
  readonly rule: ListedRule;
  readonly notice?: string;
  /** Takes it back out (best effort; a project's file in the path worker). */
  readonly undo: () => void | Promise<void>;
  /** Writes a project's file in the path worker, bounded (#530 re-check): a late or failed write takes the rule's record back and fails; awaited before the answer is recorded. */
  readonly write?: () => Promise<void>;
  /** Writes its `agent.rule.add` audit row (once; #751): an undone remember is never audited as added. */
  readonly commit: () => void;
}

/** `Approvals.answer` (module docs); `notify` wakes the card's waits once the answer is recorded. */
export function answerCard(d: ApprovalsDeps, id: string, decision: ApprovalDecision, by: Principal, remember: RememberScope | undefined, notify: (id: string) => void): Effect.Effect<Answered, FinError> {
  return Effect.gen(function* () {
    const a = d.store.approval(id);
    if (a === undefined) return yield* Effect.fail(approvalNotFound(id));
    if (remember !== undefined && !REMEMBERED_KINDS.has(a.kind)) {
      return yield* Effect.fail(finError("INVALID_REQUEST", "only a rule, provider or plugin approval can be remembered as a rule", { field: "remember", reason: "notARuleApproval", kind: a.kind }, "answer without remember"));
    }
    if (remember !== undefined && !rememberable(a)) return yield* Effect.fail(notRememberable(a));
    if (remember !== undefined && !scopesOf(a).includes(remember)) return yield* Effect.fail(scopeRefused(a, remember));
    if (d.approve === undefined) return yield* Effect.die(new Error("approvals have no runtime to answer through"));
    const approve = d.approve;
    // An answer that cannot be recorded (answered, past its deadline) writes no rule.
    const writes = remember !== undefined && a.status === "open" && a.expiresAt > d.clock.now() && d.remember !== undefined;
    // The answer-time lookup writes nothing, so it may be interrupted (a client gone, a timeout)...
    const now = writes && d.portableNow !== undefined ? yield* Effect.tryPromise({ try: () => d.portableNow!(a, remember!), catch: toFinError }) : undefined;
    // ...but the write and the recorded answer are one step: never a rule without its answer (#717 review B1).
    // An interrupted answer here waits for `approve` (the session's queue to drain, bounded by its hooks'
    // timeouts): never put a step that can wait without bound in this block.
    return yield* Effect.uninterruptible(Effect.gen(function* () {
      const written = writes ? yield* Effect.try({ try: () => d.remember!(a, decision, remember!, by, now), catch: toFinError }) : undefined;
      // The project's file, off the event loop and bounded: a late write saves nothing and refuses the answer.
      if (written?.write !== undefined) yield* Effect.tryPromise({ try: () => written.write!(), catch: toFinError });
      const r = yield* Effect.tapError(approve(id, decision, by), () => Effect.promise(async () => written?.undo()));
      // Audited only once the answer is recorded (#751): an undone remember leaves no `agent.rule.add` row.
      written?.commit();
      notify(id);
      return { approval: r.approval, ...(written === undefined ? {} : { rule: written.rule, ...(written.notice === undefined ? {} : { notice: written.notice }) }) };
    }));
  });
}
