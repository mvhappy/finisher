//! Readiness audit MEDIAIO-2 (the part Batch P ships): in-process container parses are gated. A
//! crafted MP4 that declares millions of one-byte samples (a few bytes of `stts`, `stsc` and
//! `stsz` each) makes a parse expand every table it reads, about 165 bytes a sample; any number
//! of concurrent `asset.probe` calls multiplied that. At most `PROBE_PERMITS` parses now run at
//! once, so concurrent probes of such files allocate about what `PROBE_PERMITS` of them do. Part
//! 2: an in-process probe expands at most `IN_PROCESS_MAX_SAMPLES` samples a track, and a file
//! over it is refused before its tables are expanded (the server hands it to a worker).
//!
//! Every test here measures the process's allocations, so they run one at a time (`SERIAL`).

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use fin_probe::fixtures::{write_fragmented_mp4, write_pcm_mov, write_sample_table_mp4};
use fin_probe::{
    IN_PROCESS_MAX_SAMPLES, PROBE_PERMITS, container_parses_peak, fingerprint, in_process_limit,
    probe,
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

/// The bytes allocated at the peak of `f`, above what was live when it started.
fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = LIVE.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let out = f();
    (out, PEAK.load(Ordering::SeqCst).saturating_sub(base))
}

const MIB: usize = 1 << 20;

fn crafted(path: &Path, n: u32) {
    write_sample_table_mp4(path, n);
}

#[test]
fn at_most_probe_permits_probes_parse_at_once() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("medium.mp4");
    crafted(&path, 300_000);
    let threads = 4 * PROBE_PERMITS;
    let (_, peak) = peak_of(|| {
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| probe(&path).expect("probed"));
            }
        })
    });
    let (_, one) = peak_of(|| probe(&path).expect("probed"));
    let parses = container_parses_peak();
    assert!(
        (1..=PROBE_PERMITS).contains(&parses),
        "{parses} parses ran at once"
    );
    // Eight probes at once allocate about what `PROBE_PERMITS` of them do, not eight times one.
    assert!(
        peak <= (PROBE_PERMITS + 1) * one,
        "{threads} probes peaked at {} MiB, one at {} MiB",
        peak / MIB,
        one / MIB
    );
}

#[test]
fn a_failed_parse_frees_its_permit() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let broken = dir.path().join("broken.mp4");
    // An `ftyp` and a `moov` cut short: sniffed as media, refused by the container.
    let mut bytes = vec![0, 0, 0, 20];
    bytes.extend_from_slice(b"ftypisom\0\0\0\0isom");
    bytes.extend_from_slice(&[0, 0, 0, 64]);
    bytes.extend_from_slice(b"moov");
    std::fs::write(&broken, &bytes).unwrap();
    for _ in 0..4 * PROBE_PERMITS {
        assert!(probe(&broken).is_err());
    }
    // Every permit came back: a good file still parses.
    let good = dir.path().join("good.mp4");
    crafted(&good, 1000);
    assert!(probe(&good).expect("probed").video.is_some());
}

/// MEDIAIO-2 part 2: a file over the in-process limit (by its table, or by a fragment run that
/// costs no bytes a sample) is refused before anything near its tables is allocated, and no
/// track's sample list in this process ever grew past the limit (`fin_container::samples_peak`:
/// every test in this binary probes in process only).
#[test]
fn an_in_process_probe_never_expands_past_its_limit() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let over = IN_PROCESS_MAX_SAMPLES + 1;
    let table = dir.path().join("table.mp4");
    write_sample_table_mp4(&table, over);
    let frag = dir.path().join("frag.mp4");
    write_fragmented_mp4(&frag, over);
    for path in [&table, &frag] {
        let (e, peak) = peak_of(|| probe(path).expect_err("over the in-process limit"));
        assert!(in_process_limit(&e), "{e:?}");
        assert_eq!(e.details["limit"], "maxSamples");
        assert_eq!(e.details["max"], IN_PROCESS_MAX_SAMPLES);
        // The hand-off carries what the worker's answer must match.
        assert_eq!(e.details["fingerprint"], fingerprint(path).unwrap());
        assert_eq!(e.details["size"], std::fs::metadata(path).unwrap().len());
        // A track's list at the limit is about 40 MiB of samples alone: the count is checked
        // before any list is extended, so the refusal allocates a few buffers' worth.
        assert!(peak < 8 * MIB, "{} MiB", peak / MIB);
    }
    // A PCM MOV three times the limit long is a few runs: probed in process, allocating little.
    let pcm = dir.path().join("long.mov");
    write_pcm_mov(&pcm, 3 * IN_PROCESS_MAX_SAMPLES, 1024, 16);
    let (p, peak) = peak_of(|| probe(&pcm).expect("a uniform table stays in process"));
    assert!(p.audio.is_some());
    assert!(peak < 8 * MIB, "{} MiB", peak / MIB);
    // A file at the limit probes in process.
    let at = dir.path().join("at.mp4");
    write_sample_table_mp4(&at, IN_PROCESS_MAX_SAMPLES);
    assert!(probe(&at).expect("at the limit").video.is_some());
    assert!(
        fin_container::samples_peak() <= u64::from(IN_PROCESS_MAX_SAMPLES),
        "a list grew to {}",
        fin_container::samples_peak()
    );
}
