//! The VP9 state machine (6B-2 Task 6): the eight reference slots and `refresh_frame_flags`,
//! `show_existing_frame`, superframes (hidden frames decoded, not shown), intra-only frames,
//! `frame_size_with_refs` and size changes, profiles 0 and 2, and `PictureDesc::Vp9`.
//!
//! Written for Finisher over the trimmed `cros-codecs` VP9 parser, with upstream's stateless
//! VP9 decoder as the reference: the reference update, `show_existing_frame` and the per-frame
//! flow are ported from `cros-codecs` 0.0.6 `src/decoder/stateless/vp9.rs` (Copyright 2022 The
//! ChromiumOS Authors, BSD-3-Clause, see `THIRD_PARTY_NOTICES.md`), without its event, format
//! negotiation and fd plumbing. What upstream leaves to VA-API's driver is Finisher's here:
//!
//! - **resync** (libvpx's `need_resync`): a fresh machine, and one after any failed packet,
//!   refuses inter frames (`DECODE_FAILED {reason: missingReference}`) until a key frame or an
//!   intra-only frame; an intra-only frame at a resync empties every slot first.
//! - **`use_prev_frame_mvs`** from the previous **decoded** frame; show-existing frames are not
//!   one (6B-2 revision 5, bench-proven). The machine holds that frame's surface until the next
//!   picture has begun (the pool's second spare surface, Decision 8): a shown frame that
//!   refreshes no slot is otherwise free once received, and the next frame could decode into
//!   the surface whose motion vectors it reads.
//! - **size changes** (Decision 8, revision 5): a smaller frame decodes into the surfaces made at
//!   the larger size; an inter frame whose references have another size needs reference scaling,
//!   which the backend states ([`Vp9Options::ref_scaling`]); else `CODEC_UNAVAILABLE {reason:
//!   refScaling}` before anything is decoded, and the next candidate takes over. A larger frame
//!   reallocates when no reference is held (a key frame releases all eight first), else it is
//!   `refScaling` too ([`Cx::alloc`]).
//! - segmentation and loop-filter deltas carry across frames in the parser's own state, and
//!   reach the backend in the header (DXVA takes VP9's raw segmentation).
//!
//! Pictures and shown frames are submitted in decode order; VP9 has no reordering, so that is
//! presentation order: a shown frame and a show-existing frame take their packet's pts.

mod desc;
mod refs;

use cros_codecs::codec::vp9::parser::{FrameType, Header, Parser, REFS_PER_FRAME};
use fin_core::CoreError;

use self::refs::{Last, Refs, Slot};
use super::{Codec, CodecMachine, CodecPicture, Cx, PictureDesc, Unit};

/// What the backend can do that changes the machine's decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vp9Options {
    /// The backend predicts from references of another size (D3D11VA on the bench's drivers).
    pub ref_scaling: bool,
}

/// One VP9 stream's decoding state (not `Send` by contract, Decision 3a; built on its session's
/// thread).
#[derive(Debug)]
pub struct Vp9Machine {
    parser: Parser,
    refs: Refs,
    last: Option<Last>,
    resync: bool,
    opts: Vp9Options,
}

impl Vp9Machine {
    pub fn new(opts: Vp9Options) -> Vp9Machine {
        Vp9Machine {
            parser: Parser::default(),
            refs: Refs::default(),
            last: None,
            resync: true,
            opts,
        }
    }

    fn chunk(&mut self, data: &[u8], pts: i64, cx: &mut Cx<'_>) -> Result<(), CoreError> {
        let frames = self.parser.parse_chunk(data).map_err(desc::parse_error)?;
        for f in &frames {
            if f.header.show_existing_frame {
                let i = usize::from(f.header.frame_to_show_map_idx);
                let slot = self
                    .refs
                    .get(i)
                    .ok_or_else(|| desc::missing_reference(Some(i)))?;
                cx.output(slot.surface, pts)?;
            } else {
                self.frame(&f.header, f.as_ref(), pts, cx)?;
            }
        }
        Ok(())
    }

    /// Checks the references of an inter frame of `size`.
    fn check_refs(&self, h: &Header, size: (u32, u32)) -> Result<(), CoreError> {
        if self.resync {
            return Err(desc::missing_reference(None));
        }
        for &i in &h.ref_frame_idx[..REFS_PER_FRAME] {
            let i = usize::from(i);
            let r = self
                .refs
                .get(i)
                .ok_or_else(|| desc::missing_reference(Some(i)))?;
            if r.size == size {
                continue;
            }
            if !self.opts.ref_scaling {
                return Err(desc::no_ref_scaling(size, r.size));
            }
            if !super::ref_scalable(size, r.size) {
                return Err(desc::bad_ref_size());
            }
        }
        Ok(())
    }

    /// Decodes one frame that is not a show-existing one.
    fn frame(
        &mut self,
        h: &Header,
        frame: &[u8],
        pts: i64,
        cx: &mut Cx<'_>,
    ) -> Result<(), CoreError> {
        let size = (h.width, h.height);
        let intra = h.frame_type == FrameType::KeyFrame || h.intra_only;
        // An inter frame's colour config is the parser's from the last intra frame: with no
        // references it means nothing, so the references are checked first.
        if !intra {
            self.check_refs(h, size)?;
        }
        let (format, bit_depth) = desc::format(h)?;
        if intra {
            // An intra frame predicts from nothing: the slots it refreshes (all of them at a
            // resync, libvpx's reset) are free before its surfaces are chosen, so its
            // `PictureDesc` lists them empty and its target is never a listed reference.
            let mask = if self.resync {
                0xff
            } else {
                h.refresh_frame_flags
            };
            self.refs.clear(mask, cx);
            // Nor does it read the previous frame's motion vectors when they would not be used
            // (a new size, say): that surface goes now, so a larger key frame can make the pool
            // again instead of finding it still held (`refScaling`).
            if !refs::use_prev_frame_mvs(self.last, size, h.error_resilient_mode) {
                if let Some(prev) = self.last.take() {
                    cx.release(prev.surface);
                }
            }
        }
        cx.alloc(format, size, 0)?;
        let target = cx.target()?;
        let pic = PictureDesc {
            target,
            coded: size,
            bit_depth,
            codec: CodecPicture::Vp9 {
                header: h,
                frame,
                refs: self.refs.surfaces(),
                ref_sizes: self.refs.sizes(),
                use_prev_frame_mvs: refs::use_prev_frame_mvs(
                    self.last,
                    size,
                    h.error_resilient_mode,
                ),
            },
        };
        if let Err(e) = cx.begin(&pic) {
            cx.release(target);
            return Err(e);
        }
        // The picture has begun: the previous frame's motion vectors are read from here on.
        if let Some(prev) = self.last.take() {
            cx.release(prev.surface);
        }
        cx.submit(&Unit::Vp9 { frame })?;
        if let Err(e) = cx.end() {
            // The machine is kept (the picture is ended): its target goes, and resync waits
            // for an intra frame.
            cx.release(target);
            return Err(e);
        }
        let pic = Slot {
            surface: target,
            size,
        };
        self.refs.update(h.refresh_frame_flags, pic, cx);
        cx.retain(target);
        self.last = Some(Last {
            surface: target,
            size,
            shown: h.show_frame,
            intra_only: h.intra_only,
        });
        self.resync = false;
        let shown = if h.show_frame {
            cx.output(target, pts)
        } else {
            Ok(())
        };
        cx.release(target);
        shown
    }
}

impl CodecMachine for Vp9Machine {
    fn codec(&self) -> Codec {
        Codec::Vp9
    }

    fn is_keyframe(&mut self, data: &[u8]) -> bool {
        desc::starts_key(data)
    }

    fn decode(&mut self, data: &[u8], pts: i64, cx: &mut Cx<'_>) -> Result<(), CoreError> {
        let r = self.chunk(data, pts, cx);
        if r.is_err() {
            // libvpx's rule: after a failed frame, only a key or intra-only frame resumes.
            self.resync = true;
        }
        r
    }
}
