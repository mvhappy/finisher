//! `frame_header_obu()`'s `uncompressed_header()` (AV1 5.9), restricted to what
//! [`super::SeqHeader`] allows: no superres or render size, no frame ids, short reference
//! signalling, segmentation, delta q/lf, CDEF, loop restoration or warped motion; uniform tile
//! spacing; global motion only without a primary reference frame. Frame type, showing, refresh flags, references, the order hint, a
//! frame size override (never taken from a reference), compound reference selection and skip
//! mode, the quantizer, the loop filter levels, tile columns and rows, global motion and film
//! grain are the writer's choice.

use super::bits::BitWriter;
use super::gm::{self, GlobalMotion};
use super::seq::SeqHeader;

/// `PRIMARY_REF_NONE`.
pub const PRIMARY_REF_NONE: u8 = 7;
/// `MAX_TILE_WIDTH` / `MAX_TILE_AREA` (AV1 3).
const MAX_TILE_WIDTH: u32 = 4096;
const MAX_TILE_AREA: u32 = 4096 * 2304;
const MAX_TILE_COLS: u32 = 64;
const MAX_TILE_ROWS: u32 = 64;

/// `frame_type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    Key = 0,
    Inter = 1,
    IntraOnly = 2,
}

/// Film grain synthesis parameters (AV1 5.9.30) as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrainParams {
    pub seed: u16,
    /// `(point_y_value, point_y_scaling)`, values increasing; at most 14.
    pub y_points: Vec<(u8, u8)>,
    pub chroma_scaling_from_luma: bool,
    /// At most 10 each; written only without `chroma_scaling_from_luma`.
    pub cb_points: Vec<(u8, u8)>,
    pub cr_points: Vec<(u8, u8)>,
    pub scaling_minus_8: u8,
    /// `ar_coeff_lag` 0–3; the coefficients are `+ 128`, as coded.
    pub ar_coeff_lag: u8,
    pub ar_y: Vec<u8>,
    pub ar_cb: Vec<u8>,
    pub ar_cr: Vec<u8>,
    pub ar_shift_minus_6: u8,
    pub grain_scale_shift: u8,
    /// `(mult, luma_mult, offset)`, written with chroma points.
    pub cb: (u8, u8, u16),
    pub cr: (u8, u8, u16),
    pub overlap: bool,
    pub clip_to_restricted_range: bool,
}

impl Default for GrainParams {
    fn default() -> GrainParams {
        GrainParams {
            seed: 0x1234,
            y_points: vec![(0, 20), (128, 40), (255, 30)],
            chroma_scaling_from_luma: false,
            cb_points: vec![(64, 10), (192, 12)],
            cr_points: vec![(32, 8)],
            scaling_minus_8: 2,
            ar_coeff_lag: 1,
            ar_y: vec![130, 125, 128, 140],
            ar_cb: vec![120, 128, 129, 131, 128],
            ar_cr: vec![128, 127, 126, 125, 124],
            ar_shift_minus_6: 1,
            grain_scale_shift: 0,
            cb: (128, 192, 256),
            cr: (100, 150, 300),
            overlap: true,
            clip_to_restricted_range: false,
        }
    }
}

/// What a frame signals about film grain (when the sequence has it and the frame can show).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Grain {
    /// `apply_grain` 0.
    Off,
    /// `apply_grain` 1 with new parameters (`update_grain` 1 on an inter frame).
    Update(GrainParams),
    /// `apply_grain` 1, `update_grain` 0: the parameters of the frame in slot `ref_idx` (one
    /// of the frame's `ref_frame_idx`) with a new seed. Inter frames only.
    Reuse { seed: u16, ref_idx: u8 },
}

/// What the writer writes into an uncompressed header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameHeader {
    /// `show_existing_frame` with `frame_to_show_map_idx`; nothing else is written.
    pub show_existing: Option<u8>,
    pub kind: FrameKind,
    pub show_frame: bool,
    /// Written for a frame not shown.
    pub showable_frame: bool,
    /// Written unless the frame is a shown key frame.
    pub error_resilient: bool,
    /// `refresh_frame_flags`, written unless the frame is a shown key frame (all eight).
    pub refresh: u8,
    /// Inter frames: the slot of each of LAST … ALTREF.
    pub ref_frame_idx: [u8; 7],
    /// Inter frames without error resilience; [`PRIMARY_REF_NONE`] or a reference.
    pub primary_ref_frame: u8,
    /// `order_hint`, written when the sequence enables order hints.
    pub order_hint: u32,
    /// `frame_size_override_flag` 1 with this size (`found_ref` 0 for every reference of an
    /// inter frame); `None`: the sequence's size.
    pub frame_size: Option<(u32, u32)>,
    /// Inter frames: `reference_select`.
    pub reference_select: bool,
    /// `skip_mode_present`, written when set: the caller states that the frame allows skip mode
    /// (AV1 5.9.22: an inter frame with `reference_select`, order hints and a forward and a
    /// second reference).
    pub skip_mode_present: Option<bool>,
    /// At least 1 (no lossless frames).
    pub base_q_idx: u8,
    pub loop_filter: [u8; 2],
    /// Tile columns and rows asked for (`log2`), clamped to what the frame allows.
    pub tile_cols_log2: u32,
    pub tile_rows_log2: u32,
    /// `TileSizeBytes`, 1–4 (written with more than one tile).
    pub tile_size_bytes: u8,
    /// Inter frames: each reference's global motion (LAST … ALTREF), `None` for none.
    pub global_motion: [Option<GlobalMotion>; 7],
    /// Ignored when the sequence has no film grain or the frame cannot be shown.
    pub grain: Grain,
}

impl Default for FrameHeader {
    fn default() -> FrameHeader {
        FrameHeader {
            show_existing: None,
            kind: FrameKind::Key,
            show_frame: true,
            showable_frame: false,
            error_resilient: false,
            refresh: 0xff,
            ref_frame_idx: [0; 7],
            primary_ref_frame: PRIMARY_REF_NONE,
            order_hint: 0,
            frame_size: None,
            reference_select: false,
            skip_mode_present: None,
            base_q_idx: 60,
            loop_filter: [10, 8],
            tile_cols_log2: 0,
            tile_rows_log2: 0,
            tile_size_bytes: 4,
            global_motion: [None; 7],
            grain: Grain::Off,
        }
    }
}

/// The tiles a header gives its frame (AV1 5.9.15 with uniform spacing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileLayout {
    pub cols: u32,
    pub rows: u32,
    pub cols_log2: u32,
    pub rows_log2: u32,
    pub size_bytes: u8,
}

impl TileLayout {
    pub fn count(&self) -> u32 {
        self.cols * self.rows
    }

    /// `tileBits` of a tile group's `tg_start` and `tg_end`.
    pub fn bits(&self) -> usize {
        (self.cols_log2 + self.rows_log2) as usize
    }
}

/// `tile_log2(blk, target)`.
fn tile_log2(blk: u32, target: u32) -> u32 {
    let mut k = 0;
    while (blk << k) < target {
        k += 1;
    }
    k
}

/// How a layout is written: the increments to signal and the layout.
struct Tiling {
    layout: TileLayout,
    /// `(min, max, chosen)` of the columns, then the rows.
    cols: (u32, u32, u32),
    rows: (u32, u32, u32),
}

fn tiling(seq: &SeqHeader, h: &FrameHeader) -> Tiling {
    let (width, height) = h.frame_size.unwrap_or((seq.width, seq.height));
    let (mi_cols, mi_rows) = (2 * width.div_ceil(8), 2 * height.div_ceil(8));
    let (shift, size) = if seq.use_128x128_superblock {
        (5, 7)
    } else {
        (4, 6)
    };
    let sb_cols = (mi_cols + (1 << shift) - 1) >> shift;
    let sb_rows = (mi_rows + (1 << shift) - 1) >> shift;
    let min_cols = tile_log2(MAX_TILE_WIDTH >> size, sb_cols);
    let max_cols = tile_log2(1, sb_cols.min(MAX_TILE_COLS));
    let max_rows = tile_log2(1, sb_rows.min(MAX_TILE_ROWS));
    let min_tiles = min_cols.max(tile_log2(MAX_TILE_AREA >> (2 * size), sb_rows * sb_cols));
    let cols_log2 = h.tile_cols_log2.clamp(min_cols, max_cols.max(min_cols));
    let min_rows = min_tiles.saturating_sub(cols_log2);
    let rows_log2 = h.tile_rows_log2.clamp(min_rows, max_rows.max(min_rows));
    let count = |sbs: u32, log2: u32| {
        let per = (sbs + (1 << log2) - 1) >> log2;
        sbs.div_ceil(per)
    };
    Tiling {
        layout: TileLayout {
            cols: count(sb_cols, cols_log2),
            rows: count(sb_rows, rows_log2),
            cols_log2,
            rows_log2,
            size_bytes: h.tile_size_bytes,
        },
        cols: (min_cols, max_cols, cols_log2),
        rows: (min_rows, max_rows, rows_log2),
    }
}

impl FrameHeader {
    pub fn is_intra(&self) -> bool {
        matches!(self.kind, FrameKind::Key | FrameKind::IntraOnly)
    }

    /// The tiles of this header's frame in `seq`.
    pub fn tiles(&self, seq: &SeqHeader) -> TileLayout {
        tiling(seq, self).layout
    }

    /// `uncompressed_header()`; the caller ends it (`trailing_bits()` in a frame header OBU,
    /// `byte_alignment()` in a frame OBU).
    pub fn write(&self, seq: &SeqHeader, w: &mut BitWriter) {
        if let Some(slot) = self.show_existing {
            w.field("show_existing_frame", 1, 1);
            w.field("frame_to_show_map_idx", u64::from(slot), 3);
            return;
        }
        w.field("show_existing_frame", 0, 1);
        w.field("frame_type", self.kind as u64, 2);
        w.field("show_frame", u64::from(self.show_frame), 1);
        if !self.show_frame {
            w.bit(self.showable_frame);
        }
        let shown_key = self.kind == FrameKind::Key && self.show_frame;
        let error_resilient = shown_key || self.error_resilient;
        if !shown_key {
            w.bit(self.error_resilient);
        }
        w.put(0, 1); // disable_cdf_update
        w.field(
            "frame_size_override_flag",
            u64::from(self.frame_size.is_some()),
            1,
        );
        let order_bits = usize::from(seq.order_hint_bits);
        if order_bits > 0 {
            assert!(self.order_hint < 1 << order_bits);
            w.field("order_hint", u64::from(self.order_hint), order_bits);
        }
        if !(self.is_intra() || error_resilient) {
            w.field("primary_ref_frame", u64::from(self.primary_ref_frame), 3);
        }
        if !shown_key {
            assert!(
                !(self.kind == FrameKind::IntraOnly && self.refresh == 0xff),
                "an intra-only frame cannot refresh every slot"
            );
            w.field("refresh_frame_flags", u64::from(self.refresh), 8);
            assert!(
                !(error_resilient && order_bits > 0),
                "the writer writes no ref_order_hint"
            );
        }
        if !self.is_intra() {
            if order_bits > 0 {
                w.put(0, 1); // frame_refs_short_signaling
            }
            w.mark("ref_frame_idx");
            for &i in &self.ref_frame_idx {
                w.put(u64::from(i), 3);
            }
        }
        if let Some((width, height)) = self.frame_size {
            if !(self.is_intra() || error_resilient) {
                w.put(0, 7); // found_ref, LAST … ALTREF
            }
            let (wb, hb) = seq.size_bits();
            w.field("frame_width_minus_1", u64::from(width - 1), wb);
            w.field("frame_height_minus_1", u64::from(height - 1), hb);
        }
        w.put(0, 1); // render_and_frame_size_different
        if !self.is_intra() {
            w.put(1, 1); // allow_high_precision_mv
            w.put(1, 1); // is_filter_switchable
            w.put(0, 1); // is_motion_mode_switchable
        }
        w.put(0, 1); // disable_frame_end_update_cdf
        self.tile_info(seq, w);
        assert!(self.base_q_idx > 0, "the writer makes no lossless frames");
        w.field("base_q_idx", u64::from(self.base_q_idx), 8);
        w.put(0, 1); // DeltaQYDc: delta_coded
        if seq.planes() > 1 {
            w.put(0, 2); // DeltaQUDc, DeltaQUAc
        }
        w.put(0, 1); // using_qmatrix
        w.put(0, 1); // segmentation_enabled
        w.put(0, 1); // delta_q_present (base_q_idx > 0)
        w.mark("loop_filter_level");
        w.put(u64::from(self.loop_filter[0]), 6);
        w.put(u64::from(self.loop_filter[1]), 6);
        if seq.planes() > 1 && self.loop_filter != [0, 0] {
            w.put(u64::from(self.loop_filter[0]), 6);
            w.put(u64::from(self.loop_filter[1]), 6);
        }
        w.put(0, 3); // loop_filter_sharpness
        w.put(0, 1); // loop_filter_delta_enabled
        w.put(1, 1); // tx_mode_select
        if !self.is_intra() {
            w.field("reference_select", u64::from(self.reference_select), 1);
        }
        if let Some(present) = self.skip_mode_present {
            w.field("skip_mode_present", u64::from(present), 1);
        }
        w.put(0, 1); // reduced_tx_set
        if !self.is_intra() {
            let any = self.global_motion.iter().any(Option::is_some);
            assert!(
                !any || error_resilient || self.primary_ref_frame == PRIMARY_REF_NONE,
                "global motion is written against the default parameters"
            );
            gm::write(w, &self.global_motion, true);
        }
        if seq.film_grain_params_present && (self.show_frame || self.showable_frame) {
            self.film_grain(seq, w);
        }
    }

    fn tile_info(&self, seq: &SeqHeader, w: &mut BitWriter) {
        let t = tiling(seq, self);
        w.put(1, 1); // uniform_tile_spacing_flag
        for (min, max, chosen) in [t.cols, t.rows] {
            let mut k = min;
            while k < max {
                let more = k < chosen;
                w.bit(more);
                if !more {
                    break;
                }
                k += 1;
            }
        }
        if t.layout.bits() > 0 {
            w.put(0, t.layout.bits()); // context_update_tile_id
            assert!((1..=4).contains(&self.tile_size_bytes));
            w.field(
                "tile_size_bytes_minus_1",
                u64::from(self.tile_size_bytes) - 1,
                2,
            );
        }
    }

    fn film_grain(&self, seq: &SeqHeader, w: &mut BitWriter) {
        let g = match &self.grain {
            Grain::Off => {
                w.field("apply_grain", 0, 1);
                return;
            }
            Grain::Reuse { seed, ref_idx } => {
                assert_eq!(
                    self.kind,
                    FrameKind::Inter,
                    "update_grain is an inter frame's"
                );
                w.field("apply_grain", 1, 1);
                w.field("grain_seed", u64::from(*seed), 16);
                w.field("update_grain", 0, 1);
                w.field("film_grain_params_ref_idx", u64::from(*ref_idx), 3);
                return;
            }
            Grain::Update(g) => g,
        };
        w.field("apply_grain", 1, 1);
        w.field("grain_seed", u64::from(g.seed), 16);
        if self.kind == FrameKind::Inter {
            w.field("update_grain", 1, 1);
        }
        w.field("num_y_points", g.y_points.len() as u64, 4);
        for &(v, s) in &g.y_points {
            w.put(u64::from(v), 8);
            w.put(u64::from(s), 8);
        }
        if !seq.mono_chrome {
            w.bit(g.chroma_scaling_from_luma);
        }
        let chroma = !(seq.mono_chrome
            || g.chroma_scaling_from_luma
            || (seq.is_420() && g.y_points.is_empty()));
        type Points<'a> = &'a [(u8, u8)];
        let (cb, cr): (Points<'_>, Points<'_>) = if chroma {
            (&g.cb_points, &g.cr_points)
        } else {
            (&[], &[])
        };
        if chroma {
            for points in [cb, cr] {
                w.put(points.len() as u64, 4);
                for &(v, s) in points {
                    w.put(u64::from(v), 8);
                    w.put(u64::from(s), 8);
                }
            }
        }
        w.put(u64::from(g.scaling_minus_8), 2);
        w.field("ar_coeff_lag", u64::from(g.ar_coeff_lag), 2);
        let lag = usize::from(g.ar_coeff_lag);
        let luma = 2 * lag * (lag + 1);
        let pos_chroma = if g.y_points.is_empty() {
            luma
        } else {
            luma + 1
        };
        if !g.y_points.is_empty() {
            put_coeffs(w, &g.ar_y, luma);
        }
        if g.chroma_scaling_from_luma || !cb.is_empty() {
            put_coeffs(w, &g.ar_cb, pos_chroma);
        }
        if g.chroma_scaling_from_luma || !cr.is_empty() {
            put_coeffs(w, &g.ar_cr, pos_chroma);
        }
        w.put(u64::from(g.ar_shift_minus_6), 2);
        w.put(u64::from(g.grain_scale_shift), 2);
        for (points, (mult, luma_mult, offset)) in [(cb, g.cb), (cr, g.cr)] {
            if !points.is_empty() {
                w.put(u64::from(mult), 8);
                w.put(u64::from(luma_mult), 8);
                w.put(u64::from(offset), 9);
            }
        }
        w.bit(g.overlap);
        w.bit(g.clip_to_restricted_range);
    }
}

/// `n` AR coefficients (`+ 128`), padded with 128.
fn put_coeffs(w: &mut BitWriter, coeffs: &[u8], n: usize) {
    for i in 0..n {
        w.put(u64::from(coeffs.get(i).copied().unwrap_or(128)), 8);
    }
}
