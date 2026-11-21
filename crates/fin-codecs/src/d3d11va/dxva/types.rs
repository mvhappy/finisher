//! The DXVA structures `d3d11va` fills for VP9 and AV1, written from Microsoft's public
//! specifications: the "DirectX Video Acceleration Specification for VP9" (`DXVA_PicParams_VP9`,
//! `DXVA_segmentation_VP9`, `DXVA_PicEntry_VPx`, `DXVA_Slice_VPx_Short`) and the "DirectX Video
//! Acceleration Specification for AV1" (`DXVA_PicParams_AV1`, `DXVA_PicEntry_AV1`,
//! `DXVA_Tile_AV1`), as Microsoft's struct documentation declares them. The `windows` 0.62
//! crate has none of them (6B-2 Task 1's record).
//!
//! Each structure is a plain Rust struct of its fields (bitfields as their own fields, reserved
//! fields left out) and a writer that lays it out as the specifications do: packed to one
//! byte (`#pragma pack(1)`), little-endian, bitfields allocated from the least significant bit
//! of their unit (the `UCHAR`, `USHORT` or `UINT` they are declared in), reserved bits and
//! bytes zero. `tests/dxva_fill.rs` (`struct_sizes_match_dxva_h`) checks every size and the
//! offsets of the fields against the specifications' layouts. No `unsafe`: the bytes are
//! written field by field, never transmuted.
//!
//! Serialised (serde) with their field names, for the golden dumps (`tests/golden/dxva/`).

use serde::Serialize;

/// The bytes of a DXVA structure, as `d3d11va` hands them to `GetDecoderBuffer`'s memory.
pub trait DxvaBytes {
    /// The structure's size in the specification.
    const SIZE: usize;
    fn write(&self, o: &mut Out);
    fn to_bytes(&self) -> Vec<u8> {
        let mut o = Out(Vec::with_capacity(Self::SIZE));
        self.write(&mut o);
        o.0
    }
}

/// A little-endian writer.
pub struct Out(pub Vec<u8>);

impl Out {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn i8(&mut self, v: i8) {
        self.0.push(v as u8);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn zeros(&mut self, n: usize) {
        self.0.resize(self.0.len() + n, 0);
    }
    fn bytes(&mut self, v: &[u8]) {
        self.0.extend_from_slice(v);
    }
}

/// Packs `(value, width)` fields from the least significant bit up; each value is masked to
/// its width, so an out-of-range value never reaches a neighbour.
fn pack(fields: &[(u32, u32)]) -> u32 {
    let mut at = 0;
    let mut v = 0u32;
    for &(value, width) in fields {
        let mask = if width >= 32 {
            u32::MAX
        } else {
            (1 << width) - 1
        };
        v |= (value & mask) << at;
        at += width;
    }
    v
}

fn b(v: bool) -> (u32, u32) {
    (u32::from(v), 1)
}

fn n(v: u8, width: u32) -> (u32, u32) {
    (u32::from(v), width)
}

/// An invalid picture entry (`bPicEntry` 0xFF, VP9; `Index` / texture index 0xFF, AV1).
pub const NO_PICTURE: u8 = 0xFF;

/// `DXVA_segmentation_VP9`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SegmentationVp9 {
    pub enabled: bool,
    pub update_map: bool,
    pub temporal_update: bool,
    pub abs_delta: bool,
    pub tree_probs: [u8; 7],
    pub pred_probs: [u8; 3],
    pub feature_data: [[i16; 4]; 8],
    pub feature_mask: [u8; 8],
}

impl DxvaBytes for SegmentationVp9 {
    const SIZE: usize = 83;
    fn write(&self, o: &mut Out) {
        let flags = [
            b(self.enabled),
            b(self.update_map),
            b(self.temporal_update),
            b(self.abs_delta),
        ];
        o.u8(pack(&flags) as u8);
        o.bytes(&self.tree_probs);
        o.bytes(&self.pred_probs);
        for seg in &self.feature_data {
            seg.iter().for_each(|&v| o.i16(v));
        }
        o.bytes(&self.feature_mask);
    }
}

/// `DXVA_PicParams_VP9`. Picture entries (`DXVA_PicEntry_VPx`: `Index7Bits`, `AssociatedFlag`
/// 0) are their byte, [`NO_PICTURE`] when invalid.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PicParamsVp9 {
    pub curr_pic: u8,
    pub profile: u8,
    // wFormatAndPictureInfoFlags
    pub frame_type: bool,
    pub show_frame: bool,
    pub error_resilient_mode: bool,
    pub subsampling_x: bool,
    pub subsampling_y: bool,
    pub extra_plane: bool,
    pub refresh_frame_context: bool,
    pub frame_parallel_decoding_mode: bool,
    pub intra_only: bool,
    pub frame_context_idx: u8,
    pub reset_frame_context: u8,
    pub allow_high_precision_mv: bool,
    pub width: u32,
    pub height: u32,
    pub bit_depth_minus8_luma: u8,
    pub bit_depth_minus8_chroma: u8,
    pub interp_filter: u8,
    pub ref_frame_map: [u8; 8],
    pub ref_frame_coded_width: [u32; 8],
    pub ref_frame_coded_height: [u32; 8],
    pub frame_refs: [u8; 3],
    pub ref_frame_sign_bias: [i8; 4],
    pub filter_level: i8,
    pub sharpness_level: i8,
    // wControlInfoFlags
    pub mode_ref_delta_enabled: bool,
    pub mode_ref_delta_update: bool,
    pub use_prev_in_find_mv_refs: bool,
    pub ref_deltas: [i8; 4],
    pub mode_deltas: [i8; 2],
    pub base_qindex: i16,
    pub y_dc_delta_q: i8,
    pub uv_dc_delta_q: i8,
    pub uv_ac_delta_q: i8,
    pub segmentation: SegmentationVp9,
    pub log2_tile_cols: u8,
    pub log2_tile_rows: u8,
    pub uncompressed_header_size_byte_aligned: u16,
    pub first_partition_size: u16,
    pub status_report_feedback_number: u32,
}

impl DxvaBytes for PicParamsVp9 {
    const SIZE: usize = 208;
    fn write(&self, o: &mut Out) {
        o.u8(self.curr_pic);
        o.u8(self.profile);
        let flags = [
            b(self.frame_type),
            b(self.show_frame),
            b(self.error_resilient_mode),
            b(self.subsampling_x),
            b(self.subsampling_y),
            b(self.extra_plane),
            b(self.refresh_frame_context),
            b(self.frame_parallel_decoding_mode),
            b(self.intra_only),
            n(self.frame_context_idx, 2),
            n(self.reset_frame_context, 2),
            b(self.allow_high_precision_mv),
        ];
        o.u16(pack(&flags) as u16);
        o.u32(self.width);
        o.u32(self.height);
        o.u8(self.bit_depth_minus8_luma);
        o.u8(self.bit_depth_minus8_chroma);
        o.u8(self.interp_filter);
        o.zeros(1); // Reserved8Bits
        o.bytes(&self.ref_frame_map);
        self.ref_frame_coded_width.iter().for_each(|&v| o.u32(v));
        self.ref_frame_coded_height.iter().for_each(|&v| o.u32(v));
        o.bytes(&self.frame_refs);
        self.ref_frame_sign_bias.iter().for_each(|&v| o.i8(v));
        o.i8(self.filter_level);
        o.i8(self.sharpness_level);
        let control = [
            b(self.mode_ref_delta_enabled),
            b(self.mode_ref_delta_update),
            b(self.use_prev_in_find_mv_refs),
        ];
        o.u8(pack(&control) as u8);
        self.ref_deltas.iter().for_each(|&v| o.i8(v));
        self.mode_deltas.iter().for_each(|&v| o.i8(v));
        o.i16(self.base_qindex);
        o.i8(self.y_dc_delta_q);
        o.i8(self.uv_dc_delta_q);
        o.i8(self.uv_ac_delta_q);
        self.segmentation.write(o);
        o.u8(self.log2_tile_cols);
        o.u8(self.log2_tile_rows);
        o.u16(self.uncompressed_header_size_byte_aligned);
        o.u16(self.first_partition_size);
        o.zeros(2 + 4); // Reserved16Bits, Reserved32Bits
        o.u32(self.status_report_feedback_number);
    }
}

/// `DXVA_Slice_VPx_Short`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SliceVpxShort {
    pub bs_nal_unit_data_location: u32,
    pub slice_bytes_in_buffer: u32,
    pub bad_slice_chopping: u16,
}

impl DxvaBytes for SliceVpxShort {
    const SIZE: usize = 10;
    fn write(&self, o: &mut Out) {
        o.u32(self.bs_nal_unit_data_location);
        o.u32(self.slice_bytes_in_buffer);
        o.u16(self.bad_slice_chopping);
    }
}

/// `DXVA_PicEntry_AV1`: a reference's size, its global motion and its slot (`Index`, into
/// `RefFrameMapTextureIndex`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PicEntryAv1 {
    pub width: u32,
    pub height: u32,
    pub wmmat: [i32; 6],
    pub wminvalid: bool,
    pub wmtype: u8,
    pub index: u8,
}

impl DxvaBytes for PicEntryAv1 {
    const SIZE: usize = 36;
    fn write(&self, o: &mut Out) {
        o.u32(self.width);
        o.u32(self.height);
        self.wmmat.iter().for_each(|&v| o.i32(v));
        o.u8(pack(&[b(self.wminvalid), n(self.wmtype, 2)]) as u8);
        o.u8(self.index);
        o.zeros(2); // Reserved16Bits
    }
}

/// The tiles of `DXVA_PicParams_AV1`: `widths` and `heights` hold the frame's columns and rows
/// (in superblocks); the rest of the specification's 64 entries are zero.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TilesAv1 {
    pub cols: u8,
    pub rows: u8,
    pub context_update_id: u16,
    pub widths: Vec<u16>,
    pub heights: Vec<u16>,
}

/// The tile arrays' length in the specification.
pub const MAX_TILES_PER_AXIS: usize = 64;

fn tile_sizes(o: &mut Out, v: &[u16]) {
    let v = &v[..v.len().min(MAX_TILES_PER_AXIS)];
    v.iter().for_each(|&x| o.u16(x));
    o.zeros(2 * (MAX_TILES_PER_AXIS - v.len()));
}

/// `DXVA_PicParams_AV1.coding`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CodingAv1 {
    pub use_128x128_superblock: bool,
    pub intra_edge_filter: bool,
    pub interintra_compound: bool,
    pub masked_compound: bool,
    pub warped_motion: bool,
    pub dual_filter: bool,
    pub jnt_comp: bool,
    pub screen_content_tools: bool,
    pub integer_mv: bool,
    pub cdef: bool,
    pub restoration: bool,
    pub film_grain: bool,
    pub intrabc: bool,
    pub high_precision_mv: bool,
    pub switchable_motion_mode: bool,
    pub filter_intra: bool,
    pub disable_frame_end_update_cdf: bool,
    pub disable_cdf_update: bool,
    pub reference_mode: bool,
    pub skip_mode: bool,
    pub reduced_tx_set: bool,
    pub superres: bool,
    pub tx_mode: u8,
    pub use_ref_frame_mvs: bool,
    pub enable_ref_frame_mvs: bool,
    pub reference_frame_update: bool,
}

impl CodingAv1 {
    fn bits(&self) -> u32 {
        pack(&[
            b(self.use_128x128_superblock),
            b(self.intra_edge_filter),
            b(self.interintra_compound),
            b(self.masked_compound),
            b(self.warped_motion),
            b(self.dual_filter),
            b(self.jnt_comp),
            b(self.screen_content_tools),
            b(self.integer_mv),
            b(self.cdef),
            b(self.restoration),
            b(self.film_grain),
            b(self.intrabc),
            b(self.high_precision_mv),
            b(self.switchable_motion_mode),
            b(self.filter_intra),
            b(self.disable_frame_end_update_cdf),
            b(self.disable_cdf_update),
            b(self.reference_mode),
            b(self.skip_mode),
            b(self.reduced_tx_set),
            b(self.superres),
            n(self.tx_mode, 2),
            b(self.use_ref_frame_mvs),
            b(self.enable_ref_frame_mvs),
            b(self.reference_frame_update),
        ])
    }
}

/// `DXVA_PicParams_AV1.format`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FormatAv1 {
    pub frame_type: u8,
    pub show_frame: bool,
    pub showable_frame: bool,
    pub subsampling_x: bool,
    pub subsampling_y: bool,
    pub mono_chrome: bool,
}

/// `DXVA_PicParams_AV1.loop_filter` (with loop restoration).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LoopFilterAv1 {
    pub filter_level: [u8; 2],
    pub filter_level_u: u8,
    pub filter_level_v: u8,
    pub sharpness_level: u8,
    pub mode_ref_delta_enabled: bool,
    pub mode_ref_delta_update: bool,
    pub delta_lf_multi: bool,
    pub delta_lf_present: bool,
    pub ref_deltas: [i8; 8],
    pub mode_deltas: [i8; 2],
    pub delta_lf_res: u8,
    pub frame_restoration_type: [u8; 3],
    pub log2_restoration_unit_size: [u16; 3],
}

impl DxvaBytes for LoopFilterAv1 {
    const SIZE: usize = 28;
    fn write(&self, o: &mut Out) {
        o.bytes(&self.filter_level);
        o.u8(self.filter_level_u);
        o.u8(self.filter_level_v);
        o.u8(self.sharpness_level);
        let flags = [
            b(self.mode_ref_delta_enabled),
            b(self.mode_ref_delta_update),
            b(self.delta_lf_multi),
            b(self.delta_lf_present),
        ];
        o.u8(pack(&flags) as u8);
        self.ref_deltas.iter().for_each(|&v| o.i8(v));
        self.mode_deltas.iter().for_each(|&v| o.i8(v));
        o.u8(self.delta_lf_res);
        o.bytes(&self.frame_restoration_type);
        self.log2_restoration_unit_size
            .iter()
            .for_each(|&v| o.u16(v));
        o.zeros(2); // Reserved16Bits
    }
}

/// `DXVA_PicParams_AV1.quantization`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct QuantAv1 {
    pub delta_q_present: bool,
    pub delta_q_res: u8,
    pub base_qindex: u8,
    pub y_dc_delta_q: i8,
    pub u_dc_delta_q: i8,
    pub v_dc_delta_q: i8,
    pub u_ac_delta_q: i8,
    pub v_ac_delta_q: i8,
    pub qm_y: u8,
    pub qm_u: u8,
    pub qm_v: u8,
}

impl DxvaBytes for QuantAv1 {
    const SIZE: usize = 12;
    fn write(&self, o: &mut Out) {
        o.u8(pack(&[b(self.delta_q_present), n(self.delta_q_res, 2)]) as u8);
        o.u8(self.base_qindex);
        for v in [
            self.y_dc_delta_q,
            self.u_dc_delta_q,
            self.v_dc_delta_q,
            self.u_ac_delta_q,
            self.v_ac_delta_q,
        ] {
            o.i8(v);
        }
        o.bytes(&[self.qm_y, self.qm_u, self.qm_v]);
        o.zeros(2); // Reserved16Bits
    }
}

/// One CDEF strength (`primary` 6 bits, `secondary` 2 bits, as coded).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct CdefStrength {
    pub primary: u8,
    pub secondary: u8,
}

/// `DXVA_PicParams_AV1.cdef`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CdefAv1 {
    pub damping: u8,
    pub bits: u8,
    pub y_strengths: [CdefStrength; 8],
    pub uv_strengths: [CdefStrength; 8],
}

impl DxvaBytes for CdefAv1 {
    const SIZE: usize = 17;
    fn write(&self, o: &mut Out) {
        o.u8(pack(&[n(self.damping, 2), n(self.bits, 2)]) as u8);
        for s in self.y_strengths.iter().chain(&self.uv_strengths) {
            o.u8(pack(&[n(s.primary, 6), n(s.secondary, 2)]) as u8);
        }
    }
}

/// `DXVA_PicParams_AV1.segmentation`: `feature_mask` bit `j` is feature `j` (alt_q,
/// alt_lf_y_v, alt_lf_y_h, alt_lf_u, alt_lf_v, ref_frame, skip, globalmv).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SegmentationAv1 {
    pub enabled: bool,
    pub update_map: bool,
    pub update_data: bool,
    pub temporal_update: bool,
    pub feature_mask: [u8; 8],
    pub feature_data: [[i16; 8]; 8],
}

impl DxvaBytes for SegmentationAv1 {
    const SIZE: usize = 140;
    fn write(&self, o: &mut Out) {
        let flags = [
            b(self.enabled),
            b(self.update_map),
            b(self.update_data),
            b(self.temporal_update),
        ];
        o.u8(pack(&flags) as u8);
        o.zeros(3); // Reserved24Bits
        o.bytes(&self.feature_mask);
        for seg in &self.feature_data {
            seg.iter().for_each(|&v| o.i16(v));
        }
    }
}

/// `DXVA_PicParams_AV1.film_grain`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FilmGrainAv1 {
    pub apply_grain: bool,
    pub scaling_shift_minus8: u8,
    pub chroma_scaling_from_luma: bool,
    pub ar_coeff_lag: u8,
    pub ar_coeff_shift_minus6: u8,
    pub grain_scale_shift: u8,
    pub overlap_flag: bool,
    pub clip_to_restricted_range: bool,
    pub matrix_coeff_is_identity: bool,
    pub grain_seed: u16,
    pub scaling_points_y: [[u8; 2]; 14],
    pub num_y_points: u8,
    pub scaling_points_cb: [[u8; 2]; 10],
    pub num_cb_points: u8,
    pub scaling_points_cr: [[u8; 2]; 10],
    pub num_cr_points: u8,
    pub ar_coeffs_y: [u8; 24],
    pub ar_coeffs_cb: [u8; 25],
    pub ar_coeffs_cr: [u8; 25],
    pub cb_mult: u8,
    pub cb_luma_mult: u8,
    pub cr_mult: u8,
    pub cr_luma_mult: u8,
    pub cb_offset: i16,
    pub cr_offset: i16,
}

impl DxvaBytes for FilmGrainAv1 {
    const SIZE: usize = 158;
    fn write(&self, o: &mut Out) {
        let flags = [
            b(self.apply_grain),
            n(self.scaling_shift_minus8, 2),
            b(self.chroma_scaling_from_luma),
            n(self.ar_coeff_lag, 2),
            n(self.ar_coeff_shift_minus6, 2),
            n(self.grain_scale_shift, 2),
            b(self.overlap_flag),
            b(self.clip_to_restricted_range),
            b(self.matrix_coeff_is_identity),
        ];
        o.u16(pack(&flags) as u16);
        o.u16(self.grain_seed);
        self.scaling_points_y.iter().for_each(|p| o.bytes(p));
        o.u8(self.num_y_points);
        self.scaling_points_cb.iter().for_each(|p| o.bytes(p));
        o.u8(self.num_cb_points);
        self.scaling_points_cr.iter().for_each(|p| o.bytes(p));
        o.u8(self.num_cr_points);
        o.bytes(&self.ar_coeffs_y);
        o.bytes(&self.ar_coeffs_cb);
        o.bytes(&self.ar_coeffs_cr);
        o.bytes(&[
            self.cb_mult,
            self.cb_luma_mult,
            self.cr_mult,
            self.cr_luma_mult,
        ]);
        o.zeros(1); // Reserved8Bits
        o.i16(self.cb_offset);
        o.i16(self.cr_offset);
    }
}

/// `DXVA_PicParams_AV1`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PicParamsAv1 {
    pub width: u32,
    pub height: u32,
    pub max_width: u32,
    pub max_height: u32,
    pub curr_pic_texture_index: u8,
    pub superres_denom: u8,
    pub bitdepth: u8,
    pub seq_profile: u8,
    pub tiles: TilesAv1,
    pub coding: CodingAv1,
    pub format: FormatAv1,
    pub primary_ref_frame: u8,
    pub order_hint: u8,
    pub order_hint_bits: u8,
    pub frame_refs: [PicEntryAv1; 7],
    pub ref_frame_map_texture_index: [u8; 8],
    pub loop_filter: LoopFilterAv1,
    pub quantization: QuantAv1,
    pub cdef: CdefAv1,
    pub interp_filter: u8,
    pub segmentation: SegmentationAv1,
    pub film_grain: FilmGrainAv1,
    pub status_report_feedback_number: u32,
}

impl DxvaBytes for PicParamsAv1 {
    const SIZE: usize = 912;
    fn write(&self, o: &mut Out) {
        for v in [self.width, self.height, self.max_width, self.max_height] {
            o.u32(v);
        }
        o.bytes(&[
            self.curr_pic_texture_index,
            self.superres_denom,
            self.bitdepth,
            self.seq_profile,
        ]);
        o.u8(self.tiles.cols);
        o.u8(self.tiles.rows);
        o.u16(self.tiles.context_update_id);
        tile_sizes(o, &self.tiles.widths);
        tile_sizes(o, &self.tiles.heights);
        o.u32(self.coding.bits());
        let f = &self.format;
        let format = [
            n(f.frame_type, 2),
            b(f.show_frame),
            b(f.showable_frame),
            b(f.subsampling_x),
            b(f.subsampling_y),
            b(f.mono_chrome),
        ];
        o.u8(pack(&format) as u8);
        o.bytes(&[self.primary_ref_frame, self.order_hint, self.order_hint_bits]);
        self.frame_refs.iter().for_each(|r| r.write(o));
        o.bytes(&self.ref_frame_map_texture_index);
        self.loop_filter.write(o);
        self.quantization.write(o);
        self.cdef.write(o);
        o.u8(self.interp_filter);
        self.segmentation.write(o);
        self.film_grain.write(o);
        o.zeros(4); // Reserved32Bits
        o.u32(self.status_report_feedback_number);
    }
}

/// `DXVA_Tile_AV1`: one tile's place in the bitstream buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TileAv1 {
    pub data_offset: u32,
    pub data_size: u32,
    pub row: u16,
    pub column: u16,
    pub anchor_frame: u8,
}

impl DxvaBytes for TileAv1 {
    const SIZE: usize = 16;
    fn write(&self, o: &mut Out) {
        o.u32(self.data_offset);
        o.u32(self.data_size);
        o.u16(self.row);
        o.u16(self.column);
        o.zeros(2); // Reserved16Bits
        o.u8(self.anchor_frame);
        o.zeros(1); // Reserved8Bits
    }
}
