//! The auth feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use crate::Class::*;
use crate::Entry;

const F: &str = "auth";

pub const CODES: &[Entry] = &[
    Entry::open(F, "UNAUTHENTICATED", Denied),
    Entry::open(F, "SERVER_UNTRUSTED", Denied),
    Entry::open(F, "SCOPE_DENIED", Denied),
    Entry::open(F, "HUMAN_ONLY", Denied),
    Entry::open(F, "PATH_NOT_ALLOWED", Denied),
    Entry::open(F, "BRANCH_PROTECTED", Denied),
    Entry::open(F, "BRANCH_NOT_ALLOWED", Denied),
    Entry::open(F, "CREDENTIAL_REVOKED", Denied),
    // A credential that expired (review of 5A Tasks 8–9, L4): the server proved itself, then
    // refused it; only the owner can mint a new one.
    Entry::open(F, "CREDENTIAL_EXPIRED", Denied),
    Entry::open(F, "APPROVAL_REQUIRED", Denied),
    // The server holds all the live agent and MCP credentials it keeps (5A Task 9, L4): a
    // conflict of the server's state, not exit 5; revoke some, then mint again.
    Entry::open(F, "CREDENTIAL_LIMIT", Conflict),
    Entry::open(F, "CONSENT_UI_ONLY", Usage),
];
