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
        self.reference_as("ref", name);
    }

    fn reference_as(&mut self, tx_id: &str, name: &str) {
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
                tx_id: tx_id.into(),
                author: "test".into(),
                branch: MAIN.into(),
                base_rev: self.store.head(MAIN),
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

// --- Own-placed mattes on storage that is not local (#363, owner decision 2026-11-26) ---

impl Fx {
    /// The matte hook's placement of `bytes` (`place_own_matte`): recorded, then placed.
    fn place_own(&mut self, bytes: &[u8]) -> (String, PathBuf) {
        let tmp = self.put(".job.tmp", bytes);
        let store = &self.store;
        let placed = matte_sweep::place_own_matte(
            &tmp,
            &self.assets(),
            |d| store.note_placed_matte(d).map_err(Into::into),
            |d| forget(store, d),
        )
        .unwrap();
        fs::remove_file(&tmp).ok();
        let path = self.assets().join(&placed.name);
        (placed.name, path)
    }

    /// The same project, reopened on storage the store takes for a sync folder.
    fn on_sync_storage(self) -> Fx {
        let Fx {
            _tmp,
            root,
            dir,
            store,
        } = self;
        store.close().unwrap();
        let file = dir.join("finisher.project.json");
        let mut v: Value = serde_json::from_slice(&read(&file)).unwrap();
        v["storageOverride"] = "sync:dropbox".into();
        fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
        let store = Store::open(&root.join("data"), &dir).unwrap();
        assert!(store.lease().is_some());
        Fx {
            _tmp,
            root,
            dir,
            store,
        }
    }
}

/// Drops `digest` from `store`'s record.
fn forget(store: &Store, digest: &str) -> Result<(), fin_core::CoreError> {
    store
        .forget_placed_mattes(&std::iter::once(digest.to_owned()).collect())
        .map_err(Into::into)
}

fn digest_of(name: &str) -> String {
    name["matte-".len()..name.len() - ".mp4".len()].to_owned()
}

#[test]
fn on_sync_storage_an_own_placed_orphan_is_removed() {
    let mut f = fx().on_sync_storage();
    let (name, path) = f.place_own(b"own matte");
    assert_eq!(
        name,
        format!("matte-{}.mp4", blake3::hash(b"own matte").to_hex())
    );
    assert!(f.store.placed_mattes().unwrap().contains(&digest_of(&name)));
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Swept, "{:?}", r.doubts);
    assert_eq!(r.removed.len(), 1);
    assert_eq!(r.removed[0].name, name);
    assert_eq!(r.unrecorded, 0);
    assert!(!fs::exists(&path).unwrap());
    // The removed file's entry goes with it.
    assert!(f.store.placed_mattes().unwrap().is_empty());
}

#[test]
fn on_sync_storage_an_unrecorded_matte_is_kept() {
    let mut f = fx().on_sync_storage();
    // Another machine's matte, synced ahead of the segment naming it.
    let theirs = f.put(&matte("theirs"), b"their matte");
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Kept);
    assert_eq!(r.doubts, vec!["storageNotLocal".to_owned()]);
    assert_eq!(r.unrecorded, 1);
    assert!(fs::exists(&theirs).unwrap());
    // Beside an own-placed orphan: only that one goes.
    let (name, own) = f.place_own(b"own matte");
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Swept);
    assert_eq!(r.removed.len(), 1);
    assert_eq!(r.removed[0].name, name);
    assert_eq!(r.unrecorded, 1);
    assert!(!fs::exists(&own).unwrap());
    assert!(fs::exists(&theirs).unwrap());
    let lines = f.lines();
    assert!(
        lines.iter().all(|l| l["name"] != matte("theirs").as_str()),
        "{lines:?}"
    );
}

#[test]
fn on_local_storage_the_record_changes_nothing() {
    let mut f = fx();
    let theirs = f.put(&matte("by hand"), b"x");
    let (_, own) = f.place_own(b"own matte");
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Swept);
    assert_eq!(r.removed.len(), 2);
    assert_eq!(r.unrecorded, 0);
    assert!(!fs::exists(&theirs).unwrap());
    assert!(!fs::exists(&own).unwrap());
    assert!(f.store.placed_mattes().unwrap().is_empty());
}

#[test]
fn an_own_placed_matte_a_committed_asset_add_names_is_kept() {
    let mut f = fx().on_sync_storage();
    let (name, path) = f.place_own(b"own matte");
    f.reference(&name);
    // The commit took its entry out of the record, in its own transaction.
    assert!(f.store.placed_mattes().unwrap().is_empty());
    let r = sweep(&mut f.store, 0).unwrap();
    assert!(r.removed.is_empty());
    assert!(fs::exists(&path).unwrap());
    // On local storage too: referenced.
    let mut f = fx();
    let (name, path) = f.place_own(b"own matte");
    f.reference(&name);
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!((r.outcome, r.referenced), (Outcome::Swept, 1));
    assert!(fs::exists(&path).unwrap());
}

#[test]
fn a_named_entry_left_in_the_record_is_dropped_by_a_sweep_and_its_file_kept() {
    let mut f = fx().on_sync_storage();
    let (name, path) = f.place_own(b"own matte");
    f.reference(&name);
    // Recorded again after its commit (a second job of the same bytes that did not commit).
    f.store.note_placed_matte(&digest_of(&name)).unwrap();
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!((r.outcome, r.referenced), (Outcome::Swept, 1));
    assert!(fs::exists(&path).unwrap());
    assert!(f.store.placed_mattes().unwrap().is_empty());
}

#[test]
fn the_record_is_written_before_the_file_appears() {
    let f = fx().on_sync_storage();
    let tmp = f.put(".job.tmp", b"own matte");
    let name = format!("matte-{}.mp4", blake3::hash(b"own matte").to_hex());
    let target = f.assets().join(&name);
    let store = &f.store;
    let placed = matte_sweep::place_own_matte(
        &tmp,
        &f.assets(),
        |d| {
            assert!(!fs::exists(&target).unwrap(), "recorded before it appears");
            store.note_placed_matte(d).map_err(Into::into)
        },
        |d| forget(store, d),
    )
    .unwrap();
    assert_eq!(placed.name, name);
    assert!(placed.created);
    assert!(fs::exists(&target).unwrap());
    fs::remove_file(&tmp).ok();
}

#[test]
fn a_crash_between_the_record_and_the_placement_leaves_only_a_harmless_entry() {
    let mut f = fx().on_sync_storage();
    let tmp = f.put(".job.tmp", b"own matte");
    let name = format!("matte-{}.mp4", blake3::hash(b"own matte").to_hex());
    let store = &f.store;
    // The record is durable; the process dies before the placement (here: the record's caller
    // fails after writing it).
    let e = matte_sweep::place_own_matte(
        &tmp,
        &f.assets(),
        |d| {
            store.note_placed_matte(d).unwrap();
            Err(fin_core::CoreError::new("INTERNAL", "crashed"))
        },
        |_| panic!("a crash forgets nothing"),
    )
    .unwrap_err();
    assert_eq!(e.code, "INTERNAL");
    fs::remove_file(&tmp).unwrap();
    assert!(
        !fs::exists(f.assets().join(&name)).unwrap(),
        "nothing placed"
    );
    assert!(f.store.placed_mattes().unwrap().contains(&digest_of(&name)));
    // Harmless: nothing to sweep, nothing removed.
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::None);
    assert!(r.removed.is_empty());
    // The next sweep that reads the log drops the entry of a file that is not there.
    let (other, _) = f.place_own(b"another own matte");
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.removed.len(), 1);
    assert_eq!(r.removed[0].name, other);
    assert!(f.store.placed_mattes().unwrap().is_empty());
    // A replayed hook records and places again, and its commit takes the entry out.
    let (again, path) = f.place_own(b"own matte");
    assert_eq!(again, name);
    f.reference(&again);
    assert!(f.store.placed_mattes().unwrap().is_empty());
    assert!(fs::exists(&path).unwrap());
}

#[test]
fn a_failed_record_places_nothing() {
    let f = fx().on_sync_storage();
    let tmp = f.put(".job.tmp", b"own matte");
    let e = matte_sweep::place_own_matte(
        &tmp,
        &f.assets(),
        |_| Err(fin_core::CoreError::new("DB_ERROR", "disk full")),
        |_| Ok(()),
    )
    .unwrap_err();
    assert_eq!(e.code, "DB_ERROR");
    let name = format!("matte-{}.mp4", blake3::hash(b"own matte").to_hex());
    assert!(!fs::exists(f.assets().join(name)).unwrap());
    assert!(fs::exists(&tmp).unwrap());
}

#[test]
fn every_other_doubt_still_keeps_own_placed_files() {
    // Younger than the minimum age.
    let mut f = fx().on_sync_storage();
    let (_, path) = f.place_own(b"own matte");
    let r = sweep(&mut f.store, 3600).unwrap();
    assert_eq!((r.outcome, r.young), (Outcome::None, 1));
    assert!(fs::exists(&path).unwrap());
    // A failing lease check.
    f.store.set_test_lease(1, false);
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Kept);
    assert!(r.doubts.iter().any(|d| d == "leaseCheck"), "{:?}", r.doubts);
    assert!(
        r.doubts.iter().any(|d| d == "storageNotLocal"),
        "{:?}",
        r.doubts
    );
    assert!(fs::exists(&path).unwrap());
    // The log's doubts, each written into this server's database: a broken sole-writer chain,
    // an incomplete salvage (a branch that could not be read), a gap in a branch's log.
    for (code, sql) in [
        (
            "otherWriter",
            "UPDATE meta SET value = 'broken' WHERE key = 'soleWriterEpoch'",
        ),
        (
            "salvageIncomplete",
            r#"INSERT INTO meta (key, value) VALUES ('salvageIncomplete', '[{"copy":"c.fdb","errors":["x"],"at":0}]')"#,
        ),
        ("logGap", "DELETE FROM txs WHERE tx_id = 'ref'"),
    ] {
        let mut f = fx().on_sync_storage();
        let (name, path) = f.place_own(b"own matte");
        if code == "logGap" {
            f.reference("other.mp4");
            f.reference_as("ref2", "other2.mp4");
            let db = rusqlite::Connection::open(f.store.db_path()).unwrap();
            db.execute(sql, []).unwrap();
        } else {
            let db = rusqlite::Connection::open(f.store.db_path()).unwrap();
            assert_eq!(db.execute(sql, []).unwrap(), 1, "{code}");
        }
        let r = sweep(&mut f.store, 0).unwrap();
        assert_eq!(r.outcome, Outcome::Kept, "{code}");
        assert!(r.doubts.iter().any(|d| d == code), "{code}: {:?}", r.doubts);
        assert!(fs::exists(&path).unwrap(), "{code}");
        assert!(f.store.placed_mattes().unwrap().contains(&digest_of(&name)));
    }
    // A chain never started: a database without it, opened on sync storage (which may not
    // start one).
    let f = fx();
    let db = rusqlite::Connection::open(f.store.db_path()).unwrap();
    db.execute("DELETE FROM meta WHERE key = 'soleWriterEpoch'", [])
        .unwrap();
    drop(db);
    let mut f = f.on_sync_storage();
    let (_, path) = f.place_own(b"own matte");
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.outcome, Outcome::Kept);
    assert!(
        r.doubts.iter().any(|d| d == "otherWriter"),
        "{:?}",
        r.doubts
    );
    assert!(fs::exists(&path).unwrap());
}

// --- A placement never records a file another machine wrote (#363 review) ---

#[test]
fn a_different_bytes_collision_fails_and_leaves_no_entry() {
    let mut f = fx().on_sync_storage();
    let name = format!("matte-{}.mp4", blake3::hash(b"own matte").to_hex());
    // Another file under our content name, holding other bytes.
    let other = f.put(&name, b"other bytes");
    let tmp = f.put(".job.tmp", b"own matte");
    let store = &f.store;
    let e = matte_sweep::place_own_matte(
        &tmp,
        &f.assets(),
        |d| store.note_placed_matte(d).map_err(Into::into),
        |d| forget(store, d),
    )
    .unwrap_err();
    assert_eq!(e.code, "CONFLICT");
    assert!(f.store.placed_mattes().unwrap().is_empty());
    assert_eq!(read(&other), b"other bytes");
    // The sweep on sync storage keeps it.
    fs::remove_file(&tmp).unwrap();
    let r = sweep(&mut f.store, 0).unwrap();
    assert!(r.removed.is_empty());
    assert!(fs::exists(&other).unwrap());
}

#[test]
fn a_collision_that_appears_after_the_record_fails_and_drops_the_new_entry() {
    let f = fx().on_sync_storage();
    let name = format!("matte-{}.mp4", blake3::hash(b"own matte").to_hex());
    let tmp = f.put(".job.tmp", b"own matte");
    let target = f.assets().join(&name);
    let store = &f.store;
    let e = matte_sweep::place_own_matte(
        &tmp,
        &f.assets(),
        |d| {
            let noted = store.note_placed_matte(d).map_err(Into::into);
            // Synced in between the record and the placement.
            fs::write(&target, b"other bytes").unwrap();
            noted
        },
        |d| forget(store, d),
    )
    .unwrap_err();
    assert_eq!(e.code, "CONFLICT");
    assert!(f.store.placed_mattes().unwrap().is_empty());
}

#[test]
fn a_failed_entry_removal_returns_the_placement_error_and_leaves_the_entry() {
    let f = fx().on_sync_storage();
    let name = format!("matte-{}.mp4", blake3::hash(b"own matte").to_hex());
    let tmp = f.put(".job.tmp", b"own matte");
    let target = f.assets().join(&name);
    let store = &f.store;
    let mut forgets = 0;
    let e = matte_sweep::place_own_matte(
        &tmp,
        &f.assets(),
        |d| {
            let noted = store.note_placed_matte(d).map_err(Into::into);
            fs::write(&target, b"other bytes").unwrap();
            noted
        },
        |_| {
            forgets += 1;
            Err(fin_core::CoreError::new("DB_ERROR", "disk full"))
        },
    )
    .unwrap_err();
    assert_eq!(
        e.code, "CONFLICT",
        "the placement's error, not the removal's"
    );
    assert_eq!(forgets, 1);
    assert!(f.store.placed_mattes().unwrap().contains(&digest_of(&name)));
}

#[test]
fn a_same_bytes_foreign_file_is_reused_but_never_recorded() {
    let mut f = fx().on_sync_storage();
    let name = format!("matte-{}.mp4", blake3::hash(b"own matte").to_hex());
    // Another machine's byte-identical matte, already here.
    let theirs = f.put(&name, b"own matte");
    let (placed, _) = f.place_own(b"own matte");
    assert_eq!(placed, name);
    assert!(f.store.placed_mattes().unwrap().is_empty());
    let r = sweep(&mut f.store, 0).unwrap();
    assert!(r.removed.is_empty());
    assert!(fs::exists(&theirs).unwrap());
    // One that arrives between the record and the placement: the new entry goes again.
    let f = fx().on_sync_storage();
    let tmp = f.put(".job.tmp", b"own matte");
    let target = f.assets().join(&name);
    let store = &f.store;
    let placed = matte_sweep::place_own_matte(
        &tmp,
        &f.assets(),
        |d| {
            let noted = store.note_placed_matte(d).map_err(Into::into);
            fs::write(&target, b"own matte").unwrap();
            noted
        },
        |d| forget(store, d),
    )
    .unwrap();
    assert!(!placed.created);
    assert!(f.store.placed_mattes().unwrap().is_empty());
}

#[test]
fn a_replay_reusing_our_own_recorded_orphan_keeps_its_entry() {
    let mut f = fx().on_sync_storage();
    let (name, path) = f.place_own(b"own matte");
    // The hook crashed before its commit; its replay places the same bytes again.
    let (again, _) = f.place_own(b"own matte");
    assert_eq!(again, name);
    assert!(f.store.placed_mattes().unwrap().contains(&digest_of(&name)));
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.removed.len(), 1);
    assert!(!fs::exists(&path).unwrap());
}

// --- Review 2 (#363) ---

#[test]
fn a_leftover_entry_never_claims_an_identical_file_that_arrives_before_the_placement() {
    let f = fx().on_sync_storage();
    let name = format!("matte-{}.mp4", blake3::hash(b"own matte").to_hex());
    // A crash after the record and before the placement left the entry.
    f.store.note_placed_matte(&digest_of(&name)).unwrap();
    let tmp = f.put(".job.tmp", b"own matte");
    let target = f.assets().join(&name);
    let store = &f.store;
    // The replay: another machine's identical file arrives after its existence check.
    let placed = matte_sweep::place_own_matte(
        &tmp,
        &f.assets(),
        |d| {
            fs::write(&target, b"own matte").unwrap();
            store.note_placed_matte(d).map_err(Into::into)
        },
        |d| forget(store, d),
    )
    .unwrap();
    assert!(!placed.created);
    assert!(f.store.placed_mattes().unwrap().is_empty());
}

#[test]
fn same_bytes_arriving_between_the_check_and_the_record_are_never_recorded() {
    let f = fx().on_sync_storage();
    let name = format!("matte-{}.mp4", blake3::hash(b"own matte").to_hex());
    let tmp = f.put(".job.tmp", b"own matte");
    let target = f.assets().join(&name);
    let store = &f.store;
    let placed = matte_sweep::place_own_matte(
        &tmp,
        &f.assets(),
        |d| {
            fs::write(&target, b"own matte").unwrap();
            store.note_placed_matte(d).map_err(Into::into)
        },
        |d| forget(store, d),
    )
    .unwrap();
    assert!(!placed.created);
    assert!(f.store.placed_mattes().unwrap().is_empty());
}

#[test]
fn an_undone_asset_add_whose_entry_was_dropped_keeps_its_file() {
    let mut f = fx().on_sync_storage();
    let (name, path) = f.place_own(b"own matte");
    f.reference(&name);
    assert!(f.store.placed_mattes().unwrap().is_empty());
    f.store
        .undo(fin_store::HistoryReq {
            tx_id: "u1".into(),
            author: "test".into(),
            stack: None,
            branch: MAIN.into(),
            dry_run: false,
            args_hash: None,
            to: None,
            after_seq: None,
        })
        .unwrap();
    let r = sweep(&mut f.store, 0).unwrap();
    assert!(r.removed.is_empty(), "{r:?}");
    assert!(fs::exists(&path).unwrap());
    // On local storage the undone record still names it.
    let mut f = fx();
    let (name, path) = f.place_own(b"own matte");
    f.reference(&name);
    f.store
        .undo(fin_store::HistoryReq {
            tx_id: "u1".into(),
            author: "test".into(),
            stack: None,
            branch: MAIN.into(),
            dry_run: false,
            args_hash: None,
            to: None,
            after_seq: None,
        })
        .unwrap();
    let r = sweep(&mut f.store, 0).unwrap();
    assert_eq!(r.referenced, 1);
    assert!(fs::exists(&path).unwrap());
}

#[test]
fn a_database_restored_from_before_a_commit_keeps_the_committed_matte() {
    let mut f = fx().on_sync_storage();
    let (name, path) = f.place_own(b"own matte");
    let db = f.store.db_path().to_path_buf();
    let backup = f.root.join("backup.fdb");
    // A backup with the entry and without the commit (VACUUM INTO: one consistent file).
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute("VACUUM INTO ?1", [backup.to_string_lossy()])
            .unwrap();
    }
    f.reference(&name);
    assert!(f.store.placed_mattes().unwrap().is_empty());
    let Fx {
        _tmp,
        root,
        dir,
        store,
    } = f;
    store.close().unwrap();
    // The restore: the old database back under the same server id.
    for ext in ["-wal", "-shm"] {
        let p = PathBuf::from(format!("{}{ext}", db.display()));
        if fs::exists(&p).unwrap() {
            fs::remove_file(&p).unwrap();
        }
    }
    fs::copy(&backup, &db).unwrap();
    let mut store = Store::open(&root.join("data"), &dir).unwrap();
    assert!(
        store.placed_mattes().unwrap().contains(&digest_of(&name)),
        "the restored record holds the old entry"
    );
    let r = sweep(&mut store, 0).unwrap();
    // The open imported the commit's segment from the folder: the log names the matte.
    assert_eq!((r.outcome, r.referenced), (Outcome::Swept, 1), "{r:?}");
    assert!(r.removed.is_empty(), "{r:?}");
    assert!(fs::exists(&path).unwrap());
    drop(_tmp);
}
