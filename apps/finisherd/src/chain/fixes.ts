// The chain's refusals (spec §3.5, §4.4, §4.6). Every fix addresses the person reading it, in
// words: no command line, no backticks (a fix handed to an injected agent must not be a
// runnable instruction). Human-only refusals say where the person can do it (`details.where`).
import { type FinError, type Principal, RULE_WHO, type RuleWho, type Scope } from "@finisher/contracts";
import type { AgentOrigin } from "../connections.ts";
import { PLUGIN_EGRESS_RULE } from "../agent/default-rules.ts";
import { finError } from "../errors.ts";
import type { Ask } from "./policy.ts";

/** Where a person does what a human-only refusal names (spec §3.5). */
export type Where = "app" | "console" | "settingsFile" | "env";

const WHAT: Partial<Record<Scope, string>> = {
  "project.confirm": "confirm taking over a project or moving where it lives",
  "diagnostics.admin": "change what Finisher records or remove what it recorded",
  "library.admin": "change which folders Finisher's library reads",
  "settings.admin": "change this server's settings",
  "auth.admin": "manage credentials, devices and this server",
  "plugin.install": "install plugins",
  "plugin.admin": "add, remove or distrust plugin registries, turn plugins on or off, and set whether agents may call a plugin unasked",
};

export function humanOnly(tag: string, scope: Scope, principal: Principal): FinError {
  const what = WHAT[scope] ?? "do this";
  return finError(
    "HUMAN_ONLY",
    `${tag} needs a person: ${principal.kind} principals cannot ${what}`,
    { tag, scope, principal: principal.kind, where: "console" satisfies Where },
    `Only you, the owner of this Finisher server, can ${what}: use the Finisher app or the server's console. ` +
      "If a tool or an agent asked for this, check that you want it before you do it yourself.",
  );
}

/**
 * A human principal whose connection's peer process descends from a live agent session's CLI
 * process (plan 7D/7E auto modes, Task AM-Q6; AM-16, owner 2026-11-18), or cannot be told apart
 * from one (`cause`: the review's fail-closed cases): whatever key it proved, the request is a
 * program's, not a person's. `scope`: the human-only scope it needed (none for `auth.ticket`).
 */
export function agentProcess(tag: string, scope: Scope | undefined, principal: Principal, origin: AgentOrigin): FinError {
  const from = "session" in origin ? { session: origin.session } : { cause: origin.unverified };
  // A Linux peer whose pid is invisible from finisherd's PID namespace is never cleared, so it
  // gets its own words: answering "from the Finisher app" there is what the person already did (#252).
  const outside = !("session" in origin) && origin.unverified === "otherNamespace";
  return finError(
    "HUMAN_ONLY",
    "session" in origin
      ? `${tag} needs a person: this request came from a process agent session ${origin.session} started`
      : outside
        ? `${tag} needs a person: this request came from a process whose pid is invisible from the server's PID namespace (otherNamespace)`
        : `${tag} needs a person: this request came from a local process that could not be told apart from an agent's (${origin.unverified})`,
    { tag, ...(scope === undefined ? {} : { scope }), principal: principal.kind, reason: "agentProcess", ...from, where: "console" satisfies Where },
    outside
      ? "This connection comes from a process whose pid the Finisher server cannot see (another PID namespace, such as a container), so Finisher cannot tell whether an agent started it; connect from a Finisher app or console in the server's own namespace."
      : "This request came from a program an agent session started; answer it from the Finisher app or the server's console.",
  );
}

export function scopeDenied(tag: string, missing: ReadonlyArray<Scope>, principal: Principal): FinError {
  return finError(
    "SCOPE_DENIED",
    `${tag} needs ${missing.join(", ")}, which this ${principal.kind} credential does not hold`,
    { tag, scopes: [...missing], principal: principal.kind },
    "This credential was not given the right to do this. Ask the owner of this Finisher server for a credential that includes it.",
  );
}

/**
 * `SCOPE_DENIED` (reason `principalKind`) for a call only some kinds of principal may make
 * (`RpcRule.only`, arch D53), whatever scopes the caller holds: a session's own state is its
 * credential's, and in 7A people start and drive sessions. `allowed` lists the predicate's kinds.
 */
export function wrongKind(tag: string, principal: Principal, who: RuleWho): FinError {
  const allowed = RULE_WHO[who].kinds;
  return finError(
    "SCOPE_DENIED",
    `${tag} is not available to a ${principal.kind} principal`,
    { tag, scopes: [], principal: principal.kind, allowed: [...allowed], reason: "principalKind" },
    who === "pairedDevices"
      ? "This call is for the Finisher app on a paired device only."
      : allowed.includes("agent")
        ? "This call is for a running agent session's own credential only."
        : "Agent sessions are started and driven by a person, from the Finisher app or the console.",
  );
}

/**
 * `SCOPE_DENIED {reason: reach}`: a call that acts beyond any one project (`ruleOf(tag).allProjects`)
 * from a principal that reaches only some (5C-2 review M2).
 */
export function reachDenied(tag: string, principal: Principal): FinError {
  return finError(
    "SCOPE_DENIED",
    `${tag} acts on every project, and this ${principal.kind} credential reaches only some`,
    { tag, scopes: [], reason: "reach", principal: principal.kind },
    "Ask the owner of this Finisher server for a credential that reaches every project, or act on one job at a time.",
  );
}

/** `PROJECT_NOT_FOUND` for a project outside a principal's reach: the same answer as an unknown one. */
export function outOfReach(projectId: string | undefined): FinError {
  return finError(
    "PROJECT_NOT_FOUND",
    projectId === undefined ? "no such project" : `project ${projectId} is not known to this server`,
    projectId === undefined ? {} : { projectId },
    "Check the project's id or folder.",
  );
}

/**
 * `PATH_NOT_ALLOWED` for a path outside the caller's folders, named as sent (#503: never where a
 * link leads). `linked`: the path is inside one of them by name, but a link on the way leads out
 * (#620): said so, without naming where. `agent`: an agent session is also told to copy the file
 * itself into its workspace, as the workspace-link refusal tells it.
 */
export function pathNotAllowed(tag: string, path: string, o: { readonly linked?: boolean; readonly agent?: boolean } = {}): FinError {
  const copy = o.agent === true ? " To use the file, copy the file itself into the session's workspace and use that copy." : "";
  return finError(
    "PATH_NOT_ALLOWED",
    o.linked === true ? `${tag}: ${path} leads outside the folders this credential may use: a link on the way leads outside` : `${tag}: ${path} is outside the folders this credential may use`,
    o.linked === true ? { tag, path, reason: "linkOutside" } : { tag, path },
    (o.linked === true ? "This credential may only use the folders of its own projects, reached without a link that leads out of them." : "This credential may only use the folders of its own projects.") +
      (copy === "" ? " Use a file inside one of them, or ask the owner of this Finisher server for wider access." : `${copy} Or ask the owner of this Finisher server for wider access.`),
  );
}

export function branchNotAllowed(tag: string, branch: string): FinError {
  return finError(
    "BRANCH_NOT_ALLOWED",
    `${tag}: this credential may not write to branch ${branch}`,
    { tag, branch },
    "This credential may only write to the branches it was given. Write to one of those, or ask the owner of this Finisher server for a credential that covers this branch.",
  );
}

/** A read of a branch outside the credential's reach (an agent session's subtree, #532). */
export function branchNotReadable(tag: string, branch: string): FinError {
  return finError(
    "BRANCH_NOT_ALLOWED",
    `${tag}: this credential may not read branch ${branch}`,
    { tag, branch },
    "This credential may only read the branches it was given. Use one of those, or ask the owner of this Finisher server for a credential that covers this branch.",
  );
}

/** A write into a protected branch from a principal without the scope that reaches it (5E Decision 16). */
export function branchProtected(tag: string, branch: string): FinError {
  return finError(
    "BRANCH_PROTECTED",
    `${tag}: branch ${branch} is protected`,
    { tag, branch },
    "This branch is protected: a person reviews these changes and merges them. Write to another branch and ask for a review.",
  );
}

export function approvalRequired(tag: string, approvalId: string, reason: string, ask?: Pick<Ask, "command" | "rule" | "authorization">): FinError {
  // No card holds this ask (no running session to hold one): nothing in the app lists it. An egress ask
  // says so, and names what a person can do about it when its plugin is known: the plugin's tick (8J
  // Task 4b; `finisherd plugin agents`). An unresolved one (`plugin:?/…`) names none.
  const egress = ask?.rule === PLUGIN_EGRESS_RULE;
  const plugin = egress ? (ask.authorization?.plugin ?? /^plugin:(@[^/]+\/[^/]+)\//.exec(ask.command ?? "")?.[1]) : undefined;
  const noCard = "No approval card holds this request: it was not carried out, and retrying does not change that.";
  return finError(
    "APPROVAL_REQUIRED",
    `${tag} waits for a person's approval: ${reason}`,
    { tag, approvalId, reason },
    !egress
      ? "A person must approve this first. Ask the owner of this Finisher server to look at the request in the Finisher app."
      : plugin === undefined
        ? `${noCard} The plugin it would run cannot be identified (an analyzer or plugin this server does not know, or whose record cannot be read), so it is never let through unasked. Check the name you called.`
        : `${noCard} A person who trusts ${plugin} can let agents call it without asking: \`finisherd plugin agents ${plugin} allow\` (or the same setting in the Finisher app's plugin manager). They are then no longer asked for any call into it.`,
  );
}

/**
 * `APPROVAL_PENDING {approval}` (exit 8, sub-project 7 §7.3): a person has been asked on a
 * durable card; the request is not denied. `reused`: an identical open card answered.
 */
export function approvalPending(tag: string, approval: { readonly id: string; readonly expiresAt: number }, command: string, reused: boolean): FinError {
  return finError(
    "APPROVAL_PENDING",
    `${command} waits for a person to answer approval ${approval.id}`,
    { tag, approval: approval.id, command, expiresAt: approval.expiresAt, reused },
    "A person has been asked to approve this; it is not denied. Wait for their answer, then repeat the same request.",
  );
}

/**
 * `CONSENT_UI_ONLY` (exit 2; arch §21.1, D14b): turning training on is the app's onboarding
 * question, answered by a person; every principal but a `device` is refused, the console too.
 * The fix names the ways in, in words.
 */
export function consentUiOnly(tag: string, principal: Principal): FinError {
  return finError(
    "CONSENT_UI_ONLY",
    "turning training on is a person's choice, made in the Finisher app, not a command's",
    { tag, purpose: "training", value: "on", principal: principal.kind, where: "app" satisfies Where },
    "Only you, the owner of this Finisher server, can opt in to training data: answer the question in the Finisher app, " +
      "or set privacy.training to on by hand in the server's settings file, or set FIN_TRAINING to on in the environment the server starts in.",
  );
}

/** Every human-only refusal's fix, for the test that keeps commands out of them. */
export function humanOnlyFixes(): ReadonlyArray<FinError> {
  const nobody = { kind: "agent", id: "x", scopes: [], projects: "*", branches: "*", human: false } as unknown as Principal;
  return (Object.keys(WHAT) as Scope[]).map((s) => humanOnly("test.tag", s, nobody));
}

const BY_ID_FIX = "Check the project's id with project.list, or open it by its folder (dir).";

/** `project.open {projectId}` of an id this server does not know (to a caller that reaches every project; #318). */
export function projectIdUnknown(projectId: string): FinError {
  return finError("PROJECT_NOT_FOUND", `project ${projectId} is not known to this server`, { projectId }, BY_ID_FIX);
}

/** `project.open {projectId}` whose recorded folder now holds another project, or none (#318); no path is named. */
export function projectIdMoved(projectId: string): FinError {
  return finError("PROJECT_NOT_FOUND", `project ${projectId} is no longer in the folder recorded for it`, { projectId, reason: "changed" }, BY_ID_FIX);
}

/**
 * `INVALID_REQUEST {field: author, reason: reservedAuthor}` (arch D44, design point 6): a person's
 * principal, whose author is not stamped (`local`, `console`), sent an author of a kind the
 * server keeps for non-persons (`agent:`, `mcp:`, `plugin:`, `policy:`, `system:`). Such an
 * author is its own undo stack, so a label must not reach a session's stack.
 */
export function reservedAuthor(tag: string, author: string, principal: Principal): FinError {
  return finError(
    "INVALID_REQUEST",
    `${tag}: a ${principal.kind} principal cannot write as ${author}: that kind of author is kept for agents, tools and the server`,
    { field: "author", reason: "reservedAuthor", author, principal: principal.kind },
    "Your edits are recorded under your own name; choose an author name that does not start with agent, mcp, plugin, policy or system and a colon. " +
      "A program that needs its own undo history runs under an agent or MCP credential.",
  );
}
