//! The remote-ingest staging file and its resumable hash (`src/ingest/staging.rs`, plan
//! 2026-11-28-remote-ingest Task 2). The crate is a napi `cdylib` with nothing to link natively,
//! so this includes the napi-free module, as `media_inputs.rs` does.

// Tests build and inspect temporary staging trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]
#![allow(dead_code)]

#[path = "../src/ingest/staging.rs"]
mod staging;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};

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

/// A staging root: an owner-only folder (fin-registry's private folder, owner-only from creation
/// on every OS) in a fresh temp folder, whatever the temp folder's own permissions.
struct Root(#[allow(dead_code)] tempfile::TempDir, PathBuf);

impl Root {
    fn path(&self) -> &Path {
        &self.1
    }
}

fn root() -> Root {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("root");
    fin_registry::private::create_dir(&dir).unwrap();
    Root(tmp, dir)
}

fn hash_of(b: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(b).to_hex())
}

fn data(dir: &Path, session: &str) -> PathBuf {
    dir.join(session).join("data")
}

/// Writes `bytes[offset..offset + len]` as one chunk, pushed in `piece`-byte pieces.
fn chunk(s: &Sessions, id: &str, bytes: &[u8], offset: usize, len: usize, piece: usize) -> u64 {
    let body = &bytes[offset..offset + len];
    let mut w = s
        .write(id, offset as u64, len as u64, &hash_of(body))
        .unwrap();
    for p in body.chunks(piece) {
        w.push(p).unwrap();
    }
    w.end().unwrap()
}

fn setup(bytes: usize) -> (Root, Sessions, Vec<u8>) {
    let tmp = root();
    let s = Sessions::default();
    s.open(tmp.path(), "s1", bytes as u64).unwrap();
    (tmp, s, media(bytes))
}

/// `s1` is poisoned: a write, a resume or a digest is `IO_ERROR {reason: poisoned}`, nothing
/// changed; a discard is still taken.
fn assert_poisoned(s: &Sessions, dir: &Path, offset: u64) {
    let poisoned = |e: staging::Error| {
        assert_eq!(
            (e.code.as_str(), &e.details["reason"]),
            ("IO_ERROR", &serde_json::json!("poisoned")),
            "{e:?}"
        );
    };
    poisoned(s.write("s1", offset, 10, &hash_of(b"x")).unwrap_err());
    poisoned(s.resume(dir, "s1", 3000, offset).unwrap_err());
    poisoned(s.digest("s1").unwrap_err());
}

#[test]
fn write_in_order_advances() {
    let (tmp, s, bytes) = setup(3000);
    assert_eq!(chunk(&s, "s1", &bytes, 0, 1000, 1000), 1000);
    assert_eq!(chunk(&s, "s1", &bytes, 1000, 1000, 1000), 2000);
    assert_eq!(chunk(&s, "s1", &bytes, 2000, 1000, 1000), 3000);
    assert_eq!(fs::read(data(tmp.path(), "s1")).unwrap(), bytes);
    let d = s.digest("s1").unwrap();
    assert_eq!((d.offset, d.bytes), (3000, 3000));
    assert_eq!(d.hash, blake3::hash(&bytes));
}

#[test]
fn streamed_pieces_equal_one_buffer() {
    let n = (2 << 20) + 77;
    let bytes = media(n);
    for piece in [1usize, 4093, staging::MAX_PIECE] {
        // 1-byte pieces of a 2 MiB chunk are slow; the head and an odd tail keep the point.
        let len = if piece == 1 { 4096 } else { n };
        let tmp = root();
        let s = Sessions::default();
        s.open(tmp.path(), "s1", len as u64).unwrap();
        assert_eq!(chunk(&s, "s1", &bytes, 0, len, piece), len as u64);
        assert_eq!(
            fs::read(data(tmp.path(), "s1")).unwrap(),
            &bytes[..len],
            "piece {piece}"
        );
        assert_eq!(s.digest("s1").unwrap().hash, blake3::hash(&bytes[..len]));
    }
}

#[test]
fn short_body_refused_truncated() {
    let (tmp, s, bytes) = setup(2000);
    chunk(&s, "s1", &bytes, 0, 1000, 1000);
    let mut w = s
        .write("s1", 1000, 1000, &hash_of(&bytes[1000..2000]))
        .unwrap();
    w.push(&bytes[1000..1600]).unwrap();
    let e = w.end().unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 1000);
    assert_eq!(s.digest("s1").unwrap().offset, 1000);
    // A body longer than declared is refused on the push that overruns it.
    let mut w = s
        .write("s1", 1000, 10, &hash_of(&bytes[1000..1010]))
        .unwrap();
    assert_eq!(
        w.push(&bytes[1000..1011]).unwrap_err().code,
        "INVALID_REQUEST"
    );
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 1000);
    drop(w);
    assert_eq!(chunk(&s, "s1", &bytes, 1000, 1000, 333), 2000);
}

#[test]
fn first_piece_unsupported_type_refused() {
    let tmp = root();
    let s = Sessions::default();
    s.open(tmp.path(), "s1", 4096).unwrap();
    let mut elf = b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
    elf.resize(4096, 0x41);
    let mut w = s.write("s1", 0, 4096, &hash_of(&elf)).unwrap();
    // Pushed a byte at a time: nothing is written before the head is sniffed.
    let mut refused = None;
    for b in elf.chunks(1) {
        if let Err(e) = w.push(b) {
            refused = Some(e);
            break;
        }
        assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 0);
    }
    let e = refused.expect("the ELF head is refused");
    assert_eq!(e.code, "ASSET_TYPE_UNSUPPORTED", "{e:?}");
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 0);
    assert_eq!(s.digest("s1").unwrap().offset, 0);
    // A WOFF head names what it looked like.
    drop(w);
    let mut woff = b"wOFF\x00\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
    woff.resize(4096, 0);
    let mut w = s.write("s1", 0, 4096, &hash_of(&woff)).unwrap();
    let e = w.push(&woff).unwrap_err();
    assert_eq!(e.code, "ASSET_TYPE_UNSUPPORTED");
    assert_eq!(e.details["detected"], "woff");
}

#[test]
fn short_first_chunk_sniffed_at_end() {
    // A file shorter than the sniff's head is decided when its one chunk ends.
    let tmp = root();
    let s = Sessions::default();
    let bytes = media(40);
    s.open(tmp.path(), "s1", 40).unwrap();
    assert_eq!(chunk(&s, "s1", &bytes, 0, 40, 7), 40);
    assert_eq!(fs::read(data(tmp.path(), "s1")).unwrap(), bytes);
}

#[test]
fn wrong_offset_refused_nothing_written() {
    let (tmp, s, bytes) = setup(3000);
    chunk(&s, "s1", &bytes, 0, 1000, 1000);
    for at in [0u64, 999, 1001, 2000] {
        let e = s.write("s1", at, 10, &hash_of(&bytes[..10])).unwrap_err();
        assert_eq!(e.code, "INGEST_OFFSET", "{e:?}");
        assert_eq!(e.details["expected"], 1000);
    }
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 1000);
    // The refusal held nothing: the right offset goes on.
    assert_eq!(chunk(&s, "s1", &bytes, 1000, 1000, 1000), 2000);
}

#[test]
fn chunk_hash_mismatch_refused_nothing_advances() {
    let (tmp, s, bytes) = setup(3000);
    chunk(&s, "s1", &bytes, 0, 1000, 1000);
    let mut w = s.write("s1", 1000, 1000, &hash_of(b"other bytes")).unwrap();
    w.push(&bytes[1000..2000]).unwrap();
    let e = w.end().unwrap_err();
    assert_eq!(e.code, "INGEST_CHUNK_HASH", "{e:?}");
    assert_eq!(e.details["offset"], 1000);
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 1000);
    let d = s.digest("s1").unwrap();
    assert_eq!(d.offset, 1000);
    assert_eq!(d.hash, blake3::hash(&bytes[..1000]));
    chunk(&s, "s1", &bytes, 1000, 2000, 1000);
    assert_eq!(s.digest("s1").unwrap().hash, blake3::hash(&bytes));
    // A malformed chunk hash is refused before anything starts.
    for bad in ["", "blake3:", "sha256:00", &hash_of(b"x").to_uppercase()] {
        assert_eq!(
            s.write("s1", 3000, 1, bad).unwrap_err().code,
            "INVALID_REQUEST",
            "{bad}"
        );
    }
}

#[test]
fn write_past_declared_bytes_refused() {
    let (tmp, s, bytes) = setup(3000);
    chunk(&s, "s1", &bytes, 0, 2500, 1000);
    let e = s.write("s1", 2500, 501, &hash_of(&bytes[..1])).unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
    let e = s.write("s1", 2500, 0, &hash_of(b"")).unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
    let e = s.write("s1", 2500, u64::MAX, &hash_of(b"")).unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 2500);
    assert_eq!(chunk(&s, "s1", &bytes, 2500, 500, 1000), 3000);
    // A finished file takes nothing more.
    assert_eq!(
        s.write("s1", 3000, 1, &hash_of(b"x")).unwrap_err().code,
        "INVALID_REQUEST"
    );
}

#[test]
fn partial_write_truncated_back() {
    let (tmp, s, bytes) = setup(3000);
    chunk(&s, "s1", &bytes, 0, 1000, 1000);
    // The next write fails after half a chunk.
    s.fail_writes_after_for_test("s1", 1500);
    let mut w = s
        .write("s1", 1000, 1000, &hash_of(&bytes[1000..2000]))
        .unwrap();
    w.push(&bytes[1000..1300]).unwrap();
    let e = w.push(&bytes[1300..2000]).unwrap_err();
    assert_eq!(e.code, "IO_ERROR", "{e:?}");
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 1000);
    // The failed chunk ended: its writer takes nothing more, and the failed write poisoned the
    // session (re-review 4): only a discard is taken.
    assert!(w.push(&bytes[..1]).is_err());
    drop(w);
    assert_poisoned(&s, tmp.path(), 1000);
    s.discard(tmp.path(), "s1").unwrap();
    // An abort truncates back too, and the session goes on.
    let (tmp, s, bytes) = setup(3000);
    let mut w = s.write("s1", 0, 1000, &hash_of(&bytes[..1000])).unwrap();
    w.push(&bytes[..900]).unwrap();
    w.abort().unwrap();
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 0);
    assert_eq!(chunk(&s, "s1", &bytes, 0, 1000, 1000), 1000);
}

#[test]
fn resume_rebuilds_hasher() {
    let bytes = media(5000);
    let tmp = root();
    {
        let s = Sessions::default();
        s.open(tmp.path(), "s1", 5000).unwrap();
        chunk(&s, "s1", &bytes, 0, 2048, 1000);
        chunk(&s, "s1", &bytes, 2048, 1000, 1000);
        // The process ends: its sessions are gone, the staging file stays.
    }
    let s = Sessions::default();
    assert_eq!(
        s.write("s1", 3048, 10, &hash_of(b"x")).unwrap_err().code,
        "INGEST_NOT_FOUND"
    );
    assert_eq!(s.resume(tmp.path(), "s1", 5000, 3048).unwrap(), 3048);
    assert_eq!(s.digest("s1").unwrap().hash, blake3::hash(&bytes[..3048]));
    chunk(&s, "s1", &bytes, 3048, 1952, 500);
    assert_eq!(s.digest("s1").unwrap().hash, blake3::hash(&bytes));
    // A resume of a session open here rebuilds it the same way.
    assert_eq!(s.resume(tmp.path(), "s1", 5000, 5000).unwrap(), 5000);
    assert_eq!(s.digest("s1").unwrap().hash, blake3::hash(&bytes));
}

#[test]
fn resume_truncates_tail() {
    let bytes = media(5000);
    let tmp = root();
    {
        let s = Sessions::default();
        s.open(tmp.path(), "s1", 5000).unwrap();
        chunk(&s, "s1", &bytes, 0, 3000, 1000);
    }
    // The store recorded 2000 (the process ended between the fsync and the store's write).
    let s = Sessions::default();
    assert_eq!(s.resume(tmp.path(), "s1", 5000, 2000).unwrap(), 2000);
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 2000);
    assert_eq!(s.digest("s1").unwrap().hash, blake3::hash(&bytes[..2000]));
    // An offset past what is staged is refused with what is there.
    let s = Sessions::default();
    let e = s.resume(tmp.path(), "s1", 5000, 2001).unwrap_err();
    assert_eq!(e.code, "INGEST_OFFSET", "{e:?}");
    assert_eq!(e.details["expected"], 2000);
    assert_eq!(
        s.resume(tmp.path(), "s1", 1000, 2000).unwrap_err().code,
        "INVALID_REQUEST"
    );
    // A missing session is not found.
    assert_eq!(
        s.resume(tmp.path(), "nope", 5000, 0).unwrap_err().code,
        "INGEST_NOT_FOUND"
    );
}

#[cfg(unix)]
#[test]
fn staging_dir_link_refused() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = root();
    let victim = tmp.path().join("victim");
    fs::create_dir(&victim).unwrap();
    let dir = tmp.path().join("ingest");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(&victim, dir.join("s1")).unwrap();
    let s = Sessions::default();
    let e = s.open(&dir, "s1", 10).unwrap_err();
    assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{e:?}");
    assert_eq!(e.details["problems"], serde_json::json!(["symlink"]));
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 0);
    // A link at `data` inside a real session folder is refused on resume too.
    fs::remove_file(dir.join("s1")).unwrap();
    fs::create_dir(dir.join("s2")).unwrap();
    fs::set_permissions(dir.join("s2"), fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(victim.join("data"), dir.join("s2").join("data")).unwrap();
    fs::write(victim.join("data"), b"victim").unwrap();
    let e = s.resume(&dir, "s2", 10, 0).unwrap_err();
    assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{e:?}");
    assert_eq!(e.details["problems"], serde_json::json!(["symlink"]));
    assert_eq!(
        s.resume(&dir, "s1", 10, 0).unwrap_err().code,
        "INGEST_NOT_FOUND"
    );
    assert_eq!(fs::read(victim.join("data")).unwrap(), b"victim");
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 1);
    // Discarding a session whose folder is a link removes the link, never what it leads to.
    std::os::unix::fs::symlink(&victim, dir.join("s3")).unwrap();
    s.discard(&dir, "s3").unwrap();
    assert!(fs::symlink_metadata(dir.join("s3")).is_err());
    assert_eq!(fs::read(victim.join("data")).unwrap(), b"victim");
    // A session folder already there is not taken over, nor an id already open here.
    fs::create_dir(dir.join("s4")).unwrap();
    assert_eq!(s.open(&dir, "s4", 10).unwrap_err().code, "ALREADY_EXISTS");
    s.open(&dir, "s5", 10).unwrap();
    assert_eq!(s.open(&dir, "s5", 10).unwrap_err().code, "ALREADY_EXISTS");
    // Ids are what the chunk route's path takes.
    for bad in ["", ".", "..", "a/b", "a\\b", &"x".repeat(65)] {
        assert_eq!(
            s.open(&dir, bad, 10).unwrap_err().code,
            "INVALID_REQUEST",
            "{bad}"
        );
    }
    assert_eq!(s.open(&dir, "s6", 0).unwrap_err().code, "INVALID_REQUEST");
}

/// The session folder and `data` are made owner-only, and the staging root must be: this user's,
/// no group or other bit (re-review 4: other users are kept out at the root).
#[cfg(unix)]
#[test]
fn staging_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = root();
    let s = Sessions::default();
    s.open(tmp.path(), "s1", 10).unwrap();
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&tmp.path().join("s1")), 0o700);
    assert_eq!(mode(&data(tmp.path(), "s1")), 0o600);
    // A staging root others can enter is refused for every call that opens it.
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o755)).unwrap();
    let e = s.open(tmp.path(), "s2", 10).unwrap_err();
    assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{e:?}");
    assert_eq!(e.details["problems"], serde_json::json!(["mode 0755"]));
    let s = Sessions::default();
    assert_eq!(
        s.resume(tmp.path(), "s1", 10, 0).unwrap_err().code,
        "SERVER_DATA_UNSAFE"
    );
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700)).unwrap();
    s.resume(tmp.path(), "s1", 10, 0).unwrap();
}

#[test]
fn concurrent_write_busy() {
    let (tmp, s, bytes) = setup(3000);
    let w = s.write("s1", 0, 1000, &hash_of(&bytes[..1000])).unwrap();
    let busy = |e: staging::Error| assert_eq!(e.code, "INGEST_BUSY", "{e:?}");
    busy(
        s.write("s1", 0, 1000, &hash_of(&bytes[..1000]))
            .unwrap_err(),
    );
    busy(s.resume(tmp.path(), "s1", 3000, 0).unwrap_err());
    busy(s.discard(tmp.path(), "s1").unwrap_err());
    busy(s.digest("s1").unwrap_err());
    drop(w);
    // Two threads at once: one writer, one `INGEST_BUSY`.
    let s = Arc::new(s);
    let gate = Arc::new(Barrier::new(2));
    let hash = hash_of(&bytes[..1000]);
    let runs: Vec<_> = (0..2)
        .map(|_| {
            let (s, gate, hash) = (s.clone(), gate.clone(), hash.clone());
            std::thread::spawn(move || {
                gate.wait();
                let w = s.write("s1", 0, 1000, &hash);
                gate.wait();
                w.map(|_| ()).map_err(|e| e.code)
            })
        })
        .collect();
    let got: Vec<_> = runs.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(got.iter().filter(|r| r.is_ok()).count(), 1, "{got:?}");
    assert!(got.contains(&Err("INGEST_BUSY".into())), "{got:?}");
    // Discard ends it: the folder is gone and the id is unknown.
    s.discard(tmp.path(), "s1").unwrap();
    assert!(fs::symlink_metadata(tmp.path().join("s1")).is_err());
    assert_eq!(
        s.write("s1", 0, 1, &hash_of(b"x")).unwrap_err().code,
        "INGEST_NOT_FOUND"
    );
    // A discard of what is not there is done already.
    s.discard(tmp.path(), "s1").unwrap();
}

// Review of Task 2 (Codex, FIX): the items below each failed before their fix.

/// Item 1: a discard holds its session through the deletion, so a resume (or an open) racing it
/// never leaves a live session over the removed file, whether or not the session was open here.
#[test]
fn discard_holds_the_session_through_deletion() {
    for open_here in [true, false] {
        let tmp = root();
        let dir = tmp.path().to_path_buf();
        let bytes = media(3000);
        {
            let s = Sessions::default();
            s.open(&dir, "s1", 3000).unwrap();
            chunk(&s, "s1", &bytes, 0, 1000, 1000);
        }
        let s = Sessions::default();
        if open_here {
            s.resume(&dir, "s1", 3000, 1000).unwrap();
        }
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (d, got) = (dir.clone(), seen.clone());
        s.before_remove_for_test(move |s| {
            let mut got = got.lock().unwrap();
            got.push(
                s.resume(&d, "s1", 3000, 1000)
                    .map(|_| ())
                    .map_err(|e| e.code),
            );
            got.push(s.open(&d, "s1", 3000).map_err(|e| e.code));
            got.push(
                s.write("s1", 1000, 10, &hash_of(b"x"))
                    .map(|_| ())
                    .map_err(|e| e.code),
            );
        });
        s.discard(&dir, "s1").unwrap();
        let busy = Err("INGEST_BUSY".to_string());
        assert_eq!(
            *seen.lock().unwrap(),
            vec![busy.clone(), busy.clone(), busy],
            "open here: {open_here}"
        );
        assert!(fs::symlink_metadata(dir.join("s1")).is_err());
        assert_eq!(
            s.write("s1", 1000, 10, &hash_of(b"x")).unwrap_err().code,
            "INGEST_NOT_FOUND"
        );
        assert_eq!(
            s.resume(&dir, "s1", 3000, 1000).unwrap_err().code,
            "INGEST_NOT_FOUND"
        );
    }
}

/// Item 2: a live session belongs to the staging root it was opened under.
#[test]
fn session_bound_to_its_staging_root() {
    let (a, b) = (root(), root());
    let s = Sessions::default();
    let bytes = media(3000);
    s.open(a.path(), "s1", 3000).unwrap();
    chunk(&s, "s1", &bytes, 0, 1000, 1000);
    for e in [
        s.resume(b.path(), "s1", 3000, 1000).unwrap_err(),
        s.discard(b.path(), "s1").unwrap_err(),
        s.open(b.path(), "s1", 3000).unwrap_err(),
    ] {
        assert!(
            ["INVALID_REQUEST", "ALREADY_EXISTS"].contains(&e.code.as_str()),
            "{e:?}"
        );
    }
    let e = s.discard(b.path(), "s1").unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("INVALID_REQUEST", &serde_json::json!("otherStagingRoot"))
    );
    // Nothing moved: the session goes on under its own root.
    assert_eq!(fs::metadata(data(a.path(), "s1")).unwrap().len(), 1000);
    assert_eq!(s.resume(a.path(), "s1", 3000, 1000).unwrap(), 1000);
    assert_eq!(chunk(&s, "s1", &bytes, 1000, 2000, 1000), 3000);
}

/// Item 2: ids are the server's canonical lower-case ones, the same name in the table and on disk.
#[test]
fn session_ids_are_lowercase_canonical() {
    let tmp = root();
    let s = Sessions::default();
    for bad in ["S1", "sA", "ABC"] {
        assert_eq!(
            s.open(tmp.path(), bad, 10).unwrap_err().code,
            "INVALID_REQUEST",
            "{bad}"
        );
        assert_eq!(
            s.resume(tmp.path(), bad, 10, 0).unwrap_err().code,
            "INVALID_REQUEST",
            "{bad}"
        );
        assert_eq!(
            s.discard(tmp.path(), bad).unwrap_err().code,
            "INVALID_REQUEST",
            "{bad}"
        );
    }
    s.open(tmp.path(), "a-z_09", 10).unwrap();
}

/// The coordinator's rule: an id open here is `ALREADY_EXISTS` while idle, `INGEST_BUSY` while a
/// call has it.
#[test]
fn open_of_a_live_id() {
    let (tmp, s, bytes) = setup(3000);
    assert_eq!(
        s.open(tmp.path(), "s1", 3000).unwrap_err().code,
        "ALREADY_EXISTS"
    );
    let w = s.write("s1", 0, 1000, &hash_of(&bytes[..1000])).unwrap();
    assert_eq!(
        s.open(tmp.path(), "s1", 3000).unwrap_err().code,
        "INGEST_BUSY"
    );
    drop(w);
}

/// Re-review 4: a resume cuts, then rehashes `[0, offset)` from the file, and only then takes the
/// new offset and hasher; a rehash that fails poisons the session (only a discard is taken).
#[test]
fn failed_rehash_poisons() {
    let bytes = media(3000);
    let tmp = root();
    {
        let s = Sessions::default();
        s.open(tmp.path(), "s1", 3000).unwrap();
        chunk(&s, "s1", &bytes, 0, 3000, 1000);
    }
    let s = Sessions::default();
    s.fail_next_read_for_test();
    let e = s.resume(tmp.path(), "s1", 3000, 2000).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["op"]),
        ("IO_ERROR", &"read".into())
    );
    assert_poisoned(&s, tmp.path(), 2000);
}

/// Item 5: the chunk at offset 0 covers the sniff's head (512 bytes, or all of a smaller upload).
#[test]
fn first_chunk_must_cover_the_sniff_head() {
    let (tmp, s, bytes) = setup(4096);
    for len in [1u64, 511] {
        let e = s
            .write("s1", 0, len, &hash_of(&bytes[..len as usize]))
            .unwrap_err();
        assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
        assert_eq!(e.details["reason"], "firstChunkShort");
    }
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 0);
    // A valid MP4 starts with 0x00: its 512 bytes sniff as media.
    assert_eq!(bytes[0], 0);
    assert_eq!(chunk(&s, "s1", &bytes, 0, 512, 100), 512);
    // An upload smaller than the head is sniffed whole.
    let s2 = Sessions::default();
    s2.open(tmp.path(), "s2", 40).unwrap();
    assert_eq!(
        s2.write("s2", 0, 39, &hash_of(&bytes[..39]))
            .unwrap_err()
            .details["reason"],
        "firstChunkShort"
    );
    assert_eq!(chunk(&s2, "s2", &bytes, 0, 40, 40), 40);
}

/// Item 6: a staging root that is itself a link is refused.
#[cfg(unix)]
#[test]
fn linked_staging_root_refused() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = root();
    let real = tmp.path().join("real");
    fs::create_dir(&real).unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(&real, tmp.path().join("ingest")).unwrap();
    let s = Sessions::default();
    // A trailing `/` (or `/.`) would have the kernel follow the link before `O_NOFOLLOW` applies.
    for name in ["ingest", "ingest/", "ingest//", "ingest/.", "real/."] {
        let dir = tmp.path().join(name);
        let e = s.open(&dir, "s1", 10).unwrap_err();
        assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{name}: {e:?}");
        assert_eq!(fs::read_dir(&real).unwrap().count(), 0, "{name}");
        assert_eq!(
            s.resume(&dir, "s1", 10, 0).unwrap_err().code,
            "SERVER_DATA_UNSAFE",
            "{name}"
        );
        assert_eq!(
            s.discard(&dir, "s1").unwrap_err().code,
            "SERVER_DATA_UNSAFE"
        );
    }
    // A real folder named with a trailing `/` is that folder.
    s.open(&tmp.path().join("real/"), "s1", 10).unwrap();
    assert!(real.join("s1").join("data").is_file());
}

/// Items 3 and 6: a staging file with a second link is refused.
#[cfg(unix)]
#[test]
fn hard_linked_staging_refused() {
    let tmp = root();
    {
        let s = Sessions::default();
        s.open(tmp.path(), "s1", 10).unwrap();
    }
    fs::hard_link(data(tmp.path(), "s1"), tmp.path().join("other")).unwrap();
    let e = Sessions::default()
        .resume(tmp.path(), "s1", 10, 0)
        .unwrap_err();
    assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{e:?}");
    assert_eq!(e.details["problems"], serde_json::json!(["links 2"]));
}

/// A discard removes its own names only: a second link to `data` keeps its bytes (Unix unlinks
/// the session's name; Windows refuses a staging file with two links).
#[test]
fn discard_keeps_a_second_link_to_data() {
    let tmp = root();
    {
        let s = Sessions::default();
        s.open(tmp.path(), "s1", 10).unwrap();
    }
    let other = tmp.path().join("other");
    fs::hard_link(data(tmp.path(), "s1"), &other).unwrap();
    let discarded = Sessions::default().discard(tmp.path(), "s1");
    if cfg!(windows) {
        assert_eq!(discarded.unwrap_err().code, "SERVER_DATA_UNSAFE");
    } else {
        discarded.unwrap();
        assert!(fs::symlink_metadata(tmp.path().join("s1")).is_err());
    }
    assert!(other.is_file());
}

/// Re-review 4, finding B: a discard that fails leaves the session discard-pending: poisoned, so
/// a resume, a write or an open is refused; a retried discard repeats the deletion and succeeds
/// once the folder is gone.
#[test]
fn failed_discard_leaves_session_discard_pending() {
    let tmp = root();
    {
        let s = Sessions::default();
        s.open(tmp.path(), "s1", 3000).unwrap();
    }
    fs::remove_file(data(tmp.path(), "s1")).unwrap();
    fs::create_dir(data(tmp.path(), "s1")).unwrap();
    let s = Sessions::default();
    s.discard(tmp.path(), "s1").unwrap_err();
    assert_poisoned(&s, tmp.path(), 0);
    assert_eq!(
        s.open(tmp.path(), "s1", 3000).unwrap_err().code,
        "ALREADY_EXISTS"
    );
    fs::remove_dir(data(tmp.path(), "s1")).unwrap();
    s.discard(tmp.path(), "s1").unwrap();
    assert!(fs::symlink_metadata(tmp.path().join("s1")).is_err());
    assert_eq!(
        s.resume(tmp.path(), "s1", 3000, 0).unwrap_err().code,
        "INGEST_NOT_FOUND"
    );
}

/// Re-review 4: a discard whose folder is not empty fails (`data` already gone) and the session
/// stays discard-pending; the retry repeats the same two removals and succeeds once it can.
#[test]
fn discard_retry_after_a_folder_not_empty() {
    let (tmp, s, bytes) = setup(3000);
    chunk(&s, "s1", &bytes, 0, 1000, 1000);
    let extra = tmp.path().join("s1").join("extra");
    fs::write(&extra, b"x").unwrap();
    s.discard(tmp.path(), "s1").unwrap_err();
    assert!(!data(tmp.path(), "s1").exists());
    assert_poisoned(&s, tmp.path(), 1000);
    fs::remove_file(&extra).unwrap();
    s.discard(tmp.path(), "s1").unwrap();
    assert!(fs::symlink_metadata(tmp.path().join("s1")).is_err());
    // A discard of what is already gone succeeds.
    s.discard(tmp.path(), "s1").unwrap();
}

/// Item 7, re-review 4: a cut back that fails is reported and poisons the session; so does a
/// failed write whose cut back succeeds. A refusal whose cut back succeeds, a normal abort and a
/// dropped chunk do not.
#[test]
fn rollback_failure_is_reported() {
    let (tmp, s, bytes) = setup(3000);
    chunk(&s, "s1", &bytes, 0, 1000, 1000);
    // A refused chunk and an abort, each cut back: the session goes on.
    let mut w = s.write("s1", 1000, 1000, &hash_of(b"other")).unwrap();
    w.push(&bytes[1000..2000]).unwrap();
    assert_eq!(w.end().unwrap_err().code, "INGEST_CHUNK_HASH");
    let mut w = s
        .write("s1", 1000, 1000, &hash_of(&bytes[1000..2000]))
        .unwrap();
    w.push(&bytes[1000..1500]).unwrap();
    w.abort().unwrap();
    let mut w = s
        .write("s1", 1000, 1000, &hash_of(&bytes[1000..2000]))
        .unwrap();
    w.push(&bytes[1000..1500]).unwrap();
    drop(w);
    assert_eq!(s.digest("s1").unwrap().offset, 1000);
    // A failing write whose cut back fails too.
    s.fail_writes_after_for_test("s1", 1500);
    s.fail_truncate_for_test("s1");
    let mut w = s
        .write("s1", 1000, 1000, &hash_of(&bytes[1000..2000]))
        .unwrap();
    let e = w.push(&bytes[1000..2000]).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["op"]),
        ("IO_ERROR", &serde_json::json!("truncate")),
        "{e:?}"
    );
    drop(w);
    assert_poisoned(&s, tmp.path(), 1000);
    s.discard(tmp.path(), "s1").unwrap();
    // A failing write whose cut back succeeds poisons too; so does an abort whose cut fails.
    for abort in [false, true] {
        s.open(tmp.path(), "s1", 3000).unwrap();
        chunk(&s, "s1", &bytes, 0, 1000, 1000);
        if !abort {
            s.fail_writes_after_for_test("s1", 1500);
        }
        let mut w = s
            .write("s1", 1000, 1000, &hash_of(&bytes[1000..2000]))
            .unwrap();
        if abort {
            w.push(&bytes[1000..1500]).unwrap();
            w.fail_truncate_for_test();
            assert_eq!(w.abort().unwrap_err().details["op"], "truncate");
        } else {
            let e = w.push(&bytes[1000..2000]).unwrap_err();
            assert_eq!(e.details["op"], "write", "{e:?}");
            assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 1000);
        }
        assert_poisoned(&s, tmp.path(), 1000);
        s.discard(tmp.path(), "s1").unwrap();
    }
}

/// Re-review 4, finding A: a resume whose cut succeeded but whose sync failed poisons the
/// session: the live record is never restored over the cut file, so no later write lands.
#[test]
fn failed_resume_after_truncate_poisons() {
    let (tmp, s, bytes) = setup(3000);
    chunk(&s, "s1", &bytes, 0, 1024, 1024);
    s.fail_next_sync_for_test();
    let e = s.resume(tmp.path(), "s1", 3000, 512).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["op"]),
        ("IO_ERROR", &"sync".into())
    );
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 512);
    for offset in [512, 1024] {
        let e = s.write("s1", offset, 10, &hash_of(b"x")).unwrap_err();
        assert_eq!(e.details["reason"], "poisoned", "{offset}: {e:?}");
    }
    assert_poisoned(&s, tmp.path(), 512);
    s.discard(tmp.path(), "s1").unwrap();
    assert!(fs::symlink_metadata(tmp.path().join("s1")).is_err());
}

/// An owner-only folder at `p` (a staging root of its own).
fn private_dir(p: &Path) {
    fin_registry::private::create_dir(p).unwrap();
}

/// Re-review 5, item 1: a discard holds the session before it opens the root: a root that
/// cannot be opened leaves the session poisoned and discard-pending, and the retry removes it.
#[test]
fn discard_whose_root_open_fails_stays_pending() {
    let (tmp, s, bytes) = setup(3000);
    chunk(&s, "s1", &bytes, 0, 1000, 1000);
    s.fail_next_root_open_for_test();
    let e = s.discard(tmp.path(), "s1").unwrap_err();
    assert_eq!(e.code, "IO_ERROR", "{e:?}");
    assert_poisoned(&s, tmp.path(), 1000);
    assert!(data(tmp.path(), "s1").is_file());
    s.discard(tmp.path(), "s1").unwrap();
    assert!(fs::symlink_metadata(tmp.path().join("s1")).is_err());
    assert_eq!(s.digest("s1").unwrap_err().code, "INGEST_NOT_FOUND");
}

/// Re-review 5, item 1: a discard whose root is gone succeeds by ending the session here too,
/// a discard-pending one or (Unix, where an open file does not keep its folder) a live one.
#[test]
fn discard_with_the_root_gone_ends_the_session() {
    let tmp = root();
    let dir = tmp.path().join("ingest");
    private_dir(&dir);
    {
        let s = Sessions::default();
        s.open(&dir, "s1", 3000).unwrap();
    }
    fs::write(dir.join("s1").join("extra"), b"x").unwrap();
    let s = Sessions::default();
    s.discard(&dir, "s1").unwrap_err();
    fs::remove_dir_all(&dir).unwrap();
    s.discard(&dir, "s1").unwrap();
    assert_eq!(s.digest("s1").unwrap_err().code, "INGEST_NOT_FOUND");
    if cfg!(unix) {
        private_dir(&dir);
        s.open(&dir, "s2", 3000).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        s.discard(&dir, "s2").unwrap();
        let e = s.write("s2", 0, 512, &hash_of(b"x")).unwrap_err();
        assert_eq!(e.code, "INGEST_NOT_FOUND", "{e:?}");
    }
}

/// Re-review 5, item 2: an I/O failure reopening a staging file after a restart leaves a
/// discard-only record, so a second resume cannot reopen it and make the session writable.
#[test]
fn failed_reopen_poisons() {
    let tmp = root();
    {
        let s = Sessions::default();
        s.open(tmp.path(), "s1", 3000).unwrap();
    }
    let s = Sessions::default();
    s.fail_next_reopen_for_test();
    let e = s.resume(tmp.path(), "s1", 3000, 0).unwrap_err();
    assert_eq!(e.code, "IO_ERROR", "{e:?}");
    assert_poisoned(&s, tmp.path(), 0);
    // Re-review 6, item 1: a discard naming another root that does not exist is refused and
    // keeps the record bound to this one.
    let missing = tmp.path().join("missing");
    let e = s.discard(&missing, "s1").unwrap_err();
    assert_eq!(e.details["reason"], "otherStagingRoot", "{e:?}");
    assert_poisoned(&s, tmp.path(), 0);
    assert!(data(tmp.path(), "s1").is_file());
    s.discard(tmp.path(), "s1").unwrap();
    assert!(fs::symlink_metadata(tmp.path().join("s1")).is_err());
}

/// Re-review 6, item 2: a folder planted at `data` is an unsafe file to a resume after a
/// restart, which leaves no record (not an I/O failure that would leave a discard-only one).
#[test]
fn resume_with_a_folder_at_data_is_unsafe() {
    let tmp = root();
    {
        let s = Sessions::default();
        s.open(tmp.path(), "s1", 3000).unwrap();
    }
    let at = data(tmp.path(), "s1");
    fs::remove_file(&at).unwrap();
    fs::create_dir(&at).unwrap();
    let s = Sessions::default();
    let e = s.resume(tmp.path(), "s1", 3000, 0).unwrap_err();
    assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{e:?}");
    assert_eq!(s.digest("s1").unwrap_err().code, "INGEST_NOT_FOUND");
}

/// Re-review 5, item 3: a link planted at `data` (a symlink; a junction on Windows) is removed
/// itself by a discard, never followed: what it leads to stays.
#[test]
fn discard_removes_a_link_at_data_not_its_target() {
    let tmp = root();
    {
        let s = Sessions::default();
        s.open(tmp.path(), "s1", 10).unwrap();
    }
    let target = tmp.path().join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep"), b"keep").unwrap();
    let at = data(tmp.path(), "s1");
    fs::remove_file(&at).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &at).unwrap();
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&at)
            .arg(&target)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    Sessions::default().discard(tmp.path(), "s1").unwrap();
    assert!(fs::symlink_metadata(tmp.path().join("s1")).is_err());
    assert_eq!(fs::read(target.join("keep")).unwrap(), b"keep");
}

/// Item 8: a piece is at most 1 MiB.
#[test]
fn piece_over_1mib_refused() {
    let n = staging::MAX_PIECE + 1;
    let bytes = media(n);
    let (tmp, s, _) = setup(n);
    let mut w = s.write("s1", 0, n as u64, &hash_of(&bytes)).unwrap();
    let e = w.push(&bytes).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("INVALID_REQUEST", &serde_json::json!("pieceTooLarge"))
    );
    // The napi wrapper refuses an uncopied piece with the same error, ending the chunk the same way.
    assert_eq!(e.details, staging::piece_too_large().details);
    assert_eq!(w.push(&bytes[..1]).unwrap_err().code, "INVALID_REQUEST");
    drop(w);
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 0);
    assert_eq!(chunk(&s, "s1", &bytes, 0, n, staging::MAX_PIECE), n as u64);
}

/// Item 4: a resume of a session opened in this process reads the handle it was created with
/// (on Windows that handle was write-only at the first review; a reopened one was not, which is
/// why no earlier test saw it).
#[test]
fn resume_of_a_session_opened_here_reads_its_own_handle() {
    let (tmp, s, bytes) = setup(3000);
    chunk(&s, "s1", &bytes, 0, 2048, 1000);
    assert_eq!(s.resume(tmp.path(), "s1", 3000, 2048).unwrap(), 2048);
    assert_eq!(s.digest("s1").unwrap().hash, blake3::hash(&bytes[..2048]));
    assert_eq!(s.resume(tmp.path(), "s1", 3000, 1000).unwrap(), 1000);
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 1000);
    assert_eq!(chunk(&s, "s1", &bytes, 1000, 2000, 1000), 3000);
    assert_eq!(s.digest("s1").unwrap().hash, blake3::hash(&bytes));
}

/// The staging root on Windows: an owner-only DACL and no reparse point (the Unix rows are
/// `staging_is_owner_only` and the link tests above). Needs a Windows run (`icacls`, `mklink`).
#[cfg(windows)]
mod windows_root {
    use super::*;

    fn cmd(line: &str) {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new("cmd")
            .arg("/C")
            .raw_arg(line)
            .output()
            .unwrap();
        assert!(out.status.success(), "{line}: {out:?}");
    }

    /// An owner-only staging root, made the way the registry makes its private folders.
    fn owner_only(tmp: &Path) -> PathBuf {
        let d = tmp.join("ingest");
        fin_registry::private::create_dir(&d).unwrap();
        d
    }

    fn refused(dir: &Path) {
        let e = Sessions::default().open(dir, "s1", 10).unwrap_err();
        assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{e:?}");
        assert!(fs::symlink_metadata(dir.join("s1")).is_err());
    }

    #[test]
    fn an_owner_only_root_is_taken() {
        let tmp = tempfile::tempdir().unwrap();
        let d = owner_only(tmp.path());
        Sessions::default().open(&d, "s1", 10).unwrap();
        assert!(data(&d, "s1").is_file());
    }

    #[test]
    fn a_root_others_may_read_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let d = owner_only(tmp.path());
        // Users (S-1-5-32-545) read, Everyone (S-1-1-0) read: each alone makes it unsafe.
        for sid in ["S-1-5-32-545", "S-1-1-0"] {
            cmd(&format!(
                "icacls \"{}\" /grant *{sid}:(OI)(CI)R",
                d.display()
            ));
            refused(&d);
            cmd(&format!("icacls \"{}\" /remove:g *{sid}", d.display()));
        }
        Sessions::default().open(&d, "s1", 10).unwrap();
    }

    #[test]
    fn a_root_that_is_a_link_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let target = owner_only(tmp.path());
        let junction = tmp.path().join("junction");
        cmd(&format!(
            "mklink /J \"{}\" \"{}\"",
            junction.display(),
            target.display()
        ));
        refused(&junction);
        let symlink = tmp.path().join("symlink");
        // A directory symlink needs Developer Mode or the privilege; skip the row without it.
        if std::os::windows::fs::symlink_dir(&target, &symlink).is_ok() {
            refused(&symlink);
        }
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    }
}
