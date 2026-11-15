//! From a decoded `CVPixelBuffer` to a [`DecodedFrame`] (plan 6B-1 Task 4): SDR planes are
//! copied out as NV12 or P010 (the copy path; IOSurface import is 6G); HDR sources go through
//! `VTPixelTransferSession` to 8-bit BT.709 SDR with the OS's tone mapping (spec §10.1,
//! Decision 9) and are tagged `toneMapped: os`, so the compositor's shader leaves them alone.

use fin_container::VideoTrack;
use fin_media::jobs::ToneMapped;
use fin_media::{ColourTags, PixelFormat, Size};

use super::format::{self, NV12_FULL, NV12_VIDEO, Output, P010_FULL, P010_VIDEO};
use super::sys::{CvColour, Image, Status, Transfer};
use crate::frame::{DecodedFrame, Plane};

/// `kVTVideoDecoderUnsupportedDataFormatErr`: a pixel format this path does not read.
const UNSUPPORTED_FORMAT: Status = -12910;

/// The HDR attachments a source buffer is given before its transfer.
struct Hdr {
    colour: CvColour,
    mastering: Option<Vec<u8>>,
    light: Option<Vec<u8>>,
    session: Option<Transfer>,
}

/// Turns a track's decoded buffers into frames.
pub(crate) struct Converter {
    /// What SDR frames are tagged with (the track's tags, as the container states them).
    colour: ColourTags,
    hdr: Option<Hdr>,
}

impl Converter {
    pub(crate) fn new(track: &VideoTrack, out: Output) -> Converter {
        let hdr = match out {
            Output::Copy { .. } => None,
            Output::ToneMap { transfer, .. } => {
                let (mastering, light) = format::hdr_bytes(track.hdr.as_ref());
                Some(Hdr {
                    colour: format::cv_colour(&track.colour, transfer),
                    mastering,
                    light,
                    session: None,
                })
            }
        };
        Converter {
            colour: track.colour,
            hdr,
        }
    }

    /// The frame `img` holds, stamped `pts`.
    pub(crate) fn frame(
        &mut self,
        img: &Image,
        pts: i64,
        hw: bool,
    ) -> Result<DecodedFrame, Status> {
        let Some(h) = &mut self.hdr else {
            let (format, size, planes) = copy(img)?;
            return Ok(DecodedFrame {
                pts,
                format,
                size,
                planes,
                colour: self.colour,
                hw,
                tone_mapped: None,
            });
        };
        img.set_colour(&h.colour, h.mastering.as_deref(), h.light.as_deref());
        let sdr = Image::create(img.width(), img.height(), NV12_VIDEO)?;
        let session = match &mut h.session {
            Some(s) => s,
            none => none.insert(Transfer::to_bt709()?),
        };
        session.run(img, &sdr)?;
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
fn copy(img: &Image) -> Result<(PixelFormat, Size, [Plane; 3]), Status> {
    let (format, bytes) = match img.format() {
        NV12_VIDEO | NV12_FULL => (PixelFormat::Nv12, 1),
        P010_VIDEO | P010_FULL => (PixelFormat::P010, 2),
        _ => return Err(UNSUPPORTED_FORMAT),
    };
    let size = Size::new(img.width() as u32, img.height() as u32);
    let (cw, ch) = (size.width.div_ceil(2), size.height.div_ceil(2));
    let planes = img.read(|p| {
        if p.len() != 2 {
            return Err(UNSUPPORTED_FORMAT);
        }
        let take = |i: usize, w: u32, h: u32, row: usize| -> Result<Plane, Status> {
            let src = &p[i];
            if src.height < h as usize || src.stride < row || src.width < w as usize {
                return Err(UNSUPPORTED_FORMAT);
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
    })??;
    Ok((format, size, planes))
}
