//! A matte job's staged inputs (`src/media/matte_stage.rs`, 6D Task 17). The crate is a napi
//! `cdylib` with nothing to link natively, so this includes the napi-free module, as
//! `media_inputs.rs` does.

// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]
#![cfg(unix)]

#[path = "../src/media/matte_stage.rs"]
mod matte_stage;

use fin_media::jobs::{MatteEncodeParams, chunk_file, chunk_header};
use fin_media::{FrameEntry, SampleTable};
use matte_stage::stage_inputs;
use std::fs;
use std::path::Path;

fn frame(i: i64) -> FrameEntry {
    FrameEntry {
        pts: i * 1000,
        ct: i * 1000,
        duration: 1000,
        keyframe: i == 0,
        decode_index: i as u32,
        offset: 0,
        size: 1,
    }
}

fn params() -> MatteEncodeParams {
    MatteEncodeParams {
        project_id: "p1".into(),
        source: "a1".into(),
        frames: 2,
        width: 64,
        height: 64,
        branch: None,
        tx_id: None,
        producer: Some("j1".into()),
        author: None,
    }
}

/// `<data>/media/mattes/j1/alpha-000000.bin` (a whole chunk, `cut` bytes short) and an empty
/// `<data>/jobs/j2/in/`; answers the chunk's bytes.
fn layout(data: &Path, cut: usize) -> Vec<u8> {
    let p = params();
    let staged = data.join("media").join("mattes").join("j1");
    fs::create_dir_all(&staged).unwrap();
    let header = chunk_header(0, p.frames, p.size());
    let mut chunk = header.encode().to_vec();
    chunk.resize(header.file_bytes() as usize, 7);
    fs::write(staged.join(chunk_file(0)), &chunk[..chunk.len() - cut]).unwrap();
    fs::create_dir_all(data.join("jobs").join("j2").join("in")).unwrap();
    chunk
}

fn table() -> SampleTable {
    SampleTable::new(1000, (0..3).map(frame).collect()).unwrap()
}

/// A server data below a linked folder (macOS `/var`, a symlinked home): the staging and the
/// job's `in/` are both the host's own, so the link above them is resolved, not refused.
#[test]
fn staged_chunks_below_a_linked_server_data() {
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("real");
    fs::create_dir(&real).unwrap();
    let data = tmp.path().join("linked");
    std::os::unix::fs::symlink(&real, &data).unwrap();
    let chunk = layout(&data, 0);
    let staged = data.join("media").join("mattes").join("j1");
    let input = data.join("jobs").join("j2").join("in");
    assert_eq!(
        stage_inputs(&table(), &params(), &staged, &input).unwrap(),
        1
    );
    let copied = real.join("jobs").join("j2").join("in");
    assert_eq!(fs::read(copied.join(chunk_file(0))).unwrap(), chunk);
    assert!(copied.join("table.bin").is_file());
}

/// A link at the staging itself is still refused: only the host's links above it resolve.
#[test]
fn a_linked_staging_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    layout(tmp.path(), 0);
    let mattes = tmp.path().join("media").join("mattes");
    std::os::unix::fs::symlink(mattes.join("j1"), mattes.join("j3")).unwrap();
    let input = tmp.path().join("jobs").join("j2").join("in");
    let e = stage_inputs(&table(), &params(), &mattes.join("j3"), &input).unwrap_err();
    assert_eq!(e.code, fin_shm::SHM_REFUSED, "{e:?}");
    assert_eq!(e.details["reason"], "link", "{e:?}");
    // Named as staged, with its producer, as the chunk checks' own refusals (review S6).
    assert_eq!(
        (&e.details["file"], &e.details["producer"]),
        (
            &serde_json::json!("staged/alpha-000000.bin"),
            &serde_json::json!("j3")
        ),
        "{e:?}"
    );
}

/// The checked open's refusals name the staged chunk too, keeping their reason (review S6).
#[test]
fn a_missing_staged_chunk_is_named_as_staged() {
    let tmp = tempfile::tempdir().unwrap();
    layout(tmp.path(), 0);
    let staged = tmp.path().join("media").join("mattes").join("j1");
    fs::remove_file(staged.join(chunk_file(0))).unwrap();
    let input = tmp.path().join("jobs").join("j2").join("in");
    let e = stage_inputs(&table(), &params(), &staged, &input).unwrap_err();
    assert_eq!(e.code, fin_shm::SHM_REFUSED, "{e:?}");
    assert_eq!(e.details["reason"], "missing", "{e:?}");
    assert_eq!(
        (&e.details["file"], &e.details["producer"]),
        (
            &serde_json::json!("staged/alpha-000000.bin"),
            &serde_json::json!("j1")
        ),
        "{e:?}"
    );
}

/// A short staged chunk names itself as staged, with its producer (it is not in `in/` yet).
#[test]
fn a_short_staged_chunk_is_named_as_staged() {
    let tmp = tempfile::tempdir().unwrap();
    layout(tmp.path(), 5);
    let staged = tmp.path().join("media").join("mattes").join("j1");
    let input = tmp.path().join("jobs").join("j2").join("in");
    let e = stage_inputs(&table(), &params(), &staged, &input).unwrap_err();
    assert_eq!(e.code, fin_shm::SHM_REFUSED, "{e:?}");
    assert_eq!(
        e.details,
        serde_json::json!({ "file": "staged/alpha-000000.bin", "producer": "j1", "reason": "truncated" })
    );
}

/// A source whose first frame is before 0 would shift every matte frame: refused, typed (O1).
#[test]
fn a_negative_first_pts_is_refused() {
    use matte_stage::check_start;
    let early = SampleTable::new(
        1000,
        (0..3)
            .map(|i| FrameEntry {
                pts: i * 1000 - 500,
                ..frame(i)
            })
            .collect(),
    )
    .unwrap();
    let e = check_start("a1", &early).unwrap_err();
    assert_eq!(e.code, "ASSET_TYPE_UNSUPPORTED");
    assert_eq!(
        e.details,
        serde_json::json!({ "asset": "a1", "reason": "negativeStart", "firstPts": -500 })
    );
    assert!(check_start("a1", &table()).is_ok());
}
