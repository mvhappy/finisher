//! Placement of an ingested file write-once beneath a project's `sources/` (`ingest_place`, plan
//! 2026-11-28-remote-ingest Task 3): content names, the handle-relative no-replace chain and its
//! fallbacks, refusals, the sanitised stem and the sweep of stale temporaries. The macOS and
//! Windows rows (real case-insensitive volumes, `renameatx_np`, the NT rename) run in plan
//! Task 12.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use fin_core::CoreError;
use fin_probe::create::{FolderId, folder_id};
use fin_probe::ingest_place::{
    self, Placed, Request, Staged, hooks, placed_name, sanitise_stem, sweep_temps,
};

/// An MP4 head (`ftyp isom`) and then `n - 24` bytes of a pattern seeded by `seed`.
fn media(n: usize, seed: u32) -> Vec<u8> {
    let mut v = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomiso2".to_vec();
    let mut x: u32 = 0x9e37_79b9 ^ seed;
    while v.len() < n {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        v.push((x >> 24) as u8);
    }
    v.truncate(n);
    v
}

/// A folder opened as a handle (Windows needs backup semantics for a folder).
fn open_dir(p: &Path) -> File {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        OpenOptions::new()
            .read(true)
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(p)
            .unwrap()
    }
    #[cfg(not(windows))]
    File::open(p).unwrap()
}

/// A project folder and a staging folder, both in one temp folder (one volume).
struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    stage: PathBuf,
    expect: FolderId,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(tmp.path()).unwrap();
    let root = base.join("project");
    let stage = base.join("stage");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&stage).unwrap();
    let expect = folder_id(&open_dir(&root)).unwrap();
    Fixture {
        _tmp: tmp,
        root,
        stage,
        expect,
    }
}

static NEXT: AtomicU32 = AtomicU32::new(1);

/// A fresh `.~fin-<ulid>.tmp` name (26 Crockford digits).
fn temp_name() -> String {
    format!(".~fin-{:026}.tmp", NEXT.fetch_add(1, Ordering::SeqCst))
}

impl Fixture {
    fn sources(&self) -> PathBuf {
        self.root.join("sources")
    }

    /// Stages `bytes` as `stage/<file>` and places it as `name`.
    fn place_as(&self, file: &str, bytes: &[u8], name: &str) -> Result<Placed, CoreError> {
        let path = self.stage.join(file);
        fs::write(&path, bytes).unwrap();
        self.place_staged(&path, name, &blake3::hash(bytes))
    }

    fn place(&self, bytes: &[u8], name: &str) -> Result<Placed, CoreError> {
        self.place_as("data", bytes, name)
    }

    fn place_staged(
        &self,
        path: &Path,
        name: &str,
        hash: &blake3::Hash,
    ) -> Result<Placed, CoreError> {
        self.place_staged_as(path, name, hash, &temp_name())
    }

    /// [`Self::place_staged`] through the temporary `temp`.
    fn place_staged_as(
        &self,
        path: &Path,
        name: &str,
        hash: &blake3::Hash,
        temp: &str,
    ) -> Result<Placed, CoreError> {
        let dir = open_dir(path.parent().unwrap());
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        ingest_place::place_into_sources(
            &Request {
                project_root: &self.root,
                expect: self.expect,
                temp,
                name,
                hash: *hash,
            },
            Staged {
                file: &file,
                dir: &dir,
                name: path.file_name().unwrap(),
            },
        )
    }

    /// The names in `sources/`, sorted.
    fn listed(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.sources())
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }
}

fn hex16(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex()[..16].to_string()
}

fn reason(e: &CoreError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

#[test]
fn places_content_named() {
    let f = fixture();
    let bytes = media(300_000, 1);
    let placed = f.place(&bytes, "clip.mp4").unwrap();
    let name = format!("clip-{}.mp4", hex16(&bytes));
    assert_eq!(placed.name, name);
    assert!(placed.created);
    assert_eq!(placed.bytes, bytes.len() as u64);
    assert_eq!(
        placed.content_hash,
        format!("blake3:{}", blake3::hash(&bytes).to_hex())
    );
    assert_eq!(fs::read(f.sources().join(&name)).unwrap(), bytes);
    assert_eq!(f.listed(), vec![name]);
    assert!(!f.stage.join("data").exists(), "the staging file was moved");
}

#[test]
fn same_bytes_twice_dedupes() {
    let f = fixture();
    let bytes = media(4096, 2);
    let first = f.place_as("a", &bytes, "clip.mp4").unwrap();
    let second = f.place_as("b", &bytes, "clip.mp4").unwrap();
    assert!(first.created);
    assert!(!second.created);
    assert_eq!(first.name, second.name);
    assert_eq!(first.fingerprint, second.fingerprint);
    assert_eq!(f.listed(), vec![first.name]);
}

#[test]
fn makes_sources_when_missing_and_keeps_one_there() {
    let f = fixture();
    assert!(!f.sources().exists());
    f.place(&media(1000, 3), "a.mp4").unwrap();
    assert!(f.sources().is_dir());
    f.place(&media(1000, 4), "b.mp4").unwrap();
    assert_eq!(f.listed().len(), 2);
}

#[cfg(unix)]
#[test]
fn sources_symlink_refused() {
    let f = fixture();
    let victim = f.stage.parent().unwrap().join("victim");
    fs::create_dir(&victim).unwrap();
    std::os::unix::fs::symlink(&victim, f.sources()).unwrap();
    let e = f.place(&media(1000, 5), "a.mp4").unwrap_err();
    assert_eq!(e.code, "INGEST_PLACE_REFUSED");
    assert_eq!(reason(&e), "symlink");
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 0);
    assert!(f.stage.join("data").exists(), "nothing moved");
}

#[test]
fn sources_is_file_refused() {
    let f = fixture();
    fs::write(f.sources(), b"x").unwrap();
    let e = f.place(&media(1000, 6), "a.mp4").unwrap_err();
    assert_eq!(e.code, "INGEST_PLACE_REFUSED");
    assert_eq!(reason(&e), "notAFolder");
    assert!(f.stage.join("data").exists());
}

#[cfg(unix)]
#[test]
fn swapped_sources_symlink_cannot_redirect() {
    let f = fixture();
    fs::create_dir(f.sources()).unwrap();
    let victim = f.stage.parent().unwrap().join("victim");
    fs::create_dir(&victim).unwrap();
    let (sources, moved, v) = (f.sources(), f.root.join("sources.old"), victim.clone());
    hooks::before_place(move || {
        fs::rename(&sources, &moved).unwrap();
        std::os::unix::fs::symlink(&v, &sources).unwrap();
    });
    let bytes = media(5000, 7);
    let placed = f.place(&bytes, "a.mp4");
    assert_eq!(
        fs::read_dir(&victim).unwrap().count(),
        0,
        "the victim is untouched"
    );
    if let Ok(p) = placed {
        assert_eq!(
            fs::read(f.root.join("sources.old").join(p.name)).unwrap(),
            bytes
        );
    }
}

#[cfg(unix)]
#[test]
fn ancestor_swapped_for_link_refused() {
    let f = fixture();
    fs::create_dir(f.sources()).unwrap();
    let victim = f.stage.parent().unwrap().join("victim");
    fs::create_dir(&victim).unwrap();
    let (sources, moved, v) = (f.sources(), f.root.join("sources.old"), victim.clone());
    hooks::after_root_open(move || {
        fs::rename(&sources, &moved).unwrap();
        std::os::unix::fs::symlink(&v, &sources).unwrap();
    });
    let e = f.place(&media(1000, 8), "a.mp4").unwrap_err();
    assert_eq!(reason(&e), "symlink");
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 0);
    assert!(f.stage.join("data").exists());
}

#[test]
fn root_identity_moved_refused() {
    let f = fixture();
    let other = folder_id(&open_dir(&f.stage)).unwrap();
    let path = f.stage.join("data");
    let bytes = media(1000, 9);
    fs::write(&path, &bytes).unwrap();
    let g = Fixture {
        _tmp: tempfile::tempdir().unwrap(),
        root: f.root.clone(),
        stage: f.stage.clone(),
        expect: other,
    };
    let e = g
        .place_staged(&path, "a.mp4", &blake3::hash(&bytes))
        .unwrap_err();
    assert_eq!(e.code, "INGEST_PLACE_REFUSED");
    assert_eq!(reason(&e), "rootMoved");
    assert!(path.exists());
}

#[test]
fn cyrillic_and_emoji_names_place() {
    let f = fixture();
    let (a, b) = (media(1000, 10), media(1000, 11));
    assert_eq!(
        f.place_as("a", &a, "відео.mp4").unwrap().name,
        format!("_____-{}.mp4", hex16(&a))
    );
    assert_eq!(
        f.place_as("b", &b, "🎬.mov").unwrap().name,
        format!("_-{}.mov", hex16(&b))
    );
    let hash = blake3::hash(&a);
    let e = placed_name("", &hash, false).unwrap_err();
    assert_eq!(e.code, "INGEST_PLACE_REFUSED");
    assert_eq!(reason(&e), "name");
    for bad in ["a/b.mp4", "..", ".", "a\u{0}b", "x\\y"] {
        assert_eq!(
            reason(&placed_name(bad, &hash, false).unwrap_err()),
            "name",
            "{bad:?}"
        );
    }
}

#[test]
fn nfc_and_nfd_names_sanitise_alike() {
    assert_eq!(
        sanitise_stem("caf\u{e9}.mp4"),
        sanitise_stem("cafe\u{301}.mp4")
    );
    assert_eq!(
        sanitise_stem("caf\u{e9}.mp4").unwrap(),
        ("caf_".into(), "mp4".into())
    );
}

#[test]
fn prefix_collision_same_bytes_reuses() {
    let f = fixture();
    let bytes = media(2000, 12);
    let name = format!("clip-{}.mp4", hex16(&bytes));
    fs::create_dir(f.sources()).unwrap();
    fs::write(f.sources().join(&name), &bytes).unwrap();
    let placed = f.place(&bytes, "clip.mp4").unwrap();
    assert_eq!(
        (placed.name.as_str(), placed.created),
        (name.as_str(), false)
    );
    assert_eq!(f.listed(), vec![name]);
}

#[test]
fn prefix_collision_other_bytes_takes_full_hash_name() {
    let f = fixture();
    let bytes = media(2000, 13);
    let short = format!("clip-{}.mp4", hex16(&bytes));
    let full = format!("clip-{}.mp4", blake3::hash(&bytes).to_hex());
    fs::create_dir(f.sources()).unwrap();
    fs::write(f.sources().join(&short), b"other bytes").unwrap();
    let placed = f.place(&bytes, "clip.mp4").unwrap();
    assert_eq!(
        (placed.name.as_str(), placed.created),
        (full.as_str(), true)
    );
    assert_eq!(fs::read(f.sources().join(&full)).unwrap(), bytes);
    assert_eq!(fs::read(f.sources().join(&short)).unwrap(), b"other bytes");
}

#[test]
fn full_hash_name_taken_refused() {
    let f = fixture();
    let bytes = media(2000, 14);
    let short = format!("clip-{}.mp4", hex16(&bytes));
    let full = format!("clip-{}.mp4", blake3::hash(&bytes).to_hex());
    fs::create_dir(f.sources()).unwrap();
    fs::write(f.sources().join(&short), b"other").unwrap();
    fs::write(f.sources().join(&full), b"other too").unwrap();
    let e = f.place(&bytes, "clip.mp4").unwrap_err();
    assert_eq!(e.code, "INGEST_PLACE_REFUSED");
    assert_eq!(reason(&e), "name");
    let mut want = vec![full, short];
    want.sort();
    assert_eq!(f.listed(), want, "the temporary is gone");
}

/// Linux has no case-insensitive volume here: a hook folds case in the existence check (the
/// real macOS and Windows rows run in plan Task 12).
#[cfg(target_os = "linux")]
#[test]
fn case_only_name_difference() {
    let f = fixture();
    let bytes = media(2000, 15);
    let upper = format!("CLIP-{}.MP4", hex16(&bytes).to_uppercase());
    fs::create_dir(f.sources()).unwrap();
    fs::write(f.sources().join(&upper), &bytes).unwrap();
    hooks::fold_case(true);
    let same = f.place_as("a", &bytes, "clip.mp4");
    // Other bytes under a case variant of the short name take the full-hash name.
    let other = media(2000, 16);
    let other_upper = format!("CLIP-{}.MP4", hex16(&other).to_uppercase());
    fs::write(f.sources().join(&other_upper), b"not these bytes").unwrap();
    let full = f.place_as("b", &other, "clip.mp4");
    hooks::fold_case(false);
    let same = same.unwrap();
    assert_eq!((same.name.as_str(), same.created), (upper.as_str(), false));
    let full = full.unwrap();
    assert_eq!(
        full.name,
        format!("clip-{}.mp4", blake3::hash(&other).to_hex())
    );
    assert!(full.created);
}

#[cfg(unix)]
#[test]
fn fallback_checked_rename_when_noreplace_and_links_refused() {
    let f = fixture();
    let bytes = media(3000, 17);
    hooks::refuse_noreplace(u32::MAX);
    hooks::refuse_links(u32::MAX, libc::EPERM);
    let first = f.place_as("a", &bytes, "clip.mp4");
    let second = f.place_as("b", &bytes, "clip.mp4");
    let used = hooks::checked_renames();
    hooks::refuse_noreplace(0);
    hooks::refuse_links(0, libc::EPERM);
    assert!(first.unwrap().created);
    assert!(!second.unwrap().created);
    // The move copies (no checked rename for the temporary, review H2); the content-named
    // place takes it once, and the second place reuses the name.
    assert_eq!(
        used, 1,
        "only the content-named place took the checked rename"
    );
    assert_eq!(f.listed().len(), 1);
}

#[cfg(unix)]
#[test]
fn links_refused_with_eacces_fall_back() {
    let f = fixture();
    let bytes = media(3000, 18);
    hooks::refuse_noreplace(u32::MAX);
    hooks::refuse_links(u32::MAX, libc::EACCES);
    let placed = f.place(&bytes, "clip.mp4");
    hooks::refuse_noreplace(0);
    hooks::refuse_links(0, libc::EPERM);
    let placed = placed.unwrap();
    assert!(placed.created);
    assert_eq!(fs::read(f.sources().join(placed.name)).unwrap(), bytes);
}

#[cfg(unix)]
#[test]
fn same_volume_moves_no_copy() {
    use std::os::unix::fs::MetadataExt;
    let f = fixture();
    let bytes = media(100_000, 19);
    let path = f.stage.join("data");
    fs::write(&path, &bytes).unwrap();
    let ino = fs::metadata(&path).unwrap().ino();
    let placed = f
        .place_staged(&path, "a.mp4", &blake3::hash(&bytes))
        .unwrap();
    assert!(placed.moved);
    assert_eq!(
        fs::metadata(f.sources().join(&placed.name)).unwrap().ino(),
        ino
    );
    assert_eq!(
        fs::metadata(f.sources().join(&placed.name))
            .unwrap()
            .nlink(),
        1
    );
}

#[test]
fn cross_volume_copy() {
    let f = fixture();
    let bytes = media(100_000, 20);
    hooks::refuse_move_cross_device(1);
    let placed = f.place(&bytes, "a.mp4").unwrap();
    assert!(!placed.moved);
    assert!(placed.created);
    assert_eq!(fs::read(f.sources().join(&placed.name)).unwrap(), bytes);
    assert_eq!(
        fs::read(f.stage.join("data")).unwrap(),
        bytes,
        "the copy leaves the staging"
    );
    assert_eq!(f.listed(), vec![placed.name]);
}

/// Review 3: a copy whose new file's identity cannot be read removes that file (on Windows
/// through its creating handle) and leaves the staging.
#[test]
fn a_copy_without_its_identity_leaves_no_temp() {
    let f = fixture();
    let bytes = media(4000, 32);
    hooks::refuse_move_cross_device(1);
    hooks::unreadable_copy_identity();
    let placed = f.place(&bytes, "a.mp4");
    hooks::refuse_move_cross_device(0);
    assert!(placed.is_err());
    assert!(f.listed().is_empty(), "{:?}", f.listed());
    assert_eq!(
        fs::read(f.stage.join("data")).unwrap(),
        bytes,
        "the staging is kept"
    );
}

/// A real second volume where the host has one (`/dev/shm`, a tmpfs); else skipped with a
/// notice.
#[cfg(target_os = "linux")]
#[test]
fn cross_volume_copy_tmpfs() {
    let shm = Path::new("/dev/shm");
    let f = fixture();
    let Ok(stage) = tempfile::tempdir_in(shm) else {
        eprintln!("cross_volume_copy_tmpfs: no /dev/shm here, skipped");
        return;
    };
    let stage_dir = stage.path().to_path_buf();
    if same_device(&stage_dir, &f.root) {
        eprintln!("SKIP: the temp folder is on the tmpfs too, no second volume here");
        return;
    }
    let bytes = media(100_000, 21);
    let path = stage.path().join("data");
    fs::write(&path, &bytes).unwrap();
    let placed = f
        .place_staged(&path, "a.mp4", &blake3::hash(&bytes))
        .unwrap();
    assert!(!placed.moved);
    assert_eq!(fs::read(f.sources().join(&placed.name)).unwrap(), bytes);
}

/// Whether two folders lie on one device.
#[cfg(target_os = "linux")]
fn same_device(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(a).unwrap().dev() == fs::metadata(b).unwrap().dev()
}

#[test]
fn sweep_temps_by_handle() {
    let f = fixture();
    let s = f.sources();
    fs::create_dir(&s).unwrap();
    let (old, fresh, kept) = (temp_name(), temp_name(), temp_name());
    let other = "keep-me.mp4";
    for n in [&old, &fresh, &kept, &other.to_string()] {
        fs::write(s.join(n), b"x").unwrap();
    }
    let hour_ago = SystemTime::now() - Duration::from_secs(3600);
    for n in [&old, &kept, &other.to_string()] {
        let file = OpenOptions::new().write(true).open(s.join(n)).unwrap();
        file.set_modified(hour_ago).unwrap();
    }
    let removed = sweep_temps(&f.root, f.expect, std::slice::from_ref(&kept)).unwrap();
    assert_eq!(removed, vec![old.clone()]);
    let mut want = vec![fresh, kept, other.to_string()];
    want.sort();
    assert_eq!(f.listed(), want);
    // No `sources` at all: nothing to sweep.
    let g = fixture();
    assert!(sweep_temps(&g.root, g.expect, &[]).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn sweep_does_not_follow_a_linked_sources() {
    let f = fixture();
    let victim = f.stage.parent().unwrap().join("victim");
    fs::create_dir(&victim).unwrap();
    let t = temp_name();
    fs::write(victim.join(&t), b"x").unwrap();
    let file = OpenOptions::new()
        .write(true)
        .open(victim.join(&t))
        .unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    std::os::unix::fs::symlink(&victim, f.sources()).unwrap();
    let e = sweep_temps(&f.root, f.expect, &[]).unwrap_err();
    assert_eq!(reason(&e), "symlink");
    assert!(victim.join(&t).exists());
}

#[test]
fn unsupported_type_refused() {
    let f = fixture();
    let mut elf = b"\x7fELF\x02\x01\x01\x00".to_vec();
    elf.resize(1000, 0);
    let e = f.place(&elf, "a.mp4").unwrap_err();
    assert_eq!(e.code, "ASSET_TYPE_UNSUPPORTED");
    let mut woff = b"wOFF\x00\x01\x00\x00".to_vec();
    woff.resize(1000, 0);
    let e = f.place(&woff, "a.woff").unwrap_err();
    assert_eq!(e.code, "ASSET_TYPE_UNSUPPORTED");
    assert_eq!(e.details["detected"], "woff");
    assert!(f.stage.join("data").exists(), "nothing moved");
    assert!(f.listed().is_empty());
}

#[test]
fn svg_over_16mib_refused() {
    let f = fixture();
    let path = f.stage.join("data");
    let head = b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>";
    let file = File::create(&path).unwrap();
    file.set_len((16 << 20) + 1).unwrap();
    drop(file);
    let mut file = OpenOptions::new().write(true).open(&path).unwrap();
    std::io::Write::write_all(&mut file, head).unwrap();
    drop(file);
    let hash = blake3::hash(&fs::read(&path).unwrap());
    let e = f.place_staged(&path, "a.svg", &hash).unwrap_err();
    assert_eq!(e.code, "ASSET_TOO_LARGE");
    assert_eq!(e.details["kind"], "svg");
    // A media file has no cap (only the server's headroom): a sparse 20 MiB one places.
    let mut big = media(1000, 22);
    big.resize(20 << 20, 0);
    assert!(f.place(&big, "big.mp4").unwrap().created);
}

#[test]
fn temp_name_is_fin_tmp_and_gone_after() {
    let f = fixture();
    let (seen_tx, seen_rx) = std::sync::mpsc::channel();
    let s = f.sources();
    hooks::before_place(move || {
        let names: Vec<String> = fs::read_dir(&s)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        seen_tx.send(names).unwrap();
    });
    let placed = f.place(&media(1000, 23), "a.mp4").unwrap();
    let seen = seen_rx.recv().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(ingest_place::is_temp_name(&seen[0]), "{seen:?}");
    assert_eq!(f.listed(), vec![placed.name]);
    // Only a `.~fin-<ulid>.tmp` name is taken.
    for bad in [
        "x.tmp",
        ".~fin-abc.tmp",
        ".~fin-0000000000000000000000000I.tmp",
        "../x",
    ] {
        assert!(!ingest_place::is_temp_name(bad), "{bad}");
    }
}

#[test]
fn bad_temp_name_refused() {
    let f = fixture();
    let path = f.stage.join("data");
    fs::write(&path, media(1000, 24)).unwrap();
    let dir = open_dir(&f.stage);
    let file = File::open(&path).unwrap();
    let e = ingest_place::place_into_sources(
        &Request {
            project_root: &f.root,
            expect: f.expect,
            temp: "x.tmp",
            name: "a.mp4",
            hash: blake3::hash(b""),
        },
        Staged {
            file: &file,
            dir: &dir,
            name: OsStr::new("data"),
        },
    )
    .unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
}

#[test]
fn windows_reserved_names_sanitised() {
    let h = blake3::hash(b"x");
    let h16 = &h.to_hex()[..16];
    assert_eq!(
        placed_name("CON.mp4", &h, false).unwrap(),
        format!("CON_-{h16}.mp4")
    );
    assert_eq!(
        placed_name("con.x.mp4", &h, false).unwrap(),
        format!("con_.x-{h16}.mp4")
    );
    let mut reserved = vec!["PRN", "AUX", "NUL"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    for i in 1..=9 {
        reserved.push(format!("COM{i}"));
        reserved.push(format!("LPT{i}"));
    }
    for r in reserved {
        for v in [r.clone(), r.to_lowercase()] {
            assert_eq!(
                placed_name(&format!("{v}.mov"), &h, false).unwrap(),
                format!("{v}_-{h16}.mov")
            );
        }
    }
    // Not reserved: a longer word, a number out of range.
    assert_eq!(
        placed_name("CONSOLE.mp4", &h, false).unwrap(),
        format!("CONSOLE-{h16}.mp4")
    );
    assert_eq!(
        placed_name("COM0.mp4", &h, false).unwrap(),
        format!("COM0-{h16}.mp4")
    );
    // The full-hash form.
    assert_eq!(
        placed_name("a.mp4", &h, true).unwrap(),
        format!("a-{}.mp4", h.to_hex())
    );
}

#[test]
fn trailing_dots_and_spaces_sanitised() {
    let h = blake3::hash(b"x");
    let h16 = &h.to_hex()[..16];
    assert_eq!(
        placed_name("clip. .mp4", &h, false).unwrap(),
        format!("clip._-{h16}.mp4")
    );
    assert_eq!(
        placed_name("clip...", &h, false).unwrap(),
        format!("clip-{h16}")
    );
    assert_eq!(
        placed_name("my clip.mp4", &h, false).unwrap(),
        format!("my_clip-{h16}.mp4")
    );
    assert_eq!(
        placed_name("noext", &h, false).unwrap(),
        format!("noext-{h16}")
    );
    // A stem cut to 120 bytes (the name itself at most 255 bytes, as `begin` takes it).
    let long = format!("{}.mp4", "a".repeat(250));
    assert_eq!(
        placed_name(&long, &h, false).unwrap(),
        format!("{}-{h16}.mp4", "a".repeat(120))
    );
    let e = placed_name(&"a".repeat(256), &h, false).unwrap_err();
    assert_eq!(reason(&e), "name", "over 255 bytes");
}

#[test]
fn leading_dot_sanitised() {
    let h = blake3::hash(b"x");
    let h16 = &h.to_hex()[..16];
    assert_eq!(
        placed_name(".hidden.mp4", &h, false).unwrap(),
        format!("_hidden-{h16}.mp4")
    );
    assert_eq!(
        placed_name(".mp4", &h, false).unwrap(),
        format!("_mp4-{h16}")
    );
    assert_eq!(
        placed_name("...mp4", &h, false).unwrap(),
        format!("_-{h16}.mp4")
    );
}

#[test]
fn fp2_matches_probe() {
    let f = fixture();
    let bytes = media(400_000, 25);
    let placed = f.place(&bytes, "a.mp4").unwrap();
    assert!(placed.fingerprint.starts_with("fp2:"));
    assert_eq!(
        placed.fingerprint,
        fin_probe::fingerprint(&f.sources().join(&placed.name)).unwrap()
    );
}

/// Review H1: a temporary name already taken (another session's file) is never removed, on the
/// copy path or the move path.
#[test]
fn a_taken_temp_name_survives() {
    let f = fixture();
    fs::create_dir(f.sources()).unwrap();
    let temp = temp_name();
    fs::write(f.sources().join(&temp), b"another session's bytes").unwrap();
    let bytes = media(4000, 30);
    let path = f.stage.join("data");
    for cross_device in [true, false] {
        fs::write(&path, &bytes).unwrap();
        hooks::refuse_move_cross_device(u32::from(cross_device));
        let e = f.place_staged_as(&path, "a.mp4", &blake3::hash(&bytes), &temp);
        hooks::refuse_move_cross_device(0);
        assert!(e.is_err(), "cross device: {cross_device}");
        assert_eq!(
            fs::read(f.sources().join(&temp)).unwrap(),
            b"another session's bytes",
            "cross device: {cross_device}"
        );
        assert_eq!(fs::read(&path).unwrap(), bytes, "the staging is kept");
    }
}

/// Review H2: the move to the temporary never takes the checked (replacing) rename, whose
/// write-once argument holds only for content names: where neither the no-replace rename nor
/// hard links work it copies into an exclusively created file, so an entry made under the
/// temporary's name in the meantime survives.
#[cfg(unix)]
#[test]
fn the_move_to_the_temp_never_takes_the_checked_rename() {
    let f = fixture();
    let bytes = media(4000, 31);
    let before = hooks::checked_renames();
    hooks::refuse_noreplace(u32::MAX);
    hooks::refuse_links(u32::MAX, libc::EPERM);
    let placed = f.place(&bytes, "a.mp4");
    hooks::refuse_noreplace(0);
    hooks::refuse_links(0, libc::EPERM);
    let placed = placed.unwrap();
    assert!(!placed.moved, "copied: no no-clobber move here");
    assert_eq!(
        hooks::checked_renames() - before,
        1,
        "only the content-named place"
    );
    assert_eq!(fs::read(f.sources().join(&placed.name)).unwrap(), bytes);
    // The content-named place's window: a copy of the same bytes appearing between the check
    // and the rename is replaced by identical bytes, and the answer is still ours.
    let g = fixture();
    let name = format!("b-{}.mp4", hex16(&bytes));
    let target = g.sources().join(&name);
    let b2 = bytes.clone();
    hooks::refuse_noreplace(u32::MAX);
    hooks::refuse_links(u32::MAX, libc::EPERM);
    hooks::between_check_and_rename(move || fs::write(&target, &b2).unwrap());
    let placed = g.place(&bytes, "b.mp4");
    hooks::refuse_noreplace(0);
    hooks::refuse_links(0, libc::EPERM);
    let placed = placed.unwrap();
    assert_eq!(placed.name, name);
    assert_eq!(fs::read(g.sources().join(&name)).unwrap(), bytes);
}

/// Review H3: a temporary replaced by other bytes before the place is never published as ours.
#[test]
fn a_substituted_temp_is_not_published() {
    let f = fixture();
    let s = f.sources();
    hooks::before_place(move || {
        let temp = fs::read_dir(&s)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".~fin-")
            })
            .unwrap();
        fs::remove_file(&temp).unwrap();
        fs::write(&temp, b"substituted bytes").unwrap();
    });
    let bytes = media(4000, 32);
    let e = f.place(&bytes, "a.mp4");
    assert!(e.is_err(), "{e:?}");
    let name = format!("a-{}.mp4", hex16(&bytes));
    assert!(
        !f.sources().join(&name).exists(),
        "nothing published under the content name"
    );
}

/// The Windows rows of the link refusals (#1104): a junction or a directory symbolic link at
/// `sources`, swapped in during placement or met by the sweep, is opened as itself
/// (`FILE_OPEN_REPARSE_POINT`) and refused; and a case-only name difference on NTFS's
/// case-insensitive default. Build-checked on Linux with `--target x86_64-pc-windows-gnu`.
#[cfg(windows)]
mod windows {
    use std::fs::{self, OpenOptions};
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use fin_probe::ingest_place::{hooks, sweep_temps};
    use windows_sys::Win32::Foundation::ERROR_PRIVILEGE_NOT_HELD;
    use windows_sys::Win32::System::IO::DeviceIoControl;

    use super::{Fixture, fixture, hex16, media, reason, temp_name};

    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    /// Makes `link` (a new folder) a junction (a mount point) to the folder `target` (absolute),
    /// by `FSCTL_SET_REPARSE_POINT`: no privilege needed.
    fn junction(link: &Path, target: &Path) -> io::Result<()> {
        fs::create_dir(link)?;
        let target = target.to_str().expect("a UTF-8 temp path");
        let subst: Vec<u16> = format!(r"\??\{target}").encode_utf16().collect();
        let print: Vec<u16> = target.encode_utf16().collect();
        // MountPointReparseBuffer: the substitute and print names' offsets and lengths (bytes),
        // then both names, each NUL-terminated.
        let (sl, pl) = (subst.len() * 2, print.len() * 2);
        let mut names = subst;
        names.push(0);
        names.extend_from_slice(&print);
        names.push(0);
        let data_len = 8 + names.len() * 2;
        let mut buf = Vec::with_capacity(8 + data_len);
        buf.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
        buf.extend_from_slice(&u16::try_from(data_len).unwrap().to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        for v in [0, sl, sl + 2, pl] {
            buf.extend_from_slice(&u16::try_from(v).unwrap().to_le_bytes());
        }
        for u in names {
            buf.extend_from_slice(&u.to_le_bytes());
        }
        let dir = OpenOptions::new()
            .access_mode(GENERIC_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(link)?;
        let mut got = 0u32;
        // SAFETY: a live folder handle and an input buffer of the length given; no output.
        let ok = unsafe {
            DeviceIoControl(
                dir.as_raw_handle(),
                FSCTL_SET_REPARSE_POINT,
                buf.as_ptr().cast(),
                u32::try_from(buf.len()).unwrap(),
                std::ptr::null_mut(),
                0,
                &mut got,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// A directory symbolic link at `link` to `target`. It needs Developer Mode or an elevated
    /// token: without either the test fails here, loudly, rather than passing untested.
    fn dir_symlink(link: &Path, target: &Path) {
        match std::os::windows::fs::symlink_dir(target, link) {
            Ok(()) => {}
            Err(e) if e.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD as i32) => panic!(
                "a directory symlink needs Developer Mode or an elevated shell on this host \
                 (ERROR_PRIVILEGE_NOT_HELD): turn Developer Mode on and run again"
            ),
            Err(e) => panic!("symlink_dir {}: {e}", link.display()),
        }
    }

    fn victim(f: &Fixture) -> std::path::PathBuf {
        let v = f.stage.parent().unwrap().join("victim");
        fs::create_dir(&v).unwrap();
        v
    }

    /// A link of either kind at `sources` refuses the placement before anything moves.
    fn linked_sources_refused(link: fn(&Path, &Path)) {
        let f = fixture();
        let victim = victim(&f);
        link(&f.sources(), &victim);
        let e = f.place(&media(1000, 40), "a.mp4").unwrap_err();
        assert_eq!(e.code, "INGEST_PLACE_REFUSED");
        assert_eq!(reason(&e), "symlink");
        assert_eq!(fs::read_dir(&victim).unwrap().count(), 0);
        assert!(f.stage.join("data").exists(), "nothing moved");
    }

    #[test]
    fn sources_junction_refused() {
        linked_sources_refused(|l, t| junction(l, t).unwrap());
    }

    #[test]
    fn sources_dir_symlink_refused() {
        linked_sources_refused(dir_symlink);
    }

    /// `sources` swapped for a junction after the root is opened, before `sources` is reached:
    /// refused, and nothing lands where the junction leads.
    #[test]
    fn ancestor_swapped_for_junction_refused() {
        let f = fixture();
        fs::create_dir(f.sources()).unwrap();
        let victim = victim(&f);
        let (sources, moved, v) = (f.sources(), f.root.join("sources.old"), victim.clone());
        // Nothing holds `sources` yet (only the root is open), so the swap must succeed: the hook
        // runs on this thread, and a failed swap fails the test.
        hooks::after_root_open(move || {
            fs::rename(&sources, &moved).expect("rename the unheld sources");
            junction(&sources, &v).expect("junction at sources");
            eprintln!("ancestor_swapped_for_junction_refused: swap Ok");
        });
        let e = f.place(&media(1000, 41), "a.mp4").unwrap_err();
        assert_eq!(e.code, "INGEST_PLACE_REFUSED");
        assert_eq!(reason(&e), "symlink");
        assert_eq!(fs::read_dir(&victim).unwrap().count(), 0);
        assert!(f.stage.join("data").exists(), "nothing moved");
    }

    /// `sources` swapped for a junction once the temporary is in it. The defence that fires on
    /// Windows is the hold: placement keeps `sources` and the temporary open, and Windows
    /// refuses to rename a folder with handles open beneath it (measured on Windows 11:
    /// `ERROR_ACCESS_DENIED`), so the file lands in the real `sources`. Were the rename ever
    /// allowed, the place still goes through the open `sources` handle: the file lands in the
    /// moved folder, or the place is refused, and never where the junction leads. The swap
    /// before `sources` is opened is `ancestor_swapped_for_junction_refused`.
    #[test]
    fn swapped_sources_junction_cannot_redirect() {
        use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
        let f = fixture();
        fs::create_dir(f.sources()).unwrap();
        let victim = victim(&f);
        let (sources, moved, v) = (f.sources(), f.root.join("sources.old"), victim.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        hooks::before_place(move || {
            let renamed = fs::rename(&sources, &moved);
            if renamed.is_ok() {
                junction(&sources, &v).unwrap();
            }
            tx.send(renamed).unwrap();
        });
        let bytes = media(5000, 42);
        let placed = f.place(&bytes, "a.mp4");
        let renamed = rx.recv().unwrap();
        assert_eq!(
            fs::read_dir(&victim).unwrap().count(),
            0,
            "the victim is untouched"
        );
        match renamed {
            Err(e) => {
                let held = [ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION].map(|c| c as i32);
                assert!(
                    e.raw_os_error().is_some_and(|c| held.contains(&c)),
                    "the swap failed, not because the folder is held: {e}"
                );
                let p = placed.unwrap();
                assert!(p.created);
                assert_eq!(fs::read(f.sources().join(p.name)).unwrap(), bytes);
            }
            Ok(()) => match placed {
                Ok(p) => assert_eq!(
                    fs::read(f.root.join("sources.old").join(p.name)).unwrap(),
                    bytes,
                    "placed through the held handle, in the moved folder"
                ),
                Err(e) => assert_eq!(e.code, "INGEST_PLACE_REFUSED", "{e:?}"),
            },
        }
    }

    /// The sweep refuses a junction at `sources` and removes nothing where it leads.
    #[test]
    fn sweep_does_not_follow_a_junctioned_sources() {
        let f = fixture();
        let victim = victim(&f);
        let t = temp_name();
        fs::write(victim.join(&t), b"x").unwrap();
        let file = OpenOptions::new()
            .write(true)
            .open(victim.join(&t))
            .unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
        drop(file);
        junction(&f.sources(), &victim).unwrap();
        let e = sweep_temps(&f.root, f.expect, &[]).unwrap_err();
        assert_eq!(e.code, "INGEST_PLACE_REFUSED");
        assert_eq!(reason(&e), "symlink");
        assert!(victim.join(&t).exists());
    }

    /// NTFS by default compares names without case: the same bytes under a case variant of the
    /// short name are reused under the spelling on disk; other bytes there take the full-hash
    /// name.
    #[test]
    fn case_only_name_difference_ntfs() {
        let f = fixture();
        let bytes = media(2000, 43);
        let upper = format!("CLIP-{}.MP4", hex16(&bytes).to_uppercase());
        fs::create_dir(f.sources()).unwrap();
        fs::write(f.sources().join(&upper), &bytes).unwrap();
        let same = f.place_as("a", &bytes, "clip.mp4").unwrap();
        assert_eq!((same.name.as_str(), same.created), (upper.as_str(), false));
        let other = media(2000, 44);
        let other_upper = format!("CLIP-{}.MP4", hex16(&other).to_uppercase());
        fs::write(f.sources().join(&other_upper), b"not these bytes").unwrap();
        let full = f.place_as("b", &other, "clip.mp4").unwrap();
        assert_eq!(
            full.name,
            format!("clip-{}.mp4", blake3::hash(&other).to_hex())
        );
        assert!(full.created);
        let mut want = vec![full.name, other_upper, upper];
        want.sort();
        assert_eq!(f.listed(), want);
    }
}
