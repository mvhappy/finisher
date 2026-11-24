// The workspace feature (#230 module; plan 7G Task 11, Decisions 12 and 13): `workspace.list`
// and `workspace.gc`, with their rules. Payloads and answers are in `workspace.ts`. `workspace.gc`
// needs `project.write` as an escalation, so a `plan` session's gc is the mode's refusal
// (`MODE_FORBIDS`, finisherd's `job-policy.ts`), not a missing scope.
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { WorkspaceGcPayload, WorkspaceGcSuccess, WorkspaceListPayload, WorkspaceListSuccess } from "../workspace.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  Rpc.make("workspace.list", { payload: WorkspaceListPayload, success: WorkspaceListSuccess, error: FinError }),
  Rpc.make("workspace.gc", { payload: WorkspaceGcPayload, success: WorkspaceGcSuccess, error: FinError }),
] as const;

const PROJECT: ReadonlyArray<ResolverName> = ["project"];

export const RULES: RulesFor<typeof RPCS> = {
  "workspace.list": { scopes: ["project.read"], resolve: PROJECT },
  "workspace.gc": { scopes: ["project.read"], resolve: PROJECT, escalate: () => ["project.write"] },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
