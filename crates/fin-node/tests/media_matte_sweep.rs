//! The orphan matte sweep (`src/media/matte_sweep_core.rs`, #363 phase 1) over a real store. The
//! crate is a napi `cdylib` with nothing to link natively, so this includes the napi-free module,
//! as `media_matte_stage.rs` does.

#![cfg(all(unix, feature = "test-hooks"))]

#[path = "../src/media/matte_sweep_core.rs"]
mod matte_sweep;

use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{AssetLocation, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::{MAIN, Store};
use matte_sweep::{KeptReason, Outcome, SweepPoint, SweepReport, sweep, sweep_with};
use serde_json::Value;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    root: PathBuf,
    dir: PathBuf,
    store: Store,
}

/// A fresh project whose database holds the whole log.
fn fx() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let dir = root.join("proj");
    let mut store = Store::create(
        &root.join("data"),
        &dir,
        "Demo",
        Rational::from_int(30),
        None,
    )
    .unwrap();
    assert_eq!(store.sweep_doubts().unwrap(), Vec::<&str>::new());
    Fx {
        _tmp: tmp,
        root,
        dir,
        store,
    }
}

fn digest(seed: &str) -> String {
    blake3::hash(seed.as_bytes()).to_hex().to_string()
}

fn matte(seed: &str) -> String {
    format!("matte-{}.mp4", digest(seed))
}

impl Fx {
    fn assets(&self) -> PathBuf {
        self.dir.join("assets")
    }

    /// Writes `assets/<name>` holding `bytes`; answers its path.
    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        fs::create_dir_all(self.assets()).unwrap();
        let p = self.assets().join(name);
        fs::write(&p, bytes).unwrap();
        p
    }

    fn journal(&self) -> PathBuf {
        self.store
            .db_path()
            .parent()
            .unwrap()
            .join("matte-sweep.jsonl")
    }

    fn lines(&self) -> Vec<Value> {
        read_lines(&self.journal())
    }

    fn reference(&mut self, name: &str) {
        let op = fin_core::AssetAdd::media(
            "$a",
            AssetLocation::project(format!("assets/{name}")),
            Rational::from_int(10),
            Some(VideoInfo {
                width: 64,
                height: 64,
                rate: Rational::from_int(30),
                display: None,
                rotation: None,
                pixel_aspect: None,
            }),
            None,
            format!("blake3:{}", "a".repeat(64)),
        );
        self.store
            .commit(Tx {
                tx_id: "ref".into(),
                author: "test".into(),
                branch: MAIN.into(),
                base_rev: 0,
                schema_version: SCHEMA_VERSION,
                args_hash: None,
                via: None,
                seen_rev: None,
                stack: None,
                subject: None,
                ops: vec![op.into()],
            })
            .unwrap();
    }
}

fn read_lines(path: &Path) -> Vec<Value> {
    if !fs::exists(path).unwrap() {
        return Vec::new();
    }
    let bytes = fin_store::fsio::read_uncached(path).unwrap();
    String::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn read(path: &Path) -> Vec<u8> {
    fin_store::fsio::read_uncached(path).unwrap()
}

fn kept(r: &SweepReport) -> Vec<(String, KeptReason)> {
    r.kept.iter().map(|k| (k.name.clone(), k.reason)).collect()
}

#[test]
fn old_unreferenced_matte_is_removed_after_its_intent_line() {
    let mut f = fx();
    let name = matte("a");
    let p = f.put(&name, b"matte bytes");
    let journal = f.journal();
    let mut seen = Vec::new();
    let r = sweep_with(&mut f.store, 0, &mut |_s, point, file| {
        if point == SweepPoint::BeforeUnlink {
            let lines = read_lines(&journal);
            let last = lines
                .last()
                .expect("the intent line is written before the unlink");
            assert_eq!(last["name"], file);
            assert_eq!(last["bytes"], 11);
            assert!(last.get("removed").is_none());
            assert!(fs::exists(f.dir.join("assets").join(file)).unwrap());
        }
        seen.push((point, file.to_owned()));
    })
    .unwrap();
    assert_eq!(r.outcome, Outcome::Swept);
    assert_eq!(r.candidates, 1);
    assert_eq!(r.removed.len(), 1);
    assert_eq!(r.removed[0].name, name);
    assert_eq!(r.removed[0].bytes, 11);
    assert!(r.kept.is_empty());
    assert!(!fs::exists(&p).unwrap());
    assert_eq!(
        seen,
        vec![
            (SweepPoint::BeforeLeaseCheck, name.clone()),
            (SweepPoint::BeforeUnlink, name.clone()),
        ]
    );
    let lines = f.lines();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["name"], name.as_str());
    assert!(lines[0]["records"].is_u64());
    assert!(lines[0]["quarantined"].is_u64());
    assert!(lines[0]["mtimeMs"].is_i64());
    assert_eq!(lines[1]["name"], name.as_str());
    assert_eq!(lines[1]["removed"], true);
    // The report's JSON shape.
    let json = serde_json::to_value(&r).unwrap();
    assert_eq!(json["outcome"], "swept");
    assert_eq!(json["removed"][0]["name"], name.as_str());
    assert!(json["removed"][0]["mtimeMs"].is_i64());
    for k in [
        "doubts",
        "candidates",
        "young",
        "referenced",
        "kept",
        "records",
        "quarantined",
    ] {
        assert!(json.get(k).is_some(), "{k}");
    }
}

#[test]
fn a_young_matte_stays() {
    let mut f = fx();
    let p = f.put(&matte("a"), b"x");
    let r = sweep(&mut f.store, 3600).unwrap();
    assert_eq!(r.outcome, Outcome::None);
    assert_eq!((r.candidates, r.young), (1, 1));
    assert!(fs::exists(&p).unwrap());
    assert!(f.lines().is_empty());
}

#[test]
fn a_referenced_matte_stays() {
    let mut f = fx();
    let name = matte("a");
    let p = f.put(&name, b"x");
    f.reference(&name);
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Swept);
    assert_eq!(r.referenced, 1);
    assert!(r.removed.is_empty());
    assert!(r.records >= 1);
    assert!(fs::exists(&p).unwrap());
    assert!(f.lines().is_empty());
}

#[test]
fn a_hard_linked_matte_stays() {
    let mut f = fx();
    let name = matte("a");
    let p = f.put(&name, b"x");
    fs::hard_link(&p, f.assets().join("other.bin")).unwrap();
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.candidates, 1);
    assert_eq!(kept(&r), vec![(name, KeptReason::Linked)]);
    assert!(r.removed.is_empty());
    assert!(fs::exists(&p).unwrap());
}

#[test]
fn links_and_other_names_are_not_candidates() {
    let mut f = fx();
    let target = f.root.join("outside.mp4");
    fs::write(&target, b"outside").unwrap();
    fs::create_dir_all(f.assets()).unwrap();
    let link = f.assets().join(matte("link"));
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let d = digest("b");
    let others = [
        format!("matte-{}.mp4", d.to_uppercase()),
        format!("matte-{d}.mov"),
        format!("matte-{}.mp4", &d[1..]),
        format!("matte-{d}0.mp4"),
        format!("Matte-{d}.mp4"),
        format!("matte-{d}.mp4.tmp"),
        format!("matte-{}g.mp4", &d[1..]),
    ];
    for o in &others {
        f.put(o, b"x");
    }
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::None);
    assert_eq!(r.candidates, 0);
    assert!(fs::exists(&link).unwrap());
    assert_eq!(read(&target), b"outside");
    for o in &others {
        assert!(fs::exists(f.assets().join(o)).unwrap(), "{o}");
    }
    assert!(f.lines().is_empty());
}

#[test]
fn an_assets_link_is_not_swept() {
    let mut f = fx();
    let real = f.root.join("real");
    fs::create_dir_all(&real).unwrap();
    let p = real.join(matte("a"));
    fs::write(&p, b"x").unwrap();
    std::os::unix::fs::symlink(&real, f.assets()).unwrap();
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::None);
    assert_eq!(r.candidates, 0);
    assert!(fs::exists(&p).unwrap());
}

#[test]
fn no_assets_folder_is_none() {
    let mut f = fx();
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::None);
    assert_eq!(r.candidates, 0);
    assert!(f.lines().is_empty());
}

#[test]
fn any_doubt_keeps_everything() {
    let mut f = fx();
    let p = f.put(&matte("a"), b"x");
    f.store.set_test_lease(1, false);
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Kept);
    assert!(r.doubts.iter().any(|d| d == "leaseCheck"), "{:?}", r.doubts);
    assert!(r.removed.is_empty());
    assert!(fs::exists(&p).unwrap());
    assert!(f.lines().is_empty());
}

#[test]
fn sync_storage_keeps_everything_and_says_so() {
    let f = fx();
    let (data, dir) = (f.root.join("data"), f.dir.clone());
    let p = f.put(&matte("a"), b"x");
    let Fx { _tmp, store, .. } = f;
    store.close().unwrap();
    let file = dir.join("finisher.project.json");
    let mut v: Value = serde_json::from_slice(&read(&file)).unwrap();
    v["storageOverride"] = "sync:dropbox".into();
    fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
    let mut store = Store::open(&data, &dir).unwrap();
    assert!(store.lease().is_some());
    let r = sweep(&mut store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Kept);
    assert!(
        r.doubts.iter().any(|d| d == "storageNotLocal"),
        "{:?}",
        r.doubts
    );
    assert!(fs::exists(&p).unwrap());
}

#[test]
fn a_lost_lease_mid_run_stops_the_sweep() {
    let mut f = fx();
    let (a, b) = (matte("a"), matte("b"));
    let (first, second) = if a < b { (a, b) } else { (b, a) };
    let p1 = f.put(&first, b"one");
    let p2 = f.put(&second, b"two");
    let mut checks = 0;
    let r = sweep_with(&mut f.store, 0, &mut |s, point, _| {
        if point == SweepPoint::BeforeLeaseCheck {
            checks += 1;
            if checks == 2 {
                s.set_test_lease(1, false);
            }
        }
    })
    .unwrap();
    assert_eq!(r.outcome, Outcome::Swept);
    assert_eq!(r.removed.len(), 1);
    assert_eq!(r.removed[0].name, first);
    assert_eq!(kept(&r), vec![(second.clone(), KeptReason::Fence)]);
    assert!(!fs::exists(&p1).unwrap());
    assert!(fs::exists(&p2).unwrap());
    let lines = f.lines();
    assert!(
        lines.iter().all(|l| l["name"] != second.as_str()),
        "{lines:?}"
    );
}

#[test]
fn a_matte_replaced_before_its_removal_stays() {
    let mut f = fx();
    let name = matte("a");
    let p = f.put(&name, b"old");
    let path = p.clone();
    let r = sweep_with(&mut f.store, 0, &mut |_, point, _| {
        if point == SweepPoint::BeforeLeaseCheck {
            fs::remove_file(&path).unwrap();
            fs::write(&path, b"a new, longer file").unwrap();
        }
    })
    .unwrap();
    assert_eq!(r.outcome, Outcome::Swept);
    assert!(r.removed.is_empty());
    assert_eq!(kept(&r), vec![(name, KeptReason::Changed)]);
    assert_eq!(read(&p), b"a new, longer file");
}

#[test]
fn the_probe_leaves_nothing_behind() {
    let mut f = fx();
    f.put(&matte("a"), b"x");
    sweep(&mut f.store, 3600).unwrap();
    // Listed by `ls -A` (the crate's lint keeps `read_dir` out): only the matte is left.
    let out = std::process::Command::new("ls")
        .arg("-A")
        .arg(f.assets())
        .output()
        .unwrap();
    assert!(out.status.success());
    let names: Vec<String> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(names, vec![matte("a")]);
}

#[test]
fn a_same_size_replacement_after_the_intent_line_stays_and_the_journal_says_so() {
    let mut f = fx();
    let name = matte("a");
    let p = f.put(&name, b"old bytes");
    let (path, tmp) = (p.clone(), f.assets().join("swap.tmp"));
    let r = sweep_with(&mut f.store, 0, &mut |_, point, _| {
        if point == SweepPoint::BeforeUnlink {
            // Another file of the same size renamed over it (a new inode, never a reused one).
            fs::write(&tmp, b"new bytes").unwrap();
            fs::rename(&tmp, &path).unwrap();
        }
    })
    .unwrap();
    assert_eq!(r.outcome, Outcome::Swept);
    assert!(r.removed.is_empty());
    assert_eq!(kept(&r), vec![(name.clone(), KeptReason::Changed)]);
    assert_eq!(read(&p), b"new bytes");
    let lines = f.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0]["name"], name.as_str());
    assert_eq!(lines[1]["name"], name.as_str());
    assert_eq!(lines[1]["kept"], "changed");
    assert!(lines[1].get("removed").is_none());
}

#[test]
fn an_unwritable_journal_keeps_the_file_and_stops() {
    let mut f = fx();
    let p1 = f.put(&matte("a"), b"one");
    let p2 = f.put(&matte("b"), b"two");
    fs::create_dir_all(f.journal()).unwrap();
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Swept);
    assert!(r.removed.is_empty());
    assert_eq!(r.kept.len(), 1, "{:?}", r.kept);
    assert_eq!(r.kept[0].reason, KeptReason::Io);
    assert!(fs::exists(&p1).unwrap());
    assert!(fs::exists(&p2).unwrap());
}

#[test]
fn an_unparsed_record_keeps_everything() {
    let mut f = fx();
    let p = f.put(&matte("a"), b"x");
    let db = rusqlite::Connection::open(f.store.db_path()).unwrap();
    db.execute(
        "INSERT INTO quarantine (tx_hash, branch, origin, reason, detail, record_bytes, \
         added_at, seen_at, current) VALUES ('h1', 'main', 'test', 'test', '', ?1, 0, 0, 0)",
        [br#"{"path":"\u00"#.as_slice()],
    )
    .unwrap();
    drop(db);
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Kept);
    assert_eq!(r.doubts, vec!["unparsedRecord".to_owned()]);
    assert_eq!(r.quarantined, 1);
    assert!(r.removed.is_empty());
    assert!(fs::exists(&p).unwrap());
    assert!(f.lines().is_empty());
}

#[test]
fn the_engine_call_refuses_an_age_below_the_floor() {
    assert_eq!(matte_sweep::MIN_AGE_FLOOR_S, 60);
    let e = matte_sweep::checked_min_age(59).unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
    assert_eq!(e.details["field"], "minAgeS");
    assert_eq!(e.details["min"], 60);
    assert_eq!(e.details["value"], 59);
    assert_eq!(matte_sweep::checked_min_age(60).unwrap(), 60);
    assert_eq!(matte_sweep::checked_min_age(86_400).unwrap(), 86_400);
}

#[test]
#[allow(clippy::disallowed_methods)] // the test's own temp folder, never a library path
fn a_leftover_probe_older_than_the_minimum_age_is_removed() {
    let mut f = fx();
    let probe = ".matte-sweep-0123456789abcdef.tmp";
    let p = f.put(probe, b"");
    // Not exactly a probe's name: never touched. The uppercase one is the probe itself where the
    // file system folds case (APFS, NTFS), so it is left out there (#363).
    let upper = ".matte-sweep-0123456789ABCDEF.tmp";
    let folds = fs::exists(f.assets().join(upper)).unwrap();
    let others: Vec<&str> = [
        upper,
        ".matte-sweep-0123456789abcde.tmp",
        ".matte-sweep-0123456789abcdef0.tmp",
        ".matte-sweep-0123456789abcdef.tmp.x",
        "x.matte-sweep-0123456789abcdef.tmp",
        "matte-sweep-0123456789abcdef.tmp",
    ]
    .into_iter()
    .filter(|o| !(folds && *o == upper))
    .collect();
    for o in &others {
        f.put(o, b"x");
    }
    // A link, a folder and a hard-linked file with a probe's name stay.
    let target = f.root.join("outside");
    fs::write(&target, b"outside").unwrap();
    let link = f.assets().join(".matte-sweep-fedcba9876543210.tmp");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let folder = f.assets().join(".matte-sweep-1111111111111111.tmp");
    fs::create_dir(&folder).unwrap();
    let linked = f.put(".matte-sweep-2222222222222222.tmp", b"");
    fs::hard_link(&linked, f.root.join("other-link")).unwrap();
    // Younger than the minimum age: stays.
    let r = sweep(&mut f.store, 3600).unwrap();
    assert_eq!(r.outcome, Outcome::None);
    assert!(fs::exists(&p).unwrap(), "young");
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::None, "not a matte: no report of it");
    assert_eq!(r.candidates, 0);
    assert!(!fs::exists(&p).unwrap(), "the leftover probe is removed");
    for o in &others {
        assert!(fs::exists(f.assets().join(o)).unwrap(), "{o}");
    }
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(read(&target), b"outside");
    assert!(folder.is_dir());
    assert!(fs::exists(&linked).unwrap());
    assert!(f.lines().is_empty());
    // Beside a matte the sweep removes, too.
    let p = f.put(probe, b"");
    let name = matte("a");
    f.put(&name, b"x");
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.removed.len(), 1);
    assert!(!fs::exists(&p).unwrap());
}
