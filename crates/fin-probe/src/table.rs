//! A video file's presented-frame table (6D Task 17): what `media.matteEncode`'s `prepare` writes
//! as `in/table.bin`, so a matte is encoded at its source's times without the matte worker ever
//! opening the source.

use std::io::{self, Seek};
use std::path::Path;

use fin_container::{Demuxer, Limits};
use fin_core::CoreError;
use fin_media::SampleTable;
use serde_json::json;

use super::{FileMeta, fingerprint_matches, fingerprint_reader, io_error, open, with_path};

/// The video samples [`video_table`] reads (10 M, #224): it runs in `finisherd`'s process, under
/// the parse permits, so it stays below the workers' 16 Mi ([`crate::WORKER_MAX_SAMPLES`]) rather
/// than hand off; a matte's source past it (46 h at 60 fps) is `MEDIA_LIMIT` at it. No worker
/// kind builds a table for a matte (its encode never opens the source).
pub const VIDEO_TABLE_MAX_SAMPLES: u32 = 10_000_000;

/// The fingerprint, whether the file holds the content `expected` names (checked with the
/// algorithm its tag names: [`fingerprint_matches`], so a `legacy` asset's `fp1` is checked as
/// `fp1`) and the first video track's table of the file at `path`, all through one handle opened
/// as [`super::probe`] opens (a regular file, never blocking). A file with no video track is
/// `NOT_FOUND {kind: videoTrack}`; the container's refusals are the probe's, at
/// [`VIDEO_TABLE_MAX_SAMPLES`], the audio track never read.
pub fn video_table(path: &Path, expected: &str) -> Result<(String, bool, SampleTable), CoreError> {
    let (mut file, meta) = open::open(path).map_err(|r| r.into_core(path, None))?;
    let meta = FileMeta::of(&meta);
    let fp = fingerprint_reader(&mut file, meta).map_err(|e| io_error(path, &e))?;
    // A stored value of the record's own tag is compared as it is; any other (`fp1` on a
    // `legacy` asset, `blake3`) is computed with its own algorithm.
    let same = fp == expected
        || (expected.split_once(':').map(|(t, _)| t) != fp.split_once(':').map(|(t, _)| t)
            && fingerprint_matches(expected, &mut file, meta).map_err(|e| io_error(path, &e))?);
    file.seek(io::SeekFrom::Start(0))
        .map_err(|e| io_error(path, &e))?;
    // One of the process's parse permits until the table is built (MEDIAIO-2); `MEDIA_BUSY` when
    // none frees in time. Only the video track is read (a matte needs no audio).
    let _permit = super::gate::permit().map_err(|e| with_path(e, path))?;
    let limits = Limits {
        max_samples: VIDEO_TABLE_MAX_SAMPLES,
        ..Limits::default()
    };
    let d =
        Demuxer::open_video(io::BufReader::new(file), &limits).map_err(|e| with_path(e, path))?;
    let table = d.video().map(|v| v.table.clone()).ok_or_else(|| {
        CoreError::new("NOT_FOUND", "the file has no video track")
            .with_details(json!({ "kind": "videoTrack" }))
    })?;
    Ok((fp, same, table))
}
