// The workspace feature (#230 module; plan 7G Task 11, Decisions 12 and 13): `workspace.list`
// and `workspace.gc`, with their rules, and (Task 12) the `workspace.watch` stream. Payloads and answers are in `workspace.ts`. `workspace.gc`
// needs `project.write` as an escalation, so a `plan` session's gc is the mode's refusal
// (`MODE_FORBIDS`, finisherd's `job-policy.ts`), not a missing scope.
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { WorkspaceGcPayload, WorkspaceGcSuccess, WorkspaceListPayload, WorkspaceListSuccess, WorkspaceWatchEventSchema, WorkspaceWatchPayload } from "../workspace.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  Rpc.make("workspace.list", { payload: WorkspaceListPayload, success: WorkspaceListSuccess, error: FinError }),
  Rpc.make("workspace.gc", { payload: WorkspaceGcPayload, success: WorkspaceGcSuccess, error: FinError }),
  Rpc.make("workspace.watch", { payload: WorkspaceWatchPayload, success: WorkspaceWatchEventSchema, error: FinError, stream: true }),
] as const;

const PROJECT: ReadonlyArray<ResolverName> = ["project"];

export const RULES: RulesFor<typeof RPCS> = {
  "workspace.list": { scopes: ["project.read"], resolve: PROJECT },
  "workspace.gc": { scopes: ["project.read"], resolve: PROJECT, escalate: () => ["project.write"] },
  // 7G Task 12: the drafts bin is the UI's (people: `local`, console, device; never an agent or MCP principal); an agent lists with `workspace.list`.
  "workspace.watch": { scopes: ["project.read"], resolve: PROJECT, only: "sessionDrivers" },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = ["workspace.watch"];
