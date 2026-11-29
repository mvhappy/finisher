//! The DXVA buffer filling for VP9 and AV1 (6B-2 Decision 7): portable, no `unsafe`, compiled
//! and tested on every OS (`tests/dxva_fill.rs`, the `dxva_fill` fuzz target).
//!
//! - [`vp9_buffers`]: `DXVA_PicParams_VP9` and the frame's `DXVA_Slice_VPx_Short`;
//! - [`av1_buffers`]: `DXVA_PicParams_AV1` and a tile group's `DXVA_Tile_AV1`s;
//! - [`Assembler`]: one picture's three buffers (picture parameters, slice or tile control,
//!   bitstream) from `begin_picture`, each `submit` and `end_picture`, as the D3D11VA backend
//!   hands them to `GetDecoderBuffer` (`d3d11va/decode.rs`). A picture's tile groups go into one
//!   bitstream buffer, each group's tiles rebased onto where its data sits; the buffer is
//!   zero-padded to 128 bytes (as FFmpeg's DXVA code pads it; the slice and tile sizes stay the
//!   data's own). The status-report number counts the pictures from 1. A picture ended before
//!   all its data (a decoder poisoned mid-picture) assembles to nothing: only its frame ends.
//!
//! Reference indices come from [`SurfaceId`]s: surface `n` is slice `n` of the decoder's
//! texture array and DXVA index `n` (`d3d11va` numbers its surfaces from 0, at most
//! [`crate::stateless::MAX_SURFACES`]).

mod av1;
mod types;
mod types_av1;
mod vp9;

use cros_codecs::codec::av1::parser::Tile;
use cros_codecs::codec::vp9::parser::Header as Vp9Header;
use fin_core::CoreError;
use serde::Serialize;
use serde_json::json;

pub use types::*;
pub use types_av1::*;

use super::BACKEND;
use crate::stateless::{CodecPicture, PictureDesc, SurfaceId, Unit};

/// The bitstream buffer's padding unit.
pub const BITSTREAM_ALIGN: usize = 128;

/// Surface `s`'s DXVA index (VP9's `Index7Bits`, AV1's texture index); [`check_surfaces`] has
/// refused any id that does not fit.
pub fn surface_index(s: SurfaceId) -> u8 {
    (s.0 & 0x7F) as u8
}

/// The largest surface id a picture entry holds (VP9's 7 bits, below the invalid 0x7F).
const MAX_INDEX: u32 = 0x7E;

/// A VP9 picture's buffers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Vp9Buffers {
    pub pic: PicParamsVp9,
    pub slice: SliceVpxShort,
}

/// An AV1 tile group: its tiles and where its data starts in the bitstream buffer.
#[derive(Debug, Clone, Copy)]
pub struct TileGroup<'a> {
    pub tiles: &'a [Tile],
    pub base: u32,
}

/// An AV1 picture's parameters and one tile group's tiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Av1Buffers {
    pub pic: PicParamsAv1,
    pub tiles: Vec<TileAv1>,
}

/// `pic`'s VP9 buffers for `frame` (its bytes), `None` for an AV1 picture. The status-report
/// number is 0 (the [`Assembler`] counts).
pub fn vp9_buffers(pic: &PictureDesc<'_>, frame: &[u8]) -> Option<Vp9Buffers> {
    let CodecPicture::Vp9 {
        header,
        refs,
        ref_sizes,
        use_prev_frame_mvs,
        ..
    } = &pic.codec
    else {
        return None;
    };
    let r = vp9::Vp9Refs {
        target: pic.target,
        refs,
        ref_sizes,
        use_prev_frame_mvs: *use_prev_frame_mvs,
    };
    Some(Vp9Buffers {
        pic: vp9::picture(header, &r),
        slice: vp9::slice(frame),
    })
}

/// `pic`'s AV1 parameters and `group`'s tiles, `None` for a VP9 picture.
pub fn av1_buffers(pic: &PictureDesc<'_>, group: &TileGroup<'_>) -> Option<Av1Buffers> {
    let pic = av1_picture(pic)?;
    Some(Av1Buffers {
        pic,
        tiles: av1::tiles_at(group.tiles, group.base),
    })
}

fn av1_picture(pic: &PictureDesc<'_>) -> Option<PicParamsAv1> {
    let CodecPicture::Av1 {
        seq,
        frame,
        refs,
        ref_sizes,
    } = &pic.codec
    else {
        return None;
    };
    let r = av1::Av1Refs {
        target: pic.target,
        refs,
        ref_sizes,
    };
    Some(av1::picture(seq, frame, &r))
}

/// What `d3d11va` submits: the D3D11 decoder buffer types it fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BufferKind {
    /// `D3D11_VIDEO_DECODER_BUFFER_PICTURE_PARAMETERS`.
    PictureParameters,
    /// `D3D11_VIDEO_DECODER_BUFFER_SLICE_CONTROL` (VP9 slice, AV1 tiles).
    SliceControl,
    /// `D3D11_VIDEO_DECODER_BUFFER_BITSTREAM`.
    Bitstream,
}

/// One picture's DXVA structures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "codec")]
pub enum DxvaPicture {
    Vp9(Vp9Buffers),
    Av1 {
        /// Boxed: the AV1 parameters are four times the VP9 ones.
        pic: Box<PicParamsAv1>,
        tiles: Vec<TileAv1>,
    },
}

/// One picture, assembled: its structures and its bitstream buffer (padded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assembled {
    pub picture: DxvaPicture,
    pub bitstream: Vec<u8>,
}

impl Assembled {
    /// The buffers to submit, in order, with their bytes.
    pub fn buffers(&self) -> [(BufferKind, Vec<u8>); 3] {
        let (pic, control) = match &self.picture {
            DxvaPicture::Vp9(b) => (b.pic.to_bytes(), b.slice.to_bytes()),
            DxvaPicture::Av1 { pic, tiles } => (
                pic.to_bytes(),
                tiles.iter().flat_map(|t| t.to_bytes()).collect(),
            ),
        };
        [
            (BufferKind::PictureParameters, pic),
            (BufferKind::SliceControl, control),
            (BufferKind::Bitstream, self.bitstream.clone()),
        ]
    }
}

fn failed(message: &str, reason: &str) -> CoreError {
    CoreError::new("DECODE_FAILED", message)
        .with_details(json!({ "backend": BACKEND, "reason": reason }))
}

/// Refuses a picture whose target or references do not fit a DXVA picture entry.
fn check_surfaces(pic: &PictureDesc<'_>) -> Result<(), CoreError> {
    let refs = match &pic.codec {
        CodecPicture::Vp9 { refs, .. } | CodecPicture::Av1 { refs, .. } => refs,
    };
    let bad = std::iter::once(pic.target)
        .chain(refs.iter().flatten().copied())
        .find(|s| s.0 > MAX_INDEX);
    match bad {
        Some(s) => {
            let mut e = failed("a decoder surface has no DXVA index", "surfaceIndex");
            e.details["surface"] = json!(s.0);
            Err(e)
        }
        None => Ok(()),
    }
}

/// Refuses a VP9 frame whose uncompressed and compressed headers do not fit its own bytes:
/// the parser reads the header from the rest of the superframe and takes the declared
/// compressed-header size as is, and the driver would read both lengths from the frame.
fn check_vp9_headers(h: &Vp9Header, frame: &[u8]) -> Result<(), CoreError> {
    check_header_bytes(vp9_header_bytes(h), frame)
}

/// The bytes a VP9 frame's uncompressed and compressed headers declare.
fn vp9_header_bytes(h: &Vp9Header) -> usize {
    usize::from(h.uncompressed_header_size_in_bytes) + usize::from(h.header_size_in_bytes)
}

/// Refuses a frame shorter than its `headers` bytes.
fn check_header_bytes(headers: usize, frame: &[u8]) -> Result<(), CoreError> {
    if headers <= frame.len() {
        return Ok(());
    }
    let mut e = failed("the frame's headers run past its data", "headerSize");
    e.details["headers"] = json!(headers);
    e.details["bytes"] = json!(frame.len());
    Err(e)
}

/// The picture being assembled.
#[derive(Debug)]
struct Open {
    picture: DxvaPicture,
    bitstream: Vec<u8>,
    /// VP9: the frame was submitted (one per picture).
    frame: bool,
    /// VP9: the bytes the picture's headers declare, which the submitted frame must hold too
    /// (it is the slice the driver reads, not the one `begin` checked; #979).
    headers: usize,
}

/// Assembles one picture at a time (not `Send`-bound; the backend's).
#[derive(Debug, Default)]
pub struct Assembler {
    status: u32,
    open: Option<Open>,
}

impl Assembler {
    /// Starts `pic`: its picture parameters, numbered.
    pub fn begin(&mut self, pic: &PictureDesc<'_>) -> Result<(), CoreError> {
        if self.open.is_some() {
            return Err(failed("a picture began inside another", "pictureOpen"));
        }
        check_surfaces(pic)?;
        self.status = self.status.wrapping_add(1).max(1);
        let mut headers = 0;
        let picture = match &pic.codec {
            CodecPicture::Vp9 { header, frame, .. } => {
                check_vp9_headers(header, frame)?;
                headers = vp9_header_bytes(header);
                let mut b = vp9_buffers(pic, frame)
                    .ok_or_else(|| failed("the picture is not this codec's", "codec"))?;
                b.pic.status_report_feedback_number = self.status;
                DxvaPicture::Vp9(b)
            }
            CodecPicture::Av1 { .. } => {
                let mut p = av1_picture(pic)
                    .ok_or_else(|| failed("the picture is not this codec's", "codec"))?;
                p.status_report_feedback_number = self.status;
                DxvaPicture::Av1 {
                    pic: Box::new(p),
                    tiles: Vec::new(),
                }
            }
        };
        self.open = Some(Open {
            picture,
            bitstream: Vec::new(),
            frame: false,
            headers,
        });
        Ok(())
    }

    /// Adds a VP9 frame or an AV1 tile group to the picture.
    pub fn add(&mut self, unit: &Unit<'_>) -> Result<(), CoreError> {
        let open = (self.open.as_mut())
            .ok_or_else(|| failed("data submitted outside a picture", "noPicture"))?;
        let base = u32::try_from(open.bitstream.len()).ok();
        let fits = |data: &[u8]| {
            base.and_then(|b| {
                u32::try_from(data.len())
                    .ok()
                    .and_then(|n| b.checked_add(n))
            })
        };
        match (unit, &mut open.picture) {
            (Unit::Vp9 { frame }, DxvaPicture::Vp9(b)) if !open.frame => {
                check_header_bytes(open.headers, frame)?;
                fits(frame).ok_or_else(|| failed("the frame is too large", "bitstreamSize"))?;
                b.slice = vp9::slice(frame);
                open.bitstream.extend_from_slice(frame);
                open.frame = true;
            }
            (Unit::Av1 { data, tiles }, DxvaPicture::Av1 { tiles: all, .. }) => {
                let end = fits(data)
                    .ok_or_else(|| failed("the tile group is too large", "bitstreamSize"))?;
                let base = end - data.len() as u32;
                let group = av1::tiles_at(tiles, base);
                if group.iter().any(|t| {
                    t.data_offset
                        .checked_add(t.data_size)
                        .is_none_or(|e| e > end || t.data_offset < base)
                }) {
                    return Err(failed("a tile lies outside its tile group", "tileBounds"));
                }
                all.extend(group);
                open.bitstream.extend_from_slice(data);
            }
            _ => return Err(failed("the data does not fit the picture", "unit")),
        }
        Ok(())
    }

    /// Ends the picture: its structures and padded bitstream; `DECODE_FAILED {reason:
    /// incomplete}` for a picture without its frame (VP9) or all its tiles (AV1).
    pub fn finish(&mut self) -> Result<Assembled, CoreError> {
        let mut open = (self.open.take())
            .ok_or_else(|| failed("a picture ended that never began", "noPicture"))?;
        // A picture ended early (its decoder failed or was poisoned mid-picture) is not
        // submitted: the driver gets `DecoderEndFrame` alone.
        let complete = match &open.picture {
            DxvaPicture::Vp9(_) => open.frame,
            DxvaPicture::Av1 { pic, tiles } => {
                !tiles.is_empty()
                    && tiles.len() == usize::from(pic.tiles.cols) * usize::from(pic.tiles.rows)
            }
        };
        if !complete {
            return Err(failed(
                "the picture ended before all its data",
                "incomplete",
            ));
        }
        let padded = open.bitstream.len().next_multiple_of(BITSTREAM_ALIGN);
        open.bitstream.resize(padded, 0);
        Ok(Assembled {
            picture: open.picture,
            bitstream: open.bitstream,
        })
    }

    /// Drops a picture left open (its end failed, or the decoder poisoned it).
    pub fn abort(&mut self) {
        self.open = None;
    }

    /// Pictures begun so far (the last status-report number).
    pub fn pictures(&self) -> u32 {
        self.status
    }
}
