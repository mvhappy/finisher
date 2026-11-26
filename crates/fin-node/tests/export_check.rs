//! The host's check of an export a render worker wrote (`checkExportOutput`, plan 6E Task 13,
//! Decision 15; #778): an export as a worker writes it passes, a report that differs from the
//! file is `PLAN_MISMATCH {reason: exportReport}`, and a file whose tables declare more samples
//! than the in-process limit (`fin_probe::IN_PROCESS_MAX_SAMPLES`) is handed to the
//! `media.exportCheck` worker before they are expanded (`MEDIA_LIMIT {inProcessLimit}`), or, past
//! the worker's limit too, refused here as the worker would refuse it. The crate is a napi
//! `cdylib`, so this includes the napi-free module (`src/media/export_verify.rs`).
//!
//! The tests measure this process's allocations, so they run one at a time (`SERIAL`).

#![cfg(feature = "test-hooks")]
// Tests build and inspect temporary files by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/media/export_verify.rs"]
mod export_verify;

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use fin_core::CoreError;
use fin_media::jobs::ExportReport;
use fin_media::{Size, VideoCodec};
use fin_probe::fixtures::{write_export_mp4, write_fragmented_mp4, write_sample_table_mp4};
use fin_probe::{CONTAINER_MAX_SAMPLES, IN_PROCESS_MAX_SAMPLES};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let now = LIVE.fetch_add(layout.size(), Ordering::SeqCst) + layout.size();
            PEAK.fetch_max(now, Ordering::SeqCst);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            if new_size >= layout.size() {
                let now = LIVE.fetch_add(new_size - layout.size(), Ordering::SeqCst) + new_size
                    - layout.size();
                PEAK.fetch_max(now, Ordering::SeqCst);
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::SeqCst);
            }
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

static SERIAL: Mutex<()> = Mutex::new(());

const MIB: usize = 1 << 20;

/// `f`'s result and the most it allocated above what was live before it.
fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = LIVE.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let out = f();
    (out, PEAK.load(Ordering::SeqCst) - base)
}

/// A temporary folder without a link in its path (`fin_shm::checked_open` refuses one).
fn tmp() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().canonicalize().unwrap();
    (t, p)
}

fn what(e: &CoreError) -> &str {
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["reason"], "exportReport", "{e:?}");
    e.details["what"].as_str().unwrap()
}

/// `report` for the file at `path` (a crafted one), its size the file's.
fn sized(mut report: ExportReport, path: &Path) -> ExportReport {
    report.bytes = std::fs::metadata(path).unwrap().len();
    report
}

#[test]
fn an_export_as_written_passes() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (_t, dir) = tmp();
    let path = dir.join("export.mp4");
    let report = write_export_mp4(&path, 30);
    export_verify::check(&path, &report, report.bytes).expect("the export matches its report");
}

/// The `what` a change of the report is refused with, and the change.
type Case = (&'static str, fn(&mut ExportReport));

#[test]
fn a_report_that_differs_is_a_mismatch() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (_t, dir) = tmp();
    let path = dir.join("export.mp4");
    let good = write_export_mp4(&path, 30);
    let cases: [Case; 5] = [
        ("frames", |r| r.frames += 1),
        ("size", |r| r.size = Size::new(640, 360)),
        ("videoCodec", |r| r.video.codec = VideoCodec::H264),
        ("audioFormat", |r| r.audio.channels = 1),
        ("samples", |r| r.verify.samples -= 1),
    ];
    for (want, change) in cases {
        let mut r = good.clone();
        change(&mut r);
        let e = export_verify::check(&path, &r, good.bytes).unwrap_err();
        assert_eq!(what(&e), want, "{e:?}");
    }
    let mut r = good.clone();
    r.bytes += 1;
    let e = export_verify::check(&path, &r, r.bytes).unwrap_err();
    assert_eq!(what(&e), "bytes");
}

/// #778: a file whose tables declare more samples than the in-process limit (a table, or a
/// fragment run that costs no bytes a sample; an export as a worker writes one) is handed to the
/// worker before its tables are expanded, with the fingerprint the worker's binding is checked
/// against: no track's sample list in this process grows past the limit, and the check allocates
/// a few buffers' worth. A file at the limit is demuxed here.
#[test]
fn an_export_over_the_in_process_limit_is_handed_to_a_worker_unexpanded() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (_t, dir) = tmp();
    let over = IN_PROCESS_MAX_SAMPLES + 1;
    let base = write_export_mp4(&dir.join("small.mp4"), 30);
    let table = dir.join("table.mp4");
    write_sample_table_mp4(&table, over);
    let frag = dir.join("frag.mp4");
    write_fragmented_mp4(&frag, over);
    let export = dir.join("export.mp4");
    let long = write_export_mp4(&export, over);
    for (path, report) in [
        (&table, sized(base.clone(), &table)),
        (&frag, sized(base.clone(), &frag)),
        (&export, long),
    ] {
        let (out, peak) = peak_of(|| export_verify::check(path, &report, report.bytes));
        let e = out.unwrap_err();
        assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
        assert_eq!(e.details["inProcessLimit"], true, "{e:?}");
        assert_eq!(e.details["limit"], "maxSamples", "{e:?}");
        assert_eq!(e.details["max"], IN_PROCESS_MAX_SAMPLES, "{e:?}");
        assert_eq!(e.details["value"], over, "{e:?}");
        assert_eq!(e.details["size"], report.bytes, "{e:?}");
        assert_eq!(
            e.details["fingerprint"],
            fin_probe::fingerprint(path).unwrap()
        );
        assert!(peak < 8 * MIB, "{} MiB", peak / MIB);
    }
    // A file at the limit is demuxed: the check goes on to the codecs (these tables' sample
    // entries are no codec's).
    let at = dir.join("at.mp4");
    write_sample_table_mp4(&at, IN_PROCESS_MAX_SAMPLES);
    let e = export_verify::check(&at, &sized(base, &at), u64::MAX).unwrap_err();
    assert_eq!(what(&e), "videoCodec", "{e:?}");
    assert!(
        fin_container::samples_peak() <= u64::from(IN_PROCESS_MAX_SAMPLES),
        "{}",
        fin_container::samples_peak()
    );
}

/// A file that declares more samples than the worker reads too (the container's default limit,
/// what this check read before #778) is refused here as the worker refuses it, unexpanded.
#[test]
fn an_export_over_the_worker_limit_is_refused_here() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (_t, dir) = tmp();
    let base = write_export_mp4(&dir.join("small.mp4"), 30);
    let huge = dir.join("huge.mp4");
    write_sample_table_mp4(&huge, CONTAINER_MAX_SAMPLES + 1);
    let report = sized(base, &huge);
    let (out, peak) = peak_of(|| export_verify::check(&huge, &report, report.bytes));
    let e = out.unwrap_err();
    assert_eq!(what(&e), "container", "{e:?}");
    assert_eq!(e.details["actual"], "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["limit"], "maxSamples", "{e:?}");
    assert_eq!(e.details["max"], CONTAINER_MAX_SAMPLES, "{e:?}");
    assert!(peak < 8 * MIB, "{} MiB", peak / MIB);
}
