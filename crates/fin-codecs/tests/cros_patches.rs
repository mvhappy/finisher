//! The recorded patches to the trimmed `cros-codecs` copy (6B-2 Task 5, revision 4;
//! `third_party/cros-codecs/PATCHES.md`), one test each: the AV1 tile info's column bounds,
//! the film grain point counts, a low-overhead-only AV1 parser (no Annex B probe, and a
//! refusal instead of an `assert!` on a missing size field or a set reserved bit), and VP9
//! segmentation feature values read unsigned (Task 5 review), and the length of an OBU
//! dropped outside operating point 0 covering the whole OBU, the tile group's bounds checked,
//! an operating point with no spatial layer refused, a frame size from an empty reference slot
//! refused, the warp shear's products in 64 bits, and a frame OBU shorter than the frame header
//! it reuses refused (Task 8; the last five found by fuzzing); a show-existing key frame's order
//! hint loaded and non-uniform tiles past 64 columns or rows refused (Task 8 review).

use std::io::Cursor;
use std::panic::catch_unwind;

use cros_codecs::codec::av1::parser::{
    FrameHeaderObu, FrameType, ObuAction, ObuType, ParsedObu, Parser,
};
use cros_codecs::codec::vp9::parser::Parser as Vp9Parser;
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::testing::av1_streams;
use fin_codecs::testing::av1w::{
    self, FrameHeader, FrameKind, GlobalMotion, OperatingPoint, SeqHeader,
};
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

#[test]
fn dropped_obu_length_covers_the_whole_obu() {
    // Operating point 0 is temporal layer 0; unit 1 is a temporal delimiter, then one frame OBU
    // in temporal layer 1. Upstream's `Drop(n)` counted its header and size field only.
    let units = av1_streams::two_operating_points().units;
    let mut p = Parser::default();
    let mut at = 0;
    while at < units[0].len() {
        let ObuAction::Process(o) = p.read_obu(&units[0][at..]).unwrap() else {
            unreachable!()
        };
        at += o.bytes_used;
        p.parse_obu(o).unwrap();
    }
    let u = &units[1];
    let ObuAction::Process(td) = p.read_obu(u).unwrap() else {
        unreachable!()
    };
    assert_eq!(td.header.obu_type, ObuType::TemporalDelimiter);
    let frame = &u[td.bytes_used..];
    match p.read_obu(frame) {
        Ok(ObuAction::Drop(n)) => assert_eq!(n as usize, frame.len(), "the whole OBU"),
        Ok(ObuAction::Process(o)) => panic!("not dropped: {:?}", o.header),
        Err(e) => panic!("{e}"),
    }
    // An OBU whose size runs past the data is an error, dropped or not (upstream sliced past
    // the end, a panic, or skipped past it).
    // Unit 2's frame OBU is in layer 0 (processed).
    let kept = &units[2][td.bytes_used..];
    assert!(matches!(
        p.clone().read_obu(kept),
        Ok(ObuAction::Process(_))
    ));
    for (what, obu) in [("dropped", frame), ("processed", kept)] {
        let short = &obu[..obu.len() - 1];
        let r = catch_unwind(|| p.clone().read_obu(short).map(|_| ()));
        assert!(matches!(r, Ok(Err(_))), "{what}: {r:?}");
    }
}

/// Parses every OBU of `obus` with one parser: the first error, or a panic as `Err("panic")`.
fn parse_obus(obus: &[Vec<u8>]) -> Result<(), String> {
    let r = catch_unwind(|| {
        let mut p = Parser::default();
        for o in obus {
            match p.read_obu(o)? {
                ObuAction::Process(o) => drop(p.parse_obu(o)?),
                ObuAction::Drop(_) => {}
            }
        }
        Ok(())
    });
    r.unwrap_or_else(|_| Err("panic".into()))
}

#[test]
fn tile_group_bounds_refused() {
    // A tile group with no frame header before it: upstream took its tile count as 0 and
    // computed `tg_end` as 0 - 1 (the fuzz target's first finding, minimised to two bytes).
    let r = parse_obus(&[vec![0x22, 0x00]]);
    assert!(matches!(&r, Err(e) if e != "panic"), "{r:?}");
    // Four tiles of 10 bytes, sizes in 2 bytes: a well-formed tile group parses.
    let seq = av1_streams::tiled_seq();
    let h = FrameHeader {
        tile_cols_log2: 2,
        tile_size_bytes: 2,
        ..FrameHeader::default()
    };
    let tg = av1w::tile_group(&seq, &h, None, 0, &av1w::tiles(4, 10, 0x40));
    let obus = |tg: Vec<u8>| {
        vec![
            av1w::sequence_header(&seq).data,
            av1w::frame_header(&seq, &h, None).data,
            tg,
        ]
    };
    assert_eq!(parse_obus(&obus(tg.data.clone())), Ok(()));
    // The first tile's size field (just before its data) past the group: upstream subtracted it
    // from the bytes left (an overflow, or a wrapped size later unwrapped).
    let at = tg.offsets.get("tile_data").unwrap() / 8 - 2;
    for size in [[0xff, 0xff], [44, 0], [40, 0]] {
        let mut bad = tg.data.clone();
        bad[at..at + 2].copy_from_slice(&size);
        let r = parse_obus(&obus(bad));
        assert!(matches!(&r, Err(e) if e != "panic"), "{size:?}: {r:?}");
    }
}

#[test]
fn operating_point_without_spatial_layer_refused() {
    // Upstream's `highest_operating_point` took `FloorLog2(idc >> 8)`, which asserts on 0: an
    // operating point 0 that names temporal layers but no spatial layer (fuzzing's third find).
    let seq = |idc| {
        let s = SeqHeader {
            operating_points: vec![OperatingPoint { idc, level: 5 }],
            ..SeqHeader::default()
        };
        av1w::sequence_header(&s).data
    };
    let mut p = Parser::default();
    assert!(matches!(
        parse(&mut p, &seq(0x101)),
        Ok(ParsedObu::SequenceHeader(_))
    ));
    assert_eq!(p.highest_operating_point(), Some(0));
    for idc in [0x001, 0x0ff] {
        let r = catch_unwind(|| {
            let mut p = Parser::default();
            parse(&mut p, &seq(idc)).map(|_| p.highest_operating_point())
        });
        assert!(matches!(r, Ok(Err(_))), "{idc:#x}: {r:?}");
    }
}

/// The fuzz target's committed input `name` (`fuzz/regressions/stateless_av1/`) through one
/// parser, OBU by OBU (split by their own framing: header, extension, `leb128` size).
fn parse_regression(name: &str) -> Result<(), String> {
    let path = format!(
        "{}/fuzz/regressions/stateless_av1/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let input = std::fs::read(path).unwrap();
    let (_, units) = fin_codecs::testing::fuzz::split(&input);
    let mut obus = Vec::new();
    for u in units {
        let mut at = 0;
        while at < u.len() {
            let ext = usize::from(u[at] & 0x04 != 0);
            let (mut size, mut n) = (0usize, 0);
            while let Some(&b) = u.get(at + 1 + ext + n) {
                size |= usize::from(b & 0x7f) << (7 * n);
                n += 1;
                if b & 0x80 == 0 || n == 8 {
                    break;
                }
            }
            let end = (at + 1 + ext + n).saturating_add(size).min(u.len());
            obus.push(u[at..end].to_vec());
            at = end;
        }
    }
    parse_obus(&obus)
}

#[test]
fn frame_size_from_empty_reference_refused() {
    // An inter frame whose `found_ref` names a slot no frame filled took its size, 0 × 0, and
    // the tile info divided by its 0 superblock columns.
    let r = parse_regression("frame-size-from-empty-reference");
    assert!(
        matches!(&r, Err(e) if e.contains("empty reference")),
        "{r:?}"
    );
}

#[test]
fn warp_shear_products_in_64_bits() {
    // A frame's global motion parameters whose shear products overflowed upstream's i32
    // arithmetic in `setup_shear`; computed in 64 bits the frame parses on.
    let r = parse_regression("warp-shear-product-overflow");
    assert!(
        r.as_ref().is_ok() || r.as_ref().is_err_and(|e| e != "panic"),
        "{r:?}"
    );
}

#[test]
fn frame_obu_shorter_than_its_header_refused() {
    // A frame header OBU leaves its frame pending; a frame OBU then reuses that header, and
    // upstream sliced its own (empty) payload at the header's length.
    let seq = SeqHeader::default();
    let obus = [
        av1w::sequence_header(&seq).data,
        av1w::frame_header(&seq, &FrameHeader::default(), None).data,
        vec![0x32, 0x00],
    ];
    let r = parse_obus(&obus);
    assert!(matches!(&r, Err(e) if e != "panic"), "{r:?}");
    // The header alone, and a whole frame OBU, still parse.
    assert_eq!(parse_obus(&obus[..2]), Ok(()));
    let frame = av1w::frame(
        &seq,
        &FrameHeader::default(),
        None,
        &av1w::tiles(1, 16, 0x70),
    )
    .data;
    assert_eq!(parse_obus(&[obus[0].clone(), frame]), Ok(()));
}

/// A 64 × 64 VP9 profile 0 key frame's uncompressed header with segmentation on and segment 0's
/// four features set: alt-Q 200, alt-LF −40, reference frame 3, skip (no value bits).
fn vp9_segmented_key_frame() -> Vec<u8> {
    let mut b = Bits::default();
    b.put(2, 2).put(0, 1).put(0, 1); // frame_marker, profile 0
    b.put(0, 1).put(0, 1).put(1, 1).put(0, 1); // not show-existing, key frame, shown, no error resilience
    b.put(0x49_83_42, 24); // frame_sync_code
    b.put(1, 3).put(0, 1); // BT.601, studio range
    b.put(63, 16).put(63, 16).put(0, 1); // 64 × 64, render size the same
    b.put(0, 1).put(0, 1).put(0, 2); // refresh_frame_context, frame_parallel, frame_context_idx
    b.put(10, 6).put(0, 3).put(0, 1); // loop filter level, sharpness, no deltas
    b.put(60, 8).put(0, 1).put(0, 1).put(0, 1); // base_q_idx, no delta_q
    b.put(1, 1).put(0, 1).put(1, 1).put(1, 1); // segmentation on, no map update, data, absolute
    b.put(1, 1).put(200, 8).put(0, 1); // segment 0 alt-Q: 200, positive
    b.put(1, 1).put(40, 6).put(1, 1); // alt-LF: 40, negative
    b.put(1, 1).put(3, 2); // reference frame 3 (unsigned)
    b.put(1, 1); // skip: no value bits
    for _ in 1..8 {
        b.put(0, 4); // segments 1–7: no features
    }
    b.put(0, 1); // tile_rows_log2 (one 64-wide tile column: no column bits)
    b.put(1, 16); // header_size_in_bytes
    let mut out = b.out;
    out.extend([0u8; 4]); // the "compressed header"; the last byte is no superframe marker
    out
}

#[test]
fn vp9_segmentation_feature_values_unsigned() {
    // VP9 6.2.11: feature_value is f(bits), then a sign bit for the signed features. Upstream
    // read it as a two's complement value (200 → −56, 40 → −24, 3 → −1) and underflowed on the
    // skip feature's zero bits.
    let data = vp9_segmented_key_frame();
    let r = catch_unwind(|| {
        Vp9Parser::default()
            .parse_chunk(&data)
            .map(|f| f[0].header.clone())
    });
    let header = r.expect("no panic").expect("parses");
    let seg = &header.seg;
    assert!(seg.enabled && seg.update_data && seg.abs_or_delta_update);
    assert_eq!(seg.feature_enabled[0], [true, true, true, true]);
    assert_eq!(seg.feature_data[0], [200, -40, 3, 0]);
    assert!(seg.feature_enabled[1..].iter().all(|f| *f == [false; 4]));
}

/// Parses `obus` in order, as a decoder does: the reference update after each show-existing
/// frame and each frame OBU. Every frame header, in order.
fn parse_with_updates(obus: &[Vec<u8>]) -> Result<Vec<FrameHeaderObu>, String> {
    let mut p = Parser::default();
    let mut out = Vec::new();
    for o in obus {
        let header = match parse(&mut p, o)? {
            ParsedObu::FrameHeader(h) if h.show_existing_frame => h,
            ParsedObu::Frame(f) => f.header,
            _ => continue,
        };
        p.ref_frame_update(&header)?;
        out.push(header);
    }
    Ok(out)
}

#[test]
fn show_existing_key_loads_order_hint() {
    // Order hints of 3 bits. A shown key frame (hint 0), a hidden forward key frame K (hint 4,
    // slot 1), K shown by show-existing (every slot becomes K, AV1 7.21: OrderHint =
    // RefOrderHint[1]), a hidden inter frame A (hint 6, from slot 0, into slot 1), then an inter
    // frame B (hint 5, LAST from slot 0, the others from slot 1) with compound references.
    // Upstream never loaded the order hint: every slot took 0.
    let seq = SeqHeader {
        order_hint_bits: 3,
        ..SeqHeader::default()
    };
    let frame = |h: &FrameHeader| av1w::frame(&seq, h, None, &av1w::tiles(1, 8, 0x30)).data;
    let k = FrameHeader {
        show_frame: false,
        showable_frame: true,
        refresh: 0b10,
        order_hint: 4,
        ..FrameHeader::default()
    };
    let show = FrameHeader {
        show_existing: Some(1),
        ..FrameHeader::default()
    };
    let a = FrameHeader {
        kind: FrameKind::Inter,
        show_frame: false,
        showable_frame: true,
        refresh: 0b10,
        order_hint: 6,
        ..FrameHeader::default()
    };
    // Skip mode (AV1 5.9.22): slot 0 (hint 4) is forward of 5, slot 1 (hint 6) backward; with
    // slot 0 at 0, both are backward in 3 bits (0 − 5 ≡ +3) and the bit is not coded.
    let b = FrameHeader {
        kind: FrameKind::Inter,
        refresh: 0,
        order_hint: 5,
        ref_frame_idx: [0, 1, 1, 1, 1, 1, 1],
        reference_select: true,
        skip_mode_present: Some(true),
        ..FrameHeader::default()
    };
    let obus = [
        av1w::sequence_header(&seq).data,
        frame(&FrameHeader::default()),
        frame(&k),
        av1w::frame_header(&seq, &show, None).data,
        frame(&a),
        frame(&b),
    ];
    let r = catch_unwind(|| parse_with_updates(&obus[..5]));
    let headers = r.expect("no panic").expect("parses");
    let shown = &headers[2];
    assert!(shown.show_existing_frame && shown.frame_type == FrameType::KeyFrame);
    assert_eq!(
        shown.order_hint, 4,
        "the show-existing key frame loads slot 1's hint"
    );
    // A's references are all slot 0: OrderHints[LAST … ALTREF] = RefOrderHint[0].
    assert_eq!(
        headers[3].order_hints[1..],
        [4; 7],
        "every slot holds K's hint"
    );
    let headers = parse_with_updates(&obus).expect("B parses");
    let b = &headers[4];
    assert_eq!(b.order_hints[1..], [4, 6, 6, 6, 6, 6, 6]);
    assert!(b.skip_mode_present, "skip mode allowed and coded");
    assert_eq!(
        b.skip_mode_frame,
        [1, 2],
        "LAST (forward) and LAST2 (backward)"
    );
}

/// A reduced still-picture sequence header of `width` × `height`, 8-bit 4:2:0, no film grain.
fn still_sequence_header(width: u32, height: u32) -> Vec<u8> {
    let bits = |v: u32| 32 - v.leading_zeros() as usize;
    let (wb, hb) = (bits(width - 1), bits(height - 1));
    let mut b = Bits::default();
    b.put(0, 3).put(1, 1).put(1, 1).put(0, 5); // profile 0, still, reduced, level 0
    b.put(wb as u32 - 1, 4).put(hb as u32 - 1, 4);
    b.put(width - 1, wb).put(height - 1, hb);
    b.put(0, 3).put(0, 3); // superblocks 64 × 64, no intra tools; no superres, CDEF, restoration
    b.put(0, 4).put(0, 2).put(0, 1); // colour config
    b.put(0, 1); // film_grain_params_present
    obu(1, &b.trailing())
}

/// The still picture's frame header with non-uniform tiles of one superblock each: `cols` ×
/// `rows` of them (the frame is `cols` × `rows` superblocks).
fn one_superblock_tiles(cols: u32, rows: u32) -> Vec<u8> {
    // `ns(n)` of 0 is FloorLog2(n) zero bits.
    let ns0 = |b: &mut Bits, n: u32| {
        b.put(0, 31 - n.leading_zeros() as usize);
    };
    let mut b = Bits::default();
    b.put(0, 1).put(0, 1).put(0, 1); // disable_cdf_update, screen content tools, render size
    b.put(0, 1); // uniform_tile_spacing_flag
    for i in 0..cols {
        ns0(&mut b, (cols - i).min(64)); // width_in_sbs_minus_1 (MAX_TILE_WIDTH: 64)
    }
    let tiles_log2 = |n: u32| 32 - (n - 1).leading_zeros() as usize;
    // maxTileHeightSb (AV1 5.9.15): the area over the widest tile (1), less with minLog2Tiles.
    let min_cols_log2 = tiles_log2(cols.div_ceil(64).max(1));
    let area = (cols * rows)
        >> if min_cols_log2 > 0 {
            min_cols_log2 + 1
        } else {
            0
        };
    for i in 0..rows {
        ns0(&mut b, (rows - i).min(area.max(1)));
    }
    let log2 = tiles_log2(cols) + tiles_log2(rows);
    if log2 > 0 {
        b.put(0, log2).put(3, 2); // context_update_tile_id, tile_size_bytes_minus_1
    }
    b.put(100, 8).put(0, 1).put(0, 1).put(0, 1).put(0, 1); // base_q_idx, deltas, no qmatrix
    b.put(0, 1).put(0, 1); // segmentation_enabled, delta_q_present
    b.put(0, 6).put(0, 6).put(0, 3).put(0, 1); // loop filter levels, sharpness, no deltas
    b.put(0, 1).put(0, 1); // tx_mode_select, reduced_tx_set
    obu(3, &b.trailing())
}

/// The raw input of [`non_uniform_tiles_past_64_refused`]: a temporal unit of 65 one-superblock
/// tile columns, as a fuzz input (`fuzz/regressions/stateless_av1/`).
fn sixty_five_tile_columns() -> Vec<u8> {
    let mut unit = vec![0x12, 0x00];
    unit.extend(still_sequence_header(65 * 64, 64));
    unit.extend(one_superblock_tiles(65, 1));
    fin_codecs::testing::fuzz::join(0, &[unit])
}

#[test]
fn non_uniform_tiles_past_64_refused() {
    // AV1 5.9.15: non-uniform spacing reads one width per tile column while `i < MAX_TILE_COLS`
    // (and heights while `i < MAX_TILE_ROWS`). Upstream read on and indexed its 64-entry arrays
    // past their end: a frame wider (or taller) than 64 superblocks, one superblock a tile.
    let tiles = |cols: u32, rows: u32| {
        catch_unwind(|| -> Result<(u32, u32), String> {
            let mut p = Parser::default();
            parse(&mut p, &still_sequence_header(cols * 64, rows * 64))?;
            match parse(&mut p, &one_superblock_tiles(cols, rows))? {
                ParsedObu::FrameHeader(h) => Ok((h.tile_info.tile_cols, h.tile_info.tile_rows)),
                _ => Err("not a frame header".into()),
            }
        })
    };
    assert!(
        matches!(tiles(64, 1), Ok(Ok((64, 1)))),
        "{:?}",
        tiles(64, 1)
    );
    assert!(
        matches!(tiles(1, 64), Ok(Ok((1, 64)))),
        "{:?}",
        tiles(1, 64)
    );
    assert!(matches!(tiles(3, 5), Ok(Ok((3, 5)))), "{:?}", tiles(3, 5));
    for (cols, rows) in [(65, 1), (1, 65), (80, 2)] {
        let r = tiles(cols, rows);
        assert!(matches!(r, Ok(Err(_))), "{cols} × {rows}: {r:?}");
    }
    // The same input is a fuzz regression seed, through the decoder's own path.
    let path = format!(
        "{}/fuzz/regressions/stateless_av1/non-uniform-tiles-past-64-columns",
        env!("CARGO_MANIFEST_DIR")
    );
    assert_eq!(std::fs::read(path).unwrap(), sixty_five_tile_columns());
    let r = parse_regression("non-uniform-tiles-past-64-columns");
    assert!(matches!(&r, Err(e) if e != "panic"), "{r:?}");
}

/// Sets `n` bits at bit `at` of `data` to `v` (MSB first).
fn set_bits(data: &mut [u8], at: usize, n: usize, v: u32) {
    for i in 0..n {
        let (byte, bit) = ((at + i) / 8, 7 - (at + i) % 8);
        let one = (v >> (n - 1 - i)) & 1 == 1;
        data[byte] = (data[byte] & !(1 << bit)) | (u8::from(one) << bit);
    }
}

#[test]
fn tile_group_range_outside_the_frame_refused() {
    // Three tile columns (192 wide, `tile_cols_log2` 2): `tg_start` and `tg_end` take 2 bits,
    // so a range can name tile 3, past NumTiles (AV1 6.10.1), or run backwards.
    let seq = SeqHeader {
        width: 192,
        ..SeqHeader::default()
    };
    let h = FrameHeader {
        tile_cols_log2: 2,
        tile_size_bytes: 2,
        ..FrameHeader::default()
    };
    assert_eq!(h.tiles(&seq).count(), 3);
    let tg = av1w::tile_group(&seq, &h, None, 1, &av1w::tiles(2, 6, 0x20));
    let obus = |tg: Vec<u8>| {
        vec![
            av1w::sequence_header(&seq).data,
            av1w::frame_header(&seq, &h, None).data,
            tg,
        ]
    };
    let at = |name| tg.offsets.get(name).unwrap();
    // Tiles 1–2 of 3 (tile 0 is missing, which only the machine checks).
    assert_eq!(parse_obus(&obus(tg.data.clone())), Ok(()));
    for (start, end, what) in [(2, 1, "tg_start > tg_end"), (1, 3, "tg_end >= NumTiles")] {
        let mut bad = tg.data.clone();
        set_bits(&mut bad, at("tg_start"), 2, start);
        set_bits(&mut bad, at("tg_end"), 2, end);
        let r = parse_obus(&obus(bad));
        assert!(
            matches!(&r, Err(e) if e.contains("outside the frame's tiles")),
            "{what}: {r:?}"
        );
    }
}

/// AV1 7.11.3.6 `setupShear`'s `warpValid` for parameters whose `warpParams[2]` is
/// `1 << WARPEDMODEL_PREC_BITS` (`resolve_divisor` gives `divShift` 30, `divFactor` 16384).
fn spec_warp_valid(p: [i32; 6]) -> bool {
    assert_eq!(p[2], 1 << 16);
    let round2signed = |x: i64, n: u32| {
        if x >= 0 {
            (x + (1 << (n - 1))) >> n
        } else {
            -((-x + (1 << (n - 1))) >> n)
        }
    };
    let (div_shift, div_factor) = (30, 16384i64);
    let clip = |x: i64| x.clamp(-32768, 32767);
    let alpha0 = clip(i64::from(p[2]) - (1 << 16));
    let beta0 = clip(i64::from(p[3]));
    let gamma0 = clip(round2signed(
        (i64::from(p[4]) << 16) * div_factor,
        div_shift,
    ));
    let w = i64::from(p[3]) * i64::from(p[4]);
    let delta0 = clip(i64::from(p[5]) - round2signed(w * div_factor, div_shift) - (1 << 16));
    let reduce = |x: i64| round2signed(x, 6) << 6;
    let (alpha, beta, gamma, delta) = (
        reduce(alpha0),
        reduce(beta0),
        reduce(gamma0),
        reduce(delta0),
    );
    4 * alpha.abs() + 7 * beta.abs() < 1 << 16 && 4 * gamma.abs() + 4 * delta.abs() < 1 << 16
}

/// Coded warp models (parameters 2–5 in steps of 2 about their defaults, at most 8192 away;
/// translations in steps of 1024, or 8192 alone).
fn warp_models() -> [GlobalMotion; 6] {
    let one = 1 << 16;
    [
        GlobalMotion::Affine([0, 0, one, 8192, 8192, one - 8192]),
        GlobalMotion::Affine([1024, -2048, one, -600, 900, one + 1000]),
        GlobalMotion::RotZoom([1024, 2048, one, 4000]),
        GlobalMotion::Affine([0, 0, one, 8000, -8192, one + 8192]),
        GlobalMotion::Translation([8192, -16384]),
        GlobalMotion::Affine([0, 0, one, -8192, -8192, one - 8192]),
    ]
}

/// The inter frame header of a stream whose LAST and ALTREF have warp model `m` (no primary
/// reference frame: the previous parameters are the defaults).
fn global_motion_frame(m: GlobalMotion) -> FrameHeaderObu {
    let seq = SeqHeader::default();
    let h = FrameHeader {
        kind: FrameKind::Inter,
        global_motion: [Some(m), None, None, None, None, None, Some(m)],
        ..FrameHeader::default()
    };
    let obus = [
        av1w::sequence_header(&seq).data,
        av1w::frame(&seq, &FrameHeader::default(), None, &av1w::tiles(1, 8, 1)).data,
        av1w::frame(&seq, &h, None, &av1w::tiles(1, 8, 2)).data,
    ];
    let r = catch_unwind(|| parse_with_updates(&obus));
    let mut headers = r.expect("no panic").expect("parses");
    headers.remove(1)
}

#[test]
fn global_motion_params_read_back() {
    // Upstream's `decode_subexp` dropped `+ mk` from its last branch, and its default previous
    // parameters left ALTREF's and parameter 5 at 0: written parameters read back otherwise.
    for m in warp_models() {
        let gm = global_motion_frame(m).global_motion_params;
        for r in [1, 7] {
            assert_eq!(gm.gm_params[r], m.params(), "{m:?}, reference {r}");
        }
    }
}

#[test]
fn warp_shear_matches_the_spec() {
    // Patch 9 changes valid streams too: upstream truncated gamma's product to i32 before
    // rounding (8192 << 16 × 16384 = 2^43 became 0, a valid shear) and multiplied the delta
    // product in i32. The parser's `warp_valid` against the spec's for coded parameter sets.
    // (Gamma's clamp, −32768 where upstream had −32678, is out of reach of coded parameters:
    // |gamma0| stays below 9400.)
    let mut valid = Vec::new();
    for m in warp_models() {
        let gm = global_motion_frame(m).global_motion_params;
        for r in [1, 7] {
            assert_eq!(gm.warp_valid[r], spec_warp_valid(m.params()), "{m:?}");
        }
        valid.push(gm.warp_valid[1]);
    }
    // The truncated gamma made the first, fourth and last valid (gamma 0).
    assert_eq!(valid, [false, true, true, false, true, false]);
}

#[test]
fn frame_id_difference_below_zero_refused() {
    // Patch 14: frame headers with frame ids where the previous id is at or past
    // `(1 << idLen) + current_frame_id` (the `dxva_fill` fuzz target's input, a regression seed
    // of `dxva_fill` and `stateless_av1`). Upstream's `u32` difference went below zero: a panic
    // here (overflow checks), a wrapped, accepted difference in release builds. The fuzz bodies
    // assert no parser panic is caught.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fuzz/regressions");
    for target in ["dxva_fill", "stateless_av1"] {
        let input = std::fs::read(dir.join(target).join("frame-id-difference-below-zero")).unwrap();
        fin_codecs::testing::fuzz::run_av1(&input);
        fin_codecs::testing::fuzz::run_dxva(&input);
    }
}
