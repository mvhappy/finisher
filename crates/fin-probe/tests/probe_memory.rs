//! Readiness audit MEDIAIO-2 (the part Batch P ships): in-process container parses are gated. A
//! crafted MP4 that declares millions of one-byte samples (a few bytes of `stts`, `stsc` and
//! `stsz` each) makes a parse expand every table it reads, about 165 bytes a sample; any number
//! of concurrent `asset.probe` calls multiplied that. At most `PROBE_PERMITS` parses now run at
//! once, so concurrent probes of such files allocate about what `PROBE_PERMITS` of them do. The
//! sample limit itself stays the container's default: the agreed per-file fix (a cold worker
//! probe above an in-process limit) is MEDIAIO-2's open remainder.
//!
//! Every test here measures the process's allocations, so they run one at a time (`SERIAL`).

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use fin_probe::{PROBE_PERMITS, container_parses_peak, probe};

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

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut b = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    b.extend_from_slice(kind);
    b.extend_from_slice(body);
    b
}

fn full(kind: &[u8; 4], flags: u32, body: &[u8]) -> Vec<u8> {
    let mut b = flags.to_be_bytes().to_vec(); // version 0
    b.extend_from_slice(body);
    bx(kind, &b)
}

fn be(parts: &[u32]) -> Vec<u8> {
    parts.iter().flat_map(|p| p.to_be_bytes()).collect()
}

const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

/// One track of `n` samples of one byte each, all in one chunk at `mdat`, one tick apiece.
fn trak(id: u32, video: bool, n: u32, mdat: u32) -> Vec<u8> {
    // creation, modification, track id, reserved, duration, reserved ×2 (version 0)
    let mut tkhd = be(&[0, 0, id, 0, 0, 0, 0]);
    tkhd.extend_from_slice(&[0; 8]); // layer, group, volume, reserved
    tkhd.extend(be(&MATRIX));
    tkhd.extend(be(&[320 << 16, 180 << 16]));
    let mdhd = [be(&[0, 0, 1000, 0]), vec![0x55, 0xc4, 0, 0]].concat();
    let handler: &[u8; 4] = if video { b"vide" } else { b"soun" };
    let hdlr = [be(&[0]), handler.to_vec(), vec![0; 13]].concat();
    let entry = if video {
        let mut e = vec![0u8; 78];
        e[7] = 1; // data reference index
        e[24..26].copy_from_slice(&320u16.to_be_bytes());
        e[26..28].copy_from_slice(&180u16.to_be_bytes());
        bx(b"mp4v", &e)
    } else {
        let mut e = vec![0u8; 28];
        e[7] = 1;
        e[16..18].copy_from_slice(&2u16.to_be_bytes()); // channels
        e[18..20].copy_from_slice(&16u16.to_be_bytes());
        e[24..28].copy_from_slice(&(48_000u32 << 16).to_be_bytes());
        bx(b"mp4a", &e)
    };
    let stbl = [
        full(b"stsd", 0, &[be(&[1]), entry].concat()),
        full(b"stts", 0, &be(&[1, n, 1])),
        full(b"stsc", 0, &be(&[1, 1, n, 1])),
        full(b"stsz", 0, &be(&[1, n])),
        full(b"stco", 0, &be(&[1, mdat])),
    ]
    .concat();
    let minf = bx(b"minf", &bx(b"stbl", &stbl));
    let mdia = bx(
        b"mdia",
        &[full(b"mdhd", 0, &mdhd), full(b"hdlr", 0, &hdlr), minf].concat(),
    );
    bx(b"trak", &[full(b"tkhd", 3, &tkhd), mdia].concat())
}

/// An MP4 whose video and audio tracks each declare `n` one-byte samples over one `mdat` of `n`
/// bytes: a file of about `n` bytes whose tables expand to `2n` samples.
fn crafted(path: &Path, n: u32) {
    let ftyp = bx(b"ftyp", b"isom\0\0\0\0isom");
    let moov_len = |mdat: u32| {
        let mut mvhd = be(&[0, 0, 1000, 0, 0x0001_0000]);
        mvhd.extend_from_slice(&[1, 0]);
        mvhd.extend_from_slice(&[0; 10]);
        mvhd.extend(be(&MATRIX));
        mvhd.extend_from_slice(&[0; 24]);
        mvhd.extend(be(&[3]));
        bx(
            b"moov",
            &[
                full(b"mvhd", 0, &mvhd),
                trak(1, true, n, mdat),
                trak(2, false, n, mdat),
            ]
            .concat(),
        )
    };
    // The chunk offset is the mdat body's, after ftyp, moov and the mdat header.
    let first = moov_len(0);
    let at = (ftyp.len() + first.len() + 8) as u32;
    let moov = moov_len(at);
    assert_eq!(moov.len(), first.len());
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    use std::io::Write;
    f.write_all(&ftyp).unwrap();
    f.write_all(&moov).unwrap();
    f.write_all(&(n + 8).to_be_bytes()).unwrap();
    f.write_all(b"mdat").unwrap();
    let zeros = vec![0u8; MIB];
    let mut left = n as usize;
    while left > 0 {
        let k = left.min(zeros.len());
        f.write_all(&zeros[..k]).unwrap();
        left -= k;
    }
    f.flush().unwrap();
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
    let mut bytes = bx(b"ftyp", b"isom\0\0\0\0isom");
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
