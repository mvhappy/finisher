//! A step that waits is parked (U2 stage 3 Task 6, rounds 4 and 5): a phase-2 step waits for
//! files to arrive or for the database to catch up, and a kept orphan pack (`super::cleanup`)
//! for its branch to change, so neither is retried on a timer once the leases it needs are
//! released. It is retried after [`super::RETRY`] while this server holds both its branch and
//! `main` (a retry takes nothing), and otherwise only once something it waits for may have
//! changed: the branch's listing (a phase 2's `segments/<b>` and `snapshots/<b>`, as each
//! run's listing reads them, [`super::state::observe`]; an orphan's branch in the last
//! import's scan and the manifests seen, [`orphan_listing`]), its head in the database, or
//! whether it rests on a seed. A phase 2 waiting for a file its manifest names (a pack or its
//! snapshot not in the folder, [`Waits::Files`]) waits for that alone: only the presence of
//! the files its manifest names is watched, so a user writing the branch meanwhile (new
//! segments, a new head) does not unpark it at every commit (round 6). A run then takes no
//! lease for it and writes no lease record a sync client would carry to every device. What a
//! park watches does not see every cause (a delete refused changes none of it), so a parked
//! step is also retried, with its leases, once [`super::PARKED_RETRY`] has passed since it
//! was parked: the folder still converges.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use super::PARKED_RETRY;
use super::manifest::Manifest;
use crate::Store;

/// What a parked step waits to change, and since when it waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Park {
    /// The listing it watches (all of it, or the named files' part: `waits`).
    listing: Option<u64>,
    /// The database's part, unless it waits for files alone.
    db: Option<DbMark>,
    waits: Waits,
    since: Instant,
}

/// What a step waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Waits {
    /// Anything of its branch: the whole listing and the database.
    Anything,
    /// Files its manifest names to arrive: their presence in the listing alone.
    Files,
}

/// A branch's listing as a park watches it: all of it, and the files a manifest names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Listing {
    all: u64,
    named: u64,
}

impl Listing {
    /// A listing with no manifest's part (an orphan's).
    pub(super) fn of(all: u64) -> Listing {
        Listing { all, named: all }
    }

    fn watched(self, waits: Waits) -> u64 {
        match waits {
            Waits::Anything => self.all,
            Waits::Files => self.named,
        }
    }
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

/// The fingerprints of `m`'s branch's listing (`(segments, snapshots)` present): all of it,
/// and which of the files `m` names (its packs, the segments they replace, its snapshot).
pub(super) fn listing(m: &Manifest, present: &(HashSet<String>, HashSet<String>)) -> Listing {
    fn names(set: &HashSet<String>) -> Vec<&str> {
        set.iter().map(String::as_str).collect()
    }
    fn here<'a>(files: &'a [String], set: &HashSet<String>) -> Vec<&'a str> {
        let v = files.iter().filter(|f| set.contains(f.as_str()));
        v.map(String::as_str).collect()
    }
    let snap = m.snapshot.as_slice();
    let named = [
        here(&m.packs, &present.0),
        here(&m.replaced, &present.0),
        here(snap, &present.1),
    ];
    Listing {
        all: fingerprint([names(&present.0), names(&present.1)]),
        named: fingerprint(named),
    }
}

/// The fingerprint of what an orphan look of `branch` reads: the branch's segments in the last
/// import's scan and the manifests seen in `compaction/` that may name its packs (of the
/// branch, or unread: another branch's names none of them).
pub(super) fn orphan_listing(store: &Store, branch: &str) -> u64 {
    let segs = store.import.segrefs();
    let segs = segs
        .filter(|s| s.header().branch == branch)
        .map(|s| s.hash());
    let seen = store.compact.seen.iter();
    let seen = seen.filter(|(_, s)| s.manifest.as_ref().is_none_or(|m| m.branch == branch));
    let seen: Vec<String> = seen.map(|(n, _)| n.to_string()).collect();
    fingerprint([segs.collect(), seen.iter().map(String::as_str).collect()])
}

/// A park of a step of `branch` that waited at `now` for what `waits` says, against `listing`
/// (what the run read at its start) and the database now. `fresh`: nothing changed since the
/// run started (no import applied), so the database now is what the step was checked
/// against; otherwise `None`: it is not parked and is retried on the timer.
pub(super) fn park(
    store: &Store,
    branch: &str,
    listing: Option<Listing>,
    waits: Waits,
    fresh: bool,
    now: Instant,
) -> Option<Park> {
    fresh.then(|| Park {
        listing: listing.map(|l| l.watched(waits)),
        db: (waits == Waits::Anything).then(|| db_mark(store, branch)),
        waits,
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
    listing: Option<Listing>,
    now: Instant,
) -> bool {
    let Some(p) = park else {
        return false;
    };
    let takes = !store.holds(branch) || !store.holds(crate::MAIN);
    takes
        && now.saturating_duration_since(p.since) < PARKED_RETRY
        && p.listing == listing.map(|l| l.watched(p.waits))
        && p.db.is_none_or(|d| d == db_mark(store, branch))
}
