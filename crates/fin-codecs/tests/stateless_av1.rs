//! The stateless AV1 machine (6B-2 Task 7) over a spying [`RecordingBackend`]: SVT-AV1 clips
//! encoded here from `fin-media::testing` frame-id patterns (8- and 10-bit, film grain on),
//! and structural streams written with `av1w` for what SVT-AV1 never emits; then `av1w` itself.

use std::time::Duration;

use cros_codecs::codec::av1::parser::{
    BitDepth, FrameHeaderObu, FrameType, ObuAction, ParsedObu, Parser, Profile, SequenceHeaderObu,
    Tile,
};
use fin_codecs::fixture::{ClipSpec, SvtKnobs, av1_packets, av1_packets_with, pattern_frame};
use fin_codecs::stateless::av1::Av1Machine;
use fin_codecs::stateless::{
    Call, Codec, CodecPicture, Limits, PictureDesc, RecordingBackend, StatelessBackend,
    StatelessDecoder, SurfaceFormat, SurfaceId, Unit, check_unit,
};
use fin_codecs::testing::av1_streams::{self, REUSE_SEED, TILE_GROUPS};
use fin_codecs::testing::av1w::{
    self, FrameHeader, FrameKind, Grain, GrainParams, Layer, OperatingPoint, PRIMARY_REF_NONE,
    SeqHeader, read_bits,
};
use fin_codecs::{DecodedFrame, LocalDecoder, RawFrame};
use fin_core::CoreError;
use fin_media::{PixelFormat, Size};

const DEADLINE: Duration = Duration::from_secs(1);

/// One picture the machine began.
#[derive(Debug, Clone)]
struct Pic {
    target: SurfaceId,
    coded: (u32, u32),
    bit_depth: u8,
    seq: SequenceHeaderObu,
    header: FrameHeaderObu,
    refs: [Option<SurfaceId>; 8],
    ref_sizes: [(u32, u32); 8],
}

/// A [`RecordingBackend`] that also keeps each picture's AV1 payload and each submission.
#[derive(Default)]
struct Spy {
    rec: RecordingBackend,
    pics: Vec<Pic>,
    /// Each tile group: its bytes and tiles.
    groups: Vec<(Vec<u8>, Vec<Tile>)>,
    /// `begin_picture` or `end_picture` of this picture (from 0, in decode order) fails.
    fail_begin: Option<usize>,
    fail_end: Option<usize>,
    begun: usize,
    ended: usize,
}

/// The error a [`Spy`] injects.
fn injected() -> CoreError {
    CoreError::new("DECODE_FAILED", "injected")
}

impl StatelessBackend for Spy {
    fn alloc_surfaces(
        &mut self,
        format: SurfaceFormat,
        size: (u32, u32),
        count: usize,
    ) -> Result<Vec<SurfaceId>, CoreError> {
        self.rec.alloc_surfaces(format, size, count)
    }

    fn begin_picture(&mut self, pic: &PictureDesc<'_>) -> Result<(), CoreError> {
        let CodecPicture::Av1 {
            seq,
            frame,
            refs,
            ref_sizes,
        } = pic.codec
        else {
            panic!("an AV1 machine passed a VP9 picture");
        };
        self.begun += 1;
        if self.fail_begin == Some(self.begun - 1) {
            return Err(injected());
        }
        self.pics.push(Pic {
            target: pic.target,
            coded: pic.coded,
            bit_depth: pic.bit_depth,
            seq: seq.clone(),
            header: frame.clone(),
            refs,
            ref_sizes,
        });
        self.rec.begin_picture(pic)
    }

    fn submit(&mut self, unit: &Unit<'_>) -> Result<(), CoreError> {
        if let Unit::Av1 { data, tiles } = unit {
            self.groups.push((data.to_vec(), tiles.to_vec()));
        }
        self.rec.submit(unit)
    }

    fn end_picture(&mut self) -> Result<(), CoreError> {
        self.ended += 1;
        let r = self.rec.end_picture();
        match self.fail_end == Some(self.ended - 1) {
            true => Err(injected()),
            false => r,
        }
    }

    fn download(&mut self, s: SurfaceId, deadline: Duration) -> Result<DecodedFrame, CoreError> {
        self.rec.download(s, deadline)
    }

    fn backend(&self) -> fin_codecs::BackendId {
        self.rec.backend()
    }
}

type Decoder = StatelessDecoder<Av1Machine, Spy>;

fn decoder() -> Decoder {
    StatelessDecoder::new(Av1Machine::new, Spy::default(), Limits::default(), DEADLINE)
}

/// Sends each unit with its pts and collects every frame; the first error stops it.
fn run(d: &mut Decoder, units: &[(Vec<u8>, i64)]) -> (Vec<DecodedFrame>, Option<CoreError>) {
    let mut out = Vec::new();
    for (u, pts) in units {
        if let Err(e) = d.send(u, *pts) {
            return (out, Some(e));
        }
        while let Some(f) = d.receive().unwrap() {
            out.push(f);
        }
    }
    d.finish().unwrap();
    while let Some(f) = d.receive().unwrap() {
        out.push(f);
    }
    (out, None)
}

/// Units numbered 0, 1, … as pts.
fn numbered(units: Vec<Vec<u8>>) -> Vec<(Vec<u8>, i64)> {
    units.into_iter().zip(0..).collect()
}

fn decode_ok(units: Vec<(Vec<u8>, i64)>) -> (Decoder, Vec<DecodedFrame>) {
    let mut d = decoder();
    let (out, err) = run(&mut d, &units);
    assert!(err.is_none(), "{err:?}");
    (d, out)
}

fn packets(spec: &ClipSpec, knobs: SvtKnobs) -> Vec<(Vec<u8>, i64)> {
    let p = av1_packets(spec, knobs).unwrap();
    p.into_iter().map(|p| (p.data, p.pts)).collect()
}

/// A clip with a mini-GOP's hidden frames and show-existing frames (SVT-AV1's default
/// hierarchy at preset 10).
fn clip_spec(frames: u32) -> ClipSpec {
    ClipSpec {
        frames,
        size: Size::new(128, 96),
        keyint: 40,
        ..ClipSpec::default()
    }
}

/// Every frame header of `units` in order (show-existing ones too), parsed by a parser of the
/// test's own, which runs the reference update after each frame as a decoder does.
fn parse_units(units: &[Vec<u8>]) -> Result<Vec<FrameHeaderObu>, String> {
    let mut p = Parser::default();
    let mut out = Vec::new();
    let mut open: Option<(FrameHeaderObu, u32)> = None;
    for u in units {
        let mut at = 0;
        while at < u.len() {
            let obu = match p.read_obu(&u[at..])? {
                ObuAction::Drop(_) => {
                    // The parser's count stops after the size field: skip the whole OBU.
                    at += whole_obu(&u[at..]);
                    continue;
                }
                ObuAction::Process(o) => o,
            };
            at += obu.bytes_used;
            let (header, group) = match p.parse_obu(obu)? {
                ParsedObu::FrameHeader(h) => (Some(h), None),
                ParsedObu::TileGroup(g) => (None, Some(g)),
                ParsedObu::Frame(f) => (Some(f.header), Some(f.tile_group)),
                _ => (None, None),
            };
            if let Some(h) = header {
                if h.show_existing_frame {
                    p.ref_frame_update(&h)?;
                    out.push(h);
                } else if open.is_none() {
                    let tiles = h.tile_info.tile_cols * h.tile_info.tile_rows;
                    open = Some((h, tiles));
                }
            }
            if let Some(g) = group {
                let (h, tiles) = open.as_ref().ok_or("a tile group without a header")?;
                if g.tg_end + 1 == *tiles {
                    p.ref_frame_update(h)?;
                    out.push(open.take().unwrap().0);
                }
            }
        }
    }
    Ok(out)
}

/// The length of the OBU at the start of `data` (header, extension, `leb128` size, payload).
fn whole_obu(data: &[u8]) -> usize {
    let mut at = 1 + usize::from(data[0] & 0x04 != 0);
    let (mut size, mut shift) = (0usize, 0);
    loop {
        let b = data[at];
        at += 1;
        size |= usize::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return at + size;
        }
        shift += 7;
    }
}

fn units_of(units: &[(Vec<u8>, i64)]) -> Vec<Vec<u8>> {
    units.iter().map(|(u, _)| u.clone()).collect()
}

/// The decode behind each output frame (the recording backend's first luma byte).
fn pictures(out: &[DecodedFrame]) -> Vec<u8> {
    out.iter().map(|f| f.planes[0].data[0]).collect()
}

fn pts(out: &[DecodedFrame]) -> Vec<i64> {
    out.iter().map(|f| f.pts).collect()
}

/// Walks the parsed headers against the pictures the machine began: the same headers, the
/// reference map a decoder keeps (AV1 7.20, 7.21) as `refs` and `ref_sizes`.
fn check_reference_map(headers: &[FrameHeaderObu], pics: &[Pic]) {
    let mut map: [Option<(SurfaceId, (u32, u32))>; 8] = [None; 8];
    let mut next = pics.iter();
    for h in headers {
        if h.show_existing_frame {
            if h.frame_type == FrameType::KeyFrame {
                map = [map[h.frame_to_show_map_idx as usize]; 8];
            }
            continue;
        }
        let pic = next.next().expect("a picture for every decoded header");
        assert_eq!(&pic.header, h, "the machine passes the parsed header");
        assert_eq!(pic.refs, map.map(|s| s.map(|(id, _)| id)));
        for (i, s) in map.iter().enumerate() {
            if let Some((_, size)) = s {
                assert_eq!(pic.ref_sizes[i], *size, "slot {i}'s size");
            }
        }
        if !h.frame_is_intra {
            for &i in &h.ref_frame_idx {
                assert!(pic.refs[i as usize].is_some(), "slot {i} is referenced");
            }
        }
        for (i, slot) in map.iter_mut().enumerate() {
            if h.refresh_frame_flags >> i & 1 == 1 {
                *slot = Some((pic.target, pic.coded));
            }
        }
    }
    assert!(next.next().is_none(), "no picture past the headers");
}

// --- SVT-AV1 clips ---

#[test]
fn reference_map_follows_refresh() {
    let units = packets(&clip_spec(48), SvtKnobs::default());
    let headers = parse_units(&units_of(&units)).unwrap();
    let (d, out) = decode_ok(units);
    let pics = &d.backend_ref().pics;
    check_reference_map(&headers, pics);
    assert_eq!(out.len(), 48);
    assert!(
        pics.iter().any(|p| !p.header.frame_is_intra),
        "inter frames"
    );
    assert!(
        pics.iter()
            .any(|p| !matches!(p.header.refresh_frame_flags, 0 | 0xff)),
        "partial refreshes"
    );
}

#[test]
fn output_order_equals_frame_ids() {
    let units = packets(&clip_spec(48), SvtKnobs::default());
    let headers = parse_units(&units_of(&units)).unwrap();
    assert!(
        headers
            .iter()
            .any(|h| !h.show_existing_frame && !h.show_frame),
        "hidden frames"
    );
    assert!(
        headers.iter().any(|h| h.show_existing_frame),
        "show-existing frames"
    );
    let (_, out) = decode_ok(units);
    assert_eq!(pts(&out), (0..48).collect::<Vec<_>>());
}

/// Pattern frame `i` with value noise SVT-AV1's grain estimator can model.
fn noisy(spec: &ClipSpec, i: u32) -> RawFrame {
    let mut f = pattern_frame(spec, i);
    let mut r = u64::from(i).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    for b in f.planes[0].data.iter_mut() {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        *b = (i32::from(*b) + (r % 25) as i32 - 12).clamp(16, 235) as u8;
    }
    f
}

#[test]
fn film_grain_params_passed() {
    let spec = clip_spec(24);
    let knobs = SvtKnobs {
        film_grain: 20,
        ..SvtKnobs::default()
    };
    let p = av1_packets_with(&spec, knobs, |i| noisy(&spec, i)).unwrap();
    let units: Vec<_> = p.into_iter().map(|p| (p.data, p.pts)).collect();
    let headers = parse_units(&units_of(&units)).unwrap();
    let (d, out) = decode_ok(units);
    let pics = &d.backend_ref().pics;
    assert!(pics[0].seq.film_grain_params_present);
    check_reference_map(&headers, pics);
    let grained = pics
        .iter()
        .filter(|p| p.header.film_grain_params.apply_grain)
        .filter(|p| p.header.film_grain_params.num_y_points > 0)
        .count();
    assert!(grained > 0, "SVT-AV1 signalled grain on some frame");
    assert_eq!(out.len(), 24);
}

#[test]
fn ten_bit_accepted() {
    let knobs = SvtKnobs {
        ten_bit: true,
        ..SvtKnobs::default()
    };
    let units = packets(&clip_spec(20), knobs);
    let (d, out) = decode_ok(units);
    let b = d.backend_ref();
    assert!(b.pics.iter().all(|p| p.bit_depth == 10));
    assert!(b.pics.iter().all(|p| p.seq.bit_depth == BitDepth::Depth10));
    assert!(
        b.rec
            .calls
            .iter()
            .all(|c| !matches!(c, Call::Alloc { format, .. } if *format != SurfaceFormat::P010))
    );
    assert_eq!(out.len(), 20);
    assert!(out.iter().all(|f| f.format == PixelFormat::P010));
    assert_eq!(pts(&out), (0..20).collect::<Vec<_>>());
}

// --- builder streams ---

#[test]
fn show_existing_key_refreshes() {
    let (d, out) = decode_ok(numbered(av1_streams::show_existing_key().units));
    // Pictures in decode order: K0 0, K1 1, I2 2, I3 3.
    assert_eq!(pictures(&out), [0, 2, 1, 3]);
    assert_eq!(pts(&out), [0, 1, 2, 3]);
    let pics = &d.backend_ref().pics;
    let (k0, k1) = (pics[0].target, pics[1].target);
    let mut before = [Some(k0); 8];
    before[1] = Some(k1);
    assert_eq!(pics[2].refs, before, "I2 sees K0 and the hidden K1");
    assert_eq!(
        pics[3].refs,
        [Some(k1); 8],
        "showing key frame K1 refreshed every slot"
    );
}

#[test]
fn tile_groups_submitted_in_order() {
    let (d, out) = decode_ok(numbered(av1_streams::tile_groups(false).units));
    assert_eq!(out.len(), 2);
    let groups = &d.backend_ref().groups;
    assert_eq!(groups.len(), 4, "two tile groups a frame");
    for (k, (data, tiles)) in groups.iter().enumerate() {
        let (start, n) = TILE_GROUPS[k % 2];
        assert_eq!(tiles.len() as u32, n);
        for (j, t) in tiles.iter().enumerate() {
            let i = start as usize + j;
            assert_eq!(t.tile_col as usize, i);
            let at = t.tile_offset as usize;
            let bytes = &data[at..at + t.tile_size as usize];
            assert_eq!(
                bytes,
                vec![0x50 + i as u8; 10 + i],
                "tile {i} at its offset"
            );
        }
    }
    let calls = &d.backend_ref().rec.calls;
    let order: Vec<_> = (calls.iter())
        .filter(|c| !matches!(c, Call::Alloc { .. } | Call::Download { .. }))
        .map(|c| match c {
            Call::Begin { .. } => 'B',
            Call::Submit { .. } => 'S',
            _ => 'E',
        })
        .collect();
    assert_eq!(order, ['B', 'S', 'S', 'E', 'B', 'S', 'S', 'E']);

    let mut d = decoder();
    let (out, err) = run(&mut d, &numbered(av1_streams::tile_groups(true).units));
    assert_eq!(out.len(), 1);
    let e = err.expect("tile groups out of order are refused");
    assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}");
    assert_eq!(
        d.backend_ref().groups.len(),
        2,
        "the second frame's groups are not submitted"
    );
}

#[test]
fn operating_point_0_only() {
    let (d, out) = decode_ok(numbered(av1_streams::two_operating_points().units));
    assert_eq!(
        pts(&out),
        [0, 2],
        "the temporal layer 1 frame is not in operating point 0"
    );
    let pics = &d.backend_ref().pics;
    assert_eq!(pics.len(), 2);
    assert_eq!(pics[1].refs, [Some(pics[0].target); 8]);
}

#[test]
fn high_profile_refused() {
    for (profile, mono, reason) in [
        (1, false, "profile"),
        (2, false, "profile"),
        (0, true, "chroma"),
    ] {
        let mut d = decoder();
        let (out, err) = run(
            &mut d,
            &numbered(av1_streams::other_format(profile, mono).units),
        );
        let e = err.expect("refused");
        assert_eq!(e.code, "CODEC_UNAVAILABLE", "{e:?}");
        assert_eq!(e.details["reason"], reason, "{e:?}");
        assert!(out.is_empty());
        assert!(
            d.backend_ref().rec.calls.is_empty(),
            "nothing allocated or begun"
        );
    }
}

#[test]
fn grain_update_zero_reuses_reference_params() {
    let (d, out) = decode_ok(numbered(av1_streams::grain_reuse().units));
    assert_eq!(out.len(), 2);
    let pics = &d.backend_ref().pics;
    let (key, inter) = (
        &pics[0].header.film_grain_params,
        &pics[1].header.film_grain_params,
    );
    let g = av1_streams::reuse_grain();
    assert!(key.apply_grain && key.update_grain);
    assert_eq!(key.num_y_points as usize, g.y_points.len());
    assert_eq!(key.point_cb_value[1], g.cb_points[1].0);
    assert_eq!(key.ar_coeffs_y_plus_128[3], g.ar_y[3]);
    let mut want = key.clone();
    want.grain_seed = REUSE_SEED;
    assert_eq!(
        inter, &want,
        "update_grain 0 loads slot 3's parameters with the new seed"
    );
    assert_ne!(key.grain_seed, REUSE_SEED);
}

#[test]
fn grain_reuse_loads_the_named_slot() {
    // Two slots with different grain: `update_grain` 0 loads the one `film_grain_params_ref_idx`
    // names (AV1 7.20 `load_grain_params`) with the frame's own seed; the frame saves what it
    // loaded, and a show-existing frame of it loads that again.
    let seq = SeqHeader {
        film_grain_params_present: true,
        ..SeqHeader::default()
    };
    let b = GrainParams {
        seed: 0x4321,
        y_points: vec![(10, 50), (200, 60)],
        cb_points: vec![(100, 20)],
        scaling_minus_8: 1,
        overlap: false,
        ..GrainParams::default()
    };
    let k = FrameHeader {
        grain: Grain::Update(GrainParams::default()),
        ..FrameHeader::default()
    };
    let i1 = FrameHeader {
        grain: Grain::Update(b),
        ..inter_from(0, 0b1000)
    };
    let i2 = FrameHeader {
        show_frame: false,
        showable_frame: true,
        ref_frame_idx: [0, 3, 0, 0, 0, 0, 0],
        grain: Grain::Reuse {
            seed: 0x1111,
            ref_idx: 3,
        },
        ..inter_from(0, 0b100_0000)
    };
    let i3 = FrameHeader {
        grain: Grain::Reuse {
            seed: 0x2222,
            ref_idx: 0,
        },
        ..inter_from(0, 0)
    };
    let show = FrameHeader {
        show_existing: Some(6),
        ..FrameHeader::default()
    };
    let units = vec![
        tu(&[av1w::sequence_header(&seq).data, frame_obu(&seq, &k)]),
        tu(&[frame_obu(&seq, &i1)]),
        tu(&[frame_obu(&seq, &i2)]),
        tu(&[frame_obu(&seq, &i3)]),
        tu(&[av1w::frame_header(&seq, &show, None).data]),
    ];
    let headers = parse_units(&units).unwrap();
    let (d, out) = decode_ok(numbered(units));
    assert_eq!(pts(&out), [0, 1, 3, 4], "I2 is hidden, then shown again");
    let pics = &d.backend_ref().pics;
    let grain = |i: usize| pics[i].header.film_grain_params.clone();
    let reseeded = |i: usize, seed: u16| {
        let mut g = grain(i);
        g.grain_seed = seed;
        g
    };
    assert_ne!(grain(0).num_y_points, grain(1).num_y_points, "two grains");
    assert_eq!(
        grain(2),
        reseeded(1, 0x1111),
        "I2 loads slot 3 (I1's grain)"
    );
    assert_eq!(grain(3), reseeded(0, 0x2222), "I3 loads slot 0 (K's grain)");
    let shown = &headers[4];
    assert!(shown.show_existing_frame && shown.frame_to_show_map_idx == 6);
    assert_eq!(
        shown.film_grain_params,
        grain(2),
        "slot 6 saved what I2 loaded"
    );
}

// --- review fixes (Task 8 review) ---

/// A temporal unit: a temporal delimiter, then `obus`.
fn tu(obus: &[Vec<u8>]) -> Vec<u8> {
    let mut u = av1w::temporal_delimiter();
    obus.iter().for_each(|o| u.extend_from_slice(o));
    u
}

/// A frame OBU of `h`, its tiles the writer's bytes.
fn frame_obu(seq: &SeqHeader, h: &FrameHeader) -> Vec<u8> {
    av1w::frame(seq, h, None, &av1w::tiles(h.tiles(seq).count(), 16, 0x11)).data
}

/// An inter frame shown, every reference from slot `from`, refreshing `refresh`.
fn inter_from(from: u8, refresh: u8) -> FrameHeader {
    FrameHeader {
        kind: FrameKind::Inter,
        refresh,
        ref_frame_idx: [from; 7],
        primary_ref_frame: PRIMARY_REF_NONE,
        ..FrameHeader::default()
    }
}

fn check(e: &CoreError) -> (&str, &str) {
    (e.code.as_str(), e.details["check"].as_str().unwrap_or(""))
}

#[test]
fn frame_larger_than_the_sequence_refused() {
    // The surfaces are the sequence's largest frame; with `frame_size_override_flag` a header
    // names any size its 16 bits hold. A frame past the sequence's maximum (AV1 6.8.5) is
    // refused before anything is allocated or begun.
    let seq = SeqHeader {
        width: 100,
        height: 64,
        size_bits: Some((16, 16)),
        ..SeqHeader::default()
    };
    let s = av1w::sequence_header(&seq).data;
    let sized = |size| FrameHeader {
        frame_size: Some(size),
        ..FrameHeader::default()
    };
    let one = |size| numbered(vec![tu(&[s.clone(), frame_obu(&seq, &sized(size))])]);
    let (d, out) = decode_ok(one((80, 48)));
    assert_eq!(out.len(), 1);
    assert_eq!(d.backend_ref().pics[0].coded, (80, 48));
    for size in [(65_535, 64), (101, 64), (100, 65)] {
        let mut d = decoder();
        let (out, err) = run(&mut d, &one(size));
        let e = err.unwrap_or_else(|| panic!("{size:?} decoded"));
        assert_eq!(check(&e), ("MEDIA_CORRUPT", "frameSize"), "{size:?}: {e:?}");
        assert!(out.is_empty());
        assert!(
            d.backend_ref().rec.calls.is_empty(),
            "{size:?}: nothing allocated"
        );
    }
}

#[test]
fn reference_scaling_bounds_refused() {
    // AV1 7.11.3.3 (libaom's `valid_ref_frame_size`): every reference is at most twice the
    // frame and at most 16 times smaller, in each dimension.
    let seq = SeqHeader {
        width: 1088,
        height: 256,
        ..SeqHeader::default()
    };
    let s = av1w::sequence_header(&seq).data;
    let cases = [
        ((256, 256), (128, 128), true),
        ((256, 256), (127, 256), false),
        ((256, 256), (256, 127), false),
        ((256, 256), (512, 256), true),
        ((64, 16), (1024, 256), true),
        ((64, 16), (1025, 16), false),
        ((64, 16), (64, 16), true),
    ];
    for (key, size, ok) in cases {
        let k = FrameHeader {
            frame_size: Some(key),
            ..FrameHeader::default()
        };
        let i = FrameHeader {
            frame_size: Some(size),
            ..inter_from(0, 0b1)
        };
        let units = vec![
            tu(&[s.clone(), frame_obu(&seq, &k)]),
            tu(&[frame_obu(&seq, &i)]),
        ];
        let mut d = decoder();
        let (out, err) = run(&mut d, &numbered(units));
        let pics = &d.backend_ref().pics;
        if ok {
            assert!(err.is_none(), "{key:?} → {size:?}: {err:?}");
            assert_eq!(out.len(), 2);
            assert_eq!((pics[1].coded, pics[1].ref_sizes[0]), (size, key));
        } else {
            let e = err.unwrap_or_else(|| panic!("{key:?} → {size:?} decoded"));
            assert_eq!(
                check(&e),
                ("MEDIA_CORRUPT", "refSize"),
                "{key:?} → {size:?}"
            );
            assert_eq!((out.len(), pics.len()), (1, 1), "nothing begun");
        }
    }
}

#[test]
fn failed_frame_header_forgotten_without_temporal_delimiters() {
    // MP4 and Matroska AV1 samples usually carry no temporal delimiter; a packet is a temporal
    // unit all the same. A frame that failed after its header (here a missing reference) left
    // the parser's SeenFrameHeader set, so the next packet's frame header was read as that
    // frame's copy (AV1 7.5, `frame_header_copy()`) and its key frame never decoded.
    let seq = SeqHeader::default();
    let s = av1w::sequence_header(&seq).data;
    let split = |h: &FrameHeader| {
        let tiles = av1w::tiles(1, 16, 0x21);
        [
            av1w::frame_header(&seq, h, None).data,
            av1w::tile_group(&seq, h, None, 0, &tiles).data,
        ]
        .concat()
    };
    let whole = |h: &FrameHeader| frame_obu(&seq, h);
    type Write<'a> = &'a dyn Fn(&FrameHeader) -> Vec<u8>;
    let ways: [(&str, Write<'_>); 2] = [("header + tile group", &split), ("OBU_FRAME", &whole)];
    for (fail_how, fail) in ways {
        for (key_how, key) in ways {
            let what = format!("{fail_how}, then a key frame as {key_how}");
            let mut d = decoder();
            let e = d
                .send(&[s.clone(), fail(&inter_from(0, 0b1))].concat(), 0)
                .unwrap_err();
            assert_eq!(e.details["reason"], "missingReference", "{what}: {e:?}");
            assert!(!d.poisoned());
            let r = d.send(&key(&FrameHeader::default()), 1);
            assert!(r.is_ok(), "{what}: {r:?}");
            let f = d.receive().unwrap().expect("the key frame is shown");
            assert_eq!(f.pts, 1);
            let pics = &d.backend_ref().pics;
            assert_eq!(pics.len(), 1, "{what}");
            assert_eq!(pics[0].header.frame_type, FrameType::KeyFrame, "{what}");
        }
    }
}

#[test]
fn failed_frame_empties_the_slots_it_refreshes() {
    // A frame whose picture fails to begin, or to end, never reaches its reference update: the
    // slots it refreshes would keep older pictures, and a frame predicting from them decode
    // against the wrong reference. They are emptied instead (VP9's resync, per slot).
    let seq = SeqHeader::default();
    let s = av1w::sequence_header(&seq).data;
    for at_begin in [true, false] {
        let what = if at_begin { "begin" } else { "end" };
        let mut d = decoder();
        match at_begin {
            true => d.backend_mut().fail_begin = Some(1),
            false => d.backend_mut().fail_end = Some(1),
        }
        let send = |d: &mut Decoder, h: &FrameHeader, pts| d.send(&tu(&[frame_obu(&seq, h)]), pts);
        d.send(
            &tu(&[s.clone(), frame_obu(&seq, &FrameHeader::default())]),
            0,
        )
        .unwrap();
        let e = send(&mut d, &inter_from(0, 0b100), 1).unwrap_err();
        assert_eq!(e.message, "injected", "{what}");
        assert!(!d.poisoned(), "{what}");
        let e = send(&mut d, &inter_from(2, 0), 2).unwrap_err();
        assert_eq!(e.details["reason"], "missingReference", "{what}: {e:?}");
        assert_eq!(e.details["slot"], 2, "{what}");
        send(&mut d, &inter_from(0, 0), 3).unwrap();
        let pics = &d.backend_ref().pics;
        let mut want = [Some(pics[0].target); 8];
        want[2] = None;
        assert_eq!(pics.last().unwrap().refs, want, "{what}: slot 2 emptied");
        let mut shown = Vec::new();
        while let Some(f) = d.receive().unwrap() {
            shown.push(f.pts);
        }
        assert_eq!(shown, [0, 3], "{what}");
    }
}

// --- av1w ---

fn parse_seq(obu: &[u8]) -> SequenceHeaderObu {
    let mut p = Parser::default();
    let ObuAction::Process(o) = p.read_obu(obu).unwrap() else {
        panic!("dropped");
    };
    assert_eq!(o.bytes_used, obu.len());
    match p.parse_obu(o).unwrap() {
        ParsedObu::SequenceHeader(s) => (*s).clone(),
        _ => panic!("not a sequence header"),
    }
}

#[test]
fn sequence_header_round_trip() {
    let cases = [
        SeqHeader::default(),
        SeqHeader {
            width: 1920,
            height: 1080,
            high_bitdepth: true,
            film_grain_params_present: true,
            ..SeqHeader::default()
        },
        SeqHeader {
            mono_chrome: true,
            use_128x128_superblock: true,
            ..SeqHeader::default()
        },
        SeqHeader {
            profile: 1,
            high_bitdepth: true,
            ..SeqHeader::default()
        },
        SeqHeader {
            profile: 2,
            high_bitdepth: true,
            twelve_bit: true,
            ..SeqHeader::default()
        },
        SeqHeader {
            operating_points: vec![
                OperatingPoint {
                    idc: 0x101,
                    level: 9,
                },
                OperatingPoint {
                    idc: 0x103,
                    level: 13,
                },
            ],
            width: 333,
            height: 17,
            ..SeqHeader::default()
        },
    ];
    for c in cases {
        let s = parse_seq(&av1w::sequence_header(&c).data);
        assert_eq!(s.seq_profile as u8, c.profile, "{c:?}");
        assert_eq!(
            s.operating_points_cnt_minus_1 as usize,
            c.operating_points.len() - 1
        );
        for (i, op) in c.operating_points.iter().enumerate() {
            assert_eq!(s.operating_points[i].idc, op.idc);
            assert_eq!(s.operating_points[i].seq_level_idx, op.level);
        }
        assert_eq!(u32::from(s.max_frame_width_minus_1) + 1, c.width);
        assert_eq!(u32::from(s.max_frame_height_minus_1) + 1, c.height);
        let depth = match (c.high_bitdepth, c.twelve_bit && c.profile == 2) {
            (false, _) => BitDepth::Depth8,
            (true, false) => BitDepth::Depth10,
            (true, true) => BitDepth::Depth12,
        };
        assert_eq!(s.bit_depth, depth, "{c:?}");
        assert_eq!(s.color_config.mono_chrome, c.mono_chrome);
        let cc = &s.color_config;
        assert_eq!(cc.subsampling_x && cc.subsampling_y, c.is_420(), "{c:?}");
        assert_eq!(s.use_128x128_superblock, c.use_128x128_superblock);
        assert_eq!(s.film_grain_params_present, c.film_grain_params_present);
    }
    assert_eq!(Profile::Profile0 as u8, 0);
}

/// Parses `obus` (frame OBUs or frame header OBUs) after `seq`'s, each as a frame of its own,
/// with the reference update after each.
fn parse_frames(seq: &SeqHeader, obus: &[Vec<u8>]) -> Vec<FrameHeaderObu> {
    let mut units = vec![av1w::sequence_header(seq).data];
    units.extend_from_slice(obus);
    parse_units(&[units.concat()]).unwrap()
}

#[test]
fn frame_header_round_trip() {
    let seq = SeqHeader {
        width: 256,
        film_grain_params_present: true,
        ..SeqHeader::default()
    };
    let grain = GrainParams::default();
    let key = FrameHeader {
        base_q_idx: 99,
        loop_filter: [7, 9],
        tile_cols_log2: 2,
        tile_size_bytes: 3,
        grain: Grain::Update(grain.clone()),
        ..FrameHeader::default()
    };
    let inter = FrameHeader {
        kind: FrameKind::Inter,
        refresh: 0b0110_0001,
        ref_frame_idx: [0, 1, 2, 3, 4, 5, 6],
        primary_ref_frame: 2,
        base_q_idx: 140,
        grain: Grain::Off,
        ..FrameHeader::default()
    };
    let intra = FrameHeader {
        kind: FrameKind::IntraOnly,
        refresh: 0b1000_0000,
        tile_rows_log2: 1,
        ..FrameHeader::default()
    };
    let hidden = FrameHeader {
        show_frame: false,
        showable_frame: true,
        refresh: 0b10,
        ..FrameHeader::default()
    };
    let hs = [key, inter, intra, hidden];
    let obus: Vec<Vec<u8>> = hs
        .iter()
        .map(|h| av1w::frame(&seq, h, None, &av1w::tiles(h.tiles(&seq).count(), 5, 1)).data)
        .collect();
    let got = parse_frames(&seq, &obus);
    assert_eq!(got.len(), hs.len());
    for (h, g) in hs.iter().zip(&got) {
        assert_eq!(g.frame_type as u8, h.kind as u8, "{h:?}");
        assert_eq!(g.show_frame, h.show_frame);
        assert_eq!(
            g.showable_frame,
            h.showable_frame || (h.show_frame && h.kind != FrameKind::Key)
        );
        let refresh = if h.kind == FrameKind::Key && h.show_frame {
            0xff
        } else {
            h.refresh
        };
        assert_eq!(g.refresh_frame_flags, u32::from(refresh));
        assert_eq!(g.quantization_params.base_q_idx, u32::from(h.base_q_idx));
        assert_eq!(g.loop_filter_params.loop_filter_level[..2], h.loop_filter);
        assert_eq!(g.tile_info.tile_cols, h.tiles(&seq).cols);
        assert_eq!(g.tile_info.tile_rows, h.tiles(&seq).rows);
        if h.kind == FrameKind::Inter {
            assert_eq!(g.ref_frame_idx, h.ref_frame_idx);
            assert_eq!(g.primary_ref_frame, u32::from(h.primary_ref_frame));
        }
        assert_eq!((g.upscaled_width, g.frame_height), (seq.width, seq.height));
    }
    assert_eq!(
        (got[0].tile_info.tile_cols, got[0].tile_info.tile_size_bytes),
        (4, 3)
    );
    assert_eq!(got[2].tile_info.tile_rows, 1, "64 rows: one superblock row");
    let fg = &got[0].film_grain_params;
    assert!(fg.apply_grain);
    assert_eq!(fg.grain_seed, grain.seed);
    assert_eq!(fg.num_y_points as usize, grain.y_points.len());
    assert_eq!(fg.point_y_value[2], grain.y_points[2].0);
    assert_eq!(fg.point_y_scaling[1], grain.y_points[1].1);
    assert_eq!(fg.num_cb_points as usize, grain.cb_points.len());
    assert_eq!(fg.num_cr_points as usize, grain.cr_points.len());
    assert_eq!(fg.ar_coeff_lag, u32::from(grain.ar_coeff_lag));
    assert_eq!(fg.ar_coeffs_cr_plus_128[4], grain.ar_cr[4]);
    assert_eq!((fg.cb_mult, fg.cb_luma_mult, fg.cb_offset), grain.cb);
    assert_eq!((fg.cr_mult, fg.cr_luma_mult, fg.cr_offset), grain.cr);
    assert_eq!(fg.overlap_flag, grain.overlap);
    assert!(!got[1].film_grain_params.apply_grain);
    // A show-existing frame header round-trips too.
    let show = FrameHeader {
        show_existing: Some(1),
        ..FrameHeader::default()
    };
    let mut obus = obus;
    obus.push(av1w::frame_header(&seq, &show, None).data);
    let got = parse_frames(&seq, &obus);
    assert!(got[4].show_existing_frame && got[4].frame_to_show_map_idx == 1);
    assert_eq!(
        got[4].frame_type,
        FrameType::KeyFrame,
        "slot 1 holds the hidden key frame"
    );
}

#[test]
fn bit_offsets_point_at_fields() {
    let seq = SeqHeader {
        width: 640,
        height: 360,
        film_grain_params_present: true,
        ..SeqHeader::default()
    };
    let s = av1w::sequence_header(&seq);
    let at = |w: &av1w::Written, name: &str, n: usize| {
        read_bits(&w.data, w.offsets.get(name).unwrap(), n)
    };
    assert_eq!(at(&s, "obu_type", 4), 1);
    assert_eq!(at(&s, "max_frame_width_minus_1", 10), 639);
    assert_eq!(at(&s, "max_frame_height_minus_1", 9), 359);
    assert_eq!(at(&s, "film_grain_params_present", 1), 1);
    let h = FrameHeader {
        kind: FrameKind::Inter,
        refresh: 0b1010_0101,
        ref_frame_idx: [7, 6, 5, 4, 3, 2, 1],
        base_q_idx: 0xa7,
        grain: Grain::Reuse {
            seed: 0xc0de,
            ref_idx: 5,
        },
        ..FrameHeader::default()
    };
    let layer = Some(Layer {
        temporal_id: 2,
        spatial_id: 1,
    });
    for w in [
        av1w::frame_header(&seq, &h, layer),
        av1w::frame(&seq, &h, layer, &av1w::tiles(h.tiles(&seq).count(), 3, 9)),
    ] {
        assert_eq!(at(&w, "frame_type", 2), 1);
        assert_eq!(at(&w, "refresh_frame_flags", 8), 0b1010_0101);
        assert_eq!(at(&w, "ref_frame_idx", 6), 0b111_110);
        assert_eq!(at(&w, "base_q_idx", 8), 0xa7);
        assert_eq!(at(&w, "grain_seed", 16), 0xc0de);
        assert_eq!(at(&w, "film_grain_params_ref_idx", 3), 5);
        // `obu_size` is a byte offset into the OBU: the leb128 size of the rest.
        let size_at = w.offsets.get("obu_size").unwrap() / 8;
        assert_eq!(usize::from(w.data[size_at]), w.data.len() - size_at - 1);
    }
}

#[test]
fn av1_streams_parse_back() {
    for s in av1_streams::all() {
        for u in &s.units {
            check_unit(Codec::Av1, u, &Limits::default())
                .unwrap_or_else(|e| panic!("{}: {e:?}", s.name));
        }
        let parsed = parse_units(&s.units);
        if s.name == "tile_groups_out_of_order" {
            // Deliberately invalid: its second frame's tile groups come in the wrong order.
            assert!(parsed.is_err(), "{}", s.name);
            continue;
        }
        let headers = parsed.unwrap_or_else(|e| panic!("{}: {e}", s.name));
        assert!(!headers.is_empty(), "{}", s.name);
        let parsed = parse_seq(&av1w::sequence_header(&s.seq).data);
        assert_eq!(
            u32::from(parsed.max_frame_width_minus_1) + 1,
            s.seq.width,
            "{}",
            s.name
        );
    }
}
