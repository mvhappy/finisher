//! The DXVA buffer filling (6B-2 Task 12, Decision 7), on every OS: the structures' layout
//! against the DXVA VP9 and AV1 specifications, the buffers of libvpx's vectors and an
//! SVT-AV1 clip against the golden dumps (`tests/golden/dxva/`, `fin_codecs::testing::dxva`),
//! and the fields Finisher computes (plan revisions 4 and 5) against headers this file parses
//! itself. The `dxva_fill` fuzz target's seeds and regressions are replayed here too.

use std::io::Cursor;
use std::path::PathBuf;

use cros_codecs::codec::av1::parser::{
    FrameHeaderObu, FrameType, ObuAction, ParsedObu, Parser as Av1Parser, SequenceHeaderObu,
    WarpModelType,
};
use cros_codecs::codec::vp9::parser::{Header as Vp9Header, InterpolationFilter, Parser};
use fin_codecs::RawFrame;
use fin_codecs::d3d11va::dxva::*;
use fin_codecs::fixture::{
    ClipSpec, SvtKnobs, av1_packets, av1_packets_with, pattern_frame, zooming_frame,
};
use fin_codecs::stateless::{CodecPicture, PictureDesc, REF_SLOTS, SurfaceId, Unit};
use fin_codecs::testing::av1_streams;
use fin_codecs::testing::av1w::{self, FrameHeader, FrameKind, GlobalMotion, SeqHeader};
use fin_codecs::testing::dxva::{
    av1_pictures, blessing, check_assembled, golden_mismatches, vp9_pictures,
};
use fin_codecs::testing::fuzz::{dxva_seeds, join, run_dxva};
use fin_container::{Demuxer, Limits as DemuxLimits};
use fin_media::Size;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn vectors_dir() -> PathBuf {
    root().join("tests/data/vp9")
}

/// The 4:2:0 vectors (profile 1's 4:4:4 one is refused before any picture).
fn vectors() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(vectors_dir())
        .unwrap()
        .filter_map(|e| {
            let n = e.unwrap().file_name().into_string().unwrap();
            n.strip_suffix(".webm").map(str::to_string)
        })
        .filter(|n| !n.starts_with("vp91-"))
        .collect();
    v.sort();
    assert!(v.len() >= 15, "{} vectors", v.len());
    v
}

fn packets(name: &str) -> Vec<Vec<u8>> {
    let file = std::fs::read(vectors_dir().join(format!("{name}.webm"))).unwrap();
    let mut demux = Demuxer::open(Cursor::new(file), &DemuxLimits::default()).unwrap();
    let video = demux.video().unwrap();
    let (track, n) = (video.track, video.sample_count());
    (0..n)
        .map(|i| {
            let mut buf = Vec::new();
            demux.read_sample(track, i as u32, &mut buf).unwrap();
            buf
        })
        .collect()
}

/// The headers of every decoded (not show-existing) VP9 frame, in decode order.
fn vp9_headers(packets: &[Vec<u8>]) -> Vec<Vp9Header> {
    let mut p = Parser::default();
    let mut out = Vec::new();
    for pk in packets {
        for f in p.parse_chunk(pk).unwrap() {
            if !f.header.show_existing_frame {
                out.push(f.header.clone());
            }
        }
    }
    out
}

/// The headers of every decoded (not show-existing) AV1 frame, in decode order, from a
/// parser of this file's own that runs the reference update after each frame.
fn av1_headers(units: &[Vec<u8>]) -> Vec<FrameHeaderObu> {
    let mut p = Av1Parser::default();
    let mut out = Vec::new();
    let mut open: Option<FrameHeaderObu> = None;
    for u in units {
        let mut at = 0;
        while at < u.len() {
            let obu = match p.read_obu(&u[at..]).unwrap() {
                ObuAction::Drop(n) => {
                    at += n as usize;
                    continue;
                }
                ObuAction::Process(o) => o,
            };
            at += obu.bytes_used;
            let (header, group) = match p.parse_obu(obu).unwrap() {
                ParsedObu::FrameHeader(h) => (Some(h), None),
                ParsedObu::TileGroup(g) => (None, Some(g)),
                ParsedObu::Frame(f) => (Some(f.header), Some(f.tile_group)),
                _ => (None, None),
            };
            if let Some(h) = header {
                if h.show_existing_frame {
                    p.ref_frame_update(&h).unwrap();
                } else if open.is_none() {
                    open = Some(h);
                }
            }
            if let (Some(g), Some(h)) = (group, &open)
                && g.tg_end + 1 == h.tile_info.tile_cols * h.tile_info.tile_rows
            {
                let h = open.take().unwrap();
                p.ref_frame_update(&h).unwrap();
                out.push(h);
            }
        }
    }
    out
}

/// The SVT-AV1 clip of the golden dump: 8-bit 320 × 180, a key frame, hidden and
/// show-existing frames.
fn svt_spec() -> ClipSpec {
    ClipSpec {
        frames: 12,
        keyint: 12,
        ..ClipSpec::default()
    }
}

fn units(spec: &ClipSpec, knobs: SvtKnobs) -> Vec<Vec<u8>> {
    av1_packets(spec, knobs)
        .unwrap()
        .into_iter()
        .map(|p| p.data)
        .collect()
}

fn vp9_of(a: &Assembled) -> &Vp9Buffers {
    match &a.picture {
        DxvaPicture::Vp9(b) => b,
        DxvaPicture::Av1 { .. } => panic!("an AV1 picture"),
    }
}

fn av1_of(a: &Assembled) -> (&PicParamsAv1, &[TileAv1]) {
    match &a.picture {
        DxvaPicture::Av1 { pic, tiles } => (&**pic, tiles),
        DxvaPicture::Vp9(_) => panic!("a VP9 picture"),
    }
}

/// The first non-zero byte of `t`'s bytes and the bytes from there to the last non-zero one.
fn at<T: DxvaBytes + Default>(set: impl FnOnce(&mut T)) -> (usize, Vec<u8>) {
    let mut t = T::default();
    set(&mut t);
    let b = t.to_bytes();
    assert_eq!(b.len(), T::SIZE);
    let first = b
        .iter()
        .position(|&x| x != 0)
        .expect("the field is written");
    let last = b.iter().rposition(|&x| x != 0).unwrap();
    (first, b[first..=last].to_vec())
}

#[test]
fn struct_sizes_match_dxva_h() {
    // The sizes of the DXVA VP9 and AV1 specifications' structures (`#pragma pack(1)`).
    assert_eq!(PicParamsVp9::SIZE, 208);
    assert_eq!(SliceVpxShort::SIZE, 10);
    assert_eq!(PicParamsAv1::SIZE, 912);
    assert_eq!(PicEntryAv1::SIZE, 36);
    assert_eq!(TileAv1::SIZE, 16);
    assert_eq!(PicParamsVp9::default().to_bytes().len(), 208);
    assert_eq!(SliceVpxShort::default().to_bytes().len(), 10);
    assert_eq!(PicParamsAv1::default().to_bytes().len(), 912);
    assert_eq!(PicEntryAv1::default().to_bytes().len(), 36);
    assert_eq!(TileAv1::default().to_bytes().len(), 16);

    // DXVA_PicParams_VP9: offsets and bitfields (LSB first in their unit).
    type V = PicParamsVp9;
    let w = 0x0403_0201u32;
    assert_eq!(at::<V>(|p| p.curr_pic = 5), (0, vec![5]));
    assert_eq!(at::<V>(|p| p.profile = 2), (1, vec![2]));
    assert_eq!(at::<V>(|p| p.frame_type = true), (2, vec![0x01]));
    assert_eq!(at::<V>(|p| p.show_frame = true), (2, vec![0x02]));
    assert_eq!(at::<V>(|p| p.subsampling_y = true), (2, vec![0x10]));
    assert_eq!(
        at::<V>(|p| p.frame_parallel_decoding_mode = true),
        (2, vec![0x80])
    );
    assert_eq!(at::<V>(|p| p.intra_only = true), (3, vec![0x01]));
    assert_eq!(at::<V>(|p| p.frame_context_idx = 3), (3, vec![0x06]));
    assert_eq!(at::<V>(|p| p.reset_frame_context = 3), (3, vec![0x18]));
    assert_eq!(
        at::<V>(|p| p.allow_high_precision_mv = true),
        (3, vec![0x20])
    );
    assert_eq!(at::<V>(|p| p.width = w), (4, vec![1, 2, 3, 4]));
    assert_eq!(at::<V>(|p| p.height = w), (8, vec![1, 2, 3, 4]));
    assert_eq!(at::<V>(|p| p.bit_depth_minus8_luma = 2), (12, vec![2]));
    assert_eq!(at::<V>(|p| p.bit_depth_minus8_chroma = 2), (13, vec![2]));
    assert_eq!(at::<V>(|p| p.interp_filter = 4), (14, vec![4]));
    assert_eq!(at::<V>(|p| p.ref_frame_map[0] = 9), (16, vec![9]));
    assert_eq!(
        at::<V>(|p| p.ref_frame_coded_width[0] = w),
        (24, vec![1, 2, 3, 4])
    );
    assert_eq!(at::<V>(|p| p.ref_frame_coded_height[7] = 1), (84, vec![1]));
    assert_eq!(at::<V>(|p| p.frame_refs[0] = 3), (88, vec![3]));
    assert_eq!(at::<V>(|p| p.ref_frame_sign_bias[3] = 1), (94, vec![1]));
    assert_eq!(at::<V>(|p| p.filter_level = 7), (95, vec![7]));
    assert_eq!(at::<V>(|p| p.sharpness_level = 7), (96, vec![7]));
    assert_eq!(
        at::<V>(|p| p.use_prev_in_find_mv_refs = true),
        (97, vec![0x04])
    );
    assert_eq!(at::<V>(|p| p.ref_deltas[0] = -1), (98, vec![0xFF]));
    assert_eq!(at::<V>(|p| p.mode_deltas[1] = 1), (103, vec![1]));
    assert_eq!(at::<V>(|p| p.base_qindex = 0x0102), (104, vec![2, 1]));
    assert_eq!(at::<V>(|p| p.y_dc_delta_q = 1), (106, vec![1]));
    assert_eq!(at::<V>(|p| p.uv_ac_delta_q = 1), (108, vec![1]));
    assert_eq!(
        at::<V>(|p| p.segmentation.abs_delta = true),
        (109, vec![0x08])
    );
    assert_eq!(
        at::<V>(|p| p.segmentation.tree_probs[0] = 1),
        (110, vec![1])
    );
    assert_eq!(
        at::<V>(|p| p.segmentation.pred_probs[0] = 1),
        (117, vec![1])
    );
    assert_eq!(
        at::<V>(|p| p.segmentation.feature_data[0][0] = 1),
        (120, vec![1])
    );
    assert_eq!(
        at::<V>(|p| p.segmentation.feature_data[7][3] = 1),
        (182, vec![1])
    );
    assert_eq!(
        at::<V>(|p| p.segmentation.feature_mask[0] = 1),
        (184, vec![1])
    );
    assert_eq!(at::<V>(|p| p.log2_tile_cols = 1), (192, vec![1]));
    assert_eq!(at::<V>(|p| p.log2_tile_rows = 1), (193, vec![1]));
    assert_eq!(
        at::<V>(|p| p.uncompressed_header_size_byte_aligned = 1),
        (194, vec![1])
    );
    assert_eq!(at::<V>(|p| p.first_partition_size = 1), (196, vec![1]));
    assert_eq!(
        at::<V>(|p| p.status_report_feedback_number = w),
        (204, vec![1, 2, 3, 4])
    );

    type S = SliceVpxShort;
    assert_eq!(at::<S>(|s| s.bs_nal_unit_data_location = 1), (0, vec![1]));
    assert_eq!(at::<S>(|s| s.slice_bytes_in_buffer = 1), (4, vec![1]));
    assert_eq!(at::<S>(|s| s.bad_slice_chopping = 1), (8, vec![1]));

    // DXVA_PicEntry_AV1 and DXVA_Tile_AV1.
    type E = PicEntryAv1;
    assert_eq!(at::<E>(|e| e.height = 1), (4, vec![1]));
    assert_eq!(at::<E>(|e| e.wmmat[5] = 1), (28, vec![1]));
    assert_eq!(at::<E>(|e| e.wminvalid = true), (32, vec![0x01]));
    assert_eq!(at::<E>(|e| e.wmtype = 3), (32, vec![0x06]));
    assert_eq!(at::<E>(|e| e.index = 7), (33, vec![7]));
    type T = TileAv1;
    assert_eq!(at::<T>(|t| t.data_size = 1), (4, vec![1]));
    assert_eq!(at::<T>(|t| t.row = 1), (8, vec![1]));
    assert_eq!(at::<T>(|t| t.column = 1), (10, vec![1]));
    assert_eq!(at::<T>(|t| t.anchor_frame = 0xFF), (14, vec![0xFF]));

    // DXVA_PicParams_AV1.
    type A = PicParamsAv1;
    assert_eq!(at::<A>(|p| p.max_height = 1), (12, vec![1]));
    assert_eq!(at::<A>(|p| p.curr_pic_texture_index = 1), (16, vec![1]));
    assert_eq!(at::<A>(|p| p.superres_denom = 8), (17, vec![8]));
    assert_eq!(at::<A>(|p| p.bitdepth = 10), (18, vec![10]));
    assert_eq!(at::<A>(|p| p.seq_profile = 1), (19, vec![1]));
    assert_eq!(at::<A>(|p| p.tiles.cols = 1), (20, vec![1]));
    assert_eq!(at::<A>(|p| p.tiles.rows = 1), (21, vec![1]));
    assert_eq!(at::<A>(|p| p.tiles.context_update_id = 1), (22, vec![1]));
    assert_eq!(at::<A>(|p| p.tiles.widths = vec![1]), (24, vec![1]));
    assert_eq!(
        at::<A>(|p| p.tiles.widths = [0; 63].into_iter().chain([1]).collect()),
        (150, vec![1])
    );
    assert_eq!(at::<A>(|p| p.tiles.heights = vec![1]), (152, vec![1]));
    assert_eq!(
        at::<A>(|p| p.coding.use_128x128_superblock = true),
        (280, vec![0x01])
    );
    assert_eq!(at::<A>(|p| p.coding.integer_mv = true), (281, vec![0x01]));
    assert_eq!(at::<A>(|p| p.coding.film_grain = true), (281, vec![0x08]));
    assert_eq!(at::<A>(|p| p.coding.superres = true), (282, vec![0x20]));
    assert_eq!(at::<A>(|p| p.coding.tx_mode = 2), (282, vec![0x80]));
    assert_eq!(
        at::<A>(|p| p.coding.use_ref_frame_mvs = true),
        (283, vec![0x01])
    );
    assert_eq!(
        at::<A>(|p| p.coding.reference_frame_update = true),
        (283, vec![0x04])
    );
    assert_eq!(at::<A>(|p| p.format.frame_type = 3), (284, vec![0x03]));
    assert_eq!(at::<A>(|p| p.format.show_frame = true), (284, vec![0x04]));
    assert_eq!(at::<A>(|p| p.format.mono_chrome = true), (284, vec![0x40]));
    assert_eq!(at::<A>(|p| p.primary_ref_frame = 7), (285, vec![7]));
    assert_eq!(at::<A>(|p| p.order_hint = 1), (286, vec![1]));
    assert_eq!(at::<A>(|p| p.order_hint_bits = 7), (287, vec![7]));
    assert_eq!(at::<A>(|p| p.frame_refs[0].width = 1), (288, vec![1]));
    assert_eq!(at::<A>(|p| p.frame_refs[0].wmmat[0] = 1), (296, vec![1]));
    assert_eq!(at::<A>(|p| p.frame_refs[6].index = 7), (537, vec![7]));
    assert_eq!(
        at::<A>(|p| p.ref_frame_map_texture_index[0] = 1),
        (540, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.ref_frame_map_texture_index[7] = 1),
        (547, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.loop_filter.filter_level[0] = 1),
        (548, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.loop_filter.filter_level_v = 1),
        (551, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.loop_filter.sharpness_level = 1),
        (552, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.loop_filter.delta_lf_present = true),
        (553, vec![0x08])
    );
    assert_eq!(at::<A>(|p| p.loop_filter.ref_deltas[0] = 1), (554, vec![1]));
    assert_eq!(
        at::<A>(|p| p.loop_filter.mode_deltas[0] = 1),
        (562, vec![1])
    );
    assert_eq!(at::<A>(|p| p.loop_filter.delta_lf_res = 1), (564, vec![1]));
    assert_eq!(
        at::<A>(|p| p.loop_filter.frame_restoration_type[0] = 1),
        (565, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.loop_filter.log2_restoration_unit_size[0] = 6),
        (568, vec![6])
    );
    assert_eq!(
        at::<A>(|p| p.quantization.delta_q_res = 3),
        (576, vec![0x06])
    );
    assert_eq!(at::<A>(|p| p.quantization.base_qindex = 1), (577, vec![1]));
    assert_eq!(at::<A>(|p| p.quantization.v_ac_delta_q = 1), (582, vec![1]));
    assert_eq!(at::<A>(|p| p.quantization.qm_y = 0xFF), (583, vec![0xFF]));
    assert_eq!(at::<A>(|p| p.quantization.qm_v = 0xFF), (585, vec![0xFF]));
    assert_eq!(at::<A>(|p| p.cdef.bits = 3), (588, vec![0x0C]));
    assert_eq!(
        at::<A>(|p| p.cdef.y_strengths[0].secondary = 3),
        (589, vec![0xC0])
    );
    assert_eq!(
        at::<A>(|p| p.cdef.uv_strengths[0].primary = 1),
        (597, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.cdef.uv_strengths[7].primary = 1),
        (604, vec![1])
    );
    assert_eq!(at::<A>(|p| p.interp_filter = 4), (605, vec![4]));
    assert_eq!(
        at::<A>(|p| p.segmentation.temporal_update = true),
        (606, vec![0x08])
    );
    assert_eq!(
        at::<A>(|p| p.segmentation.feature_mask[0] = 1),
        (610, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.segmentation.feature_data[0][0] = 1),
        (618, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.segmentation.feature_data[7][7] = 1),
        (744, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.film_grain.apply_grain = true),
        (746, vec![0x01])
    );
    assert_eq!(
        at::<A>(|p| p.film_grain.matrix_coeff_is_identity = true),
        (747, vec![0x10])
    );
    assert_eq!(at::<A>(|p| p.film_grain.grain_seed = 1), (748, vec![1]));
    assert_eq!(
        at::<A>(|p| p.film_grain.scaling_points_y[0][0] = 1),
        (750, vec![1])
    );
    assert_eq!(at::<A>(|p| p.film_grain.num_y_points = 1), (778, vec![1]));
    assert_eq!(
        at::<A>(|p| p.film_grain.scaling_points_cb[0][0] = 1),
        (779, vec![1])
    );
    assert_eq!(at::<A>(|p| p.film_grain.num_cb_points = 1), (799, vec![1]));
    assert_eq!(
        at::<A>(|p| p.film_grain.scaling_points_cr[0][0] = 1),
        (800, vec![1])
    );
    assert_eq!(at::<A>(|p| p.film_grain.num_cr_points = 1), (820, vec![1]));
    assert_eq!(at::<A>(|p| p.film_grain.ar_coeffs_y[0] = 1), (821, vec![1]));
    assert_eq!(
        at::<A>(|p| p.film_grain.ar_coeffs_cb[0] = 1),
        (845, vec![1])
    );
    assert_eq!(
        at::<A>(|p| p.film_grain.ar_coeffs_cr[24] = 1),
        (894, vec![1])
    );
    assert_eq!(at::<A>(|p| p.film_grain.cb_mult = 1), (895, vec![1]));
    assert_eq!(at::<A>(|p| p.film_grain.cr_luma_mult = 1), (898, vec![1]));
    assert_eq!(at::<A>(|p| p.film_grain.cb_offset = 1), (900, vec![1]));
    assert_eq!(at::<A>(|p| p.film_grain.cr_offset = 1), (902, vec![1]));
    assert_eq!(
        at::<A>(|p| p.status_report_feedback_number = 1),
        (908, vec![1])
    );
}

fn check_dump(stream: &str, pictures: &[Assembled]) -> Vec<String> {
    let path = root().join(format!("tests/golden/dxva/{stream}.json"));
    let Ok(text) = std::fs::read_to_string(&path) else {
        return vec![format!("{stream}: no dump at {}", path.display())];
    };
    let golden: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(golden["stream"], stream);
    assert!(matches!(golden["source"].as_str(), Some("hand" | "bench")));
    (golden_mismatches(&golden, pictures).into_iter())
        .map(|m| format!("{stream}: {m}"))
        .collect()
}

#[test]
fn buffers_equal_golden_dumps() {
    if blessing() {
        eprintln!(
            "FIN_BLESS_DXVA=1 re-blesses only from the Windows bench's T3 rows \
             (tests/d3d11va_decode.rs); this test compares"
        );
    }
    let mut bad = Vec::new();
    for name in vectors() {
        let pictures = vp9_pictures(&packets(&name)).unwrap();
        pictures.iter().for_each(check_assembled);
        bad.extend(check_dump(&name, &pictures));
    }
    let pictures = av1_pictures(&units(&svt_spec(), SvtKnobs::default())).unwrap();
    pictures.iter().for_each(check_assembled);
    bad.extend(check_dump("svt-av1-8bit-320x180", &pictures));
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn refs_by_surface_index() {
    // VP9: the target and every slot by surface, the frame's three references through its
    // `ref_frame_idx`, each slot's size the size of the picture decoded into that surface.
    for name in [
        "vp90-2-10-show-existing-frame",
        "vp90-2-21-resize_inter_320x180_5_1-2",
    ] {
        let pk = packets(name);
        let pictures = vp9_pictures(&pk).unwrap();
        let headers = vp9_headers(&pk);
        assert_eq!(pictures.len(), headers.len(), "{name}");
        let mut size_of = std::collections::HashMap::new();
        for (a, h) in pictures.iter().zip(&headers) {
            let p = &vp9_of(a).pic;
            for (i, &e) in p.ref_frame_map.iter().enumerate() {
                if e != NO_PICTURE {
                    let size = (p.ref_frame_coded_width[i], p.ref_frame_coded_height[i]);
                    assert_eq!(Some(&size), size_of.get(&e), "{name}: slot {i}");
                }
            }
            let intra = !p.frame_type || h.intra_only;
            for (k, &slot) in h.ref_frame_idx.iter().enumerate() {
                let want = p.ref_frame_map[usize::from(slot)];
                assert_eq!(p.frame_refs[k], want, "{name}: reference {k}");
                if !intra {
                    assert_ne!(want, NO_PICTURE, "{name}: an inter frame's reference");
                }
            }
            if intra {
                // The refreshed slots are passed empty: the target is never a reference.
                for i in 0..8 {
                    if h.refresh_frame_flags >> i & 1 == 1 {
                        assert_eq!(p.ref_frame_map[i], NO_PICTURE, "{name}: slot {i}");
                    }
                }
            }
            assert!(
                !p.ref_frame_map.contains(&p.curr_pic),
                "{name}: target is a reference"
            );
            size_of.insert(p.curr_pic, (h.width, h.height));
        }
    }
    // AV1: `RefFrameMapTextureIndex` holds surfaces, `frame_refs[i].Index` the slot.
    let u = units(&svt_spec(), SvtKnobs::default());
    let pictures = av1_pictures(&u).unwrap();
    let headers = av1_headers(&u);
    assert_eq!(pictures.len(), headers.len());
    let mut size_of = std::collections::HashMap::new();
    for (a, h) in pictures.iter().zip(&headers) {
        let (p, _) = av1_of(a);
        for (i, r) in p.frame_refs.iter().enumerate() {
            let slot = h.ref_frame_idx[i];
            let surface = p.ref_frame_map_texture_index[usize::from(slot)];
            if h.frame_is_intra {
                // An intra frame references nothing, whatever its slots hold.
                assert_eq!(r.index, NO_PICTURE, "reference {i}");
                continue;
            }
            assert_eq!(r.index, slot, "reference {i}");
            assert_eq!(
                Some(&(r.width, r.height)),
                size_of.get(&surface),
                "reference {i}"
            );
        }
        size_of.insert(p.curr_pic_texture_index, (h.upscaled_width, h.frame_height));
    }
    assert_eq!(surface_index(SurfaceId(23)), 23);
}

#[test]
fn tile_offsets_exact() {
    // Two frames of four tiles in two tile groups (tile `i`: `10 + i` bytes of `0x50 + i`):
    // every tile's `DataOffset` and `DataSize` point at its own bytes in the one bitstream
    // buffer, the groups' payloads back to back, padded to 128 bytes with zeros.
    let s = av1_streams::tile_groups(false);
    let pictures = av1_pictures(&s.units).unwrap();
    assert_eq!(pictures.len(), 2);
    for a in &pictures {
        check_assembled(a);
        let (pic, tiles) = av1_of(a);
        assert_eq!((pic.tiles.cols, pic.tiles.rows), (4, 1));
        assert_eq!(tiles.len(), 4);
        for (i, t) in tiles.iter().enumerate() {
            assert_eq!((t.row, t.column), (0, i as u16));
            assert_eq!(t.data_size as usize, 10 + i, "tile {i}");
            let at = t.data_offset as usize;
            let bytes = &a.bitstream[at..at + t.data_size as usize];
            assert!(
                bytes.iter().all(|&b| b == 0x50 + i as u8),
                "tile {i}: {bytes:?}"
            );
        }
        // Group 1 starts where group 0's payload ends.
        assert!(tiles[1].data_offset > tiles[0].data_offset + tiles[0].data_size);
        let end = tiles[3].data_offset + tiles[3].data_size;
        assert_eq!(
            a.bitstream.len(),
            (end as usize).next_multiple_of(BITSTREAM_ALIGN)
        );
        assert!(a.bitstream[end as usize..].iter().all(|&b| b == 0));
    }
    // A single-group frame (SVT-AV1): offsets are the parser's, from the payload's start.
    let u = units(&svt_spec(), SvtKnobs::default());
    for a in av1_pictures(&u).unwrap() {
        let (_, tiles) = av1_of(&a);
        assert_eq!(tiles.len(), 1);
        assert!(tiles[0].data_offset as usize + tiles[0].data_size as usize <= a.bitstream.len());
    }
}

/// Pattern frame `i` with value noise SVT-AV1's grain estimator models.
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
fn grain_fields_filled() {
    let spec = ClipSpec {
        frames: 12,
        size: Size::new(128, 96),
        keyint: 12,
        ..ClipSpec::default()
    };
    let knobs = SvtKnobs {
        film_grain: 20,
        ..SvtKnobs::default()
    };
    let u: Vec<Vec<u8>> = av1_packets_with(&spec, knobs, |i| noisy(&spec, i))
        .unwrap()
        .into_iter()
        .map(|p| p.data)
        .collect();
    let pictures = av1_pictures(&u).unwrap();
    let headers = av1_headers(&u);
    let mut grained = 0;
    for (a, h) in pictures.iter().zip(&headers) {
        let (p, _) = av1_of(a);
        let (g, fg) = (&h.film_grain_params, &p.film_grain);
        assert!(p.coding.film_grain, "film_grain_params_present");
        if !g.apply_grain {
            assert_eq!(*fg, FilmGrainAv1::default(), "no grain: all zero");
            continue;
        }
        grained += 1;
        assert!(fg.apply_grain && fg.num_y_points > 0);
        assert_eq!(fg.grain_seed, g.grain_seed);
        assert_eq!(fg.scaling_shift_minus8, g.grain_scaling_minus_8);
        assert_eq!(u32::from(fg.ar_coeff_lag), g.ar_coeff_lag);
        assert_eq!(fg.ar_coeff_shift_minus6, g.ar_coeff_shift_minus_6);
        assert_eq!(fg.grain_scale_shift, g.grain_scale_shift);
        assert_eq!(fg.overlap_flag, g.overlap_flag);
        assert_eq!(fg.clip_to_restricted_range, g.clip_to_restricted_range);
        assert!(!fg.matrix_coeff_is_identity, "a BT.709 clip");
        assert_eq!(
            (fg.num_y_points, fg.num_cb_points, fg.num_cr_points),
            (g.num_y_points, g.num_cb_points, g.num_cr_points)
        );
        for i in 0..14 {
            let want = match i < usize::from(g.num_y_points) {
                true => [g.point_y_value[i], g.point_y_scaling[i]],
                false => [0, 0],
            };
            assert_eq!(fg.scaling_points_y[i], want, "luma point {i}");
        }
        for i in 0..usize::from(g.num_cb_points) {
            assert_eq!(
                fg.scaling_points_cb[i],
                [g.point_cb_value[i], g.point_cb_scaling[i]]
            );
        }
        // Raw: the `+ 128` values as coded.
        assert_eq!(fg.ar_coeffs_y[..], g.ar_coeffs_y_plus_128[..24]);
        assert_eq!(fg.ar_coeffs_cb[..], g.ar_coeffs_cb_plus_128[..25]);
        assert_eq!(fg.ar_coeffs_cr[..], g.ar_coeffs_cr_plus_128[..25]);
        assert_eq!((fg.cb_mult, fg.cb_luma_mult), (g.cb_mult, g.cb_luma_mult));
        assert_eq!((fg.cr_mult, fg.cr_luma_mult), (g.cr_mult, g.cr_luma_mult));
        assert_eq!(
            (fg.cb_offset, fg.cr_offset),
            (g.cb_offset as i16, g.cr_offset as i16)
        );
    }
    assert!(grained > 0, "no frame applies grain");
}

/// The coded literal of a VP9 interpolation filter type (VP9 §7.2, `literal_to_type`'s
/// inverse).
fn literal(f: InterpolationFilter) -> u8 {
    match f {
        InterpolationFilter::EightTapSmooth => 0,
        InterpolationFilter::EightTap => 1,
        InterpolationFilter::EightTapSharp => 2,
        InterpolationFilter::Bilinear => 3,
        InterpolationFilter::Switchable => 4,
    }
}

#[test]
fn fixed_interp_filter_is_spec_type() {
    // `vp90-2-02-size-08x08`'s inter frames use the fixed EIGHTTAP (type 0, coded literal 1)
    // and EIGHTTAP_SMOOTH (type 1, literal 0) filters, the pair `literal_to_type` swaps.
    // Revision 5 proved the type on the bench: the literal broke every fixed-filter inter frame.
    let pk = packets("vp90-2-02-size-08x08");
    let pictures = vp9_pictures(&pk).unwrap();
    let headers = vp9_headers(&pk);
    let (mut fixed, mut seen) = (0, std::collections::BTreeSet::new());
    for (k, (a, h)) in pictures.iter().zip(&headers).enumerate() {
        let p = &vp9_of(a).pic;
        assert_eq!(p.interp_filter, h.interpolation_filter as u8, "frame {k}");
        if p.frame_type && h.interpolation_filter != InterpolationFilter::Switchable {
            fixed += 1;
            seen.insert(p.interp_filter);
            assert_ne!(
                p.interp_filter,
                literal(h.interpolation_filter),
                "frame {k}: the literal"
            );
        }
    }
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        [0, 1],
        "EIGHTTAP and SMOOTH"
    );
    assert!(fixed >= 9, "{fixed} fixed-filter inter frames");
    // The filling is the identity on the specification's types.
    for (f, t) in [
        (InterpolationFilter::EightTap, 0),
        (InterpolationFilter::EightTapSmooth, 1),
        (InterpolationFilter::EightTapSharp, 2),
        (InterpolationFilter::Bilinear, 3),
        (InterpolationFilter::Switchable, 4),
    ] {
        assert_eq!(f as u8, t);
    }
}

#[test]
fn qm_ff_without_matrix() {
    let u = units(&svt_spec(), SvtKnobs::default());
    let headers = av1_headers(&u);
    for (a, h) in av1_pictures(&u).unwrap().iter().zip(&headers) {
        assert!(!h.quantization_params.using_qmatrix);
        let q = &av1_of(a).0.quantization;
        assert_eq!((q.qm_y, q.qm_u, q.qm_v), (0xFF, 0xFF, 0xFF));
    }
    // With matrices, the parser's levels pass through.
    let knobs = SvtKnobs {
        quant_matrix: true,
        ..SvtKnobs::default()
    };
    let u = units(&svt_spec(), knobs);
    let headers = av1_headers(&u);
    let mut with = 0;
    for (a, h) in av1_pictures(&u).unwrap().iter().zip(&headers) {
        let (q, p) = (&h.quantization_params, &av1_of(a).0.quantization);
        if q.using_qmatrix {
            with += 1;
            assert_eq!(
                (u32::from(p.qm_y), u32::from(p.qm_u), u32::from(p.qm_v)),
                (q.qm_y, q.qm_u, q.qm_v)
            );
            assert!(p.qm_y < 16);
        }
    }
    assert!(with > 0, "enable-qm gave no frame with a matrix");
}

#[test]
fn global_motion_params_filled() {
    // An `av1w` inter frame whose LAST and ALTREF have a warp model (PATCHES.md 13 made the
    // parser read them back): `frame_refs[i]` carries reference frame `i + 1`'s model.
    let one = 1 << 16;
    let identity = [0, 0, one, 0, 0, one];
    for (m, kind) in [
        (
            GlobalMotion::Affine([1024, -2048, one, -600, 900, one + 1000]),
            WarpModelType::Affine,
        ),
        (
            GlobalMotion::RotZoom([1024, 2048, one, 4000]),
            WarpModelType::RotZoom,
        ),
        (
            GlobalMotion::Translation([8192, -16384]),
            WarpModelType::Translation,
        ),
    ] {
        let seq = SeqHeader::default();
        let h = FrameHeader {
            kind: FrameKind::Inter,
            global_motion: [Some(m), None, None, None, None, None, Some(m)],
            ..FrameHeader::default()
        };
        let mut unit = av1w::temporal_delimiter();
        unit.extend(av1w::sequence_header(&seq).data);
        unit.extend(av1w::frame(&seq, &FrameHeader::default(), None, &av1w::tiles(1, 8, 1)).data);
        let mut second = av1w::temporal_delimiter();
        second.extend(av1w::frame(&seq, &h, None, &av1w::tiles(1, 8, 2)).data);
        let u = vec![unit, second];
        let pictures = av1_pictures(&u).unwrap();
        let headers = av1_headers(&u);
        let (p, _) = av1_of(&pictures[1]);
        let gm = &headers[1].global_motion_params;
        for (i, r) in p.frame_refs.iter().enumerate() {
            let model = i == 0 || i == 6;
            let (want, t) = match model {
                true => (m.params(), kind),
                false => (identity, WarpModelType::Identity),
            };
            assert_eq!(r.wmmat, want, "{m:?}: reference {i}");
            assert_eq!(r.wmtype, t as u8, "{m:?}: reference {i}");
            assert_eq!(r.wminvalid, !gm.warp_valid[i + 1], "{m:?}: reference {i}");
        }
        // The key frame before it has no global motion.
        let (k, _) = av1_of(&pictures[0]);
        assert!(k.frame_refs.iter().all(|r| r.wmtype == 0));
    }
}

#[test]
fn global_motion_clip_has_warps() {
    // The Windows row `t3_av1_global_motion_equals_dav1d` (issue #280) decodes this clip: SVT-AV1
    // at preset 4 codes the zoom as global motion, which reaches `frame_refs`.
    let spec = ClipSpec {
        frames: 24,
        keyint: 24,
        preset: 4,
        ..ClipSpec::default()
    };
    let u: Vec<Vec<u8>> = av1_packets_with(&spec, SvtKnobs::default(), |i| zooming_frame(&spec, i))
        .unwrap()
        .into_iter()
        .map(|p| p.data)
        .collect();
    let pictures = av1_pictures(&u).unwrap();
    let warped = (pictures.iter())
        .filter(|a| av1_of(a).0.frame_refs.iter().any(|r| r.wmtype != 0))
        .count();
    assert!(
        warped > 0,
        "no global motion in {} pictures",
        pictures.len()
    );
}

#[test]
fn fuzz_seeds_replay() {
    // The `dxva_fill` target's body over its seeds and committed regressions (a finding is a
    // panic in `check_assembled` or the fuzz body's checks).
    let seeds = dxva_seeds(&vectors_dir()).unwrap();
    let frames: usize = seeds.iter().map(|(_, data)| run_dxva(data)).sum();
    assert!(frames > 100, "{frames} frames from {} seeds", seeds.len());
    let dir = root().join("fuzz/regressions/dxva_fill");
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries {
            run_dxva(&std::fs::read(e.unwrap().path()).unwrap());
        }
    }
}

/// An AV1 picture into surface 2 with slot 0 holding surface 5 (every `ref_frame_idx` 0).
fn av1_slot0(intra: bool) -> PicParamsAv1 {
    let seq = SequenceHeaderObu::default();
    let fh = FrameHeaderObu {
        frame_type: if intra {
            FrameType::IntraOnlyFrame
        } else {
            FrameType::InterFrame
        },
        frame_is_intra: intra,
        ..FrameHeaderObu::default()
    };
    let mut refs = [None; REF_SLOTS];
    refs[0] = Some(SurfaceId(5));
    let pic = PictureDesc {
        target: SurfaceId(2),
        coded: (64, 64),
        bit_depth: 8,
        codec: CodecPicture::Av1 {
            seq: &seq,
            frame: &fh,
            refs,
            ref_sizes: [(64, 64); REF_SLOTS],
        },
    };
    let group = TileGroup {
        tiles: &[],
        base: 0,
    };
    av1_buffers(&pic, &group).unwrap().pic
}

#[test]
fn av1_intra_only_advertises_no_reference() {
    // An intra-only frame's default `ref_frame_idx` all name slot 0; with slot 0 holding a
    // surface, its seven references are still empty (0xFF), and the slot keeps its surface in
    // `RefFrameMapTextureIndex`.
    let p = av1_slot0(true);
    assert!(
        p.frame_refs.iter().all(|r| r.index == NO_PICTURE),
        "{:?}",
        p.frame_refs
    );
    assert_eq!(p.ref_frame_map_texture_index[0], 5);
    assert!(
        p.ref_frame_map_texture_index[1..]
            .iter()
            .all(|&e| e == NO_PICTURE)
    );
    // The same slots on an inter frame are its references.
    let p = av1_slot0(false);
    assert!(
        p.frame_refs.iter().all(|r| r.index == 0),
        "{:?}",
        p.frame_refs
    );
}

#[test]
fn vp9_header_lengths_past_the_frame_refused() {
    // The uncompressed and compressed headers must lie inside the frame's own bytes (the
    // parser reads them from the rest of the superframe): one byte short is refused.
    let header = Vp9Header {
        uncompressed_header_size_in_bytes: 20,
        header_size_in_bytes: 40,
        ..Vp9Header::default()
    };
    for (len, ok) in [(60, true), (59, false), (0, false)] {
        let frame = vec![0u8; len];
        let pic = PictureDesc {
            target: SurfaceId(0),
            coded: (64, 64),
            bit_depth: 8,
            codec: CodecPicture::Vp9 {
                header: &header,
                frame: &frame,
                refs: [None; REF_SLOTS],
                ref_sizes: [(0, 0); REF_SLOTS],
                use_prev_frame_mvs: false,
            },
        };
        let r = Assembler::default().begin(&pic);
        assert_eq!(r.is_ok(), ok, "{len} bytes: {r:?}");
        if let Err(e) = r {
            assert_eq!(e.code, "DECODE_FAILED");
            assert_eq!(e.details["reason"], "headerSize");
        }
    }
}

#[test]
fn vp9_submitted_frame_rechecked_against_its_headers() {
    // #979: `begin` checks the picture's frame, but the driver reads the frame submitted; one
    // shorter than the headers is refused there too, and a full one is taken.
    let header = Vp9Header {
        uncompressed_header_size_in_bytes: 20,
        header_size_in_bytes: 40,
        ..Vp9Header::default()
    };
    let frame = vec![0u8; 60];
    let pic = PictureDesc {
        target: SurfaceId(0),
        coded: (64, 64),
        bit_depth: 8,
        codec: CodecPicture::Vp9 {
            header: &header,
            frame: &frame,
            refs: [None; REF_SLOTS],
            ref_sizes: [(0, 0); REF_SLOTS],
            use_prev_frame_mvs: false,
        },
    };
    let mut a = Assembler::default();
    a.begin(&pic).unwrap();
    let e = a
        .add(&Unit::Vp9 {
            frame: &frame[..59],
        })
        .unwrap_err();
    assert_eq!(e.code, "DECODE_FAILED");
    assert_eq!(e.details["reason"], "headerSize", "{e:?}");
    a.add(&Unit::Vp9 { frame: &frame }).unwrap();
    let done = a.finish().unwrap();
    let DxvaPicture::Vp9(b) = &done.picture else {
        panic!("{:?}", done.picture)
    };
    assert_eq!(b.slice.slice_bytes_in_buffer, 60);
}

#[test]
fn vp9_truncated_frame_refused_through_the_fuzz_body() {
    // A key frame cut one byte past its uncompressed header: the parser still reads the
    // declared compressed-header size, which now runs past the frame. The `dxva_fill` body
    // (and its `check_assembled` invariant) sees it refused, not assembled.
    let pk = packets("vp90-2-02-size-130x132");
    let h = vp9_headers(&pk[..1]).remove(0);
    assert!(h.header_size_in_bytes > 1, "{}", h.header_size_in_bytes);
    let cut = usize::from(h.uncompressed_header_size_in_bytes) + 1;
    assert_eq!(run_dxva(&join(0, &[&pk[0][..cut]])), 0);
}
