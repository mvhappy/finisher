//! The review feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use crate::Class::*;
use crate::Entry;

const F: &str = "review";

pub const CODES: &[Entry] = &[
    // Reviews (5E Decision 26): no such item (or not in reach); a merge the decisions do not allow
    // (pending entries under `requireReview`, nothing accepted, a decision a drop record outdated).
    Entry::open(F, "REVIEW_NOT_FOUND", Validation),
    Entry::open(F, "REVIEW_UNDECIDED", Validation),
    // Reviews (5E Decision 26): the snapshot moved since the view the decision was made on; the
    // merge has conflicts; the item is closed; 256 open items (or 1,000 comments).
    Entry::open(F, "REVIEW_STALE", Conflict),
    Entry::open(F, "REVIEW_HAS_CONFLICTS", Conflict),
    Entry::open(F, "REVIEW_CLOSED", Conflict),
    Entry::open(F, "REVIEW_LIMIT", Conflict),
    // A branch policy change waits for the project's writes in flight (5E Decision 18): try again.
    Entry::open(F, "POLICY_BUSY", Unavailable),
];
