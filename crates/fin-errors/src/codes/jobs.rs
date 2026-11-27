//! The jobs feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details typed in Task 4c (`jobs/lifecycle.rs`, `jobs/workers.rs`).
//! `TEST_FAIL`, `JOB_FILE_MISSING` and `JOB_ITEM_INVALID` stay `Open` (see their rows).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

#[path = "jobs/lifecycle.rs"]
mod lifecycle;
#[path = "jobs/workers.rs"]
mod workers;
pub use lifecycle::*;
pub use workers::*;

const F: &str = "jobs";

pub const CODES: &[Entry] = &[
    // Jobs (5C-1 Decision 41): a kind no family registered; params its Rust type refuses
    // (`details.errors`); a job id the server does not know; a job host call on a group or
    // host the caller should know is gone (`details.reason`: `unknownGroup`, `groupClosed`,
    // `shutDown`), a caller's bug rather than something to retry.
    Entry::typed::<JobKindUnknown>(F, Validation),
    Entry::typed::<JobParamsInvalid>(F, Validation),
    Entry::typed::<JobNotFound>(F, Validation),
    Entry::typed::<JobhostState>(F, Validation),
    Entry::typed::<JobFailed>(F, Conflict),
    Entry::typed::<JobCancelled>(F, Conflict),
    // `jobs.cancel` of a job whose run had already ended (#571 item 23): nothing was cancelled.
    Entry::typed::<JobEnded>(F, Conflict),
    Entry::typed::<JobInterrupted>(F, Conflict),
    Entry::typed::<WorkerCrashed>(F, Conflict),
    Entry::typed::<WorkerHung>(F, Conflict),
    Entry::typed::<JobStalled>(F, Conflict),
    Entry::typed::<JobTimeout>(F, Conflict),
    Entry::typed::<PoisonItem>(F, Conflict),
    Entry::typed::<HelperFailed>(F, Conflict),
    // Jobs (5C-1 Decision 41): 50,000 unfinished jobs; no worker could be started
    // (`details.reason`); a worker built for another envelope (`details.expected`, `got`); a
    // wait that timed out; an `io:` pool two abandoned processes hold (`details.pool`); a job's
    // group over its memory limit (`details.limit`, `used`); a `jobs.watch` reader that fell
    // `details.buffer` events behind (5C-2: list again, then watch again); a principal with
    // `details.limit` `jobs.wait`/`jobs.watch` calls already open (5C-2 review M1).
    Entry::typed::<JobQueueFull>(F, Unavailable),
    Entry::typed::<WorkerUnavailable>(F, Unavailable),
    Entry::typed::<WorkerProtocolMismatch>(F, Unavailable),
    Entry::typed::<ResourceStuck>(F, Unavailable),
    Entry::typed::<WorkerOom>(F, Unavailable),
    // A job's staged input is missing, not a regular file, too large or badly named. Raised
    // before the catalogue knew it; admitted untyped (#323).
    Entry::typed::<JobInputInvalid>(F, Internal),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::typed::<CallLimit>(F, Internal),
    Entry::typed::<CallTooLarge>(F, Internal),
    Entry::typed::<CheckpointTooLarge>(F, Internal),
    Entry::typed::<HostGone>(F, Internal),
    // Open (Task 4c): it carries no details (every site sends `{}`), and the Effect generator
    // has no form for an empty closed object (`core-types/src/codegen/effect.ts` `object`).
    Entry::open(F, "JOB_FILE_MISSING", Internal),
    Entry::open(F, "JOB_ITEM_INVALID", Internal),
    Entry::typed::<ResultTooLarge>(F, Internal),
    // Open (Task 4c): `test.fail` (`jobs/kinds/test.ts`) answers with the params it was given
    // as its details, so no fixed set of keys exists.
    Entry::open(F, "TEST_FAIL", Internal),
    Entry::typed::<UnknownMessage>(F, Internal),
];

/// `JOB_ENDED` (#571 item 23): a cancel came after the job's run ended; `state` is how it ended
/// (or `running` past its last cancellable phase, the hooks).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JobEnded {
    pub job: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for JobEnded {
    const CODE: &'static str = "JOB_ENDED";
}
