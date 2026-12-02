//! A VideoToolbox session's life (plan 6B-1 Task 4): made from a format description, made
//! again on every `flush` (a seek: no reference survives it), rebuilt when the OS tears it down
//! (a GPU change, sleep) at most once a [`REBUILD_WINDOW`], and the errors it answers, typed.
//! The status rules here (what counts as a lost session, how a status is reported) are shared
//! with the encoder (Task 5).

use std::time::{Duration, Instant};

use fin_core::CoreError;
use serde_json::{Value, json};

use super::sys::{Decompressor, FormatDesc, INVALID_SESSION, MALFUNCTION, Output, Status};
use crate::traits::BackendId;

pub(crate) const BACKEND: BackendId = BackendId("videotoolbox");

/// `kVTCouldNotFindVideoDecoderErr`, `kVTVideoDecoderUnsupportedDataFormatErr`: this machine
/// has no decoder for this stream (a definite no, kept by the AV1 gate).
pub(super) const NO_DECODER: [Status; 2] = [-12906, -12910];

/// `kVTVideoDecoderNotAvailableNowErr`: no decoder for this stream just now (it may be back).
const NOT_AVAILABLE_NOW: Status = -12913;

/// A status a session the OS tore down gives (`kVTInvalidSessionErr`, or
/// `kVTVideoDecoderMalfunctionErr`). The decoder rebuilds only on [`Session::lost`], which
/// checks a malfunction against the session; the encoder reports it (`details.lost`).
pub(crate) fn lost(status: Status) -> bool {
    status == INVALID_SESSION || status == MALFUNCTION
}

/// `DECODE_FAILED {backend: videotoolbox, frame, status}`: `frame` counts the packets sent
/// since the last flush (decode order); the OS status is a number, never its string.
pub(crate) fn decode_failed(status: Status, frame: u64) -> CoreError {
    CoreError::new(
        "DECODE_FAILED",
        format!("VideoToolbox could not decode packet {frame}"),
    )
    .with_details(json!({ "backend": BACKEND.0, "frame": frame, "status": status }))
}

/// `DECODE_FAILED {backend, frame, reason: pixelFormat, format}`: VideoToolbox gave a buffer
/// whose layout this decoder does not read (ours to report: no OS status).
pub(crate) fn layout_failed(format: u32, frame: u64) -> CoreError {
    let fourcc = String::from_utf8_lossy(&format.to_be_bytes()).into_owned();
    CoreError::new(
        "DECODE_FAILED",
        format!("VideoToolbox gave packet {frame} as a {fourcc:?} buffer, not NV12 or P010"),
    )
    .with_details(json!({
        "backend": BACKEND.0, "frame": frame, "reason": "pixelFormat", "format": fourcc,
    }))
}

/// `CODEC_UNAVAILABLE` for decoding `codec` (`registry::unavailable`: `codec`, `direction`,
/// `os`, spec §17) with `more` details beside those.
pub(crate) fn unavailable(codec: &str, more: Value) -> CoreError {
    let mut e = crate::registry::unavailable(codec, "decode");
    if let (Some(d), Value::Object(more)) = (e.details.as_object_mut(), more) {
        d.extend(more);
    }
    e
}

/// A session that could not be made: `CODEC_UNAVAILABLE` when the OS has no decoder for the
/// stream (the next candidate is tried), else `DECODE_FAILED`.
pub(crate) fn open_failed(status: Status, codec: &str) -> CoreError {
    if NO_DECODER.contains(&status) || status == NOT_AVAILABLE_NOW {
        return unavailable(codec, json!({ "backend": BACKEND.0, "status": status }));
    }
    CoreError::new("DECODE_FAILED", "VideoToolbox could not start a decoder")
        .with_details(json!({ "backend": BACKEND.0, "status": status }))
}

/// The least time between two rebuilds of a lost session: a loss sooner after the last one is
/// a failure (the OS keeps tearing it down, or the stream kills it), not a loop; one later (the
/// next GPU change, the next sleep) is rebuilt again.
pub(crate) const REBUILD_WINDOW: Duration = Duration::from_secs(60);

/// A decompression session and what remaking it takes.
pub(crate) struct Session {
    desc: FormatDesc,
    pixel_format: u32,
    live: Decompressor,
    /// When a lost session was last rebuilt, and the least time before the next rebuild.
    rebuilt: Option<Instant>,
    window: Duration,
    /// Sessions made so far (tests: a `flush` makes one).
    #[cfg_attr(not(feature = "testing"), allow(dead_code))]
    made: u64,
    hw: bool,
}

impl Session {
    pub(crate) fn open(desc: FormatDesc, pixel_format: u32) -> Result<Session, Status> {
        let live = Decompressor::new(&desc, pixel_format)?;
        let hw = live.hardware().unwrap_or(false);
        Ok(Session {
            desc,
            pixel_format,
            live,
            rebuilt: None,
            window: REBUILD_WINDOW,
            made: 1,
            hw,
        })
    }

    fn remake(&mut self) -> Result<(), Status> {
        self.live = Decompressor::new(&self.desc, self.pixel_format)?;
        self.made += 1;
        self.hw = self.live.hardware().unwrap_or(false);
        Ok(())
    }

    /// Makes a new session in place of a lost one: refused (`kVTInvalidSessionErr`) within
    /// [`REBUILD_WINDOW`] of the last rebuild.
    pub(crate) fn rebuild(&mut self) -> Result<(), Status> {
        if self.rebuilt.is_some_and(|at| at.elapsed() < self.window) {
            return Err(INVALID_SESSION);
        }
        self.rebuilt = Some(Instant::now());
        self.remake()
    }

    /// A fresh session for a seek: the old one's reference pictures are gone with it, so an
    /// open-GOP leading picture (HEVC RASL, H.264 before a recovery point) after the seek is
    /// not decoded against frames from before it. Not a rebuild (no budget is spent).
    pub(crate) fn reset(&mut self) -> Result<(), Status> {
        self.remake()
    }

    pub(crate) fn decode(&mut self, bytes: &[u8], tag: u64) -> Result<(), Status> {
        self.live.decode(&self.desc, bytes, tag)
    }

    pub(crate) fn finish(&mut self) -> Result<(), Status> {
        self.live.finish()
    }

    pub(crate) fn take(&self) -> Vec<Output> {
        self.live.take()
    }

    /// The live session was torn down: `kVTInvalidSessionErr`, or a malfunction from a session
    /// that no longer answers. VideoToolbox also answers bad AV1 data with
    /// `kVTVideoDecoderMalfunctionErr`, from a session that still works: that is the packet's
    /// `DECODE_FAILED`, not a rebuild (which would replay it and spend the window).
    pub(crate) fn lost(&self, status: Status) -> bool {
        status == INVALID_SESSION || (status == MALFUNCTION && !self.live.answers())
    }

    /// The session decodes on hardware (`UsingHardwareAcceleratedVideoDecoder`).
    pub(crate) fn hw(&self) -> bool {
        self.hw
    }

    /// Tears the live session down as the OS would (tests).
    #[cfg(feature = "testing")]
    pub(crate) fn invalidate(&self) {
        self.live.invalidate()
    }

    /// The next frame out comes back lost through the output callback (tests).
    #[cfg(feature = "testing")]
    pub(crate) fn lose_next_output(&self) {
        self.live.lose_next_output()
    }

    /// Sessions made so far (tests).
    #[cfg(feature = "testing")]
    pub(crate) fn made(&self) -> u64 {
        self.made
    }

    /// Sets the least time between rebuilds (tests).
    #[cfg(feature = "testing")]
    pub(crate) fn set_rebuild_window(&mut self, window: Duration) {
        self.window = window;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_say_what_they_are() {
        // Our own layout check names a reason and the format, never an OS status.
        let e = layout_failed(u32::from_be_bytes(*b"y420"), 7);
        assert_eq!(e.code, "DECODE_FAILED");
        assert_eq!(e.details["frame"], 7);
        assert_eq!(e.details["reason"], "pixelFormat");
        assert_eq!(e.details["format"], "y420");
        assert!(e.details.get("status").is_none());
        // `CODEC_UNAVAILABLE` keeps `registry::unavailable`'s details (`os` among them).
        let e = open_failed(-12906, "hevc");
        assert_eq!(e.code, "CODEC_UNAVAILABLE");
        assert_eq!(e.details["os"], std::env::consts::OS);
        assert_eq!(
            (&e.details["codec"], &e.details["status"]),
            (&"hevc".into(), &(-12906).into())
        );
        assert!(e.fix.is_some());
    }
}
