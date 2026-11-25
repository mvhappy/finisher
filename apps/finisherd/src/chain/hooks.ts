// What the chain asks of the principals it does not know itself (sub-project 7A Task 7): an
// agent session's credential reaches its own branch subtree, its project folder and the
// libraries that project references, writes under the session's author, and every write it
// makes is recorded under the session after the engine answers. `agent/reach.ts` implements
// them; without hooks the chain is 5A's.
import type { FinError, FinRpcTag, Principal } from "@finisher/contracts";
import type { Effect } from "effect";
import type { Resolved } from "./resolve.ts";

export interface ChainHooks {
  /**
   * Stage 4: more roots for a principal with roots (the libraries its project references),
   * beside its projects' folders; `only`: the project a probe is for.
   */
  readonly extraRoots?: (principal: Principal, only: string | undefined) => Effect.Effect<ReadonlyArray<string>>;
  /** Stage 4, after reach and before the escalations: a refusal of its own for this principal. */
  readonly authorize?: (tag: FinRpcTag, principal: Principal, resolved: Resolved) => Effect.Effect<void, FinError>;
  /**
   * Stage 4, after every scope check and before the paths and the policy stage: a refusal of the
   * payload itself (7G Task 11: a `workspace.gc` list the server does not keep), so a caller
   * without the scopes learns nothing of it and a rule never asks about it.
   */
  readonly validate?: (tag: FinRpcTag, payload: unknown) => FinError | undefined;
  /**
   * Before the handler: the author a credential principal's writes carry, whatever it sent
   * (`undefined`: the chain's default, `<kind>:<id>`).
   */
  readonly authorOf?: (principal: Principal) => string | undefined;
  /**
   * Stage 7, after the handler answered: never fails the call (the write has landed), and
   * reports its own failures itself. `projects`: every project stage 3 resolved for the call.
   */
  readonly after?: (tag: FinRpcTag, principal: Principal, payload: unknown, result: unknown, headers: unknown, projects?: ReadonlyArray<string>) => Effect.Effect<void>;
}
