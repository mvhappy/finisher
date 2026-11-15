//! What a VideoToolbox session is made from (plan 6B-1 Task 4): the format description of a
//! track (`avcC`/`hvcC` parameter sets, `av1C`/`vpcC` extension atoms, the ProRes sample entry),
//! the pixel format it emits, the colour a frame is read with (the container's tags, then the
//! stream's own) and whether it is HDR. Safe code; the calls are `sys`'s.

use fin_container::{CodecConfig, VideoTrack};
use fin_core::CoreError;
use fin_media::{
    ChromaSiting, ColourTags, HdrInfo, Matrix, Primaries, Range, Transfer, VideoCodec,
};
use serde_json::json;

use super::sys::{CvColour, CvMatrix, CvPrimaries, CvTransfer, FormatDesc};

/// `CVPixelFormatType`s: bi-planar 4:2:0, 8-bit and 10-bit (in the high bits), video and full
/// range.
pub(crate) const NV12_VIDEO: u32 = u32::from_be_bytes(*b"420v");
pub(crate) const NV12_FULL: u32 = u32::from_be_bytes(*b"420f");
pub(crate) const P010_VIDEO: u32 = u32::from_be_bytes(*b"x420");
pub(crate) const P010_FULL: u32 = u32::from_be_bytes(*b"xf20");

/// The ProRes sample entry types VideoToolbox decodes.
pub(crate) const PRORES: [[u8; 4]; 6] =
    [*b"apco", *b"apcs", *b"apcn", *b"apch", *b"ap4h", *b"ap4x"];

/// The `CMVideoCodecType` for a track's codec and sample entry, if VideoToolbox takes it.
pub(crate) fn codec_type(codec: VideoCodec, fourcc: [u8; 4]) -> Option<u32> {
    let t = match codec {
        VideoCodec::H264 => *b"avc1",
        VideoCodec::Hevc => *b"hvc1",
        VideoCodec::Av1 => *b"av01",
        VideoCodec::Vp9 => *b"vp09",
        VideoCodec::ProRes if PRORES.contains(&fourcc) => fourcc,
        _ => return None,
    };
    Some(u32::from_be_bytes(t))
}

/// `MEDIA_CORRUPT` for a configuration record the decoder cannot be made from.
pub(crate) fn corrupt(what: &str, status: Option<i32>) -> CoreError {
    let mut d = json!({ "backend": "videotoolbox", "box": what });
    if let Some(s) = status {
        d["status"] = json!(s);
    }
    CoreError::new(
        "MEDIA_CORRUPT",
        format!("the {what} configuration is malformed"),
    )
    .with_details(d)
}

/// A big-endian reader over a configuration record; running out is `MEDIA_CORRUPT`.
struct Rd<'a> {
    b: &'a [u8],
    at: usize,
    what: &'static str,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], CoreError> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len());
        let end = end.ok_or_else(|| corrupt(self.what, None))?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, CoreError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, CoreError> {
        let s = self.take(2)?;
        Ok(u16::from_be_bytes([s[0], s[1]]))
    }

    /// A NAL unit with a 16-bit length, its type (`h264`: 5 bits; else HEVC's 6) one of `types`.
    fn nal(&mut self, types: &[u8], h264: bool) -> Result<&'a [u8], CoreError> {
        let len = self.u16()? as usize;
        let nal = self.take(len)?;
        let ty = match nal.first() {
            Some(&b) if b & 0x80 == 0 => {
                if h264 {
                    b & 0x1f
                } else {
                    (b >> 1) & 0x3f
                }
            }
            _ => return Err(corrupt(self.what, None)),
        };
        if !types.contains(&ty) {
            return Err(corrupt(self.what, None));
        }
        Ok(nal)
    }
}

/// The parameter sets of an `avcC` record and its NAL length size (ISO/IEC 14496-15 §5.3.3).
pub(crate) fn avcc_sets(b: &[u8]) -> Result<(Vec<&[u8]>, i32), CoreError> {
    let mut r = Rd {
        b,
        at: 0,
        what: "avcC",
    };
    let head = r.take(5)?;
    let nal_len = (head[4] & 3) as i32 + 1;
    if head[0] != 1 || nal_len == 3 {
        return Err(corrupt("avcC", None));
    }
    let mut sets = Vec::new();
    let sps = r.u8()? & 0x1f;
    for _ in 0..sps {
        sets.push(r.nal(&[7], true)?);
    }
    let pps = r.u8()?;
    for _ in 0..pps {
        sets.push(r.nal(&[8], true)?);
    }
    if sps == 0 || pps == 0 {
        return Err(corrupt("avcC", None));
    }
    Ok((sets, nal_len))
}

/// The VPS, SPS, PPS and SEI NAL units of an `hvcC` record and its NAL length size
/// (ISO/IEC 14496-15 §8.3.3).
pub(crate) fn hvcc_sets(b: &[u8]) -> Result<(Vec<&[u8]>, i32), CoreError> {
    let mut r = Rd {
        b,
        at: 0,
        what: "hvcC",
    };
    let head = r.take(22)?;
    let nal_len = (head[21] & 3) as i32 + 1;
    if head[0] != 1 || nal_len == 3 {
        return Err(corrupt("hvcC", None));
    }
    let mut sets = Vec::new();
    let mut seen = [false; 3];
    for _ in 0..r.u8()? {
        let ty = r.u8()? & 0x3f;
        for _ in 0..r.u16()? {
            let nal = r.nal(&[ty], false)?;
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
    if seen != [true; 3] {
        return Err(corrupt("hvcC", None));
    }
    Ok((sets, nal_len))
}

/// The format description for `track` (`MEDIA_CORRUPT` when its record is malformed).
pub(crate) fn describe(track: &VideoTrack, codec: u32) -> Result<FormatDesc, CoreError> {
    let (w, h) = (track.coded.width as i32, track.coded.height as i32);
    match &track.config {
        CodecConfig::Avc { avcc } => {
            let (sets, n) = avcc_sets(avcc)?;
            FormatDesc::h264(&sets, n).map_err(|s| corrupt("avcC", Some(s)))
        }
        CodecConfig::Hevc { hvcc } => {
            let (sets, n) = hvcc_sets(hvcc)?;
            FormatDesc::hevc(&sets, n).map_err(|s| corrupt("hvcC", Some(s)))
        }
        CodecConfig::Av1 { av1c } => {
            FormatDesc::video(codec, w, h, &[("av1C", av1c)]).map_err(|s| corrupt("av1C", Some(s)))
        }
        CodecConfig::Vp9 { vpcc } => {
            FormatDesc::video(codec, w, h, &[("vpcC", vpcc)]).map_err(|s| corrupt("vpcC", Some(s)))
        }
        CodecConfig::Other { .. } => {
            FormatDesc::video(codec, w, h, &[]).map_err(|s| corrupt("stsd", Some(s)))
        }
        CodecConfig::Aac { .. } | CodecConfig::Opus { .. } => Err(corrupt("stsd", None)),
    }
}

/// What the stream itself says of its colour: CoreMedia's reading of an H.264 or HEVC SPS's
/// VUI, an AV1 sequence header's `color_config` (dav1d's parser; VideoToolbox only guesses
/// there), a frame's own attachments. Fields it does not name stay unknown; `full` is the range
/// only when the stream codes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct StreamColour {
    pub tags: ColourTags,
    pub full: Option<bool>,
}

impl StreamColour {
    pub(crate) fn from_cv(c: CvColour, full: Option<bool>) -> StreamColour {
        let primaries = match c.primaries {
            Some(CvPrimaries::Bt709) => Primaries::Bt709,
            Some(CvPrimaries::Bt2020) => Primaries::Bt2020,
            Some(CvPrimaries::P3D65) => Primaries::DisplayP3,
            Some(CvPrimaries::Smpte170) => Primaries::Bt601_525,
            Some(CvPrimaries::Ebu3213) => Primaries::Bt601_625,
            None => Primaries::Unknown,
        };
        let transfer = match c.transfer {
            Some(CvTransfer::Bt709) => Transfer::Bt709,
            Some(CvTransfer::Pq) => Transfer::Pq,
            Some(CvTransfer::Hlg) => Transfer::Hlg,
            Some(CvTransfer::Srgb) => Transfer::Srgb,
            Some(CvTransfer::Linear) => Transfer::Linear,
            None => Transfer::Unknown,
        };
        let matrix = match c.matrix {
            Some(CvMatrix::Bt709) => Matrix::Bt709,
            Some(CvMatrix::Bt601) => Matrix::Bt601,
            Some(CvMatrix::Bt2020) => Matrix::Bt2020Ncl,
            None => Matrix::Unknown,
        };
        StreamColour {
            tags: ColourTags {
                primaries,
                transfer,
                matrix,
                ..ColourTags::default()
            },
            full,
        }
    }

    /// An AV1 sequence header's colour, from the OBUs given (an `av1C` record's `configOBUs`
    /// or a temporal unit).
    pub(crate) fn av1(obus: &[u8]) -> Option<StreamColour> {
        let s = crate::av1::parse_sequence_header(obus)?;
        Some(StreamColour {
            full: Some(s.colour.range == Range::Full),
            tags: s.colour,
        })
    }

    /// These fields where they are named, else `under`'s.
    pub(crate) fn or(self, under: StreamColour) -> StreamColour {
        StreamColour {
            tags: merge(self.tags, under.tags),
            full: self.full.or(under.full),
        }
    }
}

/// `over`'s primaries, transfer and matrix where known, else `under`'s (range and siting
/// `over`'s).
fn merge(over: ColourTags, under: ColourTags) -> ColourTags {
    ColourTags {
        primaries: match over.primaries {
            Primaries::Unknown => under.primaries,
            p => p,
        },
        transfer: match over.transfer {
            Transfer::Unknown => under.transfer,
            t => t,
        },
        matrix: match over.matrix {
            Matrix::Unknown => under.matrix,
            m => m,
        },
        ..over
    }
}

/// The colour a frame is read with: the container's tags (`colr`, `vpcC`) field by field, the
/// stream's where the container names none (fin-container's and fin-workers' order: `colr`,
/// then the bitstream). The range is the container's when it is tagged at all, else the
/// stream's (fin-workers' `merge` rule).
pub(crate) fn effective(container: ColourTags, stream: StreamColour) -> ColourTags {
    let tagged = container.primaries != Primaries::Unknown
        || container.transfer != Transfer::Unknown
        || container.matrix != Matrix::Unknown;
    let mut c = merge(container, stream.tags);
    if let (false, Some(full)) = (tagged, stream.full) {
        c.range = if full { Range::Full } else { Range::Limited };
    }
    if c.siting == ChromaSiting::Unknown {
        c.siting = stream.tags.siting;
    }
    c
}

/// The stream's colour as known when the session is made: the VUI (H.264, HEVC), the `av1C`
/// record's sequence header (AV1; else the first one in a packet, `decode`).
pub(crate) fn stream_colour(track: &VideoTrack, desc: &FormatDesc) -> StreamColour {
    match &track.config {
        CodecConfig::Avc { .. } | CodecConfig::Hevc { .. } => {
            let (c, full) = desc.stream_colour();
            StreamColour::from_cv(c, full)
        }
        CodecConfig::Av1 { av1c } => av1c
            .get(4..)
            .and_then(StreamColour::av1)
            .unwrap_or_default(),
        _ => StreamColour::default(),
    }
}

/// The pixel format a session emits: NV12 or P010 by depth (ProRes is 10-bit and up, spec
/// §10.1), video or full range as `colour` says.
pub(crate) fn pixel_format(track: &VideoTrack, colour: &ColourTags) -> u32 {
    let deep = track.params.bit_depth > 8;
    match (deep, colour.range == Range::Full) {
        (false, false) => NV12_VIDEO,
        (false, true) => NV12_FULL,
        (true, false) => P010_VIDEO,
        (true, true) => P010_FULL,
    }
}

/// The track's transfer, with a Dolby Vision 8.x base layer's when the tags have none
/// (compatibility 1: HDR10, 4: HLG).
fn transfer(colour: &ColourTags, hdr: Option<&HdrInfo>) -> Transfer {
    match (colour.transfer, hdr.and_then(|h| h.dolby_vision)) {
        (Transfer::Unknown, Some(d)) if d.compatibility == 1 => Transfer::Pq,
        (Transfer::Unknown, Some(d)) if d.compatibility == 4 => Transfer::Hlg,
        (t, _) => t,
    }
}

/// The HDR transfer (PQ, HLG, Dolby Vision 8.x's base layer) a frame of `colour` is tone-mapped
/// from, or `None` for SDR.
pub(crate) fn hdr_transfer(colour: &ColourTags, hdr: Option<&HdrInfo>) -> Option<Transfer> {
    match transfer(colour, hdr) {
        t @ (Transfer::Pq | Transfer::Hlg) => Some(t),
        _ => None,
    }
}

/// Whether the track is Dolby Vision profile 5 (no backward-compatible base layer; cut from
/// v1, spec §10.1).
pub(crate) fn dolby_vision_5(hdr: Option<&HdrInfo>) -> bool {
    hdr.and_then(|h| h.dolby_vision)
        .is_some_and(|d| d.profile == 5)
}

/// The colour attachments of an HDR source (BT.2020 unless tagged otherwise).
pub(crate) fn cv_colour(colour: &ColourTags, t: Transfer) -> CvColour {
    let primaries = match colour.primaries {
        Primaries::Bt709 => CvPrimaries::Bt709,
        Primaries::DisplayP3 => CvPrimaries::P3D65,
        Primaries::Bt601_525 => CvPrimaries::Smpte170,
        Primaries::Bt601_625 => CvPrimaries::Ebu3213,
        Primaries::Bt2020 | Primaries::Unknown => CvPrimaries::Bt2020,
    };
    let matrix = match colour.matrix {
        Matrix::Bt709 => CvMatrix::Bt709,
        Matrix::Bt601 => CvMatrix::Bt601,
        Matrix::Bt2020Ncl | Matrix::Identity | Matrix::Unknown => CvMatrix::Bt2020,
    };
    let transfer = match t {
        Transfer::Pq => CvTransfer::Pq,
        Transfer::Hlg => CvTransfer::Hlg,
        Transfer::Srgb => CvTransfer::Srgb,
        Transfer::Linear => CvTransfer::Linear,
        Transfer::Bt709 | Transfer::Unknown => CvTransfer::Bt709,
    };
    CvColour {
        primaries: Some(primaries),
        transfer: Some(transfer),
        matrix: Some(matrix),
    }
}

/// The `mdcv` and `clli` payloads in their SEI byte layouts (what CoreVideo's attachments take).
pub(crate) fn hdr_bytes(hdr: Option<&HdrInfo>) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let Some(h) = hdr else { return (None, None) };
    let mastering = h.mastering.map(|m| {
        let mut b = Vec::with_capacity(24);
        for v in m.primaries.iter().flatten().chain(&m.white_point) {
            b.extend_from_slice(&v.to_be_bytes());
        }
        b.extend_from_slice(&m.max_luminance.to_be_bytes());
        b.extend_from_slice(&m.min_luminance.to_be_bytes());
        b
    });
    let light = h.content_light.map(|c| {
        let mut b = c.max_cll.to_be_bytes().to_vec();
        b.extend_from_slice(&c.max_fall.to_be_bytes());
        b
    });
    (mastering, light)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avcc(sps: &[&[u8]], pps: &[&[u8]], len_byte: u8) -> Vec<u8> {
        let mut b = vec![1, 100, 0, 40, len_byte, 0xe0 | sps.len() as u8];
        for s in sps {
            b.extend_from_slice(&(s.len() as u16).to_be_bytes());
            b.extend_from_slice(s);
        }
        b.push(pps.len() as u8);
        for p in pps {
            b.extend_from_slice(&(p.len() as u16).to_be_bytes());
            b.extend_from_slice(p);
        }
        b
    }

    #[test]
    fn avcc_parameter_sets_are_read_and_checked() {
        let (sps, pps): (&[u8], &[u8]) = (&[0x67, 0x64, 0, 0x28], &[0x68, 0xee]);
        let good = avcc(&[sps], &[pps], 0xff);
        let (sets, n) = avcc_sets(&good).unwrap();
        assert_eq!((sets, n), (vec![sps, pps], 4));
        for bad in [
            avcc(&[], &[pps], 0xff),
            avcc(&[sps], &[], 0xff),
            avcc(&[pps], &[pps], 0xff),
            avcc(&[sps], &[pps], 0xfe),
            avcc(&[sps], &[pps], 0xff)[..9].to_vec(),
            vec![1, 2],
        ] {
            assert_eq!(avcc_sets(&bad).unwrap_err().code, "MEDIA_CORRUPT");
        }
    }

    #[test]
    fn hvcc_needs_a_vps_sps_and_pps() {
        let arr = |ty: u8, nal: &[u8]| {
            let mut b = vec![0x80 | ty, 0, 1];
            b.extend_from_slice(&(nal.len() as u16).to_be_bytes());
            b.extend_from_slice(nal);
            b
        };
        let mut b = vec![1u8; 22];
        b[21] = 0xff;
        let (vps, sps, pps) = ([0x40u8, 1], [0x42u8, 1], [0x44u8, 1]);
        let mut full = b.clone();
        full.push(3);
        full.extend(arr(32, &vps));
        full.extend(arr(33, &sps));
        full.extend(arr(34, &pps));
        let (sets, n) = hvcc_sets(&full).unwrap();
        assert_eq!((sets.len(), n), (3, 4));
        let mut short = b;
        short.push(2);
        short.extend(arr(32, &vps));
        short.extend(arr(33, &sps));
        assert_eq!(hvcc_sets(&short).unwrap_err().code, "MEDIA_CORRUPT");
        // A NAL whose type is not its array's.
        let mut wrong = full.clone();
        let at = wrong.len() - 2;
        wrong[at] = 0x42;
        assert_eq!(hvcc_sets(&wrong).unwrap_err().code, "MEDIA_CORRUPT");
    }

    #[test]
    fn container_tags_then_the_streams() {
        let hlg = StreamColour {
            tags: ColourTags {
                primaries: Primaries::Bt2020,
                transfer: Transfer::Hlg,
                matrix: Matrix::Bt2020Ncl,
                ..ColourTags::default()
            },
            full: Some(true),
        };
        // Untagged container: the stream's colour and range.
        let c = effective(ColourTags::default(), hlg);
        assert_eq!((c.transfer, c.range), (Transfer::Hlg, Range::Full));
        assert_eq!(hdr_transfer(&c, None), Some(Transfer::Hlg));
        // A tagged container wins field by field and keeps its range.
        let c = effective(ColourTags::BT709, hlg);
        assert_eq!(c, ColourTags::BT709);
        assert_eq!(hdr_transfer(&c, None), None);
        // Only primaries tagged: the stream fills the rest, the range stays the container's.
        let p3 = ColourTags {
            primaries: Primaries::DisplayP3,
            ..ColourTags::default()
        };
        let c = effective(p3, hlg);
        assert_eq!(
            (c.primaries, c.transfer, c.matrix, c.range),
            (
                Primaries::DisplayP3,
                Transfer::Hlg,
                Matrix::Bt2020Ncl,
                Range::Limited
            )
        );
        // A frame's own attachments go over the stream's, field by field.
        let own = StreamColour {
            tags: ColourTags {
                transfer: Transfer::Pq,
                ..ColourTags::default()
            },
            full: None,
        };
        let s = own.or(hlg);
        assert_eq!(
            (s.tags.primaries, s.tags.transfer, s.full),
            (Primaries::Bt2020, Transfer::Pq, Some(true))
        );
        // Nothing anywhere: untagged (defaults are the reader's, by height).
        let c = effective(ColourTags::default(), StreamColour::default());
        assert_eq!(c, ColourTags::default());
    }

    #[test]
    fn hdr_metadata_in_sei_layout() {
        let h = HdrInfo {
            mastering: Some(fin_media::MasteringDisplay {
                primaries: [[1, 2], [3, 4], [5, 6]],
                white_point: [7, 8],
                max_luminance: 10_000_000,
                min_luminance: 50,
            }),
            content_light: Some(fin_media::ContentLight {
                max_cll: 1000,
                max_fall: 400,
            }),
            dolby_vision: None,
        };
        let (m, l) = hdr_bytes(Some(&h));
        let m = m.unwrap();
        assert_eq!(m.len(), 24);
        assert_eq!(&m[..4], &[0, 1, 0, 2]);
        assert_eq!(&m[16..20], &10_000_000u32.to_be_bytes());
        assert_eq!(l.unwrap(), vec![0x03, 0xe8, 0x01, 0x90]);
    }
}
