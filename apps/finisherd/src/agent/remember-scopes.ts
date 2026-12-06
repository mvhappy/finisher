// The scopes a card offers to remember at (`approvals/` module docs, owner decisions 2026-11-24,
// #592 and #672): pure, so the store can fill them in on cards it serves (`store-rows.ts` `toApproval`).
import { type Approval, type FinError, portableRootOf, type RememberScope } from "@finisher/contracts";
import { finError } from "../errors.ts";
import { hostPathOf, hostPathsIn, inSessionWorkspace } from "./host-paths.ts";
import { cardPortable } from "./portable-names.ts";
import { UNRESOLVED_PLUGIN } from "./rules-plugin-holds.ts";
import { exactlyRememberable } from "./remembered-file.ts";
import { SHELL_TOOLS } from "./shell-tools.ts";

/**
 * The commands no card of offers "remember" (#668): a `workspace.gc` card's grant is one list the
 * server made, and a remembered allow of the command would lift every later one's card.
 */
export const NEVER_REMEMBERED: ReadonlySet<string> = new Set(["workspace.gc"]);

/**
 * Whether a command or RPC name is never remembered: one of `NEVER_REMEMBERED`, or a call whose
 * plugin cannot be resolved (`plugin:?/…`, 8J Task 4: an allow of it would lift whatever plugin
 * the name later stands for).
 */
export const neverRemembered = (name: string): boolean => NEVER_REMEMBERED.has(name) || name.startsWith(UNRESOLVED_PLUGIN);

/**
 * Whether a card offers "remember": not when its server-written subject says `remember: false`
 * (module docs), nor for a command or RPC `neverRemembered` names (a card stored before that rule
 * too), nor ever for a `plugin` card (8G OD3 (a), whatever its subject says).
 */
export const rememberable = (a: Pick<Approval, "subject"> & { readonly kind?: string }): boolean => {
  if (a.kind === "plugin") return false; // kind-check: an approval's kind
  const s = a.subject as { remember?: unknown; rpc?: unknown; command?: unknown } | null;
  const never = (v: unknown) => typeof v === "string" && neverRemembered(v);
  return s?.remember !== false && !never(s?.rpc) && !never(s?.command);
};

/** `INVALID_REQUEST {reason: notRememberable}`: an answer with `remember` on a card no rule could lift. */
export function notRememberable(a: Pick<Approval, "id"> & { readonly subject?: unknown; readonly kind?: string }): FinError {
  const rpc = (a.subject as { rpc?: unknown } | null | undefined)?.rpc;
  const why = a.kind === "plugin" // kind-check: an approval's kind
    ? "its call leaves the machine or spends money, so each one is a person's yes"
    : typeof rpc === "string" && NEVER_REMEMBERED.has(rpc) ? `its grant is the one list it shows (${rpc})` : "the session's shell is unconfined";
  return finError("INVALID_REQUEST", `approval ${a.id} cannot be remembered: no rule could lift it (${why})`, { field: "remember", reason: "notRememberable", approval: a.id }, "answer without remember");
}

/** Every scope a card may offer, in the order a client shows them. */
export const REMEMBER_SCOPES: readonly RememberScope[] = ["session", "projectLocal", "project"];

/** Whether a card is a built-in workspace card (its command relative to the session's workspace, `subject.workspace`). */
export const isWorkspaceCard = (a: Pick<Approval, "subject">): boolean => {
  const root = (a.subject as { workspace?: unknown } | null)?.workspace;
  return root === "real" || root === "given";
};

/** Why a card offers fewer than every scope (`INVALID_REQUEST {field: remember, reason}`). */
export type ScopeLimit = "workspaceCard" | "hostPath" | "shellCard" | "portableOnly" | "notExact";

const NONE: readonly RememberScope[] = [];
const SESSION_ONLY: readonly RememberScope[] = ["session"];
const LOCAL_ONLY: readonly RememberScope[] = ["session", "projectLocal"];
const PROJECT_ONLY: readonly RememberScope[] = ["project"];
const WORKSPACE_SCOPES: readonly RememberScope[] = ["session", "project"];
const SHELL_CARD = new RegExp(`^tool:(?:${SHELL_TOOLS.join("|")})\\(`);

/** A card's command as the server wrote it. */
const commandOf = (a: { readonly subject: unknown }): string | undefined => {
  const c = (a.subject as { command?: unknown } | null)?.command;
  return typeof c === "string" ? c : undefined;
};

/**
 * What a card offers and why (module docs), from its command and, for a built-in card, the server's own `subject.portableOnly` marker (#763; a card
 * written before either is judged the same, a marker-less one by its command alone), in order: a built-in workspace card, `session`
 * (#592); a shell text card (`tool:Bash(…)`, `tool:shell(…)`: its text may hold a host path no
 * rule can see), `session` and `projectLocal` (#672); a host-absolute path card
 * (`host-paths.ts`), or any other `tool:` card whose text holds a host-path token (an MCP
 * tool's command, a `file:` URL, a prompt naming a file), `session` alone when every path is
 * inside the session's workspace (`/workspace/<session>/`, as #592), else `session` and
 * `projectLocal` (#672), unless it names one file of the session's project and carries its
 * portable name (`portable-names.ts` `cardPortable`, #687 P1): every scope, `project` writing the
 * portable name, or `project` alone when no rule can hold the host path itself (a folder named
 * with `~`, `'`, a non-ASCII letter, past 200 characters: `portableOnly`); any other card, every
 * scope. **A `${workspace}` name** (#687 P4, #671) comes first: a built-in card relative to the
 * real workspace, or a host-path card, naming a file of the session's own workspace by it offers
 * `session` and `project` (`workspaceCard`), or `project` alone (`portableOnly`: a host path no
 * rule can hold, or a built-in card whose subject says `portableOnly`, #763); never
 * `projectLocal`, whose local rules hold only absolute commands. Then (after a workspace card), a
 * command no rule can hold exactly (`exactlyRememberable`: a bare tool name, a `\`, a `*`, a
 * character outside the rule charset, past 200 characters) offers only what `remember` accepts
 * for it: `project` when it carries a portable name, else nothing (`notExact`), so no writer of a
 * card can offer a scope `remember` then refuses (#756).
 */
export function limitOf(a: { readonly subject: unknown; readonly sessionId?: string }): { readonly scopes: readonly RememberScope[]; readonly reason?: ScopeLimit } {
  const command = commandOf(a);
  const portable = command === undefined ? undefined : cardPortable(a.subject, command);
  if (portable !== undefined && portableRootOf(portable) === "workspace" && !SHELL_CARD.test(command!)) {
    // A built-in card marked `portableOnly` (its decided host path no rule can hold, #763) offers what a CLI card with such a path does.
    const holdable = (a.subject as { portableOnly?: unknown }).portableOnly !== true && (isWorkspaceCard(a) || exactlyRememberable(command!));
    return holdable ? { scopes: WORKSPACE_SCOPES, reason: "workspaceCard" } : { scopes: PROJECT_ONLY, reason: "portableOnly" };
  }
  if (isWorkspaceCard(a)) return { scopes: SESSION_ONLY, reason: "workspaceCard" };
  if (command === undefined) return { scopes: REMEMBER_SCOPES };
  if (!exactlyRememberable(command)) {
    return hostPathOf(command) !== undefined && portable !== undefined ? { scopes: PROJECT_ONLY, reason: "portableOnly" } : { scopes: NONE, reason: "notExact" };
  }
  if (SHELL_CARD.test(command)) return { scopes: LOCAL_ONLY, reason: "shellCard" };
  const whole = hostPathOf(command);
  const paths = whole !== undefined ? [whole] : command.startsWith("tool:") ? hostPathsIn(command) : [];
  if (paths.length === 0) return { scopes: REMEMBER_SCOPES };
  const sid = a.sessionId;
  if (sid !== undefined && paths.every((p) => inSessionWorkspace(p, sid))) return { scopes: SESSION_ONLY, reason: "hostPath" };
  if (whole === undefined || portable === undefined) return { scopes: LOCAL_ONLY, reason: "hostPath" };
  return { scopes: REMEMBER_SCOPES };
}

/**
 * The scopes a card offers (module docs, `limitOf`): none under `remember: false`. `sessionId`
 * is the card's session; without it a path in the session's workspace is not recognised (only a
 * card about to be stored lacks it, and the store narrows what it serves, `withScopes`).
 */
export function scopesOf(a: { readonly subject: unknown; readonly sessionId?: string; readonly kind?: string }): readonly RememberScope[] {
  return rememberable(a) ? limitOf(a).scopes : [];
}

/** `INVALID_REQUEST {field: remember, reason}`: a card remembered at a scope it does not offer (`limitOf`). */
export function scopeRefused(a: Pick<Approval, "id" | "subject">, scope: RememberScope): FinError {
  const { scopes, reason = "workspaceCard" } = limitOf(a);
  if (scopes.length === 0) {
    return finError("INVALID_REQUEST", `approval ${a.id}'s command cannot be written as an exact rule, so it offers no remember`, { field: "remember", reason, approval: a.id, scope }, "answer without remember, and add a rule by hand if you want one (`finisherd agent rules add`)");
  }
  const what = reason === "workspaceCard" ? "names a file of this session's workspace"
    : reason === "shellCard" ? "is a shell command, whose text may hold this machine's paths"
    : reason === "portableOnly" ? "names its file by a host path no rule can hold, only by its portable name"
    : scopes.length === 1 ? "names a file of this session's workspace by its host path" : "names a file by this machine's absolute path, which a shared rule cannot hold";
  return finError("INVALID_REQUEST", `approval ${a.id} ${what}: it can be remembered for ${scopes.join(" or ")} only, not ${scope}`, { field: "remember", reason, approval: a.id, scope }, `answer with remember ${scopes.join(" or ")}, or without remember`);
}

/**
 * The card kinds an answer with `remember` is judged for (`notRememberable`, not `notARuleApproval`):
 * a `plugin` card (8G Decision 5) is always `remember: false` (OD3 (a)), so it is refused as such.
 */
export const REMEMBERED_KINDS: ReadonlySet<string> = new Set(["rule", "provider", "plugin"]);

/**
 * `subject` as served (review O3): a rule, provider or plugin card's subject with its `rememberScopes`
 * filled in from what the server wrote when it has none (a card stored before them, or reused by
 * the identical-ask dedupe), and narrowed to what `scopesOf` offers when it has (one stored
 * before #672, or written without its session); any other subject as it is.
 */
export function withScopes(kind: string, subject: unknown, sessionId?: string): unknown {
  if (!REMEMBERED_KINDS.has(kind) || subject === null || typeof subject !== "object" || Array.isArray(subject)) return subject;
  const offered = scopesOf({ subject, kind, ...(sessionId === undefined ? {} : { sessionId }) });
  const stored = (subject as { rememberScopes?: unknown }).rememberScopes;
  if (!Array.isArray(stored)) return { ...subject, rememberScopes: offered };
  const kept = stored.filter((s) => offered.includes(s as RememberScope));
  return kept.length === stored.length ? subject : { ...subject, rememberScopes: kept };
}
