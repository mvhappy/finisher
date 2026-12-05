//! Compaction cleanup (Gitea #48, spec §3.9 "Cleanup"): abandoned manifests are removed after
//! another grace period, orphan packs (named by no manifest, every replaced segment present)
//! after one, and nothing of a live compaction is touched.

use crate::integration_support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fin_store::names::ManifestName;
use fin_store::segment::Segment;
use fin_store::{CompactFail, MAIN, Store, VerifyReport};
use integration_support::*;

const GRACE: Duration = Duration::from_secs(5);

fn short_grace(s: &mut Store) {
    s.set_compaction_grace_for_test(GRACE);
}

/// `n` segments of one record each, txIds `<prefix><i>`.
fn segs(e: &Env, s: &mut Store, prefix: &str, n: usize) {
    for i in 0..n {
        let id = format!("{prefix}{i}");
        commit(s, &id, vec![asset(&format!("/m/{id}.mov"))]);
        assert_eq!(e.flush(s), 1, "one segment for {id}");
    }
}

fn compaction_dir(dir: &Path) -> PathBuf {
    dir.join(".finisher").join("compaction")
}

fn manifests(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(compaction_dir(dir))
        .map(|rd| rd.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    v.sort();
    v
}

fn packs(dir: &Path) -> Vec<Segment> {
    segments(dir)
        .into_iter()
        .filter(|s| s.2.header.pack)
        .map(|s| s.2)
        .collect()
}

fn originals(dir: &Path) -> Vec<PathBuf> {
    segments(dir)
        .into_iter()
        .filter(|s| !s.2.header.pack)
        .map(|s| s.0)
        .collect()
}

/// Every record in the folder's segments: `txHash → bytes`.
fn records(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    segments(dir)
        .iter()
        .flat_map(|s| s.2.records.clone())
        .map(|r| (format!("blake3:{}", blake3::hash(&r).to_hex()), r))
        .collect()
}

fn assert_verifies(r: &VerifyReport) {
    assert!(
        r.ok,
        "{:#?}",
        r.checks.iter().filter(|c| !c.ok).collect::<Vec<_>>()
    );
}

/// The grace period passes (heartbeats keep beating), then one poll.
fn after_grace(e: &Env, s: &mut Store) -> fin_store::CompactReport {
    let _bound = s.lease().map(|_| bind_main(s));
    e.advance_stepped(&tables(&[s]), GRACE.as_secs() + 1);
    e.poll(s).compact
}

/// A holder with 4 one-record segments whose compaction crashed after its pack: one pack
/// (recorded in the database), no manifest. The process "dies" and opens again.
fn crashed_before_the_manifest(e: &Env) -> Store {
    let mut a = e.create("a");
    segs(e, &mut a, "t", 4);
    a.fail_next_compaction_at(CompactFail::AfterPack);
    let err = fin_core::CoreError::from(a.compact(true).unwrap_err());
    assert_eq!(err.code, "TEST_FAULT");
    drop(a);
    assert_eq!(packs(&e.dir).len(), 1);
    assert!(manifests(&e.dir).is_empty());
    let mut a = e.open("a");
    // Leases are acquired on demand (U2 stage 3 Task 6): the holder takes `main` back as its
    // next write would.
    assert!(a.acquire_for_test(fin_store::MAIN));
    short_grace(&mut a);
    assert_eq!(a.read_only_for(MAIN), None);
    a
}

#[test]
fn a_pack_left_by_a_crash_before_the_manifest_is_deleted_after_the_grace() {
    let e = env();
    let mut a = crashed_before_the_manifest(&e);
    let expected = records(&e.dir);
    // A follower that imported the pack (it has a row of it).
    let mut g = e.open("g");
    assert_eq!(g.head(MAIN), 4);
    // The first poll notes the orphan; before its grace is over nothing goes.
    assert_eq!(e.poll(&mut a).compact.deleted, 0);
    {
        let _bound = bind_main(&a);
        e.advance_stepped(&tables(&[&a]), GRACE.as_secs() - 2);
    }
    assert_eq!(e.poll(&mut a).compact.deleted, 0);
    assert_eq!(packs(&e.dir).len(), 1);
    let r = after_grace(&e, &mut a);
    assert_eq!(r.deleted, 1, "{r:?}");
    assert!(packs(&e.dir).is_empty());
    assert_eq!(originals(&e.dir).len(), 4);
    assert_eq!(records(&e.dir), expected);
    assert!(manifests(&e.dir).is_empty());
    assert_verifies(&a.verify());
    // The follower's row of the deleted pack is not a missing segment.
    e.poll(&mut g);
    assert_eq!(g.head(MAIN), 4);
    assert_verifies(&g.verify());
    assert_eq!(e.open("h").head(MAIN), 4);
}

#[test]
fn a_follower_never_deletes_an_orphan_pack() {
    let e = env();
    let a = crashed_before_the_manifest(&e);
    let _bound = bind_main(&a);
    let mut g = e.open("g");
    short_grace(&mut g);
    for _ in 0..3 {
        e.advance_stepped(&tables(&[&a]), GRACE.as_secs() + 1);
        assert_eq!(e.poll(&mut g).compact.deleted, 0);
    }
    assert_eq!(packs(&e.dir).len(), 1);
    drop(_bound);
    drop(a);
}

#[test]
fn an_abandoned_manifest_is_removed_after_another_grace_and_then_its_pack() {
    let e = env();
    let mut a = e.create("a");
    short_grace(&mut a);
    segs(&e, &mut a, "t", 3);
    a.compact(true).unwrap();
    segs(&e, &mut a, "u", 1);
    let expected = records(&e.dir);
    let newest = originals(&e.dir).into_iter().last().unwrap();
    // Its manifest, replaced by one that also names a segment no pack replaces.
    let real = manifests(&e.dir).remove(0);
    let mut m: serde_json::Value = serde_json::from_slice(&fs::read(&real).unwrap()).unwrap();
    m["replaced"]
        .as_array_mut()
        .unwrap()
        .push(newest.file_name().unwrap().to_str().unwrap().into());
    fs::remove_file(&real).unwrap();
    let forged = compaction_dir(&e.dir).join(ManifestName::new().to_string());
    fs::write(&forged, serde_json::to_vec(&m).unwrap()).unwrap();
    e.poll(&mut a);
    let r = after_grace(&e, &mut a);
    assert_eq!(r.abandoned.len(), 1, "{r:?}");
    assert!(forged.exists());
    // Still abandoned when checked again one grace period later: the manifest goes, every
    // file it names stays.
    let r = after_grace(&e, &mut a);
    assert_eq!((r.deleted, r.finished.len()), (0, 0), "{r:?}");
    assert!(!forged.exists(), "{r:?}");
    assert_eq!(originals(&e.dir).len(), 4);
    assert_eq!(packs(&e.dir).len(), 1);
    let st = a.status();
    assert!(st.compaction.pending.is_empty(), "{:?}", st.compaction);
    assert!(!st.warnings.iter().any(|w| w.code == "COMPACTION_ABANDONED"));
    // Its pack is an orphan now: one grace period later it goes too.
    e.poll(&mut a);
    let r = after_grace(&e, &mut a);
    assert_eq!(r.deleted, 1, "{r:?}");
    assert!(packs(&e.dir).is_empty());
    assert_eq!(records(&e.dir), expected);
    assert_verifies(&a.verify());
    assert_eq!(e.open("g").head(MAIN), 4);
    // A restart does not bring the manifest back.
    drop(a);
    let mut a = e.open("a");
    e.poll(&mut a);
    assert!(a.compaction_status().pending.is_empty());
}

#[test]
fn a_manifest_of_another_project_is_never_removed() {
    let e = env();
    let mut a = e.create("a");
    short_grace(&mut a);
    segs(&e, &mut a, "t", 2);
    let s = segments(&e.dir);
    let name = |p: &Path| p.file_name().unwrap().to_str().unwrap().to_string();
    let m = serde_json::json!({
        "magic": "finisher-compaction", "formatVersion": 1, "minReaderVersion": 1,
        "projectId": "another", "writerId": "01jstalewriter000000000000", "epoch": 1,
        "branch": MAIN, "replaced": [name(&s[0].0)], "packs": [name(&s[1].0)],
        "snapshot": null, "createdMs": 0, "kind": "local",
    });
    fs::create_dir_all(compaction_dir(&e.dir)).unwrap();
    let path = compaction_dir(&e.dir).join(ManifestName::new().to_string());
    fs::write(&path, serde_json::to_vec(&m).unwrap()).unwrap();
    for _ in 0..3 {
        after_grace(&e, &mut a);
    }
    assert!(path.exists());
    assert_eq!(a.compaction_status().pending[0].state, "abandoned");
}

#[test]
fn a_live_compaction_is_not_touched() {
    let e = env();
    let mut a = e.create("a");
    short_grace(&mut a);
    segs(&e, &mut a, "t", 4);
    let expected = records(&e.dir);
    a.compact(true).unwrap();
    // The manifest is still on its way (a sync client delivers it after the pack): the pack
    // is an orphan for now, and nothing goes within the grace period.
    let real = manifests(&e.dir).remove(0);
    let away = e.root.join("in-transit.json");
    fs::rename(&real, &away).unwrap();
    assert_eq!(e.poll(&mut a).compact.deleted, 0);
    {
        let _bound = bind_main(&a);
        e.advance_stepped(&tables(&[&a]), GRACE.as_secs() - 2);
    }
    assert_eq!(e.poll(&mut a).compact.deleted, 0);
    assert_eq!(packs(&e.dir).len(), 1);
    // It arrives: the pack is named again, and phase 2 finishes as usual.
    fs::rename(&away, &real).unwrap();
    e.poll(&mut a);
    let r = after_grace(&e, &mut a);
    assert_eq!((r.finished.len(), r.deleted), (1, 4), "{r:?}");
    // A finished compaction's pack replaces segments that are gone: never an orphan.
    for _ in 0..3 {
        assert_eq!(after_grace(&e, &mut a).deleted, 0);
    }
    assert_eq!(packs(&e.dir).len(), 1);
    assert!(originals(&e.dir).is_empty());
    assert_eq!(records(&e.dir), expected);
    assert_verifies(&a.verify());
}

#[test]
fn a_manifest_that_cannot_be_read_keeps_every_orphan() {
    let e = env();
    let mut a = crashed_before_the_manifest(&e);
    // It may name the pack: nothing is deleted while it cannot be read.
    fs::create_dir_all(compaction_dir(&e.dir)).unwrap();
    let garbled = compaction_dir(&e.dir).join(ManifestName::new().to_string());
    fs::write(&garbled, b"{\"magic\":").unwrap();
    e.poll(&mut a);
    for _ in 0..3 {
        assert_eq!(after_grace(&e, &mut a).deleted, 0);
    }
    assert_eq!(packs(&e.dir).len(), 1);
    fs::remove_file(&garbled).unwrap();
    e.poll(&mut a);
    assert_eq!(after_grace(&e, &mut a).deleted, 1);
    assert!(packs(&e.dir).is_empty());
    assert_verifies(&a.verify());
}

fn poll_until_held(e: &Env, s: &mut Store) {
    let mut waited = 0;
    while held_epoch(s).is_none() || s.read_only_for(MAIN).is_some() {
        assert!(waited <= 120, "not writable: {:?}", s.read_only_for(MAIN));
        let _bound = s.lease().map(|_| bind_main(s));
        e.advance_stepped(&tables(&[s]), 2);
        waited += 2;
        e.poll(s);
        // Leases are acquired on demand (U2 stage 3 Task 6): try as a write would.
        s.acquire_for_test(fin_store::MAIN);
    }
}

/// Review of #48: a server that applied the range through the pack before its originals
/// were listed holds `segments` rows of the pack only (the originals add no records when
/// they arrive). Once it holds the lease and deletes the orphan pack, its next export still
/// finds a known segment ending right before it: the originals' rows go in before the pack
/// and its row go, so the chain is valid at every step, also when the process dies between
/// the file's delete and the row's.
#[test]
fn a_server_that_knew_only_the_pack_exports_after_deleting_it() {
    for crash in [false, true] {
        let e = env();
        let a = crashed_before_the_manifest(&e);
        let origs = originals(&e.dir);
        for o in &origs {
            fin_store::scan::hide_for_test(o);
        }
        let mut g = e.open("g");
        assert_eq!(g.head(MAIN), 4, "applied through the pack");
        for o in &origs {
            fin_store::scan::unhide_for_test(o);
        }
        e.poll(&mut g);
        a.lease().expect("holding").fail_heartbeats(u32::MAX);
        short_grace(&mut g);
        poll_until_held(&e, &mut g);
        e.poll(&mut g); // notes the orphan
        {
            let _bound = bind_main(&g);
            e.advance_stepped(&tables(&[&g]), GRACE.as_secs() + 1);
        }
        if crash {
            g.fail_next_compaction_at(CompactFail::AfterOrphanDelete);
            let err = fin_core::CoreError::from(g.compact(false).unwrap_err());
            assert_eq!(err.code, "TEST_FAULT");
            drop(g);
            g = e.open("g");
            poll_until_held(&e, &mut g);
        } else {
            assert_eq!(g.compact(false).unwrap().deleted, 1);
        }
        assert!(packs(&e.dir).is_empty(), "crash {crash}");
        commit(&mut g, "after", vec![asset("/m/after.mov")]);
        assert_eq!(
            e.flush(&mut g),
            1,
            "crash {crash}: {:?}",
            g.status().export_error
        );
        assert_verifies(&g.verify());
        let h = e.open("h");
        assert_eq!(h.head(MAIN), 5, "crash {crash}: a fresh reader follows");
        assert_verifies(&h.verify());
        drop(a);
    }
}

/// Review of #48: a manifest that arrives after its orphan pack was deleted (later than the
/// grace period) never sees its packs. A grace period after it was listed, with every
/// segment it replaces here, it is abandoned, then removed like any abandoned manifest, so
/// it no longer blocks phase 1 of its branch.
#[test]
fn a_manifest_arriving_after_its_pack_was_deleted_stops_blocking_the_branch() {
    let e = env();
    let mut a = e.create("a");
    short_grace(&mut a);
    segs(&e, &mut a, "t", 4);
    a.compact(true).unwrap();
    let real = manifests(&e.dir).remove(0);
    let away = e.root.join("late.json");
    fs::rename(&real, &away).unwrap();
    e.poll(&mut a);
    assert_eq!(after_grace(&e, &mut a).deleted, 1, "the orphan pack goes");
    assert!(packs(&e.dir).is_empty());
    // Very late, the manifest arrives: its pack is gone for good.
    fs::rename(&away, &real).unwrap();
    e.poll(&mut a);
    assert_eq!(a.compaction_status().pending[0].state, "arriving");
    assert!(
        a.compact(true).unwrap().manifests.is_empty(),
        "blocks phase 1"
    );
    let r = after_grace(&e, &mut a);
    assert!(r.deleted == 0 && r.finished.is_empty(), "{r:?}");
    let st = a.compaction_status();
    assert_eq!(st.pending[0].state, "abandoned", "{st:?}");
    assert!(
        st.pending[0]
            .reason
            .as_deref()
            .is_some_and(|w| w.contains("packs never arrived")),
        "{st:?}"
    );
    after_grace(&e, &mut a);
    assert!(
        manifests(&e.dir).is_empty(),
        "removed one grace period later"
    );
    assert_eq!(originals(&e.dir).len(), 4);
    // Phase 1 runs again, and the new compaction finishes.
    assert_eq!(a.compact(true).unwrap().manifests.len(), 1);
    e.poll(&mut a);
    let r = after_grace(&e, &mut a);
    assert_eq!((r.finished.len(), r.deleted), (1, 4), "{r:?}");
    assert_verifies(&a.verify());
}

/// #283: a manifest whose packs are here while its snapshot is still syncing, listed by a
/// server that did not write it, is arriving, not abandoned as "its packs never arrived".
/// Once the snapshot lands it finishes as any compaction does.
#[test]
fn a_manifest_whose_snapshot_is_still_syncing_is_not_abandoned() {
    let e = env();
    let mut a = e.create("a");
    segs(&e, &mut a, "t", 4);
    a.compact(true).unwrap();
    let snaps = e.dir.join(".finisher").join("snapshots").join(MAIN);
    let snap: Vec<PathBuf> = fs::read_dir(&snaps)
        .unwrap()
        .map(|d| d.unwrap().path())
        .collect();
    assert_eq!(snap.len(), 1, "{snap:?}");
    let away = e.root.join("syncing.fsnap");
    fs::rename(&snap[0], &away).unwrap();
    a.close().unwrap();
    // Another server takes the folder over and lists the manifest before its snapshot.
    let mut b = e.open("b");
    short_grace(&mut b);
    poll_until_held(&e, &mut b);
    for _ in 0..2 {
        let r = after_grace(&e, &mut b);
        assert!(
            r.skipped.is_none() && r.deleted == 0 && r.finished.is_empty(),
            "{r:?}"
        );
        let st = b.compaction_status();
        assert_eq!(st.pending[0].state, "arriving", "{st:?}");
        assert_eq!(st.pending[0].reason, None, "{st:?}");
    }
    assert_eq!(manifests(&e.dir).len(), 1);
    // The snapshot lands: the compaction finishes.
    fs::rename(&away, &snap[0]).unwrap();
    e.poll(&mut b);
    let mut finished = 0;
    for _ in 0..3 {
        let r = after_grace(&e, &mut b);
        finished += r.finished.len();
    }
    assert_eq!(finished, 1);
    assert_eq!(originals(&e.dir).len(), 0);
    assert_verifies(&b.verify());
}
