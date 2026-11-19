// The auto-mode lines of Claude Code's stream (plan 7D Task 20; auto-modes plan §2.1 items 5–6),
// decoded beside `protocol.ts` (which calls these), under the same rule: drift fails closed on a
// field Finisher reads, unknown extra keys are kept out.
//
// - `system/permission_denied` (2.1.321 offsets 303263878, 312668419): a call the CLI refused
//   itself. `decision_reason_type: "classifier"` is auto mode's classifier; others are the
//   `blockWrites…` refusal, a settings deny, "auto mode is unavailable". Every field is optional
//   (the recorded 2.1.321 line carries `tool_name` alone); a field of the wrong type is drift.
// - `system/permission_check_status {tool_use_id, status}` (offset 285821438): the classifier is
//   still deciding; nothing is recorded of it.
// - `can_use_tool`'s escalation fields (offsets 312594700–312595190): `decision_reason_type`,
//   `decision_reason` (a string, or `{type, reason}` as recorded), `decision_reason_code`,
//   `classifier_approvable`, read into the `Request` event's `escalation` (capped, AM-0).
//   TODO(7D Task 18): the real `decision_reason_type` values of an escalation.
import type { Escalation } from "@finisher/contracts";
import { Schema } from "effect";

const opt = Schema.optionalKey;
const Str = Schema.String;

export const PermissionDeniedLine = Schema.Struct({
  subtype: Schema.Literal("permission_denied"),
  tool_name: opt(Str),
  tool_use_id: opt(Str),
  decision_reason_type: opt(Str),
  decision_reason: opt(Schema.NullOr(Str)),
  decision_reason_code: opt(Schema.NullOr(Str)),
  message: opt(Str),
});
export const PermissionCheckStatusLine = Schema.Struct({
  subtype: Schema.Literal("permission_check_status"),
  tool_use_id: Str,
  status: Str,
});

export type PermissionDenied = { readonly kind: "permissionDenied" } & Omit<typeof PermissionDeniedLine.Type, "subtype">;
export type PermissionCheckStatus = { readonly kind: "permissionCheckStatus" } & Omit<typeof PermissionCheckStatusLine.Type, "subtype">;

/** The escalation fields of `can_use_tool`, as `protocol.ts`' `CanUseTool` reads them. */
export const ESCALATION_FIELDS = {
  decision_reason_type: opt(Str),
  decision_reason_code: opt(Schema.NullOr(Str)),
  classifier_approvable: opt(Schema.Boolean),
} as const;

/** The longest escalation reason kept (the contracts' `DECISION_REASON_MAX` is the hard cap). */
const REASON_MAX = 1024;
const CODE_MAX = 128;
const TYPE_MAX = 64;

/**
 * The `Request` event's `escalation` from a `can_use_tool` request (module docs), or undefined
 * when it names no reason type (`decision_reason_type`, else `decision_reason.type`).
 */
export function escalationOf(r: { readonly decision_reason_type?: string | undefined; readonly decision_reason?: unknown; readonly decision_reason_code?: string | null | undefined; readonly classifier_approvable?: boolean | undefined }): Escalation | undefined {
  const dr = r.decision_reason;
  const obj = typeof dr === "object" && dr !== null && !Array.isArray(dr) ? (dr as { type?: unknown; reason?: unknown }) : undefined;
  const type = r.decision_reason_type ?? (typeof obj?.type === "string" ? obj.type : undefined);
  if (type === undefined || type === "") return undefined;
  const reason = typeof dr === "string" ? dr : typeof obj?.reason === "string" ? obj.reason : undefined;
  return {
    type: type.slice(0, TYPE_MAX),
    ...(reason === undefined || reason === "" ? {} : { reason: reason.slice(0, REASON_MAX) }),
    ...(typeof r.decision_reason_code === "string" && r.decision_reason_code !== "" ? { code: r.decision_reason_code.slice(0, CODE_MAX) } : {}),
    ...(r.classifier_approvable === undefined ? {} : { classifierApprovable: r.classifier_approvable }),
  };
}
