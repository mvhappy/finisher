// How an audit row names a rule (#744). A rule's id is audited as `ruleId` when it is ULID-shaped
// (`AUDIT_ID_PATTERN`: every id the server makes). A hand-written id of a project file (any 1-128
// characters, so it could hold a name or a path) never enters a row as text: it is named by
// `ruleRef`, the first 16 hex characters of its SHA-256, and the row keeps its other details.
import { createHash } from "node:crypto";
import { AUDIT_ID_PATTERN } from "@finisher/contracts";

/** The reference an audit row names a hand-written rule id by. */
export const ruleRef = (id: string): string => createHash("sha256").update(id, "utf8").digest("hex").slice(0, 16);

/** `{ruleId}` for a ULID-shaped id, else `{ruleRef}` (module docs). */
export const auditRule = (id: string): { readonly ruleId: string } | { readonly ruleRef: string } => (AUDIT_ID_PATTERN.test(id) ? { ruleId: id } : { ruleRef: ruleRef(id) });

/** A record's approval as an audit row names it: an adopted record's (`adopt:<trustedAt>`, #687 P2) as `adopt`. */
export const auditFrom = (approvalId: string): string => (approvalId.startsWith("adopt:") ? "adopt" : approvalId);
