// Generated from the contracts' schemas and rules by packages/contracts/scripts/generate-page.mjs.
// Do not edit by hand: change the contract and run `pnpm regen`.

/** The node kinds this build knows; an answer may carry a newer one (arch D39). */
export const NODE_KINDS = ["userMessage", "assistantMessage", "reasoning", "plan", "toolCall", "toolResult", "approval", "subagent", "usage", "notice", "error", "summary", "note"] as const;
export type KnownNodeKind = (typeof NODE_KINDS)[number];
export type NodeKind = KnownNodeKind | (string & {});

/** The approval kinds this build knows; an answer may carry a newer one. */
export const APPROVAL_KINDS = ["rule", "budget", "provider", "plugin"] as const;
export type KnownApprovalKind = (typeof APPROVAL_KINDS)[number];
export type ApprovalKind = KnownApprovalKind | (string & {});
