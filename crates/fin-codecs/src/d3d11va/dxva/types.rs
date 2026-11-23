//! The DXVA structures `d3d11va` fills for VP9 and AV1, written from Microsoft's public
//! specifications: the "DirectX Video Acceleration Specification for VP9" (`DXVA_PicParams_VP9`,
//! `DXVA_segmentation_VP9`, `DXVA_PicEntry_VPx`, `DXVA_Slice_VPx_Short`) and the "DirectX Video
//! Acceleration Specification for AV1" (`DXVA_PicParams_AV1`, `DXVA_PicEntry_AV1`,
//! `DXVA_Tile_AV1`), as Microsoft's struct documentation declares them. The `windows` 0.62
//! crate has none of them (6B-2 Task 1's record).
//!
//! The AV1 structures are in `types_av1.rs`. Each structure is a plain Rust struct of its fields (bitfields as their own fields, reserved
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
    pub(super) fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub(super) fn i8(&mut self, v: i8) {
        self.0.push(v as u8);
    }
    pub(super) fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(super) fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(super) fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(super) fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(super) fn zeros(&mut self, n: usize) {
        self.0.resize(self.0.len() + n, 0);
    }
    pub(super) fn bytes(&mut self, v: &[u8]) {
        self.0.extend_from_slice(v);
    }
}

/// Packs `(value, width)` fields from the least significant bit up; each value is masked to
/// its width, so an out-of-range value never reaches a neighbour.
pub(super) fn pack(fields: &[(u32, u32)]) -> u32 {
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

pub(super) fn b(v: bool) -> (u32, u32) {
    (u32::from(v), 1)
}

pub(super) fn n(v: u8, width: u32) -> (u32, u32) {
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
