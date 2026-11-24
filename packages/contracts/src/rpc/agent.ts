// The agent feature (#230): the agent runtime's RPCs (sub-project 7), their rules, the
// principal-kind sets those rules name, and their streams. Payloads are in `agent.ts`, `rules.ts`,
// `hooks.ts`, `saved-prompts.ts` and the `agent-*.ts` files.
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { AgentAccountConfirmPayload, AgentAccountConfirmSuccess, AgentKeyListSuccess, AgentKeyRemovePayload, AgentKeyRemoveSuccess, AgentKeySetPayload, AgentKeySetSuccess, AgentLocalRemovePayload, AgentLocalRemoveSuccess, AgentLocalSetPayload, AgentLocalSetSuccess, AgentLocalShowSuccess, AgentLocalTestSuccess } from "../agent-admin.ts";
import { AgentContextPayload, AgentContextSuccess } from "../agent-context.ts";
import { AgentGuidePayload, AgentGuideSuccess } from "../agent-guide.ts";
import { AgentNotePayload, AgentNoteSuccess } from "../agent-note.ts";
import { AgentApprovalAnswerPayload, AgentApprovalAnswerSuccess, AgentApprovalListPayload, AgentApprovalListSuccess, AgentApprovalWaitPayload, AgentApprovalWaitSuccess, AgentProvidersPayload, AgentProvidersSuccess, AgentSelfSuccess, AgentSelfTryPayload, AgentSessionControlPayload, AgentSessionControlSuccess, AgentSessionDeletePayload, AgentSessionDeleteSuccess, AgentSessionGetPayload, AgentSessionGetSuccess, AgentSessionListPayload, AgentSessionListSuccess, AgentSessionPromptPayload, AgentSessionPromptSuccess, AgentSessionResumePayload, AgentSessionResumeSuccess, AgentSessionRollbackPayload, AgentSessionRollbackSuccess, AgentSessionStartPayload, AgentSessionStartSuccess, AgentSessionSteerPayload, AgentSessionSteerSuccess, AgentSessionWaitPayload, AgentSessionWaitSuccess, AgentWatchPayload, WatchItem } from "../agent.ts";
import { AgentHooksListPayload, AgentHooksListSuccess } from "../hooks.ts";
import { AgentProjectTrustPayload, AgentProjectTrustSuccess, AgentRulesAddPayload, AgentRulesAddSuccess, AgentRulesListPayload, AgentRulesListSuccess, AgentRulesLocalizePayload, AgentRulesLocalizeSuccess, AgentRulesRemovePayload, AgentRulesRemoveSuccess } from "../rules.ts";
import { AgentSavedPromptListPayload, AgentSavedPromptListSuccess, AgentSavedPromptRunPayload, AgentSavedPromptRunSuccess } from "../saved-prompts.ts";
import type { PrincipalKind } from "../auth.ts";
import { FinError } from "../errors.ts";
import { RULE_WHO } from "../principal-is.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  // The agent runtime (7A Task 2): sessions, the watch stream, approvals, the session's own state.
  Rpc.make("agent.session.start", { payload: AgentSessionStartPayload, success: AgentSessionStartSuccess, error: FinError }),
  Rpc.make("agent.session.prompt", { payload: AgentSessionPromptPayload, success: AgentSessionPromptSuccess, error: FinError }),
  Rpc.make("agent.session.steer", { payload: AgentSessionSteerPayload, success: AgentSessionSteerSuccess, error: FinError }),
  Rpc.make("agent.session.interrupt", { payload: AgentSessionControlPayload, success: AgentSessionControlSuccess, error: FinError }),
  Rpc.make("agent.session.resume", { payload: AgentSessionResumePayload, success: AgentSessionResumeSuccess, error: FinError }),
  Rpc.make("agent.session.end", { payload: AgentSessionControlPayload, success: AgentSessionControlSuccess, error: FinError }),
  Rpc.make("agent.session.wait", { payload: AgentSessionWaitPayload, success: AgentSessionWaitSuccess, error: FinError }),
  Rpc.make("agent.session.rollback", { payload: AgentSessionRollbackPayload, success: AgentSessionRollbackSuccess, error: FinError }),
  Rpc.make("agent.session.list", { payload: AgentSessionListPayload, success: AgentSessionListSuccess, error: FinError }),
  Rpc.make("agent.session.get", { payload: AgentSessionGetPayload, success: AgentSessionGetSuccess, error: FinError }),
  Rpc.make("agent.session.delete", { payload: AgentSessionDeletePayload, success: AgentSessionDeleteSuccess, error: FinError }),
  Rpc.make("agent.watch", { payload: AgentWatchPayload, success: WatchItem, error: FinError, stream: true }),
  Rpc.make("agent.approval.list", { payload: AgentApprovalListPayload, success: AgentApprovalListSuccess, error: FinError }),
  Rpc.make("agent.approval.answer", { payload: AgentApprovalAnswerPayload, success: AgentApprovalAnswerSuccess, error: FinError }),
  Rpc.make("agent.approval.wait", { payload: AgentApprovalWaitPayload, success: AgentApprovalWaitSuccess, error: FinError }),
  Rpc.make("agent.providers", { payload: AgentProvidersPayload, success: AgentProvidersSuccess, error: FinError }),
  Rpc.make("agent.self", { payload: Schema.Struct({}), success: AgentSelfSuccess, error: FinError }),
  Rpc.make("agent.self.try", { payload: AgentSelfTryPayload, success: AgentSelfSuccess, error: FinError }),
  Rpc.make("agent.context", { payload: AgentContextPayload, success: AgentContextSuccess, error: FinError }), // 7G Task 6
  Rpc.make("agent.note", { payload: AgentNotePayload, success: AgentNoteSuccess, error: FinError }), // 7G Task 7
  Rpc.make("agent.guide", { payload: AgentGuidePayload, success: AgentGuideSuccess, error: FinError }), // 7G Task 8
  // Command rules and project trust (7B Task 2); saved prompts (Task 10).
  Rpc.make("agent.rules.list", { payload: AgentRulesListPayload, success: AgentRulesListSuccess, error: FinError }),
  Rpc.make("agent.rules.add", { payload: AgentRulesAddPayload, success: AgentRulesAddSuccess, error: FinError }),
  Rpc.make("agent.rules.remove", { payload: AgentRulesRemovePayload, success: AgentRulesRemoveSuccess, error: FinError }),
  Rpc.make("agent.rules.localize", { payload: AgentRulesLocalizePayload, success: AgentRulesLocalizeSuccess, error: FinError }), // #672
  Rpc.make("agent.project.trust", { payload: AgentProjectTrustPayload, success: AgentProjectTrustSuccess, error: FinError }),
  Rpc.make("agent.hooks.list", { payload: AgentHooksListPayload, success: AgentHooksListSuccess, error: FinError }), // 7F
  Rpc.make("agent.savedPrompt.list", { payload: AgentSavedPromptListPayload, success: AgentSavedPromptListSuccess, error: FinError }),
  Rpc.make("agent.savedPrompt.run", { payload: AgentSavedPromptRunPayload, success: AgentSavedPromptRunSuccess, error: FinError }),
  Rpc.make("agent.key.set", { payload: AgentKeySetPayload, success: AgentKeySetSuccess, error: FinError }),
  Rpc.make("agent.key.list", { payload: Schema.Struct({}), success: AgentKeyListSuccess, error: FinError }),
  Rpc.make("agent.key.remove", { payload: AgentKeyRemovePayload, success: AgentKeyRemoveSuccess, error: FinError }),
  Rpc.make("agent.local.set", { payload: AgentLocalSetPayload, success: AgentLocalSetSuccess, error: FinError }),
  Rpc.make("agent.local.show", { payload: Schema.Struct({}), success: AgentLocalShowSuccess, error: FinError }),
  Rpc.make("agent.local.test", { payload: Schema.Struct({}), success: AgentLocalTestSuccess, error: FinError }),
  Rpc.make("agent.local.remove", { payload: AgentLocalRemovePayload, success: AgentLocalRemoveSuccess, error: FinError }),
  Rpc.make("agent.account.confirm", { payload: AgentAccountConfirmPayload, success: AgentAccountConfirmSuccess, error: FinError }),
] as const;

const PROJECT: ReadonlyArray<ResolverName> = ["project"];

// The kind sets of the rule predicates the rules below name (`only`, arch D53); each is
// `RULE_WHO[…].kinds`, kept for the callers that list them.
/** Who drives agent sessions in 7A: people, through `fin` (`local`), the console and the app (Decision 15). */
export const SESSION_DRIVERS: ReadonlyArray<PrincipalKind> = RULE_WHO.sessionDrivers.kinds;
/** The only kind with a session of its own. */
export const SESSION_OWN: ReadonlyArray<PrincipalKind> = RULE_WHO.sessionOwn.kinds;
/** Who drives a session's children (7B Decision 16): people, and a parent session (its own children only). */
export const CHILD_DRIVERS: ReadonlyArray<PrincipalKind> = RULE_WHO.childDrivers.kinds;
/** People's own principals (7B Decision 7: rule writes and project trust; never `local`, `agent`, `mcp`). */
export const PEOPLE: ReadonlyArray<PrincipalKind> = RULE_WHO.people.kinds;

export const RULES: RulesFor<typeof RPCS> = {
  // The agent runtime (sub-project 7A Task 2, spec §3.5). Starting and driving sessions is
  // `agent.run` and, in 7A, a person's through a human-driven kind (`SESSION_DRIVERS`); a start
  // creates the root branch as the starter and mints the session's credential from the mode
  // table, so the starter must itself hold `project.write` unless the session is `plan`.
  // Reading sessions is `agent.read`; answering an approval is a person's (`agent.approve`,
  // human-only), deleting a session the owner's (`agent.admin`), both with the challenge code. A
  // session's id is not a project: the handlers check the principal's reach.
  "agent.session.start": {
    scopes: ["agent.run"],
    resolve: PROJECT,
    escalate: (p) => (p.mode === "plan" ? ["project.read"] : ["project.read", "project.write"]),
    only: "childDrivers",
  },
  // 7B Decision 16: a session starts children (`fin agent spawn`) and drives its own ones; a
  // delete stays people's, and so does a resume except of a child the parent itself interrupted
  // (owner decision 2026-11-13: stage 4, `child-resume.ts`).
  "agent.session.prompt": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.steer": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.interrupt": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.resume": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.end": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.wait": { scopes: ["agent.run"], only: "childDrivers" },
  // 7B Decision 23 (owner decision 2026-11-08): people, and a parent for its own direct children
  // only (stage 4, `reach.ts`), never itself, a sibling or a grandchild.
  "agent.session.rollback": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.list": { scopes: ["agent.read"], resolve: PROJECT },
  "agent.session.get": { scopes: ["agent.read"] },
  "agent.session.delete": { scopes: ["agent.admin"], only: "sessionDrivers" },
  "agent.watch": { scopes: ["agent.read"] },
  "agent.approval.list": { scopes: ["agent.read"], resolve: PROJECT },
  // A person's, from any device or the console: never an agent's (`agent.approve` is human-only).
  "agent.approval.answer": { scopes: ["agent.approve"] },
  // A session waits on its own cards (the handler checks it is its own), a person on any in reach.
  "agent.approval.wait": { scopes: ["agent.read"], only: "childDrivers" },
  // Server facts: detection, sign-in state as reported, whether keys are set (never a value).
  "agent.providers": { scopes: ["server.read"] },
  // The calling session's own default branch and tries; `branch` is checked against the session's
  // subtree by the handler (the payload names no project, so the policy stage cannot).
  "agent.self": { scopes: ["project.read"], only: "sessionOwn" },
  "agent.self.try": { scopes: ["project.write"], resolve: ["branch"], only: "sessionOwn" },
  // 7G Task 6: where the caller is, any principal; a session sees its own (the handler's).
  "agent.context": { scopes: ["project.read"], resolve: PROJECT },
  // 7G Task 7: a session's own note. No `only`: that would answer a person `reason:
  // principalKind`, Decision 17 names `noSession` (the handler: any caller with no session).
  // The project is resolved for reach as for every RPC; the handler refuses another project.
  "agent.note": { scopes: ["project.read"], resolve: PROJECT },
  // 7G Task 8: the skill topics; a session lists its role's, a person every one.
  "agent.guide": { scopes: ["project.read"], resolve: PROJECT },
  // Command rules (7B Decision 7): reading them is `agent.read`; the `local` layer and project
  // trust are the owner's (`agent.admin`), people only (an agent is `SCOPE_DENIED` by kind), each
  // change with the typed code. A rule's or trust's project is checked for reach.
  "agent.rules.list": { scopes: ["agent.read"], resolve: PROJECT },
  "agent.rules.add": { scopes: ["agent.admin"], resolve: PROJECT, only: "people" },
  // A local rule, or one of a project's finisher.remembered.json (#678 review; its project checked for reach).
  "agent.rules.remove": { scopes: ["agent.admin"], resolve: PROJECT, only: "people" },
  // #672: rewrites the project's shared finisher.rules.json (and, #678, appends this server's other
  // remembered allows to finisher.remembered.json); a dry run changes nothing, so it needs no code.
  "agent.rules.localize": { scopes: ["agent.admin"], resolve: PROJECT, only: "people", unconfirmedIf: (p) => (p.dryRun === true ? "readOnly" : undefined) },
  "agent.project.trust": { scopes: ["agent.admin"], resolve: PROJECT, only: "people" },
  "agent.hooks.list": { scopes: ["agent.admin"], resolve: PROJECT, only: "people", unconfirmed: "readOnly" }, // 7F: the hooks, a person's to read
  // Saved prompts (7B Task 10, spec §6.4): anyone may read the list; running one starts a session
  // as the starter (so the root branch and mode's scopes need `project.write`), people only.
  "agent.savedPrompt.list": { scopes: ["agent.read"], resolve: PROJECT },
  "agent.savedPrompt.run": { scopes: ["agent.run", "project.read", "project.write"], resolve: PROJECT, only: "sessionDrivers" },
  // The owner's agent settings (Task 12): the key, the local endpoint (`agent.admin`) and the
  // counsel gate (`settings.admin`), each change with the challenge code; reading them needs none.
  // A key's project is checked for reach when named.
  "agent.key.set": { scopes: ["agent.admin"], resolve: PROJECT },
  "agent.key.list": { scopes: ["agent.admin"], unconfirmed: "readOnly" },
  "agent.key.remove": { scopes: ["agent.admin"] },
  "agent.local.set": { scopes: ["agent.admin"] },
  "agent.local.show": { scopes: ["agent.admin"], unconfirmed: "readOnly" },
  "agent.local.test": { scopes: ["agent.admin"], unconfirmed: "readOnly" },
  "agent.local.remove": { scopes: ["agent.admin"] },
  // 7D Decision 19: taking Claude Code's new account is a person's at the server's console (y/N),
  // never a device's or an agent's.
  "agent.account.confirm": { scopes: ["agent.admin"], only: "consoleOnly" },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = ["agent.watch"];
