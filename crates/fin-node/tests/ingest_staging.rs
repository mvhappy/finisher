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

fn setup(bytes: usize) -> (tempfile::TempDir, Sessions, Vec<u8>) {
    let tmp = tempfile::tempdir().unwrap();
    let s = Sessions::default();
    s.open(tmp.path(), "s1", bytes as u64).unwrap();
    (tmp, s, media(bytes))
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
    for piece in [1usize, 4093, 1 << 20, n] {
        // 1-byte pieces of a 2 MiB chunk are slow; the head and an odd tail keep the point.
        let len = if piece == 1 { 4096 } else { n };
        let tmp = tempfile::tempdir().unwrap();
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
    let tmp = tempfile::tempdir().unwrap();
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
    let tmp = tempfile::tempdir().unwrap();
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
    // The failed chunk ended: its writer takes nothing more, and the session goes on.
    assert!(w.push(&bytes[..1]).is_err());
    drop(w);
    let d = s.digest("s1").unwrap();
    assert_eq!((d.offset, d.hash), (1000, blake3::hash(&bytes[..1000])));
    assert_eq!(chunk(&s, "s1", &bytes, 1000, 2000, 1000), 3000);
    assert_eq!(fs::read(data(tmp.path(), "s1")).unwrap(), bytes);
    // An abort truncates back too.
    let (tmp, s, bytes) = setup(3000);
    let mut w = s.write("s1", 0, 1000, &hash_of(&bytes[..1000])).unwrap();
    w.push(&bytes[..900]).unwrap();
    w.abort();
    assert_eq!(fs::metadata(data(tmp.path(), "s1")).unwrap().len(), 0);
    assert_eq!(chunk(&s, "s1", &bytes, 0, 1000, 1000), 1000);
}

#[test]
fn resume_rebuilds_hasher() {
    let bytes = media(5000);
    let tmp = tempfile::tempdir().unwrap();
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
    let tmp = tempfile::tempdir().unwrap();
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
    let tmp = tempfile::tempdir().unwrap();
    let victim = tmp.path().join("victim");
    fs::create_dir(&victim).unwrap();
    let dir = tmp.path().join("ingest");
    fs::create_dir(&dir).unwrap();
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

#[cfg(unix)]
#[test]
fn staging_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let s = Sessions::default();
    s.open(tmp.path(), "s1", 10).unwrap();
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&tmp.path().join("s1")), 0o700);
    assert_eq!(mode(&data(tmp.path(), "s1")), 0o600);
    // A staging file someone else can read is refused on resume.
    drop(s);
    fs::set_permissions(data(tmp.path(), "s1"), fs::Permissions::from_mode(0o644)).unwrap();
    let s = Sessions::default();
    assert_eq!(
        s.resume(tmp.path(), "s1", 10, 0).unwrap_err().code,
        "SERVER_DATA_UNSAFE"
    );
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
