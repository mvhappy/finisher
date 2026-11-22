//! `DXVA_PicParams_AV1` and `DXVA_Tile_AV1` from a [`PictureDesc::Av1`] and its tile groups
//! (6B-2 Decision 7), by the "DirectX Video Acceleration Specification for AV1"'s semantics.
//! What the parser does not hold, or holds otherwise, is computed here (plan revision 4, all
//! bench-proven by revision 5):
//!
//! - `width` is the upscaled width (superres), `height` the frame height; `max_*` the
//!   sequence's;
//! - `frame_refs[i].Index` is the **slot** (`ref_frame_idx[i]`, an index into
//!   `RefFrameMapTextureIndex`), [`NO_PICTURE`] when the slot is empty or the frame is intra
//!   (its slots stay in `RefFrameMapTextureIndex`); the slot's size is the
//!   machine's (`ref_sizes`); `RefFrameMapTextureIndex` holds surface indices;
//! - `integer_mv` = `force_integer_mv || FrameIsIntra`; `order_hint_bits` 0 without order
//!   hints; `reference_frame_update` 1 (a show-existing frame is never a picture here);
//! - `log2_restoration_unit_size` from the parser's `LoopRestorationSize` (0 when none);
//! - `qm_y/u/v` 0xFF when the frame uses no quantiser matrix (the parser's 0 breaks decoding);
//! - CDEF damping as coded (`CdefDamping − 3`) and the secondary strengths as coded (the parser
//!   holds 4 for a coded 3);
//! - film grain only when `apply_grain` (all zero otherwise), its points up to their counts,
//!   `ar_coeffs` raw (`+128`), `matrix_coeff_is_identity` from the sequence header; the
//!   driver writes the grained picture to the target and keeps the grain-free reference;
//! - each tile's `DataOffset` is where its tile group's data sits in the bitstream buffer plus
//!   the parser's `tile_offset` (relative to the tile group OBU's payload), `anchor_frame`
//!   0xFF (no large-scale tile).
//!
//! Order hints, sign biases and skip-mode frames are tracked by the driver per surface.

use cros_codecs::codec::av1::parser::{
    BitDepth, FrameHeaderObu, MatrixCoefficients, SequenceHeaderObu, Tile,
};

use super::super::super::stateless::{REF_SLOTS, SurfaceId};
use super::surface_index;
use super::types::NO_PICTURE;
use super::types_av1::{
    CdefAv1, CdefStrength, CodingAv1, FilmGrainAv1, FormatAv1, LoopFilterAv1, PicEntryAv1,
    PicParamsAv1, QuantAv1, SegmentationAv1, TileAv1, TilesAv1,
};

/// An AV1 picture's slots, as `PictureDesc::Av1` gives them.
pub(super) struct Av1Refs<'a> {
    pub target: SurfaceId,
    pub refs: &'a [Option<SurfaceId>; REF_SLOTS],
    pub ref_sizes: &'a [(u32, u32); REF_SLOTS],
}

fn tiles(fh: &FrameHeaderObu) -> TilesAv1 {
    let t = &fh.tile_info;
    let sizes = |v: &[u32], n: u32| -> Vec<u16> {
        v.iter()
            .take(n as usize)
            .map(|&m| u16::try_from(m + 1).unwrap_or(u16::MAX))
            .collect()
    };
    TilesAv1 {
        cols: t.tile_cols as u8,
        rows: t.tile_rows as u8,
        context_update_id: t.context_update_tile_id as u16,
        widths: sizes(&t.width_in_sbs_minus_1, t.tile_cols),
        heights: sizes(&t.height_in_sbs_minus_1, t.tile_rows),
    }
}

fn coding(seq: &SequenceHeaderObu, fh: &FrameHeaderObu) -> CodingAv1 {
    CodingAv1 {
        use_128x128_superblock: seq.use_128x128_superblock,
        intra_edge_filter: seq.enable_intra_edge_filter,
        interintra_compound: seq.enable_interintra_compound,
        masked_compound: seq.enable_masked_compound,
        warped_motion: fh.allow_warped_motion,
        dual_filter: seq.enable_dual_filter,
        jnt_comp: seq.enable_jnt_comp,
        screen_content_tools: fh.allow_screen_content_tools != 0,
        integer_mv: fh.force_integer_mv != 0 || fh.frame_is_intra,
        cdef: seq.enable_cdef,
        restoration: seq.enable_restoration,
        film_grain: seq.film_grain_params_present,
        intrabc: fh.allow_intrabc,
        high_precision_mv: fh.allow_high_precision_mv,
        switchable_motion_mode: fh.is_motion_mode_switchable,
        filter_intra: seq.enable_filter_intra,
        disable_frame_end_update_cdf: fh.disable_frame_end_update_cdf,
        disable_cdf_update: fh.disable_cdf_update,
        reference_mode: fh.reference_select,
        skip_mode: fh.skip_mode_present,
        reduced_tx_set: fh.reduced_tx_set,
        superres: fh.use_superres,
        tx_mode: fh.tx_mode as u8,
        use_ref_frame_mvs: fh.use_ref_frame_mvs,
        enable_ref_frame_mvs: seq.enable_ref_frame_mvs,
        reference_frame_update: true,
    }
}

fn loop_filter(fh: &FrameHeaderObu) -> LoopFilterAv1 {
    let lf = &fh.loop_filter_params;
    let lr = &fh.loop_restoration_params;
    let log2 = |s: u16| if s == 0 { 0 } else { s.trailing_zeros() as u16 };
    LoopFilterAv1 {
        filter_level: [lf.loop_filter_level[0], lf.loop_filter_level[1]],
        filter_level_u: lf.loop_filter_level[2],
        filter_level_v: lf.loop_filter_level[3],
        sharpness_level: lf.loop_filter_sharpness,
        mode_ref_delta_enabled: lf.loop_filter_delta_enabled,
        mode_ref_delta_update: lf.loop_filter_delta_update,
        delta_lf_multi: lf.delta_lf_multi,
        delta_lf_present: lf.delta_lf_present,
        ref_deltas: lf.loop_filter_ref_deltas,
        mode_deltas: lf.loop_filter_mode_deltas,
        delta_lf_res: lf.delta_lf_res,
        frame_restoration_type: lr.frame_restoration_type.map(|t| t as u8),
        log2_restoration_unit_size: lr.loop_restoration_size.map(log2),
    }
}

fn quantization(fh: &FrameHeaderObu) -> QuantAv1 {
    let q = &fh.quantization_params;
    let qm = |level: u32| match q.using_qmatrix {
        true => level as u8,
        false => 0xFF,
    };
    QuantAv1 {
        delta_q_present: q.delta_q_present,
        delta_q_res: q.delta_q_res as u8,
        base_qindex: q.base_q_idx as u8,
        y_dc_delta_q: q.delta_q_y_dc as i8,
        u_dc_delta_q: q.delta_q_u_dc as i8,
        v_dc_delta_q: q.delta_q_v_dc as i8,
        u_ac_delta_q: q.delta_q_u_ac as i8,
        v_ac_delta_q: q.delta_q_v_ac as i8,
        qm_y: qm(q.qm_y),
        qm_u: qm(q.qm_u),
        qm_v: qm(q.qm_v),
    }
}

fn cdef(fh: &FrameHeaderObu) -> CdefAv1 {
    let c = &fh.cdef_params;
    // The parser holds the derived secondary strength (a coded 3 is 4).
    let coded = |s: u32| if s == 4 { 3 } else { s as u8 };
    let strengths = |pri: &[u32], sec: &[u32]| -> [CdefStrength; 8] {
        std::array::from_fn(|i| CdefStrength {
            primary: pri[i] as u8,
            secondary: coded(sec[i]),
        })
    };
    CdefAv1 {
        damping: c.cdef_damping.saturating_sub(3) as u8,
        bits: c.cdef_bits as u8,
        y_strengths: strengths(&c.cdef_y_pri_strength, &c.cdef_y_sec_strength),
        uv_strengths: strengths(&c.cdef_uv_pri_strength, &c.cdef_uv_sec_strength),
    }
}

fn segmentation(fh: &FrameHeaderObu) -> SegmentationAv1 {
    let s = &fh.segmentation_params;
    let mut out = SegmentationAv1 {
        enabled: s.segmentation_enabled,
        update_map: s.segmentation_update_map,
        update_data: s.segmentation_update_data,
        temporal_update: s.segmentation_temporal_update,
        ..SegmentationAv1::default()
    };
    for (i, (enabled, data)) in s.feature_enabled.iter().zip(&s.feature_data).enumerate() {
        for (f, (&on, &v)) in enabled.iter().zip(data).enumerate() {
            out.feature_mask[i] |= u8::from(on) << f;
            out.feature_data[i][f] = v;
        }
    }
    out
}

/// The points `(value, scaling)` up to `count` (at most the DXVA array's `N`).
fn points<const N: usize>(value: &[u8], scaling: &[u8], count: u8) -> [[u8; 2]; N] {
    let mut out = [[0; 2]; N];
    for (i, p) in out.iter_mut().enumerate().take(usize::from(count)) {
        *p = [value[i], scaling[i]];
    }
    out
}

fn film_grain(seq: &SequenceHeaderObu, fh: &FrameHeaderObu) -> FilmGrainAv1 {
    let g = &fh.film_grain_params;
    if !g.apply_grain {
        return FilmGrainAv1::default();
    }
    let ar = |v: &[u8]| -> [u8; 25] { std::array::from_fn(|i| v[i]) };
    let ar_y = ar(&g.ar_coeffs_y_plus_128);
    FilmGrainAv1 {
        apply_grain: true,
        scaling_shift_minus8: g.grain_scaling_minus_8,
        chroma_scaling_from_luma: g.chroma_scaling_from_luma,
        ar_coeff_lag: g.ar_coeff_lag as u8,
        ar_coeff_shift_minus6: g.ar_coeff_shift_minus_6,
        grain_scale_shift: g.grain_scale_shift,
        overlap_flag: g.overlap_flag,
        clip_to_restricted_range: g.clip_to_restricted_range,
        matrix_coeff_is_identity: seq.color_config.matrix_coefficients
            == MatrixCoefficients::Identity,
        grain_seed: g.grain_seed,
        scaling_points_y: points(&g.point_y_value, &g.point_y_scaling, g.num_y_points),
        num_y_points: g.num_y_points,
        scaling_points_cb: points(&g.point_cb_value, &g.point_cb_scaling, g.num_cb_points),
        num_cb_points: g.num_cb_points,
        scaling_points_cr: points(&g.point_cr_value, &g.point_cr_scaling, g.num_cr_points),
        num_cr_points: g.num_cr_points,
        ar_coeffs_y: std::array::from_fn(|i| ar_y[i]),
        ar_coeffs_cb: ar(&g.ar_coeffs_cb_plus_128),
        ar_coeffs_cr: ar(&g.ar_coeffs_cr_plus_128),
        cb_mult: g.cb_mult,
        cb_luma_mult: g.cb_luma_mult,
        cr_mult: g.cr_mult,
        cr_luma_mult: g.cr_luma_mult,
        cb_offset: g.cb_offset as i16,
        cr_offset: g.cr_offset as i16,
    }
}

fn frame_refs(fh: &FrameHeaderObu, r: &Av1Refs<'_>) -> [PicEntryAv1; 7] {
    let gm = &fh.global_motion_params;
    std::array::from_fn(|i| {
        let slot = usize::from(fh.ref_frame_idx[i]).min(REF_SLOTS - 1);
        // Global motion is indexed by reference frame: LAST (1) … ALTREF (7).
        let (width, height) = r.ref_sizes[slot];
        PicEntryAv1 {
            width,
            height,
            wmmat: gm.gm_params[i + 1],
            wminvalid: !gm.warp_valid[i + 1],
            wmtype: gm.gm_type[i + 1] as u8,
            // An intra frame references nothing: its default `ref_frame_idx` would name a
            // live slot, so its entries are 0xFF (unused) and the slot stays in
            // `RefFrameMapTextureIndex` (drivers' acceptance is a bench row).
            index: match r.refs[slot] {
                Some(_) if !fh.frame_is_intra => slot as u8,
                _ => NO_PICTURE,
            },
        }
    })
}

pub(super) fn picture(
    seq: &SequenceHeaderObu,
    fh: &FrameHeaderObu,
    r: &Av1Refs<'_>,
) -> PicParamsAv1 {
    let cc = &seq.color_config;
    PicParamsAv1 {
        width: fh.upscaled_width,
        height: fh.frame_height,
        max_width: u32::from(seq.max_frame_width_minus_1) + 1,
        max_height: u32::from(seq.max_frame_height_minus_1) + 1,
        curr_pic_texture_index: surface_index(r.target),
        superres_denom: fh.superres_denom as u8,
        bitdepth: match seq.bit_depth {
            BitDepth::Depth8 => 8,
            BitDepth::Depth10 => 10,
            BitDepth::Depth12 => 12,
        },
        seq_profile: seq.seq_profile as u8,
        tiles: tiles(fh),
        coding: coding(seq, fh),
        format: FormatAv1 {
            frame_type: fh.frame_type as u8,
            show_frame: fh.show_frame,
            showable_frame: fh.showable_frame,
            subsampling_x: cc.subsampling_x,
            subsampling_y: cc.subsampling_y,
            mono_chrome: cc.mono_chrome,
        },
        primary_ref_frame: fh.primary_ref_frame as u8,
        order_hint: fh.order_hint as u8,
        order_hint_bits: if seq.enable_order_hint {
            seq.order_hint_bits as u8
        } else {
            0
        },
        frame_refs: frame_refs(fh, r),
        ref_frame_map_texture_index: r.refs.map(|s| s.map_or(NO_PICTURE, surface_index)),
        loop_filter: loop_filter(fh),
        quantization: quantization(fh),
        cdef: cdef(fh),
        interp_filter: fh.interpolation_filter as u8,
        segmentation: segmentation(fh),
        film_grain: film_grain(seq, fh),
        status_report_feedback_number: 0,
    }
}

/// The tiles of one tile group whose data starts at `base` in the bitstream buffer.
pub(super) fn tiles_at(tiles: &[Tile], base: u32) -> Vec<TileAv1> {
    tiles
        .iter()
        .map(|t| TileAv1 {
            data_offset: base.saturating_add(t.tile_offset),
            data_size: t.tile_size,
            row: t.tile_row as u16,
            column: t.tile_col as u16,
            anchor_frame: NO_PICTURE,
        })
        .collect()
}
