//! From a decoded `CVPixelBuffer` to a [`DecodedFrame`] (plan 6B-1 Task 4): SDR planes are
//! copied out as NV12 or P010 (the copy path; IOSurface import is 6G); HDR frames go through
//! `VTPixelTransferSession` to 8-bit BT.709 SDR with the OS's tone mapping (spec §10.1,
//! Decision 9) and are tagged `toneMapped: os`, so the compositor's shader leaves them alone.
//!
//! **What is HDR** is decided per frame, from the colour it is read with
//! ([`format::effective`]: the container's tags, then the stream's), so a PQ or HLG stream whose
//! container has no `colr` is tone-mapped too. The session's pixel format (chosen when it is
//! made) depends only on depth and range, so this needs no new session: a frame that turns out
//! HDR is converted from the buffer as decoded.

use fin_container::VideoTrack;
use fin_media::jobs::ToneMapped;
use fin_media::{ColourTags, HdrInfo, PixelFormat, Range, Size};

use super::format::{self, NV12_FULL, NV12_VIDEO, P010_FULL, P010_VIDEO, StreamColour};
use super::sys::{Image, Status, Transfer};
use crate::frame::{DecodedFrame, Plane};

/// Why a frame could not be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fail {
    /// An OS call answered this status.
    Os(Status),
    /// The buffer is not the bi-planar 4:2:0 layout this path reads (`format`: its
    /// `CVPixelFormatType`): ours to report, not an OS status.
    Layout { format: u32 },
}

/// Turns a track's decoded buffers into frames.
pub(crate) struct Converter {
    /// The container's tags (`colr`, `vpcC`).
    container: ColourTags,
    /// What the stream says, as known so far (frames' own attachments go over it).
    stream: StreamColour,
    /// Whether `stream` came from a sequence header or VUI (else an AV1 packet may still say).
    stream_known: bool,
    hdr: Option<HdrInfo>,
    /// The `mdcv` and `clli` payloads an HDR buffer is given before its transfer.
    mastering: Option<Vec<u8>>,
    light: Option<Vec<u8>>,
    session: Option<Transfer>,
}

impl Converter {
    pub(crate) fn new(track: &VideoTrack, stream: StreamColour) -> Converter {
        let (mastering, light) = format::hdr_bytes(track.hdr.as_ref());
        Converter {
            container: track.colour,
            stream_known: stream != StreamColour::default(),
            stream,
            hdr: track.hdr,
            mastering,
            light,
            session: None,
        }
    }

    /// Whether the stream's colour is still unknown (an AV1 track whose `av1C` has no
    /// sequence header: the first packet with one says).
    pub(crate) fn wants_stream(&self) -> bool {
        !self.stream_known
    }

    pub(crate) fn learn(&mut self, stream: StreamColour) {
        self.stream = stream;
        self.stream_known = true;
    }

    /// The colour `img` is read with: the container's, then the frame's own attachments, then
    /// what the stream said; the range is the buffer's own.
    fn colour_of(&self, img: &Image, full: bool) -> ColourTags {
        let own = StreamColour::from_cv(img.stream_colour(), None);
        let mut c = format::effective(self.container, own.or(self.stream));
        c.range = if full { Range::Full } else { Range::Limited };
        c
    }

    /// The frame `img` holds, stamped `pts`.
    pub(crate) fn frame(&mut self, img: &Image, pts: i64, hw: bool) -> Result<DecodedFrame, Fail> {
        let full = matches!(img.format(), NV12_FULL | P010_FULL);
        let colour = self.colour_of(img, full);
        let Some(t) = format::hdr_transfer(&colour, self.hdr.as_ref()) else {
            let (format, size, planes) = copy(img)?;
            return Ok(DecodedFrame {
                pts,
                format,
                size,
                planes,
                colour,
                hw,
                tone_mapped: None,
            });
        };
        let cv = format::cv_colour(&colour, t);
        img.set_colour(&cv, self.mastering.as_deref(), self.light.as_deref());
        let sdr = Image::create(img.width(), img.height(), NV12_VIDEO).map_err(Fail::Os)?;
        let session = match &mut self.session {
            Some(s) => s,
            none => none.insert(Transfer::to_bt709().map_err(Fail::Os)?),
        };
        session.run(img, &sdr).map_err(Fail::Os)?;
        let (format, size, planes) = copy(&sdr)?;
        Ok(DecodedFrame {
            pts,
            format,
            size,
            planes,
            colour: ColourTags::BT709,
            hw,
            tone_mapped: Some(ToneMapped::Os),
        })
    }
}

/// The planes of a bi-planar 4:2:0 buffer, copied tight: Y, then interleaved UV.
fn copy(img: &Image) -> Result<(PixelFormat, Size, [Plane; 3]), Fail> {
    let layout = Fail::Layout {
        format: img.format(),
    };
    let (format, bytes) = match img.format() {
        NV12_VIDEO | NV12_FULL => (PixelFormat::Nv12, 1),
        P010_VIDEO | P010_FULL => (PixelFormat::P010, 2),
        _ => return Err(layout),
    };
    let size = Size::new(img.width() as u32, img.height() as u32);
    let (cw, ch) = (size.width.div_ceil(2), size.height.div_ceil(2));
    let planes = img
        .read(|p| {
            if p.len() != 2 {
                return Err(layout);
            }
            let take = |i: usize, w: u32, h: u32, row: usize| -> Result<Plane, Fail> {
                let src = &p[i];
                if src.height < h as usize || src.stride < row || src.width < w as usize {
                    return Err(layout);
                }
                let mut data = Vec::with_capacity(row * h as usize);
                for y in 0..h as usize {
                    data.extend_from_slice(&src.data[y * src.stride..y * src.stride + row]);
                }
                Ok(Plane {
                    data,
                    stride: row,
                    width: w,
                    height: h,
                })
            };
            let y = take(0, size.width, size.height, size.width as usize * bytes)?;
            let uv = take(1, cw, ch, cw as usize * 2 * bytes)?;
            let none = Plane {
                data: Vec::new(),
                stride: 0,
                width: 0,
                height: 0,
            };
            Ok([y, uv, none])
        })
        .map_err(Fail::Os)??;
    Ok((format, size, planes))
}
