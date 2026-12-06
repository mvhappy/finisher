// `@finisher/contracts/page`: the contracts as the page may load them (sp9 spec X1, plan Task 5).
// Nothing reachable from here imports `effect` (scripts/page-contracts.test.mjs walks the graph),
// and the client imports the contracts through this entry and its sub-paths only
// (scripts/check-client-imports.mjs):
//   @finisher/contracts/page                 RPC payloads and answers by tag, the stream tags, the
//                                            rules and `mayCall`, node and approval kinds,
//                                            `ClientContext`, the error an RPC fails with, error
//                                            classes and details, the measure of an inline
//                                            value's size, whose device a person's own is
//   @finisher/contracts/page/ui-expr         the `when` expression evaluator
//   @finisher/contracts/page/ui-keys         chords, host actions, keybinding resolution and dispatch
//   @finisher/contracts/page/ui-tables       the UI tables (theme tokens, slots, limits)
//   @finisher/contracts/page/customise-keys  the customisation key tables
//   @finisher/contracts/page/panel           panel URLs and request filters
// Types and tables under `generated/` are written by scripts/generate-page.mjs (`pnpm regen`).
// The page validates nothing with these: they are types and data, not schemas.
// The types say what the wire carries, which is what the transport's JSON codec writes: an answer,
// a stream element and an error have `null` where the server's value is `undefined`, so an
// optional member there is absent, `null` or its value; a payload's optional member may be
// `undefined`, which JSON leaves out. A number is typed `number`, though the codec sends one no
// check holds finite as the text "NaN", "Infinity" or "-Infinity" when it is not (#1246).
export type { RpcPayloads, RpcSuccesses, RpcTag } from "./generated/rpc.ts";
export { HUMAN_ONLY, PRINCIPAL_KINDS, RPC_RULES, RULE_WHO, SCOPES, STREAM_TAGS } from "./generated/rules.ts";
export type { BranchField, PageRule, PrincipalKind, RuleFacts, RuleWho, Scope } from "./generated/rules.ts";
export { mayCall, requiredScopes, type PagePrincipal } from "./may-call.ts";
export { APPROVAL_KINDS, NODE_KINDS } from "./generated/kinds.ts";
export type { ApprovalKind, KnownApprovalKind, KnownNodeKind, NodeKind } from "./generated/kinds.ts";
export { CLIENT_ID_MAX, CLIENT_SELECTION_MAX, type ClientContext } from "./generated/client-context.ts";
export { ERROR_CLASS, type ErrorClass, type ErrorCode } from "../generated/error-class.ts";
export type { ErrorDetails, WireError } from "./generated/error-details.ts";
// The server's own functions, not copies: the page counts a personal key's value as the server's
// cap does before it sends, and asks who the personal waiver admits as `mayCall` does (plan P6).
export { inlineValueBytes } from "../inline-value.ts";
export { isPersonsOwnDevice } from "../principal-is.ts";
