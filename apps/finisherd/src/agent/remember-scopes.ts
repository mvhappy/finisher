// The scopes a card offers to remember at (`approvals.ts` module docs, owner decision 2026-11-24,
// #592): pure, so the store can fill them in on cards it serves (`store-rows.ts` `toApproval`).
import type { Approval, RememberScope } from "@finisher/contracts";

/** Whether a card offers "remember": not when its server-written subject says `remember: false` (module docs). */
export const rememberable = (a: Pick<Approval, "subject">): boolean => (a.subject as { remember?: unknown } | null)?.remember !== false;

/** Every scope a card may offer, in the order a client shows them. */
export const REMEMBER_SCOPES: readonly RememberScope[] = ["session", "projectLocal", "project"];

/** Whether a card is a built-in workspace card (its command relative to the session's workspace, `subject.workspace`). */
export const isWorkspaceCard = (a: Pick<Approval, "subject">): boolean => {
  const root = (a.subject as { workspace?: unknown } | null)?.workspace;
  return root === "real" || root === "given";
};

/**
 * The scopes a card offers (module docs), from what the server wrote, never from a stored
 * `rememberScopes` (a card written before it has none): none under `remember: false`, `session`
 * alone for a built-in workspace card, else every scope.
 */
export function scopesOf(a: Pick<Approval, "subject">): readonly RememberScope[] {
  if (!rememberable(a)) return [];
  return isWorkspaceCard(a) ? ["session"] : REMEMBER_SCOPES;
}

/**
 * `subject` as served (review O3): a rule or provider card's subject with its `rememberScopes`
 * filled in from what the server wrote when it has none (a card stored before them, or reused by
 * the identical-ask dedupe); any other subject as it is.
 */
export function withScopes(kind: string, subject: unknown): unknown {
  if ((kind !== "rule" && kind !== "provider") || subject === null || typeof subject !== "object" || Array.isArray(subject) || "rememberScopes" in subject) return subject;
  return { ...subject, rememberScopes: scopesOf({ subject }) };
}
