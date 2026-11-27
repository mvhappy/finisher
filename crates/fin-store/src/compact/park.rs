//! A phase-2 step that waits is parked (U2 stage 3 Task 6, round 4): it waits for files to
//! arrive or for the database to catch up, so it is not retried on a timer once the leases it
//! needs are released. It is retried after [`super::RETRY`] while this server holds both its
//! branch and `main` (a retry takes nothing), and otherwise only once something it waits for
//! may have changed: the branch's listing in the folder (`segments/<b>` and `snapshots/<b>`,
//! as each run's listing reads them, [`super::state::observe`]), its head in the database, or
//! whether it rests on a seed. A run then takes no lease for it and writes no lease record a
//! sync client would carry to every device.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use super::state::Seen;
use crate::Store;

/// What a parked step waits to change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Park {
    listing: Option<u64>,
    db: DbMark,
}

/// The database's part: the branch's head and whether it rests on a seed (`None`: unreadable).
type DbMark = (u64, Option<bool>);

fn db_mark(store: &Store, branch: &str) -> DbMark {
    let seed = crate::diffs::rests_on_seed(&store.conn, branch).ok();
    (store.head_of(branch), seed)
}

/// The fingerprint of a branch's listing (`(segments, snapshots)` present).
pub(super) fn listing(present: &(HashSet<String>, HashSet<String>)) -> u64 {
    let mut h = DefaultHasher::new();
    for set in [&present.0, &present.1] {
        let mut v: Vec<&String> = set.iter().collect();
        v.sort();
        v.hash(&mut h);
    }
    h.finish()
}

/// Parks the step of `s` (its branch `branch`) against what the run saw: the listing of the
/// run's start and the database now. `fresh`: nothing changed since the run started (no import
/// applied), so the database now is what the step was checked against; otherwise it is not
/// parked and is retried on the timer.
pub(super) fn park(store: &Store, s: &mut Seen, branch: &str, fresh: bool) {
    s.parked = fresh.then(|| Park {
        listing: s.listing,
        db: db_mark(store, branch),
    });
}

/// Whether the step of `s` (its branch `branch`) is parked: what it waits for unchanged, and
/// a retry would take a lease.
pub(super) fn parked(store: &Store, s: &Seen, branch: &str) -> bool {
    let Some(p) = &s.parked else {
        return false;
    };
    let takes = !store.holds(branch) || !store.holds(crate::MAIN);
    takes && p.listing == s.listing && p.db == db_mark(store, branch)
}
