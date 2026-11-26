//! A folder whose project file is below the version this code writes opens read-only
//! `OLD_LAYOUT` (sub-project 4 spec §4.9.5): reads, verify, `tx.get` and recovery's listing
//! work; writes and takeovers are refused; the store never takes the lease and never
//! rewrites the project file or anything under `.finisher/`.

mod integration_support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{CoreError, SCHEMA_VERSION};
use fin_store::project_file::{FORMAT_VERSION, MIN_READER_VERSION};
use fin_store::{MAIN, ReadOnlyReason, RecoverReq, TxStatus, read_project_file};
use integration_support::*;

const FIX: &str = "open it with the Finisher version that made it, or re-create the project";

/// Every file under `.finisher/`, by relative path, with its bytes.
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

/// A project made by this code, one record exported, then its file set to `edit`.
fn old_project(edit: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) -> Env {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    e.flush(&mut a);
    drop(a);
    edit_project_file(&e.dir, edit);
    e
}

fn version(v: u32) -> impl FnOnce(&mut serde_json::Map<String, serde_json::Value>) {
    move |f| {
        f.insert("formatVersion".into(), v.into());
        f.insert("minReaderVersion".into(), v.into());
    }
}

fn version_1(f: &mut serde_json::Map<String, serde_json::Value>) {
    version(1)(f);
}

/// U2 stage 2 (spec §4.9.5): project file 3/3, with `replicaOf` absent until sub-project 12
/// writes it, and read when present.
#[test]
fn new_projects_write_format_3() {
    assert_eq!((FORMAT_VERSION, MIN_READER_VERSION), (3, 3));
    let e = env();
    let a = e.create("a");
    drop(a);
    let f = read_project_file(&e.dir).unwrap();
    assert_eq!((f.format_version, f.min_reader_version), (Some(3), Some(3)));
    assert!(!f.is_old());
    assert_eq!(f.replica_of, None);
    let raw: serde_json::Value =
        serde_json::from_slice(&fs::read(e.dir.join("finisher.project.json")).unwrap()).unwrap();
    assert!(raw.get("replicaOf").is_none(), "not written");
    let hash = "ab".repeat(32);
    edit_project_file(&e.dir, |f| {
        f.insert("replicaOf".into(), hash.clone().into());
    });
    assert_eq!(read_project_file(&e.dir).unwrap().replica_of, Some(hash));
}

/// The project file and `.finisher/` stay byte-identical through opens by the server that
/// made the project and by another one, polls past the staleness window, refused writes and
/// takeovers; reads, verify, `tx.get` and recovery's listing work. Format 1 (before U2) and
/// format 2 (U2 stage 1, every folder made before stage 2) alike.
#[test]
fn versions_1_and_2_open_old_layout_and_touch_nothing() {
    for v in [1, 2] {
        old_layout_touches_nothing(v);
    }
}

fn old_layout_touches_nothing(v: u32) {
    let e = old_project(version(v));
    let file = fs::read(e.dir.join("finisher.project.json")).unwrap();
    let before = dot_files(&e.dir);
    for server in ["a", "b"] {
        let mut s = e.open(server);
        assert_eq!(s.read_only(), Some(ReadOnlyReason::OldLayout), "{server}");
        let st = s.status().read_only.unwrap();
        assert_eq!(
            (st.reason, st.fix.as_str()),
            (ReadOnlyReason::OldLayout, FIX)
        );
        assert_eq!(held_epoch(&s), None, "{server}");
        for _ in 0..4 {
            e.advance(20);
            e.poll(&mut s);
            assert_eq!(held_epoch(&s), None, "{server}");
        }
        let err = try_commit(&mut s, "t2", vec![asset("/m/b.mov")]).unwrap_err();
        assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
        assert_eq!(err.details["reason"], "OLD_LAYOUT");
        assert_eq!(err.fix.as_deref(), Some(FIX));
        for confirm in [false, true] {
            let t = CoreError::from(s.takeover(confirm).unwrap_err());
            assert_eq!(t.code, "LEASE_TAKEOVER_REFUSED", "{t:?}");
            assert_eq!(t.details["reason"], "OLD_LAYOUT");
            assert_eq!(t.fix.as_deref(), Some(FIX));
        }
        assert_eq!(s.snapshot(MAIN).unwrap().0, 1, "{server}: reads work");
        assert!(matches!(s.tx_status("t1").unwrap(), TxStatus::Committed(_)));
        assert!(s.verify().ok, "{server}: verify works");
        let empty = e.root.join(format!("empty-{server}"));
        fs::create_dir_all(&empty).unwrap();
        let listed = s
            .recover(RecoverReq {
                tx_id: String::new(),
                author: String::new(),
                create: None,
                import_dir: Some(empty),
                dismiss: None,
                dry_run: false,
            })
            .unwrap();
        assert!(listed.groups.is_empty());
        drop(s);
        assert_eq!(
            fs::read(e.dir.join("finisher.project.json")).unwrap(),
            file,
            "{server}: the project file is not rewritten"
        );
        assert!(
            dot_files(&e.dir) == before,
            "{server}: .finisher/ is byte-identical"
        );
    }
}

/// A sub-project 2 file (no version fields) is format 1: `OLD_LAYOUT` too.
#[test]
fn absent_version_fields_are_format_1() {
    let e = old_project(|f| {
        f.remove("formatVersion");
        f.remove("minReaderVersion");
    });
    let file = fs::read(e.dir.join("finisher.project.json")).unwrap();
    let mut s = e.open("b");
    assert_eq!(s.read_only(), Some(ReadOnlyReason::OldLayout));
    e.poll(&mut s);
    assert_eq!(held_epoch(&s), None);
    drop(s);
    assert_eq!(fs::read(e.dir.join("finisher.project.json")).unwrap(), file);
}

/// A newer `minReaderVersion` or `schemaVersion` wins over `OLD_LAYOUT`.
#[test]
fn newer_format_wins_over_old_layout() {
    let e = old_project(|f| {
        f.insert("formatVersion".into(), 1.into());
        f.insert("minReaderVersion".into(), (FORMAT_VERSION + 1).into());
    });
    let mut s = e.open("b");
    assert_eq!(s.read_only(), Some(ReadOnlyReason::NewerFormat));
    assert_eq!(refused(&mut s, "t2"), "NEWER_FORMAT");
    drop(s);
    let e = old_project(|f| {
        version_1(f);
        f.insert("schemaVersion".into(), (SCHEMA_VERSION + 1).into());
        f.remove("minSchemaVersion");
    });
    let s = e.open("b");
    assert_eq!(s.read_only(), Some(ReadOnlyReason::NewerFormat));
}

/// The project file turning old under a holder lets the lease go at the next poll.
#[test]
fn project_file_turning_old_lets_go_of_the_lease() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    e.flush(&mut a);
    assert!(held_epoch(&a).is_some());
    edit_project_file(&e.dir, version_1);
    e.poll(&mut a);
    assert_eq!(held_epoch(&a), None);
    assert_eq!(a.read_only(), Some(ReadOnlyReason::OldLayout));
    assert_eq!(refused(&mut a, "t2"), "OLD_LAYOUT");
}
