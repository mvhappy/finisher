//! `DXVA_PicParams_VP9` and `DXVA_Slice_VPx_Short` from a [`PictureDesc::Vp9`] (6B-2 Decision
//! 7), by the "DirectX Video Acceleration Specification for VP9"'s semantics, with what the
//! Windows GPU bench proved (plan revision 5):
//!
//! - `interp_filter` is the VP9 specification's type (EIGHTTAP 0, SMOOTH 1, SHARP 2, BILINEAR 3,
//!   SWITCHABLE 4: the parser's value after `literal_to_type`), not the coded literal;
//! - `use_prev_in_find_mv_refs` is the machine's (`use_prev_frame_mvs`: the previous decoded
//!   frame, show-existing frames skipped);
//! - the slice is the frame's own bytes (`SliceBytesInBuffer` = the frame's size inside its
//!   superframe), at offset 0 of the bitstream buffer.
//!
//! Picture entries are surface indices ([`super::surface_index`]); an empty slot is
//! [`NO_PICTURE`] (an intra frame's refreshed slots are empty: the machine cleared them).
//! `pred_probs` are 255 without a temporal update (VP9 §6.2.11), and the skip feature has no
//! data. The status-report number is the backend's counter ([`super::Assembler`]).

use cros_codecs::codec::vp9::parser::{BitDepth, FrameType, Header, Profile};

use super::super::super::stateless::{REF_SLOTS, SurfaceId};
use super::surface_index;
use super::types::{NO_PICTURE, PicParamsVp9, SegmentationVp9, SliceVpxShort};

/// A VP9 picture's slots, as `PictureDesc::Vp9` gives them.
pub(super) struct Vp9Refs<'a> {
    pub target: SurfaceId,
    pub refs: &'a [Option<SurfaceId>; REF_SLOTS],
    pub ref_sizes: &'a [(u32, u32); REF_SLOTS],
    pub use_prev_frame_mvs: bool,
}

fn entry(s: Option<SurfaceId>) -> u8 {
    s.map_or(NO_PICTURE, surface_index)
}

fn segmentation(h: &Header) -> SegmentationVp9 {
    let s = &h.seg;
    let mut out = SegmentationVp9 {
        enabled: s.enabled,
        update_map: s.update_map,
        temporal_update: s.temporal_update,
        abs_delta: s.abs_or_delta_update,
        tree_probs: s.tree_probs,
        pred_probs: if s.temporal_update {
            s.pred_probs
        } else {
            [255; 3]
        },
        ..SegmentationVp9::default()
    };
    for (i, (enabled, data)) in s.feature_enabled.iter().zip(&s.feature_data).enumerate() {
        let mut mask = 0;
        for (f, &on) in enabled.iter().enumerate().take(4) {
            mask |= u8::from(on) << f;
        }
        out.feature_mask[i] = mask;
        // Alternate quantiser, loop filter and reference; the skip feature has no data.
        out.feature_data[i] = [data[0], data[1], data[2], 0];
    }
    out
}

pub(super) fn picture(h: &Header, r: &Vp9Refs<'_>) -> PicParamsVp9 {
    let depth = match h.bit_depth {
        BitDepth::Depth8 => 0,
        BitDepth::Depth10 => 2,
        BitDepth::Depth12 => 4,
    };
    let profile = match h.profile {
        Profile::Profile0 => 0,
        Profile::Profile1 => 1,
        Profile::Profile2 => 2,
        Profile::Profile3 => 3,
    };
    let mut p = PicParamsVp9 {
        curr_pic: surface_index(r.target),
        profile,
        frame_type: h.frame_type != FrameType::KeyFrame,
        show_frame: h.show_frame,
        error_resilient_mode: h.error_resilient_mode,
        subsampling_x: h.subsampling_x,
        subsampling_y: h.subsampling_y,
        extra_plane: false,
        refresh_frame_context: h.refresh_frame_context,
        frame_parallel_decoding_mode: h.frame_parallel_decoding_mode,
        intra_only: h.intra_only,
        frame_context_idx: h.frame_context_idx,
        reset_frame_context: h.reset_frame_context,
        allow_high_precision_mv: h.allow_high_precision_mv,
        width: h.width,
        height: h.height,
        bit_depth_minus8_luma: depth,
        bit_depth_minus8_chroma: depth,
        interp_filter: h.interpolation_filter as u8,
        filter_level: h.lf.level as i8,
        sharpness_level: h.lf.sharpness as i8,
        mode_ref_delta_enabled: h.lf.delta_enabled,
        mode_ref_delta_update: h.lf.delta_update,
        use_prev_in_find_mv_refs: r.use_prev_frame_mvs,
        ref_deltas: h.lf.ref_deltas,
        mode_deltas: h.lf.mode_deltas,
        base_qindex: i16::from(h.quant.base_q_idx),
        y_dc_delta_q: h.quant.delta_q_y_dc,
        uv_dc_delta_q: h.quant.delta_q_uv_dc,
        uv_ac_delta_q: h.quant.delta_q_uv_ac,
        segmentation: segmentation(h),
        log2_tile_cols: h.tile_cols_log2,
        log2_tile_rows: h.tile_rows_log2,
        uncompressed_header_size_byte_aligned: h.uncompressed_header_size_in_bytes,
        first_partition_size: h.header_size_in_bytes,
        ..PicParamsVp9::default()
    };
    for i in 0..REF_SLOTS {
        p.ref_frame_map[i] = entry(r.refs[i]);
        (p.ref_frame_coded_width[i], p.ref_frame_coded_height[i]) = r.ref_sizes[i];
    }
    for (i, &slot) in h.ref_frame_idx.iter().enumerate() {
        p.frame_refs[i] = r
            .refs
            .get(usize::from(slot))
            .copied()
            .map_or(NO_PICTURE, entry);
    }
    // Indexed by reference frame (0 is INTRA_FRAME, never signed).
    for (i, &s) in h.ref_frame_sign_bias.iter().enumerate() {
        p.ref_frame_sign_bias[i] = if i == 0 { 0 } else { s as i8 };
    }
    p
}

/// The frame's one slice: all of its bytes, from the start of the bitstream buffer.
pub(super) fn slice(frame: &[u8]) -> SliceVpxShort {
    SliceVpxShort {
        bs_nal_unit_data_location: 0,
        slice_bytes_in_buffer: u32::try_from(frame.len()).unwrap_or(u32::MAX),
        bad_slice_chopping: 0,
    }
}
