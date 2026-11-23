//! What a Media Foundation decoder is given and what its output means (plan 6B-1 Task 6):
//! the input subtype per codec; H.264 and HEVC samples rewritten from the MP4's length
//! prefixes to Annex B start codes, the parameter sets of `avcC`/`hvcC` in front of every
//! keyframe; keyframes judged from the bitstream when the sample table does not know a packet;
//! the colour an output type reports, as `ColourTags`; and the typed errors.

use fin_container::CodecConfig;
use fin_core::CoreError;
use fin_media::{ChromaSiting, ColourTags, Matrix, Primaries, Range, Transfer, VideoCodec};
use serde_json::{Value, json};
use windows::Win32::Media::MediaFoundation::{
    MFNominalRange_0_255, MFNominalRange_16_235, MFVideoFormat_AV1, MFVideoFormat_H264,
    MFVideoFormat_HEVC, MFVideoFormat_VP90, MFVideoPrimaries_BT470_2_SysBG, MFVideoPrimaries_BT709,
    MFVideoPrimaries_BT2020, MFVideoPrimaries_SMPTE170M, MFVideoTransFunc_10, MFVideoTransFunc_709,
    MFVideoTransFunc_2020, MFVideoTransFunc_2084, MFVideoTransFunc_HLG, MFVideoTransFunc_sRGB,
    MFVideoTransferMatrix_BT601, MFVideoTransferMatrix_BT709, MFVideoTransferMatrix_BT2020_10,
    MFVideoTransferMatrix_BT2020_12,
};
use windows::core::GUID;

use crate::probe::guidance::{Gap, row};

/// The input subtype of `codec`, `None` for a codec Media Foundation does not decode here.
pub(crate) fn subtype(codec: VideoCodec) -> Option<GUID> {
    Some(match codec {
        VideoCodec::H264 => MFVideoFormat_H264,
        VideoCodec::Hevc => MFVideoFormat_HEVC,
        VideoCodec::Av1 => MFVideoFormat_AV1,
        VideoCodec::Vp9 => MFVideoFormat_VP90,
        _ => return None,
    })
}

/// `MEDIA_CORRUPT {backend, box}`: the track's configuration record is malformed.
pub(crate) fn corrupt(backend: &str, what: &str) -> CoreError {
    CoreError::new(
        "MEDIA_CORRUPT",
        format!("the {what} configuration is malformed"),
    )
    .with_details(json!({ "backend": backend, "box": what }))
}

/// `CODEC_UNAVAILABLE` for `codec` with `more` in its details and, for a guidance gap, the
/// table's fix.
pub(crate) fn unavailable(codec: &str, gap: Option<Gap>, more: Value) -> CoreError {
    let mut e = crate::registry::unavailable(codec, "decode");
    if let (Some(d), Value::Object(more)) = (e.details.as_object_mut(), more) {
        d.extend(more);
    }
    match gap {
        Some(g) => {
            let r = row(g);
            if let Some(d) = e.details.as_object_mut() {
                d.insert("guidance".into(), json!(r.code));
            }
            e.with_fix(r.fix)
        }
        None => e,
    }
}

/// `MEDIA_CORRUPT {backend, reason: bitstream, frame}`: a sample [`Framing::well_formed`] refuses.
pub(crate) fn corrupt_sample(backend: &str, frame: u64) -> CoreError {
    CoreError::new(
        "MEDIA_CORRUPT",
        format!("packet {frame} is malformed: its NAL lengths run past it or it holds no NAL"),
    )
    .with_details(json!({ "backend": backend, "reason": "bitstream", "frame": frame }))
}

/// `DECODE_FAILED {backend, frame, hresult}` (the `HRESULT` as a number, never its text).
pub(crate) fn decode_failed(backend: &str, hr: i32, frame: u64) -> CoreError {
    CoreError::new(
        "DECODE_FAILED",
        format!("Media Foundation could not decode packet {frame}"),
    )
    .with_details(json!({ "backend": backend, "frame": frame, "hresult": hr }))
}

/// A cursor over a configuration record.
struct Rd<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|s| u16::from_be_bytes([s[0], s[1]]))
    }

    fn nal(&mut self) -> Option<&'a [u8]> {
        let n = self.u16()? as usize;
        self.take(n).filter(|s| !s.is_empty())
    }
}

/// The SPS and PPS of an `avcC` record and its NAL length size (ISO/IEC 14496-15 §5.3.3).
fn avcc(b: &[u8]) -> Option<(Vec<&[u8]>, usize)> {
    let mut r = Rd { b, at: 0 };
    let head = r.take(5)?;
    let nal_len = (head[4] & 3) as usize + 1;
    if head[0] != 1 || nal_len == 3 {
        return None;
    }
    let mut sets = Vec::new();
    let sps = r.u8()? & 0x1f;
    for _ in 0..sps {
        sets.push(r.nal().filter(|n| n[0] & 0x1f == 7)?);
    }
    let pps = r.u8()?;
    for _ in 0..pps {
        sets.push(r.nal().filter(|n| n[0] & 0x1f == 8)?);
    }
    (sps > 0 && pps > 0).then_some((sets, nal_len))
}

/// The VPS, SPS, PPS (and SEI) of an `hvcC` record and its NAL length size (§8.3.3).
fn hvcc(b: &[u8]) -> Option<(Vec<&[u8]>, usize)> {
    let mut r = Rd { b, at: 0 };
    let head = r.take(22)?;
    let nal_len = (head[21] & 3) as usize + 1;
    if head[0] != 1 || nal_len == 3 {
        return None;
    }
    let (mut sets, mut seen) = (Vec::new(), [false; 3]);
    for _ in 0..r.u8()? {
        let ty = r.u8()? & 0x3f;
        for _ in 0..r.u16()? {
            let nal = r.nal()?;
            match ty {
                32..=34 => {
                    seen[(ty - 32) as usize] = true;
                    sets.push(nal);
                }
                39 | 40 => sets.push(nal),
                _ => {}
            }
        }
    }
    (seen == [true; 3]).then_some((sets, nal_len))
}

/// How a track's packets reach the decoder.
#[derive(Debug, Clone)]
pub(crate) struct Framing {
    pub(crate) codec: VideoCodec,
    /// The NAL length size of a length-prefixed (H.264, HEVC) track.
    pub(crate) nal_len: usize,
    /// The parameter sets as Annex B, sent before every keyframe.
    pub(crate) sets: Vec<u8>,
}

const START: [u8; 4] = [0, 0, 0, 1];

impl Framing {
    /// From the track's record: `MEDIA_CORRUPT` when an `avcC`/`hvcC` is malformed.
    pub(crate) fn of(
        codec: VideoCodec,
        config: &CodecConfig,
        backend: &str,
    ) -> Result<Framing, CoreError> {
        let (sets, nal_len) = match config {
            CodecConfig::Avc { avcc: b } => avcc(b).ok_or_else(|| corrupt(backend, "avcC"))?,
            CodecConfig::Hevc { hvcc: b } => hvcc(b).ok_or_else(|| corrupt(backend, "hvcC"))?,
            _ => (Vec::new(), 0),
        };
        Ok(Framing {
            codec,
            nal_len,
            sets: sets
                .iter()
                .flat_map(|s| START.iter().chain(s.iter()).copied())
                .collect(),
        })
    }

    /// The bytes to send for one packet: Annex B (parameter sets first on a keyframe) for a
    /// length-prefixed track, the packet itself otherwise. `None` for a corrupt sample
    /// ([`Framing::well_formed`]).
    pub(crate) fn packet(&self, data: &[u8], key: bool) -> Option<Vec<u8>> {
        if self.nal_len == 0 {
            return Some(data.to_vec());
        }
        let mut out = Vec::with_capacity(data.len() + self.sets.len() + 16);
        if key {
            out.extend_from_slice(&self.sets);
        }
        self.each_nal(data, |nal| {
            out.extend_from_slice(&START);
            out.extend_from_slice(nal);
        })?;
        Some(out)
    }

    /// Whether a sample is one Media Foundation can be given: on a length-prefixed track, NAL
    /// lengths that end inside it and at least one NAL with bytes. A sample of zero-length NALs
    /// (the CLI fixtures' stub) gives no picture and no error from the MFT, so it is refused here
    /// as corrupt (#493; VideoToolbox refuses the same stub at open, for its record). An empty
    /// sample (some muxers write one for a dropped frame) is passed on as before.
    pub(crate) fn well_formed(&self, data: &[u8]) -> bool {
        self.nal_len == 0 || self.each_nal(data, |_| {}).is_some()
    }

    /// Calls `f` with each NAL of a length-prefixed sample, without collecting them (a sample of
    /// one-byte zero lengths holds many). `None` when a length runs past it, or when the sample
    /// has bytes and no NAL holds any.
    fn each_nal<'d>(&self, data: &'d [u8], mut f: impl FnMut(&'d [u8])) -> Option<()> {
        let (mut at, mut any) = (0usize, false);
        while at < data.len() {
            let head = data.get(at..at.checked_add(self.nal_len)?)?;
            let len = head.iter().fold(0usize, |n, &b| (n << 8) | b as usize);
            let nal = data.get(at + self.nal_len..(at + self.nal_len).checked_add(len)?)?;
            any |= !nal.is_empty();
            f(nal);
            at += self.nal_len + len;
        }
        (any || data.is_empty()).then_some(())
    }

    /// Whether a packet starts a run a decoder can begin at: an IDR (H.264), an IRAP (HEVC), a
    /// temporal unit with a sequence header (AV1), a VP9 key frame.
    pub(crate) fn is_key(&self, data: &[u8]) -> bool {
        match self.codec {
            VideoCodec::H264 => nal_types(data, self.nal_len).any(|b| b & 0x1f == 5),
            VideoCodec::Hevc => {
                nal_types(data, self.nal_len).any(|b| (16..=21).contains(&((b >> 1) & 0x3f)))
            }
            VideoCodec::Av1 => av1_has_sequence_header(data),
            VideoCodec::Vp9 => vp9_key(data),
            _ => false,
        }
    }
}

/// The first byte of each length-prefixed NAL unit.
fn nal_types(data: &[u8], nal_len: usize) -> impl Iterator<Item = u8> + '_ {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        if nal_len == 0 {
            return None;
        }
        let head = data.get(at..at.checked_add(nal_len)?)?;
        let len = head.iter().fold(0usize, |n, &b| (n << 8) | b as usize);
        let first = *data.get(at + nal_len)?;
        at = at.checked_add(nal_len + len)?;
        Some(first)
    })
}

/// An AV1 temporal unit (low-overhead OBUs, sizes present) holding a sequence header OBU.
fn av1_has_sequence_header(data: &[u8]) -> bool {
    let mut at = 0usize;
    while let Some(&h) = data.get(at) {
        if (h >> 3) & 0xf == 1 {
            return true;
        }
        if h & 2 == 0 {
            return false;
        }
        let (mut size, mut n, mut i) = (0usize, 0u32, at + 1 + usize::from(h & 4 != 0));
        loop {
            let Some(&b) = data.get(i) else { return false };
            size |= ((b & 0x7f) as usize) << (7 * n);
            i += 1;
            n += 1;
            if b & 0x80 == 0 || n == 8 {
                break;
            }
        }
        at = i.saturating_add(size);
    }
    false
}

/// A VP9 frame header's `frame_type` is key (VP9 bitstream §6.2).
fn vp9_key(data: &[u8]) -> bool {
    let Some(&b) = data.first() else { return false };
    if b >> 6 != 2 {
        return false;
    }
    let profile = ((b >> 5) & 1) | (((b >> 4) & 1) << 1);
    let at = if profile == 3 { 3 } else { 4 };
    (b >> (at - 1)) & 1 == 0 && (b >> (at - 2)) & 1 == 0
}

/// The colour an output type reports from the bitstream (`MF_MT_VIDEO_PRIMARIES`, `…TRANSFER_
/// FUNCTION`, `…YUV_MATRIX`, `…VIDEO_NOMINAL_RANGE`), each `Unknown` when it names none or
/// one Finisher has no tag for; the worker reads the container's tags over it (fin-workers'
/// `scale::colour_of`).
pub(crate) fn colour(
    primaries: Option<u32>,
    transfer: Option<u32>,
    matrix: Option<u32>,
    range: Option<u32>,
) -> ColourTags {
    let p = primaries.map(|v| v as i32);
    let t = transfer.map(|v| v as i32);
    let m = matrix.map(|v| v as i32);
    ColourTags {
        primaries: match p {
            Some(v) if v == MFVideoPrimaries_BT709.0 => Primaries::Bt709,
            Some(v) if v == MFVideoPrimaries_BT470_2_SysBG.0 => Primaries::Bt601_625,
            Some(v) if v == MFVideoPrimaries_SMPTE170M.0 => Primaries::Bt601_525,
            Some(v) if v == MFVideoPrimaries_BT2020.0 => Primaries::Bt2020,
            _ => Primaries::Unknown,
        },
        transfer: match t {
            Some(v) if v == MFVideoTransFunc_709.0 || v == MFVideoTransFunc_2020.0 => {
                Transfer::Bt709
            }
            Some(v) if v == MFVideoTransFunc_sRGB.0 => Transfer::Srgb,
            Some(v) if v == MFVideoTransFunc_2084.0 => Transfer::Pq,
            Some(v) if v == MFVideoTransFunc_HLG.0 => Transfer::Hlg,
            Some(v) if v == MFVideoTransFunc_10.0 => Transfer::Linear,
            _ => Transfer::Unknown,
        },
        matrix: match m {
            Some(v) if v == MFVideoTransferMatrix_BT709.0 => Matrix::Bt709,
            Some(v) if v == MFVideoTransferMatrix_BT601.0 => Matrix::Bt601,
            Some(v)
                if v == MFVideoTransferMatrix_BT2020_10.0
                    || v == MFVideoTransferMatrix_BT2020_12.0 =>
            {
                Matrix::Bt2020Ncl
            }
            _ => Matrix::Unknown,
        },
        range: match range.map(|v| v as i32) {
            Some(v) if v == MFNominalRange_0_255.0 => Range::Full,
            Some(v) if v == MFNominalRange_16_235.0 => Range::Limited,
            _ => Range::Limited,
        },
        siting: ChromaSiting::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avc_record() -> Vec<u8> {
        let mut b = vec![
            1, 0x64, 0, 0x1f, 0xff, 0xe1, 0, 3, 0x67, 1, 2, 1, 0, 2, 0x68, 9,
        ];
        b.truncate(16);
        b
    }

    #[test]
    fn annex_b_with_parameter_sets_on_keyframes() {
        let f = Framing::of(
            VideoCodec::H264,
            &CodecConfig::Avc { avcc: avc_record() },
            "mf-ms",
        )
        .unwrap();
        assert_eq!(f.nal_len, 4);
        assert_eq!(f.sets, [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 9]);
        let idr = [0, 0, 0, 2, 0x65, 7, 0, 0, 0, 1, 0x06];
        let out = f.packet(&idr, true).unwrap();
        assert_eq!(&out[..13], &f.sets[..]);
        assert_eq!(&out[13..], [0, 0, 0, 1, 0x65, 7, 0, 0, 0, 1, 0x06]);
        assert_eq!(
            f.packet(&idr, false).unwrap(),
            [0, 0, 0, 1, 0x65, 7, 0, 0, 0, 1, 0x06]
        );
        // A NAL length past the packet is refused, not read past.
        assert_eq!(f.packet(&[0, 0, 0, 9, 0x41], false), None);
        assert!(!f.well_formed(&[0, 0, 0, 9, 0x41]));
        // A sample of zero-length NALs (the fixtures' stub) holds nothing to decode (#493).
        assert!(!f.well_formed(&[0u8; 64]));
        assert_eq!(f.packet(&[0u8; 64], true), None);
        // An empty sample (a muxer's dropped frame) is passed on, as before.
        assert!(f.well_formed(&[]));
        assert!(f.well_formed(&idr));
        assert!(f.is_key(&idr));
        assert!(!f.is_key(&[0, 0, 0, 1, 0x41]));
    }

    #[test]
    fn malformed_records_are_corrupt() {
        let e = Framing::of(
            VideoCodec::H264,
            &CodecConfig::Avc { avcc: vec![1, 2] },
            "mf-ms",
        )
        .unwrap_err();
        assert_eq!(
            (e.code.as_str(), e.details["box"].as_str()),
            ("MEDIA_CORRUPT", Some("avcC"))
        );
        let e = Framing::of(
            VideoCodec::Hevc,
            &CodecConfig::Hevc { hvcc: vec![1; 23] },
            "mf-ms",
        )
        .unwrap_err();
        assert_eq!(e.details["box"], "hvcC");
    }

    #[test]
    fn keyframes_of_other_codecs() {
        let f = Framing {
            codec: VideoCodec::Av1,
            nal_len: 0,
            sets: Vec::new(),
        };
        assert!(f.is_key(&[0x12, 0, 0x0a, 1, 0]));
        assert!(!f.is_key(&[0x12, 0, 0x32, 1, 0]));
        let f = Framing {
            codec: VideoCodec::Vp9,
            ..f
        };
        assert!(f.is_key(&[0b1000_0000]));
        assert!(!f.is_key(&[0b1000_0100]));
        let f = Framing {
            codec: VideoCodec::Hevc,
            nal_len: 4,
            ..f
        };
        assert!(f.is_key(&[0, 0, 0, 2, 19 << 1, 1]));
        assert!(!f.is_key(&[0, 0, 0, 2, 1 << 1, 1]));
    }

    #[test]
    fn output_colour_maps_to_tags() {
        let c = colour(
            Some(MFVideoPrimaries_BT2020.0 as u32),
            Some(MFVideoTransFunc_2084.0 as u32),
            Some(MFVideoTransferMatrix_BT2020_10.0 as u32),
            Some(MFNominalRange_0_255.0 as u32),
        );
        assert_eq!(
            (c.primaries, c.transfer, c.matrix, c.range),
            (
                Primaries::Bt2020,
                Transfer::Pq,
                Matrix::Bt2020Ncl,
                Range::Full
            )
        );
        let none = colour(None, None, None, None);
        assert_eq!(
            (none.primaries, none.transfer, none.matrix),
            (Primaries::Unknown, Transfer::Unknown, Matrix::Unknown)
        );
    }
}
