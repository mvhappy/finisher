//! `media.svgCheck` v2 (6D Decision 13, owner decision 2026-11-15): the SVG in `in/svg.svg`
//! sanitised (the pre-pass: only ever in a worker, fin-node parses no SVG), its text bounded by
//! the faces it is converted with (#130), converted by usvg and drawn by resvg once at the
//! largest raster any look can ask for (`fin_graphics::svg::largest_raster`), through the very
//! functions the look draws with (`svgs::prepare`, `svgs::draw`), and its font families scanned.
//! **The faces** are exactly the params' (#275): each font file is the job's
//! `in/fonts/<sha256>` grant, whose bytes must hash to its name and hold the face
//! (`JOB_INPUT_INVALID` otherwise: never fewer faces than named); the result answers them for
//! the look's listing. **Cold and single-use:** a worker started for it serves this one job and
//! exits (a warm worker refuses it), so a conversion that crashes, recurses past its stack,
//! hangs or exhausts memory ends only this process; `finisherd` maps that end to the verdict
//! (`SVG_INVALID {reason: crashed|hung}`, `SVG_UNSAFE {reason: memory}`).
//!
//! **Limits.** The host's (the kind's `timeoutS` and its memory rule, enforced by the job host:
//! cgroup `memory.max`, a Windows job object, else its sampler), and on Linux the worker's own
//! address-space limit ([`ADDRESS_SPACE`], `RLIMIT_AS`, set before the input is read): a hard cap
//! that a burst between the host's samples cannot outrun. An allocation past it fails, and Rust
//! aborts with "memory allocation of N bytes failed" on stderr, which the host reports as a
//! crash with that tail and `finisherd` maps to `SVG_UNSAFE {reason: memory}`.
//!
//! `test-hooks` builds read a marker comment in the SVG (`<!--fin-test:svgCheck:…-->`) that makes
//! the check crash, hang, grow its memory slowly or burst past a lowered address-space limit, so
//! the host's mapping is tested without a real exploit.

use std::time::Instant;

use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::jobs::{SVG_CHECK_INPUT, SvgCheckParams, SvgCheckResult, SvgFace, svg_check_font};
use fin_text::FontBytes;
use serde_json::{Value, json};

use super::{inputs, job_error, svgs};

/// The address space a check may map (Linux `RLIMIT_AS`), **the memory bound that decides a
/// verdict** (Task 14 re-review of fd583fd4, S2: it is deterministic, a sampler is not): twice
/// the 512 MiB resident limit that cgroups or a job object add, for what is mapped but never
/// touched: the binary and its libraries (an idle cold media worker maps 164 MiB, 7 MiB
/// resident), the 16 MiB conversion stack, the allocator's arenas, and resvg's layers (zeroed and
/// touched only where drawn: 8 nested full-frame opacity groups at 4096² mapped 665 MB for 133
/// MB resident). The worst accepted inputs measured mapped 829 MB (8 nested full-frame masks at
/// 4096²) and 705–730 MB (full-frame filter chains). Where the host only samples memory its
/// limit for the check is this same 1 GiB, which a resident figure cannot pass, so the sampler
/// never decides on Linux (plan 6D Decision 13).
pub const ADDRESS_SPACE: u64 = 1 << 30;

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: bool) -> Result<Value, JobError> {
    let started = Instant::now();
    if warm {
        return Err(JobError::new(
            "JOB_KIND_UNKNOWN",
            "media.svgCheck runs only in a cold, single-use worker",
        ));
    }
    let p: SvgCheckParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    limit_address_space(ADDRESS_SPACE)?;
    let dir = inputs::job_dir(ctx)?;
    let bytes = inputs::read_bytes(ctx, &dir, SVG_CHECK_INPUT, svgs::READ_LIMIT)?;
    let blake3 = same_bytes(&bytes, &p.blake3, SVG_CHECK_INPUT)?;
    #[cfg(feature = "test-hooks")]
    hooks::run(&bytes)?;
    let (files, named) = face_files(ctx, &dir, &p.faces)?;
    let faces = svgs::faces_of(&files, &named);
    if faces.len() != named.len() {
        return Err(JobError::new(
            "JOB_INPUT_INVALID",
            "a font file the check names does not hold the face it names",
        )
        .with_details(json!({ "faces": named, "loaded": faces.loaded() })));
    }
    let facts = svgs::prepare(&bytes, &faces).map_err(job_error)?;
    if ctx.cancelled().is_some() {
        return Err(JobError::cancelled());
    }
    let raster = fin_graphics::svg::largest_raster(facts.size);
    let (rgba, fonts) = svgs::draw(&bytes, raster, &faces).map_err(job_error)?;
    drop(rgba);
    let result = SvgCheckResult {
        fingerprint: p.fingerprint,
        blake3,
        size: facts.size,
        fonts,
        raster,
        faces: named,
        millis: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        peak_rss_bytes: peak_rss_bytes(),
    };
    serde_json::to_value(result).map_err(|e| JobError::new("INTERNAL", e.to_string()))
}

/// The font files of the faces a check names, read from its `in/fonts/<sha256>` grants (each
/// at most `fin_fonts::MAX_FILE_SIZE`, its bytes hashing to its name), and the faces sorted.
fn face_files(
    ctx: &JobCtx<'_>,
    dir: &fin_shm::JobDir,
    faces: &[SvgFace],
) -> Result<(Files, Vec<SvgFace>), JobError> {
    let mut named = faces.to_vec();
    named.sort();
    named.dedup();
    let mut files = Files::default();
    for f in &named {
        if files.0.iter().any(|(sha, _)| *sha == f.sha256) {
            continue;
        }
        let file = svg_check_font(&f.sha256);
        let invalid = |why: &str| {
            JobError::new("JOB_INPUT_INVALID", format!("{file}: {why}"))
                .with_details(json!({ "file": file }))
        };
        if !fin_fonts::is_sha256(&f.sha256) {
            return Err(invalid("not a SHA-256"));
        }
        let bytes = inputs::read_bytes(ctx, dir, &file, fin_fonts::MAX_FILE_SIZE + 1)?;
        if bytes.len() as u64 > fin_fonts::MAX_FILE_SIZE
            || fin_fonts::sha256_hex(&bytes) != f.sha256
        {
            return Err(invalid("not the font file the check names"));
        }
        files.0.push((f.sha256.clone(), bytes.into()));
    }
    Ok((files, named))
}

/// A check's font files by SHA-256.
#[derive(Default)]
struct Files(Vec<(String, std::sync::Arc<[u8]>)>);

impl FontBytes for Files {
    fn get(&self, sha256: &str) -> Option<std::sync::Arc<[u8]>> {
        self.0
            .iter()
            .find(|(s, _)| s == sha256)
            .map(|(_, b)| b.clone())
    }
}

/// The BLAKE3 (hex) of `bytes`, the job's input `file`, when it is `want` (the params' key: the
/// host keeps the verdict under it, 6D Decision 29); else `JOB_INPUT_INVALID`, so a verdict is
/// never of other bytes than its key names.
pub(super) fn same_bytes(bytes: &[u8], want: &str, file: &str) -> Result<String, JobError> {
    let got = blake3::hash(bytes).to_hex().to_string();
    if got != want {
        return Err(JobError::new(
            "JOB_INPUT_INVALID",
            "the input is not the bytes the check was asked for",
        )
        .with_details(serde_json::json!({ "file": file, "expected": want, "found": got })));
    }
    Ok(got)
}

/// This process's resident high-water mark (`ru_maxrss`: KiB on Linux, bytes on macOS).
#[cfg(unix)]
pub(super) fn peak_rss_bytes() -> Option<u64> {
    // SAFETY: `rusage` is a plain C struct (zeros are valid) that `getrusage` fills.
    let (r, usage) = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        (libc::getrusage(libc::RUSAGE_SELF, &mut usage), usage)
    };
    if r != 0 {
        return None;
    }
    let max = u64::try_from(usage.ru_maxrss).ok()?;
    let unit = if cfg!(target_vendor = "apple") {
        1
    } else {
        1024
    };
    Some(max.saturating_mul(unit)).filter(|&b| b > 0)
}

/// Windows' job object limits commit charge exactly; nothing is sampled there.
#[cfg(not(unix))]
pub(super) fn peak_rss_bytes() -> Option<u64> {
    None
}

/// Lowers this process's address-space limit to `bytes` (soft and hard: a single-use worker
/// never needs it back).
#[cfg(target_os = "linux")]
pub(crate) fn limit_address_space(bytes: u64) -> Result<(), JobError> {
    let r = libc::rlimit {
        rlim_cur: bytes as libc::rlim_t,
        rlim_max: bytes as libc::rlim_t,
    };
    // SAFETY: `setrlimit` reads the plain struct above and nothing else.
    if unsafe { libc::setrlimit(libc::RLIMIT_AS, &r) } != 0 {
        let e = std::io::Error::last_os_error();
        return Err(JobError::new(
            "WORKER_UNAVAILABLE",
            format!("the check could not limit its address space: {e}"),
        ));
    }
    Ok(())
}

/// Elsewhere the host's limit is the only one (a Windows job object is kernel-enforced; macOS
/// has the host's sampler, 6D Task 14's validation item).
#[cfg(not(target_os = "linux"))]
pub(crate) fn limit_address_space(_bytes: u64) -> Result<(), JobError> {
    Ok(())
}

#[cfg(feature = "test-hooks")]
mod hooks {
    use std::time::Duration;

    use fin_jobs::JobError;

    const MARK: &[u8] = b"<!--fin-test:svgCheck:";

    /// The most re-touch passes `all_resident` makes before it gives up on `mincore`.
    #[cfg(unix)]
    const PASSES: usize = 50;

    /// Makes every page of `buf` resident at the same time: `mlock` pins them where the
    /// memlock limit allows it; otherwise up to `PASSES` passes touch every page again until
    /// `mincore` finds them all in memory, then it goes on (the peak assertion reports the
    /// measured value, rather than the worker spinning).
    #[cfg(unix)]
    fn all_resident(buf: &mut [u8]) {
        let page = page_size();
        // SAFETY: `buf` is a live allocation of `buf.len()` bytes; `mlock` only pins it, and
        // `drop` (`munmap` or `free`) releases the lock with the memory.
        if unsafe { libc::mlock(buf.as_ptr().cast(), buf.len()) } == 0 {
            return;
        }
        for _ in 0..PASSES {
            for i in (0..buf.len()).step_by(page) {
                // SAFETY: `i` is inside `buf`; a volatile read-write keeps the touch.
                unsafe {
                    let p = buf.as_mut_ptr().add(i);
                    std::ptr::write_volatile(p, std::ptr::read_volatile(p));
                }
            }
            if resident(buf, page) {
                return;
            }
        }
    }

    /// Windows charges the commit, not the resident set: nothing to pin.
    #[cfg(not(unix))]
    fn all_resident(_buf: &mut [u8]) {}

    /// Whether `mincore` finds every page of `buf` in memory.
    #[cfg(unix)]
    fn resident(buf: &[u8], page: usize) -> bool {
        // `mincore` takes a page-aligned start: from the page `buf` begins in.
        let start = buf.as_ptr() as usize & !(page - 1);
        let len = buf.as_ptr() as usize + buf.len() - start;
        let mut vec = vec![0; len.div_ceil(page)];
        // SAFETY: `start..start + len` covers only pages of `buf`'s mapping; `vec` holds one
        // byte per page of it.
        let r = unsafe { libc::mincore(start as *mut _, len, vec.as_mut_ptr()) };
        r == 0 && vec.iter().all(|&v| v & 1 == 1)
    }

    #[cfg(unix)]
    fn page_size() -> usize {
        // SAFETY: `sysconf` reads a constant of the system.
        usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or(4096)
    }

    /// The marker's action: `crash` aborts, `hang` sleeps for good, `grow` touches 8 MiB every
    /// 10 ms up to 2 GiB (the host's memory limit ends it), `burst` lowers the address-space
    /// limit to 512 MiB and allocates past it at once, `peak<N>` touches N MiB, holds it for
    /// 300 ms and frees it, then the check goes on (a brief peak near the resident cap).
    pub fn run(bytes: &[u8]) -> Result<(), JobError> {
        let Some(at) = bytes.windows(MARK.len()).position(|w| w == MARK) else {
            return Ok(());
        };
        let rest = &bytes[at + MARK.len()..];
        let action = &rest[..rest.iter().position(|&b| b == b'-').unwrap_or(rest.len())];
        match action {
            b"crash" => std::process::abort(),
            b"hang" => loop {
                std::thread::sleep(Duration::from_secs(1));
            },
            b"grow" => {
                let mut held: Vec<Vec<u8>> = Vec::new();
                while held.len() < 256 {
                    let mut chunk = vec![0u8; 8 << 20];
                    for i in (0..chunk.len()).step_by(4096) {
                        chunk[i] = 1;
                    }
                    held.push(std::hint::black_box(chunk));
                    std::thread::sleep(Duration::from_millis(10));
                }
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            b"burst" if cfg!(target_os = "linux") => {
                super::limit_address_space(512 << 20)?;
                let mut held: Vec<Vec<u8>> = Vec::new();
                loop {
                    let mut chunk = vec![0u8; 64 << 20];
                    chunk[0] = 1;
                    held.push(std::hint::black_box(chunk));
                }
            }
            _ => match action.strip_prefix(b"peak") {
                Some(n) => {
                    let mib: usize = std::str::from_utf8(n)
                        .ok()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0);
                    // Every word distinct (xorshift): a page holding one byte compresses to
                    // nearly nothing, and under memory pressure macOS's compressor can take it
                    // out of the resident set while it is held, so a fresh worker's `ru_maxrss`
                    // would read below the peak (#189: seen with cold checks under load).
                    let mut held = vec![0u8; mib << 20];
                    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
                    for w in held.as_chunks_mut::<8>().0 {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        *w = x.to_ne_bytes();
                    }
                    std::hint::black_box(&mut held);
                    // Distinct words alone still page out under pressure (#1020: 110 of 200 MiB
                    // resident): the peak is reached only once every page is resident at once.
                    all_resident(&mut held);
                    std::thread::sleep(Duration::from_millis(300));
                    drop(held);
                    Ok(())
                }
                None => Ok(()),
            },
        }
    }
}
