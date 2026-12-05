//! Finishing an upload into the project's `sources/` (`src/ingest/finish.rs`, plan
//! 2026-11-28-remote-ingest Task 3): the whole hash checked against the declared one, the
//! staging moved (same volume) or copied, the session ended or kept for its discard. The crate is
//! a napi `cdylib` with nothing to link natively, so this includes the napi-free modules, as
//! `ingest_staging.rs` does. The placement's own rows are fin-probe's `tests/ingest_place.rs`.

// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]
#![allow(dead_code)]

#[path = "../src/ingest/staging.rs"]
mod staging;

#[path = "../src/ingest/finish.rs"]
mod finish;

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use fin_probe::create::{FolderId, folder_id};
use finish::Finish;
use staging::Sessions;

/// An MP4 head (`ftyp isom`) and then `n - 24` bytes of a fixed pseudo-random pattern.
fn media(n: usize) -> Vec<u8> {
    let mut v = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomiso2".to_vec();
    let mut x: u32 = 0x9e37_79b9;
    while v.len() < n {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        v.push((x >> 24) as u8);
    }
    v.truncate(n);
    v
}

fn hash_of(b: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(b).to_hex())
}

fn open_dir(p: &Path) -> File {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(p)
            .unwrap()
    }
    #[cfg(not(windows))]
    File::open(p).unwrap()
}

/// A staging root (owner-only, as `finisherd` makes it) and a project folder.
struct Fixture {
    _tmp: tempfile::TempDir,
    _stage_tmp: Option<tempfile::TempDir>,
    stage: PathBuf,
    root: PathBuf,
    expect: FolderId,
    s: Sessions,
}

fn fixture_in(stage_base: Option<tempfile::TempDir>) -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(tmp.path()).unwrap();
    let stage = stage_base
        .as_ref()
        .map_or_else(|| base.join("stage"), |t| t.path().join("stage"));
    fin_registry::private::create_dir(&stage).unwrap();
    let root = base.join("project");
    fs::create_dir(&root).unwrap();
    let expect = folder_id(&open_dir(&root)).unwrap();
    Fixture {
        _tmp: tmp,
        _stage_tmp: stage_base,
        stage,
        root,
        expect,
        s: Sessions::default(),
    }
}

fn fixture() -> Fixture {
    fixture_in(None)
}

impl Fixture {
    /// Opens `id` and uploads `bytes` whole, in 64 KiB chunks.
    fn upload(&self, id: &str, bytes: &[u8]) {
        self.s.open(&self.stage, id, bytes.len() as u64).unwrap();
        let mut at = 0;
        while at < bytes.len() {
            let len = (bytes.len() - at).min(64 << 10);
            let body = &bytes[at..at + len];
            let mut w = self
                .s
                .write(id, at as u64, len as u64, &hash_of(body))
                .unwrap();
            w.push(body).unwrap();
            w.end().unwrap();
            at += len;
        }
    }

    fn finish(
        &self,
        id: &str,
        expected: &str,
        temp: &str,
    ) -> Result<fin_probe::ingest_place::Placed, fin_core::CoreError> {
        finish::finish(
            &self.s,
            &Finish {
                dir: &self.stage,
                session: id,
                expected,
                project_root: &self.root,
                expect: self.expect,
                name: "clip.mp4",
                temp,
            },
        )
    }

    fn data(&self, id: &str) -> PathBuf {
        self.stage.join(id).join("data")
    }

    fn listed(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.root.join("sources"))
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }
}

const TEMP: &str = ".~fin-01JDZ8X9Q00000000000000000.tmp";
const TEMP2: &str = ".~fin-01JDZ8X9Q00000000000000001.tmp";

#[test]
fn finish_places_and_ends_the_session() {
    let f = fixture();
    let bytes = media(300_000);
    f.upload("s1", &bytes);
    let placed = f.finish("s1", &hash_of(&bytes), TEMP).unwrap();
    let name = format!("clip-{}.mp4", &blake3::hash(&bytes).to_hex()[..16]);
    assert_eq!(placed.name, name);
    assert!(placed.created && placed.moved);
    assert_eq!(placed.content_hash, hash_of(&bytes));
    assert_eq!(fs::read(f.root.join("sources").join(&name)).unwrap(), bytes);
    assert_eq!(f.listed(), vec![name]);
    assert!(
        !f.stage.join("s1").exists(),
        "the staging folder is removed"
    );
    assert_eq!(f.s.digest("s1").unwrap_err().code, "INGEST_NOT_FOUND");
}

#[test]
fn hash_mismatch_refused_staging_kept_for_discard() {
    let f = fixture();
    let bytes = media(5000);
    f.upload("s1", &bytes);
    let other = hash_of(b"other");
    let e = f.finish("s1", &other, TEMP).unwrap_err();
    assert_eq!(e.code, "INGEST_HASH_MISMATCH");
    assert_eq!(e.details["expected"], other);
    assert_eq!(e.details["actual"], hash_of(&bytes));
    assert_eq!(
        fs::read(f.data("s1")).unwrap(),
        bytes,
        "the staging is kept"
    );
    assert!(f.listed().is_empty());
    f.s.discard(&f.stage, "s1").unwrap();
    assert!(!f.stage.join("s1").exists());
}

#[test]
fn incomplete_upload_refused() {
    let f = fixture();
    let bytes = media(5000);
    f.s.open(&f.stage, "s1", 10_000).unwrap();
    let mut w = f.s.write("s1", 0, 5000, &hash_of(&bytes)).unwrap();
    w.push(&bytes).unwrap();
    w.end().unwrap();
    let e = f.finish("s1", &hash_of(&bytes), TEMP).unwrap_err();
    assert_eq!(e.code, "INGEST_OFFSET");
    assert_eq!(e.details["expected"], 5000);
    assert_eq!(
        f.s.digest("s1").unwrap().offset,
        5000,
        "still open, untouched"
    );
}

#[test]
fn refusal_before_the_move_keeps_the_session() {
    let f = fixture();
    let bytes = media(5000);
    f.upload("s1", &bytes);
    fs::write(f.root.join("sources"), b"a file").unwrap();
    let e = f.finish("s1", &hash_of(&bytes), TEMP).unwrap_err();
    assert_eq!(e.code, "INGEST_PLACE_REFUSED");
    assert_eq!(e.details["reason"], "notAFolder");
    assert_eq!(fs::read(f.data("s1")).unwrap(), bytes);
    // Not poisoned: once `sources` is a folder the finish goes through.
    fs::remove_file(f.root.join("sources")).unwrap();
    assert!(f.finish("s1", &hash_of(&bytes), TEMP2).unwrap().created);
}

#[test]
fn refusal_after_the_move_poisons_and_cleans_up() {
    let f = fixture();
    let bytes = media(5000);
    f.upload("s1", &bytes);
    let h = blake3::hash(&bytes).to_hex();
    let src = f.root.join("sources");
    fs::create_dir(&src).unwrap();
    fs::write(src.join(format!("clip-{}.mp4", &h[..16])), b"other").unwrap();
    fs::write(src.join(format!("clip-{h}.mp4")), b"other too").unwrap();
    let e = f.finish("s1", &hash_of(&bytes), TEMP).unwrap_err();
    assert_eq!(e.details["reason"], "name");
    assert_eq!(f.listed().len(), 2, "the temporary is removed");
    assert_eq!(f.s.digest("s1").unwrap_err().details["reason"], "poisoned");
    f.s.discard(&f.stage, "s1").unwrap();
    assert!(!f.stage.join("s1").exists());
}

/// Review 2, #1: where the POSIX-semantics delete is unavailable (Windows' classic
/// delete-on-last-close, forced here by a hook; no effect elsewhere), a poisoned finish closes
/// the staging handle, so the moved temporary's removal completes.
#[test]
fn refusal_after_the_move_cleans_up_with_the_classic_delete() {
    let f = fixture();
    let bytes = media(5000);
    f.upload("s1", &bytes);
    let h = blake3::hash(&bytes).to_hex();
    let src = f.root.join("sources");
    fs::create_dir(&src).unwrap();
    fs::write(src.join(format!("clip-{}.mp4", &h[..16])), b"other").unwrap();
    fs::write(src.join(format!("clip-{h}.mp4")), b"other too").unwrap();
    fin_probe::ingest_place::hooks::classic_delete(u32::MAX);
    let e = f.finish("s1", &hash_of(&bytes), TEMP);
    fin_probe::ingest_place::hooks::classic_delete(0);
    assert_eq!(e.unwrap_err().details["reason"], "name");
    assert_eq!(f.listed().len(), 2, "the temporary is removed");
    f.s.discard(&f.stage, "s1").unwrap();
    assert!(!f.stage.join("s1").exists());
}

#[cfg(unix)]
#[test]
fn same_volume_moves_no_copy() {
    use std::os::unix::fs::MetadataExt;
    let f = fixture();
    let bytes = media(200_000);
    f.upload("s1", &bytes);
    let ino = fs::metadata(f.data("s1")).unwrap().ino();
    let placed = f.finish("s1", &hash_of(&bytes), TEMP).unwrap();
    let meta = fs::metadata(f.root.join("sources").join(&placed.name)).unwrap();
    assert!(placed.moved);
    assert_eq!((meta.ino(), meta.nlink()), (ino, 1));
}

/// A tmpfs staging root where the host has one; else skipped with a notice.
#[cfg(target_os = "linux")]
#[test]
fn cross_volume_copy() {
    let Ok(shm) = tempfile::tempdir_in("/dev/shm") else {
        eprintln!("cross_volume_copy: no /dev/shm here, skipped");
        return;
    };
    let f = fixture_in(Some(shm));
    {
        use std::os::unix::fs::MetadataExt;
        if fs::metadata(&f.stage).unwrap().dev() == fs::metadata(&f.root).unwrap().dev() {
            eprintln!("SKIP: the temp folder is on the tmpfs too, no second volume here");
            return;
        }
    }
    let bytes = media(200_000);
    f.upload("s1", &bytes);
    let placed = f.finish("s1", &hash_of(&bytes), TEMP).unwrap();
    assert!(!placed.moved && placed.created);
    assert_eq!(
        fs::read(f.root.join("sources").join(&placed.name)).unwrap(),
        bytes
    );
    assert!(
        !f.stage.join("s1").exists(),
        "the staging is removed after the copy"
    );
    assert_eq!(f.listed(), vec![placed.name]);
}

#[test]
fn temp_name_is_fin_tmp_and_gone_after() {
    let f = fixture();
    let bytes = media(5000);
    f.upload("s1", &bytes);
    let e = f.finish("s1", &hash_of(&bytes), "upload.tmp").unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
    let placed = f.finish("s1", &hash_of(&bytes), TEMP).unwrap();
    assert_eq!(f.listed(), vec![placed.name]);
}

#[test]
fn fp2_matches_probe() {
    let f = fixture();
    let bytes = media(400_000);
    f.upload("s1", &bytes);
    let placed = f.finish("s1", &hash_of(&bytes), TEMP).unwrap();
    assert_eq!(
        placed.fingerprint,
        fin_probe::fingerprint(&f.root.join("sources").join(&placed.name)).unwrap()
    );
}

#[test]
fn placed_name_refuses_a_bad_name_or_hash() {
    let bytes = media(100);
    let name = finish::placed_name("відео.mp4", &hash_of(&bytes)).unwrap();
    assert_eq!(
        name,
        format!("_____-{}.mp4", &blake3::hash(&bytes).to_hex()[..16])
    );
    let e = finish::placed_name("", &hash_of(&bytes)).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("INGEST_PLACE_REFUSED", &"name".into())
    );
    let e = finish::placed_name("a.mp4", "blake3:XYZ").unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
}

impl Fixture {
    fn recover(
        &self,
        expected: &str,
    ) -> Result<fin_probe::ingest_place::Placed, fin_core::CoreError> {
        finish::recover(&self.root, self.expect, expected, "clip.mp4", TEMP)
    }

    /// The state a finish cut off after its same-volume move leaves: the bytes as the temporary.
    fn left(&self, bytes: &[u8]) {
        fs::create_dir_all(self.root.join("sources")).unwrap();
        fs::write(self.root.join("sources").join(TEMP), bytes).unwrap();
    }
}

#[test]
fn recover_places_the_left_temporary() {
    let f = fixture();
    let bytes = media(300_000);
    f.left(&bytes);
    let placed = f.recover(&hash_of(&bytes)).unwrap();
    let name = format!("clip-{}.mp4", &blake3::hash(&bytes).to_hex()[..16]);
    assert_eq!(
        (placed.name.as_str(), placed.created),
        (name.as_str(), true)
    );
    assert_eq!(placed.content_hash, hash_of(&bytes));
    assert_eq!(placed.bytes, bytes.len() as u64);
    assert_eq!(f.listed(), vec![name.clone()]);
    assert_eq!(fs::read(f.root.join("sources").join(&name)).unwrap(), bytes);
    // Run again (cut off after the place, before its row moved on): the placed file answers.
    let again = f.recover(&hash_of(&bytes)).unwrap();
    assert_eq!(
        (again.name, again.created, again.fingerprint),
        (name.clone(), false, placed.fingerprint)
    );
    assert_eq!(f.listed(), vec![name]);
}

#[test]
fn recover_with_nothing_left_is_not_found() {
    let f = fixture();
    let bytes = media(5000);
    // No `sources` at all: none is made.
    assert_eq!(
        f.recover(&hash_of(&bytes)).unwrap_err().code,
        "INGEST_NOT_FOUND"
    );
    assert!(!f.root.join("sources").exists());
    // A `sources` holding other bytes under the content name.
    fs::create_dir(f.root.join("sources")).unwrap();
    let name = format!("clip-{}.mp4", &blake3::hash(&bytes).to_hex()[..16]);
    fs::write(f.root.join("sources").join(&name), media(4000)).unwrap();
    assert_eq!(
        f.recover(&hash_of(&bytes)).unwrap_err().code,
        "INGEST_NOT_FOUND"
    );
}

#[test]
fn recover_hash_mismatch_removes_the_temporary() {
    let f = fixture();
    let bytes = media(5000);
    f.left(&bytes[..4000]);
    let e = f.recover(&hash_of(&bytes)).unwrap_err();
    assert_eq!(e.code, "INGEST_HASH_MISMATCH");
    assert_eq!(e.details["actual"], hash_of(&bytes[..4000]));
    assert_eq!(f.listed(), Vec::<String>::new());
}

#[test]
fn recover_unsupported_type_removes_the_temporary() {
    let f = fixture();
    let elf = b"\x7fELF\x02\x01\x01\x00rest of a binary".to_vec();
    f.left(&elf);
    assert_eq!(
        f.recover(&hash_of(&elf)).unwrap_err().code,
        "ASSET_TYPE_UNSUPPORTED"
    );
    assert_eq!(f.listed(), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn recover_never_follows_a_link_at_the_temporary() {
    let f = fixture();
    let bytes = media(5000);
    let victim = f.root.join("victim.mp4");
    fs::write(&victim, &bytes).unwrap();
    fs::create_dir(f.root.join("sources")).unwrap();
    std::os::unix::fs::symlink(&victim, f.root.join("sources").join(TEMP)).unwrap();
    assert_eq!(
        f.recover(&hash_of(&bytes)).unwrap_err().code,
        "INGEST_NOT_FOUND"
    );
    assert_eq!(fs::read(&victim).unwrap(), bytes);
    assert_eq!(f.listed(), vec![TEMP.to_string()]);
}

#[test]
fn recover_refuses_a_moved_root() {
    let f = fixture();
    let bytes = media(5000);
    f.left(&bytes);
    let other = fixture();
    let e = finish::recover(&f.root, other.expect, &hash_of(&bytes), "clip.mp4", TEMP).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.details["reason"].as_str()),
        ("INGEST_PLACE_REFUSED", Some("rootMoved"))
    );
    assert_eq!(f.listed(), vec![TEMP.to_string()]);
}

#[test]
fn placed_answer_carries_the_files_stat() {
    let f = fixture();
    let bytes = media(5000);
    f.upload("s1", &bytes);
    let placed = f.finish("s1", &hash_of(&bytes), TEMP).unwrap();
    let file = File::open(f.root.join("sources").join(&placed.name)).unwrap();
    assert_eq!(placed.id, folder_id(&file).unwrap());
    let mtime = fs::metadata(f.root.join("sources").join(&placed.name))
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    assert_eq!(placed.mtime_ns as u128, mtime);
}

#[test]
fn remove_placed_takes_back_only_its_own_file() {
    let f = fixture();
    let bytes = media(5000);
    f.upload("s1", &bytes);
    let placed = f.finish("s1", &hash_of(&bytes), TEMP).unwrap();
    // Another file under the name now: it stays. It is written beside the placed file and
    // renamed over it, so the placed file's inode is still in use when the other one is made
    // (removing first lets the filesystem hand the freed inode straight back: same id).
    let path = f.root.join("sources").join(&placed.name);
    let other_path = f.root.join("sources").join("other.part");
    fs::write(&other_path, &bytes).unwrap();
    fs::rename(&other_path, &path).unwrap();
    assert_ne!(
        folder_id(&File::open(&path).unwrap()).unwrap(),
        placed.id,
        "another file is under the name"
    );
    assert!(!finish::remove_placed(&f.root, f.expect, &placed.name, placed.id).unwrap());
    assert!(path.exists());
    // Its own file: removed.
    let id = folder_id(&File::open(&path).unwrap()).unwrap();
    assert!(finish::remove_placed(&f.root, f.expect, &placed.name, id).unwrap());
    assert_eq!(f.listed(), Vec::<String>::new());
    // Gone already, a bad name, a moved root.
    assert!(!finish::remove_placed(&f.root, f.expect, &placed.name, id).unwrap());
    assert_eq!(
        finish::remove_placed(&f.root, f.expect, "../x", id)
            .unwrap_err()
            .code,
        "INVALID_REQUEST"
    );
    let other = fixture();
    assert_eq!(
        finish::remove_placed(&f.root, other.expect, &placed.name, id)
            .unwrap_err()
            .code,
        "INGEST_PLACE_REFUSED"
    );
}

#[cfg(unix)]
#[test]
fn remove_placed_never_follows_a_swapped_sources_link() {
    let f = fixture();
    let bytes = media(5000);
    f.upload("s1", &bytes);
    let placed = f.finish("s1", &hash_of(&bytes), TEMP).unwrap();
    // `sources` swapped for a link to a victim folder holding the same file.
    let victim = f.root.join("victim");
    fs::rename(f.root.join("sources"), &victim).unwrap();
    std::os::unix::fs::symlink(&victim, f.root.join("sources")).unwrap();
    let e = finish::remove_placed(&f.root, f.expect, &placed.name, placed.id).unwrap_err();
    assert_eq!(e.details["reason"], "symlink");
    assert!(victim.join(&placed.name).exists());
}

/// A staged file moved into `sources/` keeps its mtime; an old one would look like a stale
/// temporary to the sweep (10 minutes) between the move and the place. It is touched first.
#[test]
fn moved_staging_is_fresh_when_it_appears() {
    let f = fixture();
    let bytes = media(5000);
    f.upload("s1", &bytes);
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_577_836_800); // 2020
    fs::OpenOptions::new()
        .write(true)
        .open(f.data("s1"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let placed = f.finish("s1", &hash_of(&bytes), TEMP).unwrap();
    assert!(placed.moved);
    let mtime = fs::metadata(f.root.join("sources").join(&placed.name))
        .unwrap()
        .modified()
        .unwrap();
    let age = std::time::SystemTime::now()
        .duration_since(mtime)
        .unwrap_or_default();
    assert!(age < std::time::Duration::from_secs(600), "{age:?}");
}
