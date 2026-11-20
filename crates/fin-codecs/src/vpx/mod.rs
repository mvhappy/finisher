//! VP9 decoding with libvpx (6B-2 plan Task 9; spec §6.4), **Linux x86_64 only** (OD11: no
//! libvpx on Windows, where D3D11VA and Media Foundation decode VP9; macOS has VideoToolbox;
//! Linux aarch64 is gated off until it can be built and tested, see `fin-vpx-sys`).
//!
//! libvpx v1.17.0's VP9 decoder, built from the pinned submodule by `fin-vpx-sys` with high bit
//! depth: profile 0 (8-bit 4:2:0) and profile 2 (10-bit 4:2:0) decode. Every frame of a packet
//! (each of a superframe's, `header.rs`) is checked from its header before libvpx sees it:
//! profiles 1 and 3 (4:2:2, 4:4:0, 4:4:4) are refused `CODEC_UNAVAILABLE {reason: chroma}`, a
//! 12-bit key or intra-only frame `CODEC_UNAVAILABLE {reason: bitDepth}`, and a key or
//! intra-only frame over `max_pixels` `DECODE_FAILED {reason: size}` (as dav1d's limit
//! answers). What a header does not say (an inter frame's size, frames after the first with no
//! superframe index) is held by the shim's frame-buffer pool, which refuses any buffer larger
//! than a picture within `max_pixels` needs (`DECODE_FAILED {reason: size}` too), and every
//! picture out is checked again. The decoder is synchronous (VP9 decoding in libvpx has no frame
//! threading): every packet's shown frame (none for a hidden one) is out as soon as the packet
//! is in, with that packet's pts. More threads decode rows in parallel (`VP9D_SET_ROW_MT`),
//! bit-exact with one. `flush` starts libvpx again, so no reference survives a seek.

#[allow(unsafe_code)]
mod ffi;
mod header;

use std::collections::VecDeque;

use fin_core::CoreError;
use fin_media::backend::BackendEntry;
use fin_media::jobs::Profile;
use fin_media::{Chroma, ColourTags, PixelFormat, Size, VideoCodec};
use fin_vpx_sys as sys;
use serde_json::json;

use crate::av1::DecodeThreads;
use crate::config::{DecoderConfig, StreamDesc};
use crate::frame::{DecodedFrame, Plane};
use crate::registry::{DecoderBackend, entry};
use crate::traits::{BackendId, VideoDecoder};

pub(crate) const BACKEND: BackendId = BackendId("libvpx");

/// The most threads a decoder is given (row multithreading gains little past this).
const MAX_THREADS: u32 = 16;

/// libvpx's VP9 decoder (class `software`): profiles 0 and 2, 4:2:0, 8 and 10 bits.
pub struct LibvpxBackend;

impl DecoderBackend for LibvpxBackend {
    fn entry(&self) -> &'static BackendEntry {
        entry("libvpx")
    }

    fn hw(&self) -> bool {
        false
    }

    fn decodes(&self, s: &StreamDesc) -> bool {
        s.codec == VideoCodec::Vp9
            && s.chroma == Chroma::Yuv420
            && matches!(s.bit_depth, 8 | 10)
            && matches!(
                s.profile,
                None | Some(Profile::Profile0) | Some(Profile::Profile2)
            )
    }

    fn open(&self, cfg: &DecoderConfig) -> Result<Box<dyn VideoDecoder>, CoreError> {
        Ok(Box::new(VpxDecoder::new(cfg.threads, cfg.max_pixels)?))
    }
}

/// The linked libvpx's version (`v1.17.0`).
pub fn version() -> String {
    ffi::version()
}

/// The threads a decoder runs for `threads` (0: one per logical processor), 1 to 16.
fn thread_count(threads: DecodeThreads) -> u32 {
    let n = match threads.threads {
        0 => std::thread::available_parallelism().map_or(1, |n| n.get() as u32),
        n => n,
    };
    n.clamp(1, MAX_THREADS)
}

fn failed(message: String, details: serde_json::Value) -> CoreError {
    let mut d = json!({ "backend": BACKEND.0 });
    if let (Some(d), serde_json::Value::Object(more)) = (d.as_object_mut(), details) {
        d.extend(more);
    }
    CoreError::new("DECODE_FAILED", message).with_details(d)
}

fn unavailable(reason: &str, message: String, more: serde_json::Value) -> CoreError {
    let mut d = json!({ "backend": BACKEND.0, "codec": "vp9", "reason": reason });
    if let (Some(d), serde_json::Value::Object(more)) = (d.as_object_mut(), more) {
        d.extend(more);
    }
    CoreError::new("CODEC_UNAVAILABLE", message)
        .with_details(d)
        .with_fix("transcode the source to 8- or 10-bit 4:2:0 (VP9 profile 0 or 2), or to AV1")
}

/// A VP9 frame header's profile (its first byte: `frame_marker`, `profile_low_bit`,
/// `profile_high_bit`), when the byte starts a frame (`frame_marker` 2).
fn profile(data: &[u8]) -> Option<u8> {
    let b = *data.first()?;
    (b >> 6 == 2).then_some(((b >> 4) & 1) << 1 | ((b >> 5) & 1))
}

/// The matrix of a VP9 `color_space` (H.273 code point; VP9 signals no primaries or
/// transfer, which the container's tags give).
fn matrix(colour_space: i32) -> u16 {
    match colour_space {
        sys::CS_BT_601 => 5,
        sys::CS_BT_709 => 1,
        sys::CS_SMPTE_170 => 6,
        sys::CS_SMPTE_240 => 7,
        sys::CS_BT_2020 => 9,
        sys::CS_SRGB => 0,
        _ => 2,
    }
}

/// A libvpx VP9 decoder: each packet decodes as it is sent, its shown frame waits in `ready`.
pub struct VpxDecoder {
    dec: ffi::Decoder,
    ready: VecDeque<DecodedFrame>,
    max_pixels: u32,
}

fn not_started(e: &ffi::VpxError) -> CoreError {
    failed(
        format!("libvpx could not start ({})", e.name()),
        json!({ "error": e.code }),
    )
}

impl VpxDecoder {
    /// A decoder refusing pictures of more than `max_pixels` pixels (libvpx itself refuses
    /// frames over 16384 × 16384 before allocating).
    pub fn new(threads: DecodeThreads, max_pixels: u32) -> Result<VpxDecoder, CoreError> {
        let dec =
            ffi::Decoder::open(thread_count(threads), max_pixels).map_err(|e| not_started(&e))?;
        Ok(VpxDecoder {
            dec,
            ready: VecDeque::new(),
            max_pixels,
        })
    }

    /// Refuses a packet from its frame headers, before libvpx decodes any of it.
    fn check(&self, data: &[u8]) -> Result<(), CoreError> {
        for frame in header::frames(data) {
            if let Some(p @ (1 | 3)) = profile(frame) {
                return Err(unavailable(
                    "chroma",
                    format!("VP9 profile {p} (4:2:2, 4:4:0 or 4:4:4) does not decode here"),
                    json!({ "profile": p }),
                ));
            }
            let Some(h) = header::header(frame) else {
                continue;
            };
            if let Some(d @ 12) = h.bit_depth {
                return Err(unavailable(
                    "bitDepth",
                    format!("{d}-bit VP9 does not decode here"),
                    json!({ "bitDepth": d }),
                ));
            }
            if let Some(e) = h.size.and_then(|(w, h)| self.too_big(w, h)) {
                return Err(e);
            }
        }
        Ok(())
    }

    fn too_big(&self, w: u32, h: u32) -> Option<CoreError> {
        (u64::from(w) * u64::from(h) > u64::from(self.max_pixels)).then(|| {
            failed(
                format!("a {w}×{h} picture is over this decoder's limit"),
                json!({ "reason": "size", "width": w, "height": h, "maxPixels": self.max_pixels }),
            )
        })
    }

    fn frame(&self, p: ffi::Picture, pts: i64) -> Result<DecodedFrame, CoreError> {
        if p.shift != (1, 1) {
            return Err(unavailable(
                "chroma",
                "only 4:2:0 VP9 decodes here".into(),
                json!({ "shift": [p.shift.0, p.shift.1] }),
            ));
        }
        let format = match p.bit_depth {
            8 => PixelFormat::I420,
            10 => PixelFormat::I420p10,
            d => {
                return Err(unavailable(
                    "bitDepth",
                    format!("{d}-bit VP9 does not decode here"),
                    json!({ "bitDepth": d }),
                ));
            }
        };
        if let Some(e) = self.too_big(p.width, p.height) {
            return Err(e);
        }
        let [(y, yw, yh), (u, cw, ch), (v, _, _)] = p.planes;
        let plane = |data: Vec<u8>, width: u32, height: u32| Plane {
            data,
            stride: width as usize * p.bytes,
            width,
            height,
        };
        Ok(DecodedFrame {
            pts,
            format,
            size: Size::new(p.width, p.height),
            planes: [plane(y, yw, yh), plane(u, cw, ch), plane(v, cw, ch)],
            colour: ColourTags::from_cicp(2, 2, matrix(p.colour_space), p.full_range),
            hw: false,
            tone_mapped: None,
        })
    }
}

impl VideoDecoder for VpxDecoder {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError> {
        if data.is_empty() {
            return Err(failed("an empty VP9 packet".into(), json!({})));
        }
        self.check(data)?;
        self.dec.decode(data).map_err(|e| match e.refused {
            Some(bytes) => failed(
                format!(
                    "a picture in this packet is over this decoder's limit of {} pixels",
                    self.max_pixels
                ),
                json!({ "reason": "size", "maxPixels": self.max_pixels, "bufferBytes": bytes }),
            ),
            None => failed(
                format!("libvpx could not decode a packet ({})", e.name()),
                json!({ "error": e.code, "name": e.name(), "detail": e.detail }),
            ),
        })?;
        while let Some(p) = self.dec.next() {
            let f = self.frame(p, pts)?;
            self.ready.push_back(f);
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        Ok(self.ready.pop_front())
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        Ok(())
    }

    /// Drops the pictures waiting and starts libvpx again with the same configuration: a seek
    /// may send from a sync sample that is no keyframe, which must not decode against the
    /// references from before it.
    fn flush(&mut self) -> Result<(), CoreError> {
        self.ready.clear();
        self.dec.reset().map_err(|e| not_started(&e))
    }

    fn backend(&self) -> BackendId {
        BACKEND
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_from_the_first_byte() {
        // frame_marker 2, then profile_low_bit, profile_high_bit.
        assert_eq!(profile(&[0b1000_0000]), Some(0));
        assert_eq!(profile(&[0b1010_0000]), Some(1));
        assert_eq!(profile(&[0b1001_0000]), Some(2));
        assert_eq!(profile(&[0b1011_0000]), Some(3));
        assert_eq!(profile(&[0b0100_0000]), None);
        assert_eq!(profile(&[]), None);
    }

    #[test]
    fn threads_are_clamped() {
        let t = |threads| DecodeThreads {
            threads,
            frame_delay: 0,
        };
        assert_eq!(thread_count(t(1)), 1);
        assert_eq!(thread_count(t(4)), 4);
        assert_eq!(thread_count(t(1000)), MAX_THREADS);
        assert!((1..=MAX_THREADS).contains(&thread_count(t(0))));
    }

    #[test]
    fn colour_spaces_map_to_matrices() {
        assert_eq!(matrix(sys::CS_BT_709), 1);
        assert_eq!(matrix(sys::CS_BT_601), 5);
        assert_eq!(matrix(sys::CS_SMPTE_170), 6);
        assert_eq!(matrix(sys::CS_BT_2020), 9);
        assert_eq!(matrix(sys::CS_UNKNOWN), 2);
        assert_eq!(version(), "v1.17.0");
    }
}
