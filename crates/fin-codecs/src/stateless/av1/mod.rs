//! The AV1 state machine (6B-2 Task 7): one temporal unit per packet, its OBUs read in order
//! by the trimmed `cros-codecs` parser; the eight-slot reference map and
//! `refresh_frame_flags`; `show_existing_frame`, including a key frame's refresh of every slot
//! (AV1 7.21); tile groups submitted in order, one [`Unit::Av1`] each; film grain passed
//! through in the frame header (the parser resolves `update_grain` 0, `load_grain_params`);
//! operating point 0 only (the parser drops OBUs outside it); Main profile, 8- or 10-bit 4:2:0.
//!
//! What hostile or broken input must not do (Task 8 review):
//!
//! - **a packet is a temporal unit** whether or not it starts with a temporal delimiter (MP4 and
//!   Matroska samples usually have none): the parser is given one first, so a frame header a
//!   failed packet left pending is forgotten (AV1 7.5, `SeenFrameHeader`).
//! - **sizes:** a frame larger than the sequence's largest (the surfaces' size) and a reference
//!   outside the scaling bound are `MEDIA_CORRUPT {check: frameSize | refSize}` before anything
//!   is allocated or begun.
//! - **a failed frame** (an error before its reference update, the picture's end included)
//!   empties the slots of its `refresh_frame_flags`, all eight when its header did not parse:
//!   frames predicting from them fail `missingReference` instead of decoding against the older
//!   pictures still there (VP9's resync, per slot).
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
    FrameHeaderObu, FrameType, ObuAction, ObuType, ParsedObu, Parser, SequenceHeaderObu,
    TileGroupObu,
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
    /// The `refresh_frame_flags` of the frame in progress until its reference update: the slots
    /// a failed packet empties.
    pending: Option<u32>,
}

/// A temporal delimiter OBU (`obu_type` 2, `obu_has_size_field`, size 0).
const TEMPORAL_DELIMITER: [u8; 2] = [0x12, 0x00];

/// Starts a temporal unit in `p` (AV1 7.5: `SeenFrameHeader` = 0), as a temporal delimiter does.
fn start_unit(p: &mut Parser) -> Result<(), String> {
    match p.read_obu(&TEMPORAL_DELIMITER)? {
        ObuAction::Process(o) => p.parse_obu(o).map(drop),
        ObuAction::Drop(_) => Err("the temporal delimiter was dropped".into()),
    }
}

/// `MEDIA_CORRUPT {reason: bitstream, check: parse}` for a parser error.
fn parse_error(e: String) -> CoreError {
    let mut c = corrupt("parse");
    c.details["parser"] = json!(e);
    c
}

/// The bytes to skip for a dropped OBU (outside operating point 0): the parser's `Drop(n)` is
/// the whole OBU, checked to fit (`PATCHES.md` 5). `None` for `n == 0`, which would not advance.
fn dropped(n: u32) -> Option<usize> {
    usize::try_from(n).ok().filter(|&n| n > 0)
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
        self.pending = Some(h.refresh_frame_flags);
        if h.frame_type == FrameType::IntraOnlyFrame && h.refresh_frame_flags == 0xff {
            return Err(corrupt("intraOnlyRefreshesAll"));
        }
        let missing = (h.ref_frame_idx.iter()).find(|&&i| self.refs.get(i.into()).is_none());
        if let (false, Some(&i)) = (h.frame_is_intra, missing) {
            return Err(missing_reference(i.into()));
        }
        desc::check_size(&seq, &h, &self.refs)?;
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
        self.pending = Some(h.refresh_frame_flags);
        let slot = usize::from(h.frame_to_show_map_idx);
        let (s, size) = match (self.refs.get(slot), self.refs.size(slot)) {
            (Some(s), Some(size)) => (s, size),
            _ => return Err(missing_reference(slot)),
        };
        if h.frame_type == FrameType::KeyFrame {
            self.refs.refresh(cx, h.refresh_frame_flags, s, size);
        }
        self.parser.ref_frame_update(h).map_err(parse_error)?;
        self.pending = None;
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
        self.pending = None;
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
        if start_unit(&mut p).is_err() {
            return false;
        }
        let mut seen = self.seq.is_some();
        let mut at = 0;
        while at < data.len() {
            let obu = match p.read_obu(&data[at..]) {
                Ok(ObuAction::Process(o)) => o,
                Ok(ObuAction::Drop(n)) => match dropped(n) {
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
        start_unit(&mut self.parser).map_err(parse_error)?;
        self.pending = None;
        let r = self.unit(data, pts, cx);
        if r.is_err()
            && let Some(flags) = self.pending.take()
        {
            self.refs.clear_slots(cx, flags);
        }
        r
    }
}

impl Av1Machine {
    /// The OBUs of one temporal unit.
    fn unit(&mut self, data: &[u8], pts: i64, cx: &mut Cx<'_>) -> Result<(), CoreError> {
        let mut at = 0;
        while at < data.len() {
            let obu = match self.parser.read_obu(&data[at..]).map_err(parse_error)? {
                ObuAction::Process(o) => o,
                ObuAction::Drop(n) => {
                    at += dropped(n).ok_or_else(|| corrupt("obuSize"))?;
                    continue;
                }
            };
            at += obu.bytes_used;
            let kind = obu.header.obu_type;
            let parsed = self.parser.parse_obu(obu).map_err(|e| {
                // A frame header that does not parse may have refreshed any slot.
                if matches!(kind, ObuType::FrameHeader | ObuType::Frame) {
                    self.pending = Some(0xff);
                }
                parse_error(e)
            })?;
            match parsed {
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
