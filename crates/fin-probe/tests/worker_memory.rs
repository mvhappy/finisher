//! #224 (owner's decision of 2026-11-26): the worker's sample limit is 16 Mi samples a track, and
//! the cold workers that read such a file are sized to it. These measure, with a counting
//! allocator, what the worst shapes cost at that limit: two tracks of 16 Mi samples each in an
//! MP4's sample tables, in one fragment of a fragmented MP4, and in a WebM's blocks; and an MP4
//! whose tables are written out sample by sample, as long as `maxBoxBytes` lets them be. A probe
//! (`media.probe`) and a demuxer open (every decoder's, `media.exportCheck`'s) peak under
//! `WORKER_HEAP_PEAK`, from which the workers' memory limits were sized; a demuxer that stays
//! open holds under `WORKER_HEAP_HELD`. One past the limit is `MEDIA_LIMIT` at it, for each (the
//! explicit tables: `maxBoxBytes`, met first).
//!
//! Every test here measures the process's allocations, so they run one at a time (`SERIAL`).
//! They run in release builds only (`cargo test --release -p fin-probe --test worker_memory`):
//! a debug build takes minutes over these tables.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use fin_container::{Demuxer, Limits};
use fin_probe::fixtures::{
    EXPLICIT_MAX_SAMPLES, write_explicit_tables_mp4, write_fragmented_av_mp4,
    write_sample_table_av_mp4, write_webm_av,
};
use fin_probe::{
    FileMeta, WORKER_HEAP_HELD, WORKER_HEAP_PEAK, WORKER_MAX_SAMPLES, probe_reader_with_limit,
};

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
        // Counted as a copy (the old block live until the new one is filled): what an
        // allocator that cannot grow in place, or remap, commits at the peak.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            let now = LIVE.fetch_add(new_size, Ordering::SeqCst) + new_size;
            PEAK.fetch_max(now, Ordering::SeqCst);
            LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// One test at a time under `cargo test` (one process). Under cargo-nextest each test is its own
/// process, so `.config/nextest.toml`'s `worker-memory` group runs them one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

const MIB: u64 = 1 << 20;

/// The bytes allocated at the peak of `f`, above what was live when it started.
fn peak_of<T>(f: impl FnOnce() -> T) -> (T, u64) {
    let base = LIVE.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let out = f();
    (out, PEAK.load(Ordering::SeqCst).saturating_sub(base) as u64)
}

fn live() -> u64 {
    LIVE.load(Ordering::SeqCst) as u64
}

type Writer = fn(&Path, u32);

const SHAPES: [(&str, Writer); 3] = [
    ("table.mp4", write_sample_table_av_mp4),
    ("frag.mp4", write_fragmented_av_mp4),
    ("blocks.webm", write_webm_av),
];

fn probe_at_limit(path: &Path) -> Result<fin_probe::Probe, fin_core::CoreError> {
    let file = File::open(path).unwrap();
    let meta = FileMeta::of(&file.metadata().unwrap());
    probe_reader_with_limit(file, meta, path, WORKER_MAX_SAMPLES).probe
}

type Open = fn(BufReader<File>, &Limits) -> Result<Demuxer<BufReader<File>>, fin_core::CoreError>;

fn open_at_limit(path: &Path) -> Result<Demuxer<BufReader<File>>, fin_core::CoreError> {
    open_with(path, Demuxer::open)
}

fn open_with(path: &Path, open: Open) -> Result<Demuxer<BufReader<File>>, fin_core::CoreError> {
    let limits = Limits {
        max_samples: WORKER_MAX_SAMPLES,
        ..Limits::default()
    };
    open(BufReader::new(File::open(path).unwrap()), &limits)
}

/// The peak and held bytes of `open` of `path`.
fn costs(path: &Path, open: Open) -> (u64, u64) {
    let before = live();
    let (opened, peak) = peak_of(|| open_with(path, open));
    let d = opened.unwrap();
    let held = live() - before;
    drop(d);
    (peak, held)
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "16 Mi samples a track: minutes in debug, run with --release"
)]
fn two_tracks_at_the_worker_limit_fit_the_workers_memory() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    for (name, write) in SHAPES {
        let path = dir.path().join(name);
        write(&path, WORKER_MAX_SAMPLES);
        let (probed, probe_peak) = peak_of(|| probe_at_limit(&path));
        let probed = probed.unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let media = probed.media.as_ref().unwrap();
        assert_eq!(
            media.video.as_ref().unwrap().frames,
            u64::from(WORKER_MAX_SAMPLES)
        );
        assert!(media.audio.is_some(), "{name}");
        let before = live();
        let (opened, open_peak) = peak_of(|| open_at_limit(&path));
        let d = opened.unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(
            d.audio().unwrap().sample_count(),
            WORKER_MAX_SAMPLES as usize
        );
        let held = live() - before;
        drop(d);
        eprintln!(
            "{name}: probe peak {} MiB, open peak {} MiB, held {} MiB",
            probe_peak / MIB,
            open_peak / MIB,
            held / MIB
        );
        assert!(probe_peak <= WORKER_HEAP_PEAK, "{name}: probe {probe_peak}");
        assert!(open_peak <= WORKER_HEAP_PEAK, "{name}: open {open_peak}");
        assert!(held <= WORKER_HEAP_HELD, "{name}: held {held}");
        let (vp, vh) = costs(&path, Demuxer::open_video);
        let (ap, ah) = costs(&path, Demuxer::open_audio);
        eprintln!(
            "{name}: video alone peak {} MiB held {} MiB, audio alone peak {} MiB held {} MiB",
            vp / MIB,
            vh / MIB,
            ap / MIB,
            ah / MIB
        );
        // A frame reader and an audio reader of one source (`open_audio`) hold no more than one
        // full open, and the audio reader's open peaks at half a full one's bound.
        assert!(
            vp <= WORKER_HEAP_PEAK && vh + ah <= WORKER_HEAP_HELD,
            "{name}"
        );
        assert!(ap <= WORKER_HEAP_PEAK / 2, "{name}: audio {ap}");
    }
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "16 Mi samples a track: minutes in debug, run with --release"
)]
fn one_past_the_worker_limit_is_media_limit_for_every_shape() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    for (name, write) in SHAPES {
        let path = dir.path().join(name);
        write(&path, WORKER_MAX_SAMPLES + 1);
        for e in [
            probe_at_limit(&path).expect_err(name),
            open_at_limit(&path).err().expect(name),
        ] {
            assert_eq!(e.code, "MEDIA_LIMIT", "{name}: {e:?}");
            assert_eq!(e.details["limit"], "maxSamples", "{name}: {e:?}");
            assert_eq!(e.details["max"], WORKER_MAX_SAMPLES, "{name}: {e:?}");
        }
    }
}

/// Tables written out sample by sample (a size, a chunk and a sync entry per sample, a `ctts`
/// entry per two) at the most `maxBoxBytes` allows on both tracks cost what the run-length
/// shapes cost: the list a track expands to, not the boxes it is read from, sets the peak. One
/// sample more and `stsz` is refused for its size before any table is expanded.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "16 Mi samples a track: minutes in debug, run with --release"
)]
fn explicit_tables_fit_the_workers_memory_and_meet_max_box_bytes_first() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("explicit.mp4");
    write_explicit_tables_mp4(&path, EXPLICIT_MAX_SAMPLES);
    let (probed, probe_peak) = peak_of(|| probe_at_limit(&path));
    let video = probed.unwrap().media.unwrap().video.unwrap();
    assert_eq!(video.frames, u64::from(EXPLICIT_MAX_SAMPLES));
    let before = live();
    let (opened, open_peak) = peak_of(|| open_at_limit(&path));
    let d = opened.unwrap();
    assert_eq!(
        d.audio().unwrap().sample_count(),
        EXPLICIT_MAX_SAMPLES as usize
    );
    let held = live() - before;
    drop(d);
    eprintln!(
        "explicit.mp4: probe peak {} MiB, open peak {} MiB, held {} MiB",
        probe_peak / MIB,
        open_peak / MIB,
        held / MIB
    );
    assert!(probe_peak <= WORKER_HEAP_PEAK, "probe {probe_peak}");
    assert!(open_peak <= WORKER_HEAP_PEAK, "open {open_peak}");
    assert!(held <= WORKER_HEAP_HELD, "held {held}");
    write_explicit_tables_mp4(&path, EXPLICIT_MAX_SAMPLES + 1);
    let (e, peak) = peak_of(|| probe_at_limit(&path).unwrap_err());
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["limit"], "maxBoxBytes", "{e:?}");
    assert!(peak < 8 * MIB, "{} MiB", peak / MIB);
}
