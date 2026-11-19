//! The AV1 state machine (6B-2 Task 7): one temporal unit per packet, its OBUs read in order
//! by the trimmed `cros-codecs` parser; the eight-slot reference map and
//! `refresh_frame_flags`; `show_existing_frame`, including a key frame's refresh of every slot
//! (AV1 7.21); tile groups submitted in order, one [`Unit::Av1`] each; film grain passed
//! through in the frame header (the parser resolves `update_grain` 0, `load_grain_params`);
//! operating point 0 only (the parser drops OBUs outside it); Main profile, 8- or 10-bit 4:2:0.
//!
//! Ported in part from `cros-codecs` 0.0.6 `src/decoder/stateless/av1.rs` (Copyright 2023 The
//! ChromiumOS Authors, BSD-3-Clause; `THIRD_PARTY_NOTICES.md`): the order of reference
//! updates, the show-existing key frame refresh and the spatial-layer output rule. Its
//! decoding states, format-change events and backend plumbing are not ported; the rest is
//! written fresh over [`Cx`].
//!
//! Not `Send` (the parser keeps its sequence header in an `Rc`, Decision 3a).

mod desc;
mod refs;
mod tiles;

use std::rc::Rc;

use cros_codecs::codec::av1::parser::{
    FrameHeaderObu, FrameType, ObuAction, ParsedObu, Parser, SequenceHeaderObu, TileGroupObu,
};
use fin_core::CoreError;
use serde_json::json;

use super::guard::corrupt;
use super::{Codec, CodecMachine, Cx, SurfaceId, Unit};
use refs::RefMap;
use tiles::TileCursor;

/// The picture being decoded: begun, its tiles not all submitted.
struct Open {
    header: FrameHeaderObu,
    target: SurfaceId,
    tiles: TileCursor,
}

/// The AV1 machine (feature `testing` exposes it to tests; `d3d11va` builds it, Task 12).
#[derive(Default)]
pub struct Av1Machine {
    parser: Parser,
    seq: Option<Rc<SequenceHeaderObu>>,
    refs: RefMap,
    open: Option<Open>,
    /// Operating point 0's highest spatial layer (`None`: no scalability): only its frames are
    /// shown.
    out_layer: Option<u32>,
}

/// `MEDIA_CORRUPT {reason: bitstream, check: parse}` for a parser error.
fn parse_error(e: String) -> CoreError {
    let mut c = corrupt("parse");
    c.details["parser"] = json!(e);
    c
}

/// The whole length of the OBU at the start of `data` (header, `leb128` size and payload), or
/// `None` when it does not fit. The parser's `ObuAction::Drop(n)` counts only the header and
/// the size field, so a dropped OBU (outside operating point 0) is skipped by this length;
/// the framing checks (`guard.rs`) already passed.
fn obu_len(data: &[u8]) -> Option<usize> {
    let h = *data.first()?;
    let mut at = 1 + usize::from(h & 0x04 != 0);
    let (mut size, mut shift) = (0u64, 0);
    loop {
        let b = *data.get(at)?;
        at += 1;
        size |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift >= 56 {
            return None;
        }
    }
    let end = at.checked_add(usize::try_from(size).ok()?)?;
    (end <= data.len()).then_some(end)
}

fn missing_reference(slot: usize) -> CoreError {
    CoreError::new("DECODE_FAILED", "a frame references an empty slot")
        .with_details(json!({ "reason": "missingReference", "slot": slot }))
}

impl Av1Machine {
    pub fn new() -> Av1Machine {
        Av1Machine::default()
    }

    fn sequence(&mut self, s: Rc<SequenceHeaderObu>, cx: &mut Cx<'_>) -> Result<(), CoreError> {
        desc::check_sequence(&s)?;
        if self.seq.as_deref() == Some(&*s) {
            return Ok(());
        }
        if self.open.is_some() {
            return Err(corrupt("sequenceMidFrame"));
        }
        // A new coded video sequence starts with a key frame that refreshes every slot; the
        // old references go now, so a larger sequence can reallocate the surfaces.
        self.refs.clear(cx);
        self.out_layer = self.parser.highest_operating_point();
        self.seq = Some(s);
        Ok(())
    }

    fn frame_header(
        &mut self,
        h: FrameHeaderObu,
        pts: i64,
        cx: &mut Cx<'_>,
    ) -> Result<(), CoreError> {
        if let Some(open) = &self.open {
            // The parser copies the header of the frame in progress (`frame_header_copy()`).
            return match open.header == h {
                true => Ok(()),
                false => Err(corrupt("frameHeaderMidFrame")),
            };
        }
        let seq = self
            .seq
            .clone()
            .ok_or_else(|| corrupt("noSequenceHeader"))?;
        if h.show_existing_frame {
            return self.show_existing(&h, pts, cx);
        }
        if h.frame_type == FrameType::IntraOnlyFrame && h.refresh_frame_flags == 0xff {
            return Err(corrupt("intraOnlyRefreshesAll"));
        }
        let missing = (h.ref_frame_idx.iter()).find(|&&i| self.refs.get(i.into()).is_none());
        if let (false, Some(&i)) = (h.frame_is_intra, missing) {
            return Err(missing_reference(i.into()));
        }
        let format = desc::check_sequence(&seq)?;
        cx.alloc(format, desc::max_size(&seq), 0)?;
        let target = cx.target()?;
        let pic = desc::picture(&seq, &h, target, &self.refs);
        if let Err(e) = cx.begin(&pic) {
            cx.release(target);
            return Err(e);
        }
        self.open = Some(Open {
            tiles: TileCursor::new(&h),
            header: h,
            target,
        });
        Ok(())
    }

    /// `show_existing_frame`: the slot's surface is shown again; a key frame also loads into
    /// every slot (the parser sets `refresh_frame_flags` to all eight, AV1 7.21).
    fn show_existing(
        &mut self,
        h: &FrameHeaderObu,
        pts: i64,
        cx: &mut Cx<'_>,
    ) -> Result<(), CoreError> {
        let slot = usize::from(h.frame_to_show_map_idx);
        let (s, size) = match (self.refs.get(slot), self.refs.size(slot)) {
            (Some(s), Some(size)) => (s, size),
            _ => return Err(missing_reference(slot)),
        };
        if h.frame_type == FrameType::KeyFrame {
            self.refs.refresh(cx, h.refresh_frame_flags, s, size);
        }
        self.parser.ref_frame_update(h).map_err(parse_error)?;
        if self.shown_layer(h) {
            cx.output(s, pts)?;
        }
        Ok(())
    }

    fn tile_group(
        &mut self,
        tg: &TileGroupObu<'_>,
        pts: i64,
        cx: &mut Cx<'_>,
    ) -> Result<(), CoreError> {
        let open = self
            .open
            .as_mut()
            .ok_or_else(|| corrupt("tileGroupWithoutHeader"))?;
        let last = open.tiles.accept(tg)?;
        cx.submit(&Unit::Av1 {
            data: tg.obu.as_ref(),
            tiles: &tg.tiles,
        })?;
        if last {
            self.finish(pts, cx)?;
        }
        Ok(())
    }

    /// Ends the picture after its last tile: the reference update (AV1 7.20), then the output
    /// if the frame is shown in operating point 0's top layer.
    fn finish(&mut self, pts: i64, cx: &mut Cx<'_>) -> Result<(), CoreError> {
        let Some(open) = self.open.take() else {
            return Ok(());
        };
        if let Err(e) = cx.end() {
            cx.release(open.target);
            return Err(e);
        }
        let h = &open.header;
        self.refs
            .refresh(cx, h.refresh_frame_flags, open.target, desc::coded(h));
        self.parser.ref_frame_update(h).map_err(parse_error)?;
        let shown = h.show_frame && self.shown_layer(h);
        let r = if shown {
            cx.output(open.target, pts)
        } else {
            Ok(())
        };
        cx.release(open.target);
        r
    }

    /// Spatial layers below operating point 0's highest are decoded, not shown (upstream's
    /// `highest_spatial_layer` rule).
    fn shown_layer(&self, h: &FrameHeaderObu) -> bool {
        self.out_layer
            .is_none_or(|top| h.obu_header.spatial_id >= top)
    }
}

impl CodecMachine for Av1Machine {
    fn codec(&self) -> Codec {
        Codec::Av1
    }

    /// A temporal unit with a sequence header (or one this machine has) and a shown key frame
    /// as its first frame.
    fn is_keyframe(&mut self, data: &[u8]) -> bool {
        let mut p = self.parser.clone();
        let mut seen = self.seq.is_some();
        let mut at = 0;
        while at < data.len() {
            let obu = match p.read_obu(&data[at..]) {
                Ok(ObuAction::Process(o)) => o,
                Ok(ObuAction::Drop(_)) => match obu_len(&data[at..]) {
                    Some(n) => {
                        at += n;
                        continue;
                    }
                    None => return false,
                },
                _ => return false,
            };
            at += obu.bytes_used;
            match p.parse_obu(obu) {
                Ok(ParsedObu::SequenceHeader(_)) => seen = true,
                Ok(ParsedObu::FrameHeader(h)) => {
                    return seen && h.frame_type == FrameType::KeyFrame && h.show_frame;
                }
                Ok(ParsedObu::Frame(f)) => {
                    let h = &f.header;
                    return seen && h.frame_type == FrameType::KeyFrame && h.show_frame;
                }
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        false
    }

    fn decode(&mut self, data: &[u8], pts: i64, cx: &mut Cx<'_>) -> Result<(), CoreError> {
        let mut at = 0;
        while at < data.len() {
            let obu = match self.parser.read_obu(&data[at..]).map_err(parse_error)? {
                ObuAction::Process(o) => o,
                ObuAction::Drop(_) => {
                    at += obu_len(&data[at..]).ok_or_else(|| corrupt("obuSize"))?;
                    continue;
                }
            };
            at += obu.bytes_used;
            match self.parser.parse_obu(obu).map_err(parse_error)? {
                ParsedObu::SequenceHeader(s) => self.sequence(s, cx)?,
                ParsedObu::FrameHeader(h) => self.frame_header(h, pts, cx)?,
                ParsedObu::TileGroup(tg) => self.tile_group(&tg, pts, cx)?,
                ParsedObu::Frame(f) => {
                    self.frame_header(f.header, pts, cx)?;
                    self.tile_group(&f.tile_group, pts, cx)?;
                }
                ParsedObu::TileList => return Err(corrupt("tileList")),
                _ => {}
            }
        }
        // A temporal unit holds whole frames.
        if self.open.is_some() {
            return Err(corrupt("unitEndsMidFrame"));
        }
        Ok(())
    }
}
