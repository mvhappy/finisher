//! The cli feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use crate::Class::*;
use crate::Entry;

const F: &str = "cli";

pub const CODES: &[Entry] = &[
    Entry::open(F, "CONSOLE_NEEDS_TTY", Denied),
    Entry::open(F, "CONFIRMATION_REQUIRED", Denied),
    Entry::open(F, "USAGE", Usage),
    Entry::open(F, "WAIT_TIMEOUT", Unavailable),
    Entry::open(F, "GUIDE_TOPIC_UNKNOWN", Validation),
];
