//! The recorded patches to the trimmed `cros-codecs` copy (6B-2 Task 5, revision 4;
//! `third_party/cros-codecs/PATCHES.md`), one test each: the AV1 tile info's column bounds,
//! the film grain point counts, and a low-overhead-only AV1 parser (no Annex B probe, and a
//! refusal instead of an `assert!` on a missing size field or a set reserved bit).

use std::io::Cursor;
use std::panic::catch_unwind;

use cros_codecs::codec::av1::parser::{ObuAction, ObuType, ParsedObu, Parser};
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_container::{Demuxer, Limits};
use fin_media::Size;

/// MSB-first bits.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    n: usize,
}

impl Bits {
    fn put(&mut self, v: u32, bits: usize) -> &mut Self {
        for i in (0..bits).rev() {
            if self.n.is_multiple_of(8) {
                self.out.push(0);
            }
            if (v >> i) & 1 == 1 {
                *self.out.last_mut().unwrap() |= 0x80 >> (self.n % 8);
            }
            self.n += 1;
        }
        self
    }

    /// `trailing_bits()`: a 1, then 0s to the byte.
    fn trailing(mut self) -> Vec<u8> {
        self.put(1, 1);
        while !self.n.is_multiple_of(8) {
            self.put(0, 1);
        }
        self.out
    }
}

/// An OBU of `obu_type` with a size field.
fn obu(obu_type: u8, payload: &[u8]) -> Vec<u8> {
    assert!(payload.len() < 128);
    let mut v = vec![(obu_type << 3) | 0b10, payload.len() as u8];
    v.extend_from_slice(payload);
    v
}

/// A reduced still-picture sequence header, 64 × 64, 8-bit 4:2:0, film grain present.
fn sequence_header() -> Vec<u8> {
    let mut b = Bits::default();
    b.put(0, 3).put(1, 1).put(1, 1).put(0, 5); // profile 0, still, reduced, level 0
    b.put(5, 4).put(5, 4).put(63, 6).put(63, 6); // 6-bit sizes, 64 × 64
    b.put(0, 1).put(0, 1).put(0, 1); // 64 × 64 superblocks, no filter intra, no edge filter
    b.put(0, 1).put(0, 1).put(0, 1); // no superres, CDEF or restoration
    b.put(0, 1)
        .put(0, 1)
        .put(0, 1)
        .put(0, 1)
        .put(0, 2)
        .put(0, 1); // colour config
    b.put(1, 1); // film_grain_params_present
    obu(1, &b.trailing())
}

/// The still picture's frame header with film grain of `y`, `cb` and `cr` points.
fn frame_header(y: u32, cb: u32, cr: u32) -> Vec<u8> {
    let mut b = Bits::default();
    b.put(0, 1).put(0, 1); // disable_cdf_update, allow_screen_content_tools
    b.put(0, 1); // render_and_frame_size_different
    b.put(1, 1); // uniform_tile_spacing_flag (one tile: no more bits)
    b.put(100, 8).put(0, 1).put(0, 1).put(0, 1).put(0, 1); // base_q_idx, deltas, no qmatrix
    b.put(0, 1); // segmentation_enabled
    b.put(0, 1); // delta_q_present
    b.put(0, 6).put(0, 6).put(0, 3).put(0, 1); // loop filter levels, sharpness, no deltas
    b.put(0, 1); // tx_mode_select
    b.put(0, 1); // reduced_tx_set
    b.put(1, 1).put(0x1234, 16); // apply_grain, grain_seed (a key frame updates the grain)
    let points = |b: &mut Bits, n: u32| {
        b.put(n, 4);
        for i in 0..n {
            b.put(i * 16, 8).put(64, 8);
        }
    };
    points(&mut b, y);
    b.put(0, 1); // chroma_scaling_from_luma
    points(&mut b, cb);
    points(&mut b, cr);
    b.put(0, 2).put(0, 2); // grain_scaling_minus_8, ar_coeff_lag 0
    if cb > 0 {
        b.put(128, 8);
    }
    if cr > 0 {
        b.put(128, 8);
    }
    b.put(0, 2).put(0, 2); // ar_coeff_shift_minus_6, grain_scale_shift
    if cb > 0 {
        b.put(128, 8).put(192, 8).put(256, 9);
    }
    if cr > 0 {
        b.put(128, 8).put(192, 8).put(256, 9);
    }
    b.put(0, 1).put(0, 1); // overlap_flag, clip_to_restricted_range
    obu(3, &b.trailing())
}

/// Parses one OBU of `data` with `p`.
fn parse<'a>(p: &mut Parser, data: &'a [u8]) -> Result<ParsedObu<'a>, String> {
    match p.read_obu(data)? {
        ObuAction::Process(o) => p.parse_obu(o),
        ObuAction::Drop(_) => Err("dropped".into()),
    }
}

fn grain(y: u32, cb: u32, cr: u32) -> Result<(u8, u8, u8), String> {
    let mut p = Parser::default();
    let seq = sequence_header();
    assert!(matches!(parse(&mut p, &seq)?, ParsedObu::SequenceHeader(_)));
    let fh = frame_header(y, cb, cr);
    let ParsedObu::FrameHeader(h) = parse(&mut p, &fh)? else {
        return Err("not a frame header".into());
    };
    let g = &h.film_grain_params;
    assert!(g.apply_grain);
    Ok((g.num_y_points, g.num_cb_points, g.num_cr_points))
}

#[test]
fn film_grain_point_counts_refused() {
    // The AV1 limits (spec 6.8.20): at most 14 luma and 10 chroma points.
    assert_eq!(grain(14, 10, 10), Ok((14, 10, 10)));
    assert_eq!(grain(2, 0, 3), Ok((2, 0, 3)));
    assert!(grain(15, 0, 0).is_err(), "15 luma points");
    assert!(grain(4, 2, 11).is_err(), "11 Cr points");
    assert!(
        grain(4, 11, 2).is_err(),
        "11 Cb points (upstream already refused these)"
    );
}

#[test]
fn tile_info_columns_read_column_starts() {
    // A wider-than-tall frame: one tile, 80 mi columns and 46 mi rows. Upstream read the
    // column bounds from the row starts (46).
    let clip = pattern_clip(&ClipSpec {
        frames: 1,
        size: Size::new(320, 180),
        ..Default::default()
    })
    .unwrap();
    let mut demux = Demuxer::open(Cursor::new(clip), &Limits::default()).unwrap();
    let track = demux.video().unwrap().track;
    let mut tu = Vec::new();
    demux.read_sample(track, 0, &mut tu).unwrap();
    let (mut p, mut at) = (Parser::default(), 0);
    let mut tiles = None;
    while at < tu.len() {
        let ObuAction::Process(o) = p.read_obu(&tu[at..]).unwrap() else {
            unreachable!()
        };
        at += o.bytes_used;
        if let ParsedObu::Frame(f) = p.parse_obu(o).unwrap() {
            assert_eq!((f.header.mi_cols, f.header.mi_rows), (80, 46));
            tiles = Some(f.tile_group.tiles.clone());
        }
    }
    let tiles = tiles.expect("a frame OBU");
    assert_eq!(tiles.len(), 1);
    let t = &tiles[0];
    assert_eq!((t.mi_row_start, t.mi_row_end), (0, 46));
    assert_eq!((t.mi_col_start, t.mi_col_end), (0, 80));
}

#[test]
fn annex_b_probe_gone() {
    // An Annex B temporal unit: tu size 12, frame unit size 11, then length-prefixed OBUs
    // without size fields (a temporal delimiter, a sequence header, a frame header). Upstream
    // took it for Annex B; the copy reads low-overhead OBUs only, and its first byte (12) is an
    // OBU header without a size field.
    let annex_b = [12, 11, 1, 0x10, 4, 0x08, 0, 0, 0, 3, 0x18, 0, 0];
    let mut p = Parser::default();
    let r = p.read_obu(&annex_b).map(|a| match a {
        ObuAction::Process(o) => Some(o.header.obu_type),
        ObuAction::Drop(_) => None,
    });
    assert!(r.is_err(), "parsed as Annex B: {r:?}");
    // A low-overhead stream still parses.
    let mut p = Parser::default();
    let td = [0x12, 0x00];
    let ObuAction::Process(o) = p.read_obu(&td).unwrap() else {
        unreachable!()
    };
    assert_eq!(o.header.obu_type, ObuType::TemporalDelimiter);
}

#[test]
fn obu_header_refusals_instead_of_asserts() {
    // No size field (Annex B framing, or hostile), and a set reserved bit: errors, not panics.
    for data in [&[0x10u8][..], &[0x13, 0x00][..]] {
        let r = catch_unwind(|| Parser::default().read_obu(data).map(|_| ()));
        assert!(matches!(r, Ok(Err(_))), "{data:?}: {r:?}");
    }
}
