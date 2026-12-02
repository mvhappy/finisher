//! A project that needs a newer Finisher is followed without the lease (`crate::newer`): no
//! acquisition, renewal, takeover or probe touches `.finisher/`, and a lease held when the
//! project turns newer is let go.

use crate::integration_support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{CoreError, SCHEMA_VERSION};
use fin_store::ReadOnlyReason;
use integration_support::*;

/// Every file under `.finisher/` (segments included), by relative path, with its bytes.
fn dot_files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, at: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in fs::read_dir(at).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                out.insert(p.strip_prefix(root).unwrap().into(), fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    let dot = dir.join(".finisher");
    walk(&dot, &dot, &mut out);
    out
}

/// Each file's path below `.finisher/`, `/`-separated on every OS (#861: `\\` on Windows).
fn names(files: &BTreeMap<PathBuf, Vec<u8>>) -> Vec<String> {
    files
        .keys()
        .map(|p| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect()
}

fn bump_schema(dir: &Path, v: u32) {
    edit_project_file(dir, |f| {
        f.insert("schemaVersion".into(), v.into());
        // Breaking: no floor this code meets (it writes one only below its version: 9 at 10).
        f.remove("minSchemaVersion");
    });
}

fn refused_takeover(e: CoreError) {
    assert_eq!(e.code, "LEASE_TAKEOVER_REFUSED", "{e:?}");
    assert_eq!(e.details["reason"], "NEWER_FORMAT");
    assert!(
        e.fix
            .as_deref()
            .is_some_and(|f| f.contains("update Finisher"))
    );
}

/// A newer project file: the open, many polls past the staleness window (the server's own
/// stopped lease, which it would re-take at once, and another server's, which it would take
/// over) and takeovers leave `.finisher/` byte-identical: no claim, no lease record write
/// (`leases/main.json`), no beat, no probe file.
#[test]
fn newer_project_file_never_touches_the_lease() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    e.flush(&mut a);
    drop(a);
    bump_schema(&e.dir, SCHEMA_VERSION + 1);
    let before = dot_files(&e.dir);
    assert!(
        names(&before).iter().any(|n| n == "leases/main.json"),
        "{:?}",
        names(&before)
    );

    for server in ["a", "b"] {
        let mut s = e.open(server);
        assert_eq!(s.read_only(), Some(ReadOnlyReason::NewerFormat), "{server}");
        assert_eq!(held_epoch(&s), None, "{server}");
        for _ in 0..4 {
            e.advance(20);
            e.poll(&mut s);
            assert_eq!(held_epoch(&s), None, "{server}");
        }
        refused_takeover(CoreError::from(s.takeover(false).unwrap_err()));
        refused_takeover(CoreError::from(s.takeover(true).unwrap_err()));
        assert_eq!(refused(&mut s, "t2"), "NEWER_FORMAT");
        assert_eq!(s.snapshot(fin_store::MAIN).unwrap().0, 1, "reads work");
        drop(s);
        let after = dot_files(&e.dir);
        assert_eq!(names(&after), names(&before), "{server}: no file added");
        assert!(after == before, "{server}: .finisher/ is byte-identical");
    }
}

/// The project file turns newer while this server holds the lease: the next poll lets it go
/// (no more heartbeats or probes), and once the file is back to our version the server
/// acquires again, at a fresh epoch.
/// Waits (real time, up to 5 s) until `table` holds no lease: a lease let go was released by
/// its step 5 (U2 stage 3 Task 5a: the store's lease is `main`'s branch lease).
fn emptied(table: &fin_store::lease::scheduler::Handle) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while table.held() > 0 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(table.held(), 0, "the lease let go left its table");
}

#[test]
fn project_file_turning_newer_lets_go_of_the_lease() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    e.flush(&mut a);
    let epoch = held_epoch(&a).unwrap();
    let table = a.lease().expect("holding").scheduler().clone();
    bump_schema(&e.dir, SCHEMA_VERSION + 1);
    e.poll(&mut a);
    assert_eq!(held_epoch(&a), None);
    assert_eq!(a.read_only(), Some(ReadOnlyReason::NewerFormat));
    // Let go: its table writes its release, then stops beating; nothing under `.finisher/`
    // changes from there on.
    emptied(&table);
    let let_go = dot_files(&e.dir);
    for _ in 0..4 {
        e.advance(20);
        e.poll(&mut a);
    }
    assert!(dot_files(&e.dir) == let_go, "no heartbeat, claim or probe");
    refused_takeover(CoreError::from(a.takeover(true).unwrap_err()));

    bump_schema(&e.dir, SCHEMA_VERSION);
    e.poll_try(&mut a);
    assert!(
        held_epoch(&a).is_some_and(|n| n > epoch),
        "re-acquired at a fresh epoch"
    );
    assert_eq!(a.read_only(), None);
}

/// A segment that needs a newer Finisher arrives while this server holds the lease: the
/// import pass lets the lease go, and later polls neither renew nor retry it.
#[test]
fn newer_segment_lets_go_of_the_lease() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    e.flush(&mut a);
    assert!(held_epoch(&a).is_some());
    let (_, _, seg) = segments(&e.dir).remove(0);
    let mut h = seg.header.clone();
    (h.first_seq, h.last_seq) = (2, 2);
    h.prev_segment_hash = Some(seg.hash.clone());
    // One past what this Finisher reads (`READER_VERSION`).
    let newer = fin_store::segment::READER_VERSION + 1;
    (h.format_version, h.min_reader_version) = (newer, newer);
    let (bytes, hash) = fin_store::segment::encode(&h, &[b"{\"future\":true}".as_slice()]);
    let name =
        fin_store::names::SegmentName::new(1, 2, 2, fin_store::names::hash12(&hash).unwrap())
            .unwrap();
    fs::write(seg_dir(&e.dir).join(name.to_string()), bytes).unwrap();
    let table = a.lease().expect("holding").scheduler().clone();
    e.poll(&mut a);
    assert_eq!(held_epoch(&a), None);
    assert_eq!(a.read_only(), Some(ReadOnlyReason::NewerFormat));
    emptied(&table);
    let let_go = dot_files(&e.dir);
    for _ in 0..4 {
        e.advance(20);
        e.poll(&mut a);
        assert_eq!(held_epoch(&a), None);
    }
    assert!(dot_files(&e.dir) == let_go, "no heartbeat, claim or probe");
    refused_takeover(CoreError::from(a.takeover(true).unwrap_err()));
}

/// U2 stage 3 (spec §4.9.5): a stage-2 build (project file 3) meets the project file this
/// build writes as `NEWER_FORMAT`, so it follows the folder and never takes its root
/// `lease.json` beside a branch lease. Checked on the project file this build writes with a copy
/// of stage 2's rule (`ProjectFile::is_newer` at its `FORMAT_VERSION` 3: `minReaderVersion > 3`;
/// format 4 adds no field), and a `NEWER_FORMAT` project is never leased (`newer.rs`, as this
/// file's other tests show).
#[test]
fn a_stage_2_build_meets_project_file_4_as_newer() {
    const STAGE_2_FORMAT_VERSION: u64 = 3;
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    e.flush(&mut a);
    drop(a);
    let bytes = fs::read(e.dir.join("finisher.project.json")).unwrap();
    let raw: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let min_reader = raw["minReaderVersion"].as_u64().expect("written");
    assert_eq!(
        (raw["formatVersion"].as_u64(), min_reader),
        (Some(4), 4),
        "{raw}"
    );
    assert!(
        min_reader > STAGE_2_FORMAT_VERSION,
        "a stage-2 build would open it writable and take the root lease.json"
    );
    // The same bytes as this build reads them: current, not newer, not old.
    let f = fin_store::read_project_file(&e.dir).unwrap();
    assert!(!f.is_newer() && !f.is_old());
    let names = names(&dot_files(&e.dir));
    assert!(names.iter().any(|n| n == "leases/main.json"), "{names:?}");
    assert!(!names.iter().any(|n| n == "lease.json"), "{names:?}");
}
