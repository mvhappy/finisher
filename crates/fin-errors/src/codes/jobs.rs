//! The jobs feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use crate::Class::*;
use crate::Entry;

const F: &str = "jobs";

pub const CODES: &[Entry] = &[
    // Jobs (5C-1 Decision 41): a kind no family registered; params its Rust type refuses
    // (`details.errors`); a job id the server does not know; a job host call on a group or
    // host the caller should know is gone (`details.reason`: `unknownGroup`, `groupClosed`,
    // `shutDown`), a caller's bug rather than something to retry.
    Entry::open(F, "JOB_KIND_UNKNOWN", Validation),
    Entry::open(F, "JOB_PARAMS_INVALID", Validation),
    Entry::open(F, "JOB_NOT_FOUND", Validation),
    Entry::open(F, "JOBHOST_STATE", Validation),
    Entry::open(F, "JOB_FAILED", Conflict),
    Entry::open(F, "JOB_CANCELLED", Conflict),
    Entry::open(F, "JOB_INTERRUPTED", Conflict),
    Entry::open(F, "WORKER_CRASHED", Conflict),
    Entry::open(F, "WORKER_HUNG", Conflict),
    Entry::open(F, "JOB_STALLED", Conflict),
    Entry::open(F, "JOB_TIMEOUT", Conflict),
    Entry::open(F, "POISON_ITEM", Conflict),
    Entry::open(F, "HELPER_FAILED", Conflict),
    // Jobs (5C-1 Decision 41): 50,000 unfinished jobs; no worker could be started
    // (`details.reason`); a worker built for another envelope (`details.expected`, `got`); a
    // wait that timed out; an `io:` pool two abandoned processes hold (`details.pool`); a job's
    // group over its memory limit (`details.limit`, `used`); a `jobs.watch` reader that fell
    // `details.buffer` events behind (5C-2: list again, then watch again); a principal with
    // `details.limit` `jobs.wait`/`jobs.watch` calls already open (5C-2 review M1).
    Entry::open(F, "JOB_QUEUE_FULL", Unavailable),
    Entry::open(F, "WORKER_UNAVAILABLE", Unavailable),
    Entry::open(F, "WORKER_PROTOCOL_MISMATCH", Unavailable),
    Entry::open(F, "RESOURCE_STUCK", Unavailable),
    Entry::open(F, "WORKER_OOM", Unavailable),
    // A job's staged input is missing, not a regular file, too large or badly named. Raised
    // before the catalogue knew it; admitted untyped (#323).
    Entry::open(F, "JOB_INPUT_INVALID", Internal),
];
