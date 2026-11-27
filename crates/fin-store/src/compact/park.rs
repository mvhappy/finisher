//! A step that waits is parked (U2 stage 3 Task 6, rounds 4 and 5): a phase-2 step waits for
//! files to arrive or for the database to catch up, and a kept orphan pack (`super::cleanup`)
//! for its branch to change, so neither is retried on a timer once the leases it needs are
//! released. It is retried after [`super::RETRY`] while this server holds both its branch and
//! `main` (a retry takes nothing), and otherwise only once something it waits for may have
//! changed: the branch's listing (a phase 2's `segments/<b>` and `snapshots/<b>`, as each
//! run's listing reads them, [`super::state::observe`]; an orphan's branch in the last
//! import's scan and the manifests seen, [`orphan_listing`]), its head in the database, or
//! whether it rests on a seed. A run then takes no lease for it and writes no lease record a
//! sync client would carry to every device. What a park watches does not see every cause (a
//! delete refused changes none of it), so a parked step is also retried, with its leases, once
//! [`super::PARKED_RETRY`] has passed since it was parked: the folder still converges.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use super::PARKED_RETRY;
use crate::Store;

/// What a parked step waits to change, and since when it waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Park {
    listing: Option<u64>,
    db: DbMark,
    since: Instant,
}

/// The database's part: the branch's head and whether it rests on a seed (`None`: unreadable).
type DbMark = (u64, Option<bool>);

fn db_mark(store: &Store, branch: &str) -> DbMark {
    let seed = crate::diffs::rests_on_seed(&store.conn, branch).ok();
    (store.head_of(branch), seed)
}

/// The fingerprint of sets of names, each in any order.
fn fingerprint<'a>(sets: impl IntoIterator<Item = Vec<&'a str>>) -> u64 {
    let mut h = DefaultHasher::new();
    for mut v in sets {
        v.sort_unstable();
        v.hash(&mut h);
    }
    h.finish()
}

/// The fingerprint of a branch's listing (`(segments, snapshots)` present).
pub(super) fn listing(present: &(HashSet<String>, HashSet<String>)) -> u64 {
    fn names(set: &HashSet<String>) -> Vec<&str> {
        set.iter().map(String::as_str).collect()
    }
    fingerprint([names(&present.0), names(&present.1)])
}

/// The fingerprint of what an orphan look of `branch` reads: the branch's segments in the last
/// import's scan and the manifests seen in `compaction/`.
pub(super) fn orphan_listing(store: &Store, branch: &str) -> u64 {
    let segs = store.import.segrefs();
    let segs = segs
        .filter(|s| s.header().branch == branch)
        .map(|s| s.hash());
    let seen: Vec<String> = store.compact.seen.keys().map(|n| n.to_string()).collect();
    fingerprint([segs.collect(), seen.iter().map(String::as_str).collect()])
}

/// A park of a step of `branch` that waited at `now`, against `listing` (what the run read at
/// its start) and the database now. `fresh`: nothing changed since the run started (no import
/// applied), so the database now is what the step was checked against; otherwise `None`: it
/// is not parked and is retried on the timer.
pub(super) fn park(
    store: &Store,
    branch: &str,
    listing: Option<u64>,
    fresh: bool,
    now: Instant,
) -> Option<Park> {
    fresh.then(|| Park {
        listing,
        db: db_mark(store, branch),
        since: now,
    })
}

/// Whether a step of `branch` parked as `park` is still parked at `now`, its listing now
/// `listing`: what it waits for unchanged, a retry would take a lease, and
/// [`super::PARKED_RETRY`] not over since it was parked.
pub(super) fn parked(
    store: &Store,
    park: Option<&Park>,
    branch: &str,
    listing: Option<u64>,
    now: Instant,
) -> bool {
    let Some(p) = park else {
        return false;
    };
    let takes = !store.holds(branch) || !store.holds(crate::MAIN);
    takes
        && now.saturating_duration_since(p.since) < PARKED_RETRY
        && p.listing == listing
        && p.db == db_mark(store, branch)
}
