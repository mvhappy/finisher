//! U2 stage 3 Task 6, round 6: what an orphan's park covers and watches.

use std::time::Duration;

use fin_core::Rational;

use super::super::manifest::Manifest;
use super::super::park;
use super::super::state::Seen;
use super::{Orphan, park_orphans};
use crate::Store;
use crate::names::ManifestName;

fn store() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let s = Store::create(
        &data,
        &tmp.path().join("p"),
        "Demo",
        Rational::from_int(30),
        None,
    );
    (tmp, s.unwrap())
}

fn manifest(branch: &str) -> Manifest {
    Manifest {
        magic: "finisher-compaction".into(),
        format_version: 1,
        min_reader_version: 1,
        project_id: "p".into(),
        writer_id: "w".into(),
        epoch: 1,
        branch: branch.into(),
        replaced: vec!["r.seg".into()],
        packs: vec!["p.seg".into()],
        snapshot: None,
        created_ms: 0,
        kind: "local".into(),
    }
}

fn orphan(branch: &str, since: std::time::Instant) -> Orphan {
    Orphan {
        branch: branch.into(),
        name: format!("{branch}.seg"),
        epoch: 1,
        since,
        retry_at: None,
        listing: 7,
        parked: None,
    }
}

// Optional 1: a run looks only at the orphans past their grace; only those are parked.
#[test]
fn a_look_parks_only_the_orphans_it_looked_at() {
    let (_tmp, mut s) = store();
    s.compact.grace = Some(Duration::from_secs(60));
    let start = s.ctl.now();
    let now = start + Duration::from_secs(120);
    s.compact.orphans.insert("due".into(), orphan("b", start));
    s.compact.orphans.insert("young".into(), orphan("b", now));
    park_orphans(&mut s, "b", true, now);
    assert!(s.compact.orphans["due"].parked.is_some());
    assert!(
        s.compact.orphans["young"].parked.is_none(),
        "parked an orphan still in its grace"
    );
}

// Optional 2: an orphan's listing is its own branch's; another branch's manifest is not.
#[test]
fn an_orphans_listing_ignores_other_branches_manifests() {
    let (_tmp, mut s) = store();
    let before = park::orphan_listing(&s, "b");
    let now = s.ctl.now();
    let other = Seen::written(manifest("c"), now, 0);
    s.compact.seen.insert(ManifestName::new(), other);
    assert_eq!(
        park::orphan_listing(&s, "b"),
        before,
        "another branch's manifest unparks b's orphans"
    );
    let own = Seen::written(manifest("b"), now, 0);
    s.compact.seen.insert(ManifestName::new(), own);
    assert_ne!(park::orphan_listing(&s, "b"), before);
}
