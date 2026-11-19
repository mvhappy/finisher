//! `sequence_header_obu()` (AV1 5.5), restricted: no timing or decoder model information, no
//! frame ids, no order hints, no screen content tools, superres, CDEF or loop restoration;
//! colour without a description. Operating points, the profile, the size, the bit depth,
//! monochrome, the superblock size and film grain are the writer's choice.

use super::bits::{BitWriter, Written, bit_length};

/// One operating point: `operating_point_idc` (temporal layers in bits 0–7, spatial layers in
/// bits 8–11; 0 for a stream without scalability) and `seq_level_idx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperatingPoint {
    pub idc: u16,
    pub level: u8,
}

/// What the writer writes into a sequence header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeqHeader {
    /// `seq_profile`: 0 Main, 1 High, 2 Professional.
    pub profile: u8,
    /// At least one; the first is operating point 0.
    pub operating_points: Vec<OperatingPoint>,
    /// The largest frame (every frame of the writer has this size).
    pub width: u32,
    pub height: u32,
    /// 10-bit (Main and High), or 10/12-bit with `twelve_bit` (Professional).
    pub high_bitdepth: bool,
    pub twelve_bit: bool,
    pub mono_chrome: bool,
    pub use_128x128_superblock: bool,
    pub film_grain_params_present: bool,
}

impl Default for SeqHeader {
    fn default() -> SeqHeader {
        SeqHeader {
            profile: 0,
            operating_points: vec![OperatingPoint { idc: 0, level: 5 }],
            width: 64,
            height: 64,
            high_bitdepth: false,
            twelve_bit: false,
            mono_chrome: false,
            use_128x128_superblock: false,
            film_grain_params_present: false,
        }
    }
}

impl SeqHeader {
    /// Planes (`NumPlanes`).
    pub fn planes(&self) -> u32 {
        if self.mono_chrome { 1 } else { 3 }
    }

    /// Whether chroma is subsampled both ways (AV1 6.4.2's `subsampling_x && subsampling_y`).
    /// Monochrome counts (both are 1), as do Main and the writer's 12-bit Professional choice;
    /// High is 4:4:4 and 8/10-bit Professional 4:2:2.
    pub fn is_420(&self) -> bool {
        self.mono_chrome || self.profile == 0 || (self.profile == 2 && self.twelve_bit())
    }

    fn twelve_bit(&self) -> bool {
        self.profile == 2 && self.high_bitdepth && self.twelve_bit
    }

    /// The OBU payload: `sequence_header_obu()` and `trailing_bits()`.
    pub fn write(&self) -> Written {
        assert!(!self.operating_points.is_empty() && self.operating_points.len() <= 32);
        let mut w = BitWriter::new();
        w.field("seq_profile", u64::from(self.profile), 3);
        w.put(0, 1); // still_picture
        w.put(0, 1); // reduced_still_picture_header
        w.put(0, 1); // timing_info_present_flag
        w.put(0, 1); // initial_display_delay_present_flag
        w.field(
            "operating_points_cnt_minus_1",
            self.operating_points.len() as u64 - 1,
            5,
        );
        for op in &self.operating_points {
            w.field("operating_point_idc", u64::from(op.idc), 12);
            w.put(u64::from(op.level), 5);
            if op.level > 7 {
                w.put(0, 1); // seq_tier
            }
        }
        let (wb, hb) = (bit_length(self.width - 1), bit_length(self.height - 1));
        w.put(wb as u64 - 1, 4);
        w.put(hb as u64 - 1, 4);
        w.field("max_frame_width_minus_1", u64::from(self.width - 1), wb);
        w.field("max_frame_height_minus_1", u64::from(self.height - 1), hb);
        w.put(0, 1); // frame_id_numbers_present_flag
        w.bit(self.use_128x128_superblock);
        // enable_filter_intra, enable_intra_edge_filter, enable_interintra_compound,
        // enable_masked_compound, enable_warped_motion, enable_dual_filter, enable_order_hint,
        // seq_choose_screen_content_tools, seq_force_screen_content_tools (0: no integer mv
        // choice follows), enable_superres, enable_cdef, enable_restoration.
        w.put(0, 12);
        self.color_config(&mut w);
        w.field(
            "film_grain_params_present",
            u64::from(self.film_grain_params_present),
            1,
        );
        w.trailing_bits();
        w.finish()
    }

    /// `color_config()` (AV1 5.5.2) without a colour description.
    fn color_config(&self, w: &mut BitWriter) {
        w.field("high_bitdepth", u64::from(self.high_bitdepth), 1);
        if self.profile == 2 && self.high_bitdepth {
            w.bit(self.twelve_bit);
        }
        if self.profile != 1 {
            w.bit(self.mono_chrome);
        }
        w.put(0, 1); // color_description_present_flag
        w.put(0, 1); // color_range
        if self.mono_chrome {
            return;
        }
        let twelve = self.twelve_bit();
        if twelve {
            // subsampling_x, subsampling_y: 4:2:0.
            w.put(0b11, 2);
        }
        if self.profile == 0 || twelve {
            w.put(0, 2); // chroma_sample_position
        }
        w.put(0, 1); // separate_uv_delta_q
    }
}
