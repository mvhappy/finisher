// How an audit row names a rule (#744). A rule's id is audited as `ruleId` when it has the server's
// own ULID shape (Crockford base32, `control/ulid.ts`): every id the server makes. Any other id (a
// hand-written one of a project file, any 1-128 characters, so it could hold a name or a path) is
// named by `ruleRef`, the first 16 hex characters of its SHA-256, and the row keeps its other
// details. `ruleRef` is a pseudonym, not a secret: anyone who can guess a short id can hash it, and
// that is how a person finds the rule a row names (the audit log is read by admins only).
import { createHash } from "node:crypto";

/** The server's own ULID shape: 26 Crockford base32 characters, the first at most `7` (48-bit time). */
const SERVER_ULID = /^[0-7][0-9a-hjkmnp-tv-z]{25}$/i;

/** The reference an audit row names a hand-written rule id by (module docs). */
export const ruleRef = (id: string): string => createHash("sha256").update(id, "utf8").digest("hex").slice(0, 16);

/** `{ruleId}` for an id of the server's ULID shape, else `{ruleRef}` (module docs). */
export const auditRule = (id: string): { readonly ruleId: string } | { readonly ruleRef: string } => (SERVER_ULID.test(id) ? { ruleId: id } : { ruleRef: ruleRef(id) });

/**
 * A record's approval as an audit row names it: an adopted record's (`adopt:<trustedAt>`, #687 P2)
 * as `adopt`. A guard: localize sees only rules-file records today (`provenBy`), never an adopted one.
 */
export const auditFrom = (approvalId: string): string => (approvalId.startsWith("adopt:") ? "adopt" : approvalId);
