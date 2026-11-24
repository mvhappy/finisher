//! The registry feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use crate::Class::*;
use crate::Entry;

const F: &str = "registry";

pub const CODES: &[Entry] = &[
    // Plugin registries (sub-project 8A Task 9a, spec §13): a person must look. The root is not
    // the pinned one, or signed metadata did not verify (`TUF_*`: signatures, thresholds,
    // rollback, expiry beyond `maxStaleDays`, delegations, a target that is not what was signed).
    Entry::open(F, "REGISTRY_UNTRUSTED", Denied),
    Entry::open(F, "TUF_SIGNATURE", Denied),
    Entry::open(F, "TUF_THRESHOLD", Denied),
    Entry::open(F, "TUF_ROLLBACK", Denied),
    Entry::open(F, "TUF_EXPIRED", Denied),
    Entry::open(F, "TUF_DELEGATION", Denied),
    Entry::open(F, "TUF_TARGET_MISMATCH", Denied),
    // Registries and plugins (sub-project 8A Task 9a): no such registry or plugin; a registry
    // whose metadata does not parse, breaks a size cap or the layout (`details.reason`).
    Entry::open(F, "REGISTRY_NOT_FOUND", Validation),
    Entry::open(F, "REGISTRY_INVALID", Validation),
    // A registry with this id exists (8A Task 9a).
    Entry::open(F, "REGISTRY_EXISTS", Conflict),
    Entry::open(F, "REGISTRY_AMBIGUOUS", Usage),
    // A registry folder that cannot be read; the clock is more than a day before the last
    // refresh (`fix`: set the clock, then refresh) (8A Task 9a). `REGISTRY_STALE` is a warning.
    Entry::open(F, "REGISTRY_UNREACHABLE", Unavailable),
    // `REGISTRY_STALE` (a warning in `plugin ls`); a disabled plugin; a code plugin with no
    // runtime yet; too many open plans or suggestions for this principal (8A Tasks 9b, 12a):
    // wait, then retry.
    Entry::open(F, "REGISTRY_STALE", Unavailable),
];
