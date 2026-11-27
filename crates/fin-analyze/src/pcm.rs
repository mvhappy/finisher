//! The input's samples through `media.pcm` (plan 8C Decision 15, Task 12): 16 kHz mono `f32`
//! little-endian copies of a range into this job's `in/`, at most [`PAGE_MS`] per call.
//!
//! **Two passes** (Task 12 design ruling): pass 1 pages the whole input in order for the VAD
//! (only its probabilities are kept); pass 2 asks only for the ranges that hold the chunks'
//! aligner windows ([`plan_pages`]: each page starts at the first window not yet served, holds
//! whole windows and ends with the last of them), and the language detection asks for the first 30 s of speech region
//! by region. Memory stays one page whatever the input's length.
//!
//! **The `in/` budget.** Every copy counts towards the host's 4 GiB of `in/` per job
//! (`MEDIA_LIMIT {limit: inputBytes}`), so [`check_budget`] refuses an input whose worst case
//! (both passes in full, one window's re-read per page, the detection's 30 s) passes it before
//! any work: at most 33,235,432 ms (9 h 13 min 55 s) of input.

use fin_plugin_api::protocol::PluginError;
use fin_plugin_api::protocol::calls_analysis::{MediaPcm, MediaPcmReply, MsRange};
use fin_plugin_sdk::onnx::ANALYSIS_FAILED;
use fin_speech::ctc::{CHUNK_MARGIN_MS, MAX_CHUNK_MS, Window};

use crate::speech::JobIo;

/// The feed's rate and layout (Decision 15: 16 kHz mono in 8C).
pub const RATE: u32 = 16_000;
pub const CHANNELS: u8 = 1;
/// Samples per millisecond.
pub const PER_MS: u64 = RATE as u64 / 1_000;
/// Bytes per sample (`f32`).
pub const SAMPLE_BYTES: u64 = 4;
/// The most one `media.pcm` call copies: 30 minutes (115.2 MB).
pub const PAGE_MS: u64 = 30 * 60 * 1_000;
/// The host's `in/` cap per job.
pub const IN_BYTES_CAP: u64 = 4 << 30;
/// How far the feed's end may fall short of the input's stated duration (its rounding).
pub const SHORT_END_MS: u64 = 100;
/// The speech the language detection hears.
pub const DETECT_MS: u64 = 30_000;

/// `ANALYSIS_FAILED {stage: pcm, reason}`.
fn failed(reason: &str, message: impl Into<String>) -> PluginError {
    PluginError::new(ANALYSIS_FAILED, message)
        .with("stage", "pcm")
        .with("reason", reason)
}

/// The worst case of `in/` bytes for an input of `duration_ms` read in pages of `page_ms`.
pub fn worst_bytes(duration_ms: u64, page_ms: u64) -> u64 {
    let pages = duration_ms.div_ceil(page_ms.max(1)).max(1);
    let window_ms = MAX_CHUNK_MS + 2 * CHUNK_MARGIN_MS;
    let ms = 2 * duration_ms + pages * window_ms + DETECT_MS;
    ms * PER_MS * SAMPLE_BYTES
}

/// `MEDIA_LIMIT {limit: inputBytes, bytes, max}` when [`worst_bytes`] passes the cap.
pub fn check_budget(duration_ms: u64, page_ms: u64) -> Result<(), PluginError> {
    let bytes = worst_bytes(duration_ms, page_ms);
    if bytes > IN_BYTES_CAP {
        return Err(PluginError::new(
            "MEDIA_LIMIT",
            format!(
                "an input of {duration_ms} ms needs up to {bytes} bytes of in/, over {IN_BYTES_CAP}"
            ),
        )
        .with("limit", "inputBytes")
        .with("bytes", bytes)
        .with("max", IN_BYTES_CAP));
    }
    Ok(())
}

/// The samples of `[from_ms, to_ms)` of the input `fingerprint`: one `media.pcm` call and the
/// read of its file. The reply must be this range's (16 kHz mono, starting at `from_ms`, at
/// most the range's samples) and the file exactly its frames; else `ANALYSIS_FAILED {stage:
/// pcm, reason: reply | size}`.
pub fn fetch(
    io: &mut dyn JobIo,
    fingerprint: &str,
    from_ms: u64,
    to_ms: u64,
) -> Result<Vec<f32>, PluginError> {
    let req = MediaPcm {
        fingerprint: Some(fingerprint.to_owned()),
        asset: None,
        range: Some(MsRange { from_ms, to_ms }),
        rate: RATE,
        channels: CHANNELS,
    };
    let reply: MediaPcmReply = io.pcm(&req)?;
    let most = (to_ms - from_ms) * PER_MS;
    if reply.rate != RATE
        || reply.channels != CHANNELS
        || reply.start_sample != from_ms * PER_MS
        || reply.frames > most
        || !fin_plugin_api::protocol::output_name_ok(&reply.file)
    {
        return Err(failed(
            "reply",
            format!(
                "media.pcm {from_ms}..{to_ms} ms answered {} frames at {} ({} Hz, {} channels)",
                reply.frames, reply.start_sample, reply.rate, reply.channels
            ),
        ));
    }
    let want = reply.frames * SAMPLE_BYTES;
    let bytes = io.read("in", &reply.file, want)?;
    if bytes.len() as u64 != want {
        return Err(failed(
            "size",
            format!("{} holds {} bytes, not {want}", reply.file, bytes.len()),
        ));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect())
}

/// Pass 1's pages: `[0, duration_ms)` in order, `page_ms` each (the last one shorter).
pub fn pass1_pages(duration_ms: u64, page_ms: u64) -> Vec<(u64, u64)> {
    let page_ms = page_ms.max(1);
    (0..duration_ms.div_ceil(page_ms))
        .map(|k| (k * page_ms, ((k + 1) * page_ms).min(duration_ms)))
        .collect()
}

/// One pass-2 page: a range and the windows (by index) it holds whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub from_ms: u64,
    pub to_ms: u64,
    pub windows: std::ops::Range<usize>,
}

/// Pass 2's pages over `windows` (in order): each starts at the first window not yet held,
/// holds every following window that ends within `page_ms` of that start (at least the first),
/// and ends where its last window ends. Nothing outside the windows' spans is asked for but the
/// gaps between windows of one page.
pub fn plan_pages(windows: &[Window], page_ms: u64) -> Vec<Page> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < windows.len() {
        let from_ms = windows[k].start_ms;
        let first = k;
        k += 1;
        while k < windows.len() && windows[k].end_ms <= from_ms + page_ms {
            k += 1;
        }
        out.push(Page {
            from_ms,
            to_ms: windows[k - 1].end_ms,
            windows: first..k,
        });
    }
    out
}
