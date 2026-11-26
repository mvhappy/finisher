//! MEDIAIO-2 part 2: the probe the cold `media.probe` worker runs (`probe_file_in_worker`, at
//! `WORKER_MAX_SAMPLES`) answers what the in-process probe answers for a file both can read, its
//! fingerprint included; it reads a file the in-process limit hands off; and past its own limit
//! it is `MEDIA_LIMIT`, as the in-process probe then is without handing anything off.

use std::fs::File;
use std::path::Path;

use fin_probe::fixtures::{write_fragmented_mp4, write_sample_table_mp4};
use fin_probe::{
    CONTENT_HASH_MAX_BYTES, IN_PROCESS_MAX_SAMPLES, PROBE_VERSION, VIDEO_TABLE_MAX_SAMPLES,
    WORKER_MAX_SAMPLES, fingerprint, in_process_limit, probe, probe_file_in_worker, probe_svg,
};

fn in_worker(path: &Path) -> Result<fin_probe::Probe, fin_core::CoreError> {
    probe_file_in_worker(
        &mut File::open(path).unwrap(),
        path,
        Some(CONTENT_HASH_MAX_BYTES),
    )
}

#[test]
fn just_under_the_limit_the_worker_answers_what_the_process_does() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("under.mp4");
    write_sample_table_mp4(&path, IN_PROCESS_MAX_SAMPLES);
    // `asset.probe`'s own entry: the content hash through the same handle.
    let here = probe_svg(None, &path, None, Some(CONTENT_HASH_MAX_BYTES)).unwrap();
    let there = in_worker(&path).unwrap();
    assert_eq!(there, here);
    assert_eq!(there.fingerprint, fingerprint(&path).unwrap());
    assert!(there.content_hash.is_some());
}

#[test]
fn over_the_limit_the_process_hands_off_and_the_worker_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    for (name, write) in [
        ("table.mp4", write_sample_table_mp4 as fn(&Path, u32)),
        ("frag.mp4", write_fragmented_mp4),
    ] {
        let path = dir.path().join(name);
        write(&path, IN_PROCESS_MAX_SAMPLES + 1);
        let e = probe(&path).expect_err("over the in-process limit");
        assert!(in_process_limit(&e), "{name}: {e:?}");
        let there = in_worker(&path).unwrap();
        assert_eq!(there.fingerprint, e.details["fingerprint"], "{name}");
        assert_eq!(there.size, e.details["size"], "{name}");
        let video = there.media.as_ref().unwrap().video.as_ref().unwrap();
        assert_eq!(
            video.frames,
            u64::from(IN_PROCESS_MAX_SAMPLES) + 1,
            "{name}"
        );
    }
}

#[test]
fn past_the_worker_limit_both_are_media_limit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("huge.mp4");
    write_sample_table_mp4(&path, WORKER_MAX_SAMPLES + 1);
    let e = in_worker(&path).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT");
    assert_eq!(e.details["limit"], "maxSamples");
    assert_eq!(e.details["max"], WORKER_MAX_SAMPLES);
    // The table's count is past the worker's limit too: nothing to hand off.
    let here = probe(&path).unwrap_err();
    assert_eq!(here.code, "MEDIA_LIMIT");
    assert!(!in_process_limit(&here), "{here:?}");
    assert_eq!(here.details["max"], WORKER_MAX_SAMPLES);
}

/// A table or a fragment run that declares more samples than the file has bytes is refused in
/// process: nothing is handed to a worker (review S1).
#[test]
fn a_file_shorter_than_its_count_is_not_handed_off() {
    let dir = tempfile::tempdir().unwrap();
    let table = dir.path().join("table.mp4");
    write_sample_table_mp4(&table, 2 * IN_PROCESS_MAX_SAMPLES);
    let frag = dir.path().join("frag.mp4");
    write_fragmented_mp4(&frag, IN_PROCESS_MAX_SAMPLES + 1);
    for path in [&table, &frag] {
        // The header stays; the samples' bytes are cut away.
        let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        f.set_len(64 * 1024).unwrap();
        let e = probe(path).unwrap_err();
        assert!(!in_process_limit(&e), "{path:?}: {e:?}");
        assert!(
            matches!(e.code.as_str(), "MEDIA_CORRUPT" | "MEDIA_LIMIT"),
            "{e:?}"
        );
    }
    assert_eq!(probe(&table).unwrap_err().code, "MEDIA_CORRUPT");
}

/// One limit for every worker (#224): the decoders' default is the worker's, so a file the cold
/// probe reads, a decoder reads too; the library scan moved to it, so its catalogued probes are
/// redone (`PROBE_VERSION` 10); `video_table`, in process, stays at 10 M.
#[test]
fn every_worker_reads_up_to_the_worker_limit() {
    assert_eq!(WORKER_MAX_SAMPLES, 1 << 24);
    assert_eq!(
        fin_container::Limits::default().max_samples,
        WORKER_MAX_SAMPLES
    );
    assert_eq!(PROBE_VERSION, 9 + 1);
    assert_eq!(VIDEO_TABLE_MAX_SAMPLES, 10_000_000);
}

/// A matte's table reads the video track alone, in process at `VIDEO_TABLE_MAX_SAMPLES` (review
/// O3; #224).
#[test]
fn video_table_reads_the_video_at_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("over.mp4");
    write_sample_table_mp4(&path, IN_PROCESS_MAX_SAMPLES + 1);
    let fp = fingerprint(&path).unwrap();
    let (got, same, table) = fin_probe::video_table(&path, &fp).unwrap();
    assert_eq!((got, same), (fp, true));
    assert_eq!(table.len() as u64, u64::from(IN_PROCESS_MAX_SAMPLES) + 1);
    let huge = dir.path().join("huge.mp4");
    write_sample_table_mp4(&huge, VIDEO_TABLE_MAX_SAMPLES + 1);
    let fp = fingerprint(&huge).unwrap();
    let e = fin_probe::video_table(&huge, &fp).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["max"]),
        ("MEDIA_LIMIT", &serde_json::json!(VIDEO_TABLE_MAX_SAMPLES))
    );
}
