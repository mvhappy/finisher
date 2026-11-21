//! Structural AV1 test streams written with [`super::av1w`] (6B-2 Task 7; feature `testing`):
//! temporal units (each a `Vec<u8>` starting with a temporal delimiter) for what SVT-AV1 never
//! emits. Every frame is 64 × 64 unless a stream says otherwise; tiles carry the writer's bytes.

use super::av1w::{
    self, FrameHeader, FrameKind, Grain, GrainParams, Layer, OperatingPoint, PRIMARY_REF_NONE,
    SeqHeader,
};

/// A stream and what it is for.
pub struct Stream {
    pub name: &'static str,
    pub seq: SeqHeader,
    /// Temporal units, in decode order.
    pub units: Vec<Vec<u8>>,
}

fn unit(obus: &[Vec<u8>]) -> Vec<u8> {
    let mut u = av1w::temporal_delimiter();
    obus.iter().for_each(|o| u.extend_from_slice(o));
    u
}

fn key() -> FrameHeader {
    FrameHeader::default()
}

/// An inter frame shown, every reference slot `from`, refreshing `refresh`.
fn inter(from: u8, refresh: u8) -> FrameHeader {
    FrameHeader {
        kind: FrameKind::Inter,
        refresh,
        ref_frame_idx: [from; 7],
        primary_ref_frame: PRIMARY_REF_NONE,
        ..FrameHeader::default()
    }
}

fn frame(seq: &SeqHeader, h: &FrameHeader, seed: u8) -> Vec<u8> {
    let n = h.tiles(seq).count();
    av1w::frame(seq, h, None, &av1w::tiles(n, 16, seed)).data
}

/// A shown key frame `K0` (every slot), then a hidden key frame `K1` (slot 1) and a shown
/// inter frame `I2` (from slot 0, into slot 2), then `show_existing_frame` of slot 1 (a key
/// frame: every slot becomes `K1`, AV1 7.21), then an inter frame `I3` from slot 2 (which now
/// holds `K1`). Decode order K0 K1 I2 I3; output K0 I2 K1 I3.
pub fn show_existing_key() -> Stream {
    let seq = SeqHeader::default();
    let s = av1w::sequence_header(&seq).data;
    let hidden_key = FrameHeader {
        show_frame: false,
        showable_frame: true,
        refresh: 0b10,
        ..key()
    };
    let show = FrameHeader {
        show_existing: Some(1),
        ..FrameHeader::default()
    };
    let units = vec![
        unit(&[s.clone(), frame(&seq, &key(), 0x10)]),
        unit(&[
            frame(&seq, &hidden_key, 0x20),
            frame(&seq, &inter(0, 0b100), 0x30),
        ]),
        unit(&[av1w::frame_header(&seq, &show, None).data]),
        unit(&[frame(&seq, &inter(2, 0b100), 0x40)]),
    ];
    Stream {
        name: "show_existing_key",
        seq,
        units,
    }
}

/// The 256 × 64 frames of [`tile_groups`]: four tile columns.
pub fn tiled_seq() -> SeqHeader {
    SeqHeader {
        width: 256,
        ..SeqHeader::default()
    }
}

fn tiled(kind: FrameKind) -> FrameHeader {
    FrameHeader {
        tile_cols_log2: 2,
        tile_size_bytes: 2,
        ..if kind == FrameKind::Key {
            key()
        } else {
            inter(0, 0b1)
        }
    }
}

/// The tile groups of each frame of [`tile_groups`], as `(start, tiles)`.
pub const TILE_GROUPS: [(u32, u32); 2] = [(0, 1), (1, 3)];

/// A key frame and an inter frame of four tiles each, as a frame header OBU and two tile group
/// OBUs (tile 0, then tiles 1–3; tile `i` is `10 + i` bytes), with `out_of_order` the second
/// frame's groups in the wrong order.
pub fn tile_groups(out_of_order: bool) -> Stream {
    let seq = tiled_seq();
    let mut units = Vec::new();
    for (k, kind) in [FrameKind::Key, FrameKind::Inter].into_iter().enumerate() {
        let h = tiled(kind);
        let all: Vec<Vec<u8>> = (0..4).map(|i| vec![0x50 + i as u8; 10 + i]).collect();
        let mut groups: Vec<Vec<u8>> = TILE_GROUPS
            .iter()
            .map(|&(start, n)| {
                let tiles = &all[start as usize..(start + n) as usize];
                av1w::tile_group(&seq, &h, None, start, tiles).data
            })
            .collect();
        if out_of_order && k == 1 {
            groups.reverse();
        }
        let mut obus = Vec::new();
        if k == 0 {
            obus.push(av1w::sequence_header(&seq).data);
        }
        obus.push(av1w::frame_header(&seq, &h, None).data);
        obus.extend(groups);
        units.push(unit(&obus));
    }
    Stream {
        name: if out_of_order {
            "tile_groups_out_of_order"
        } else {
            "tile_groups"
        },
        seq,
        units,
    }
}

/// Two operating points: 0 decodes temporal layer 0 only (`idc` 0x101), 1 both layers
/// (0x103). Every frame OBU has an extension header: a key frame (layer 0), an inter frame in
/// layer 1 (slot 1), an inter frame in layer 0 from slot 0. Operating point 0 shows units 0
/// and 2.
pub fn two_operating_points() -> Stream {
    let seq = SeqHeader {
        operating_points: vec![
            OperatingPoint {
                idc: 0x101,
                level: 5,
            },
            OperatingPoint {
                idc: 0x103,
                level: 5,
            },
        ],
        ..SeqHeader::default()
    };
    let layer = |t| {
        Some(Layer {
            temporal_id: t,
            spatial_id: 0,
        })
    };
    let f =
        |h: &FrameHeader, t, seed| av1w::frame(&seq, h, layer(t), &av1w::tiles(1, 16, seed)).data;
    let units = vec![
        unit(&[av1w::sequence_header(&seq).data, f(&key(), 0, 0x60)]),
        unit(&[f(&inter(0, 0b10), 1, 0x61)]),
        unit(&[f(&inter(0, 0b1), 0, 0x62)]),
    ];
    Stream {
        name: "two_operating_points",
        seq,
        units,
    }
}

/// A key frame of `profile` (1 High 4:4:4, 2 Professional 4:2:2) or, with `mono`, a
/// monochrome Main one.
pub fn other_format(profile: u8, mono: bool) -> Stream {
    let seq = SeqHeader {
        profile,
        mono_chrome: mono,
        ..SeqHeader::default()
    };
    let units = vec![unit(&[
        av1w::sequence_header(&seq).data,
        frame(&seq, &key(), 0x70),
    ])];
    Stream {
        name: "other_format",
        seq,
        units,
    }
}

/// The grain of [`grain_reuse`]'s key frame.
pub fn reuse_grain() -> GrainParams {
    GrainParams::default()
}

/// The seed of [`grain_reuse`]'s inter frame.
pub const REUSE_SEED: u16 = 0xbeef;

/// Film grain on: a key frame with [`reuse_grain`], then an inter frame from slot 3 with
/// `update_grain` 0 (`film_grain_params_ref_idx` 3) and the seed [`REUSE_SEED`].
pub fn grain_reuse() -> Stream {
    let seq = SeqHeader {
        film_grain_params_present: true,
        ..SeqHeader::default()
    };
    let k = FrameHeader {
        grain: Grain::Update(reuse_grain()),
        ..key()
    };
    let i = FrameHeader {
        grain: Grain::Reuse {
            seed: REUSE_SEED,
            ref_idx: 3,
        },
        ..inter(3, 0b1)
    };
    let units = vec![
        unit(&[av1w::sequence_header(&seq).data, frame(&seq, &k, 0x80)]),
        unit(&[frame(&seq, &i, 0x81)]),
    ];
    Stream {
        name: "grain_reuse",
        seq,
        units,
    }
}

/// Every stream above.
pub fn all() -> Vec<Stream> {
    vec![
        show_existing_key(),
        tile_groups(false),
        tile_groups(true),
        two_operating_points(),
        other_format(1, false),
        other_format(2, false),
        other_format(0, true),
        grain_reuse(),
    ]
}
