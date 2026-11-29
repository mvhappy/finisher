//! The D3D11VA device, profiles and surfaces (6B-2 plan Task 11; Decisions 5, 8, 9, 10 and
//! revision 5), with a scripted DXGI/D3D11 fake on every OS: the adapter choice (pinned, other
//! GPU, override, WARP), the capabilities for the VP9 and AV1 profiles only, the decoder config,
//! the texture-array pool's bounds, the staging download and the `!Send` marker.
//!
//! The Windows hardware rows (`mod hardware`) run only with `FIN_REQUIRE_D3D11VA=1` on the
//! Windows GPU bench and skip with a notice otherwise.

use std::time::{Duration, Instant};

use fin_codecs::d3d11va::dxva::BufferKind;
use fin_codecs::d3d11va::{
    ADAPTER_ENV, ArrayPlan, COPY_PATH, D3d11va, D3d11vaCaps, DXVA_NO_ENCRYPT, DecoderConfigDesc,
    DxvaProfile, Guid, MAX_ARRAY_SIZE, Mapped, PROBE_SIZE, VideoDevice, array_size, begin_pending,
    choose, choose_config, download_deadline, hr_error, parse_override, plan,
};
use fin_codecs::stateless::{MAX_SURFACES, MAX_SURFACES_LARGE, SurfaceFormat, SurfaceId};
use fin_codecs::testing::d3d11va_fake::{FakeAdapter, FakeDevice, FakeHost, Query, sample};
use fin_codecs::{DeadlineRule, is_device_removed, is_gpu_hang};
use fin_media::{ColourTags, PixelFormat, VideoCodec};

const VP9_0: Guid = DxvaProfile::Vp9Profile0.guid();
const VP9_2: Guid = DxvaProfile::Vp9Profile2.guid();
const AV1_0: Guid = DxvaProfile::Av1Profile0.guid();
// What a real driver lists beside them (Microsoft's published GUID values): the fake lists
// them so the test proves `d3d11va` never asks about them (OD1, Decision 5).
const H264_VLD_NOFGT: Guid = Guid(0x1b81be68_a0c7_11d3_b984_00c04f2e73c5);
const HEVC_VLD_MAIN: Guid = Guid(0x5b11d51b_2f4c_4452_bcc3_09f2a1160cc0);
const HEVC_VLD_MAIN10: Guid = Guid(0x107af0e0_ef1a_4d19_aba8_67a163073d13);
const SOME_ENCRYPTION: Guid = Guid(0x2ad4e1a1_0000_4c4e_9a4b_0123456789ab);

const IGPU: u64 = 0x0000_0001_0000_1111;
const DGPU: u64 = 0x0000_0001_0000_2222;
const WARP: u64 = 0x0000_0001_0000_3333;

fn raw_config(index: u32) -> DecoderConfigDesc {
    DecoderConfigDesc {
        index,
        bitstream_raw: 1,
        encryption: DXVA_NO_ENCRYPT,
        min_surfaces: 0,
    }
}

/// A GPU listing every 6B-2 profile with both formats (as the bench's AMD adapters do).
fn full(luid: u64, device: u32) -> FakeAdapter {
    FakeAdapter::gpu(luid, 0x1002, device)
        .listing(VP9_0, &[SurfaceFormat::Nv12])
        .listing(VP9_2, &[SurfaceFormat::Nv12, SurfaceFormat::P010])
        .listing(AV1_0, &[SurfaceFormat::Nv12, SurfaceFormat::P010])
}

/// An iGPU with VP9 profile 0 and nothing else.
fn vp9_only(luid: u64) -> FakeAdapter {
    FakeAdapter::gpu(luid, 0x1002, 0x164e).listing(VP9_0, &[SurfaceFormat::Nv12])
}

#[test]
fn pinned_adapter_with_profile_chosen() {
    let host = FakeHost::new(vec![full(IGPU, 0x164e), full(DGPU, 0x7550)]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Av1, 8)
        .unwrap()
        .expect("the pinned adapter decodes AV1");
    assert_eq!(c.adapter.luid, DGPU);
    assert!(!c.other_adapter && !c.overridden);
    assert_eq!(c.note(), None);
    // Only the pinned adapter was opened.
    assert_eq!(host.opened(), vec![DGPU]);
    // With no pin, the host's default adapter (6B-1's choice) counts as pinned.
    let host = FakeHost::new(vec![full(IGPU, 0x164e), full(DGPU, 0x7550)]).with_default(DGPU);
    let c = choose(&host, None, None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    assert_eq!((c.adapter.luid, c.other_adapter), (DGPU, false));
}

#[test]
fn pinned_without_profile_falls_back_and_notes_it() {
    let host = FakeHost::new(vec![vp9_only(IGPU), full(DGPU, 0x7550)]);
    let c = choose(&host, Some(IGPU), None, VideoCodec::Av1, 8)
        .unwrap()
        .expect("another GPU decodes AV1");
    assert_eq!(c.adapter.luid, DGPU);
    assert!(c.other_adapter);
    assert_eq!(c.note(), Some("otherDecodeAdapter"));
    assert_eq!(host.opened(), vec![IGPU, DGPU]);
    // The pinned adapter keeps VP9.
    let c = choose(&host, Some(IGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    assert_eq!((c.adapter.luid, c.other_adapter), (IGPU, false));
    // No adapter with the profile: no device, no error.
    let host = FakeHost::new(vec![vp9_only(IGPU)]);
    assert!(
        choose(&host, Some(IGPU), None, VideoCodec::Av1, 8)
            .unwrap()
            .is_none()
    );
}

#[test]
fn adapter_is_none_while_copy_path_is_cpu() {
    assert_eq!(COPY_PATH, "cpu");
    let host = FakeHost::new(vec![vp9_only(IGPU), full(DGPU, 0x7550)]);
    let c = choose(&host, Some(IGPU), None, VideoCodec::Av1, 8)
        .unwrap()
        .unwrap();
    // The registry's same-adapter filter must not drop `d3d11va` (Decision 10) ...
    assert_eq!(c.registry_adapter(), None);
    // ... while the report records the adapter it decodes on.
    let b = c.report_adapter();
    assert_eq!(b.luid, Some(DGPU));
    assert_eq!((b.id.vendor_id, b.id.device_id), (0x1002, 0x7550));
}

#[test]
fn override_wins() {
    assert_eq!(ADAPTER_ENV, "FIN_D3D11VA_ADAPTER");
    assert_eq!(parse_override("0x0000000100002222").unwrap(), DGPU);
    assert_eq!(parse_override(" 100002222 ").unwrap(), DGPU);
    assert_eq!(parse_override("100002222").unwrap(), DGPU);
    for bad in ["", "0x", "zz", "1234567890abcdef0"] {
        let e = parse_override(bad).unwrap_err();
        assert_eq!(e.code, "GPU_UNAVAILABLE", "{bad:?}");
        assert_eq!(e.details["reason"], "badAdapterPin", "{bad:?}");
    }
    // The pinned adapter has the profile; the override still wins.
    let host = FakeHost::new(vec![full(IGPU, 0x164e), full(DGPU, 0x7550)]);
    let c = choose(&host, Some(IGPU), Some(DGPU), VideoCodec::Av1, 8)
        .unwrap()
        .unwrap();
    assert_eq!(c.adapter.luid, DGPU);
    assert!(c.overridden && !c.other_adapter);
    assert_eq!(host.opened(), vec![DGPU]);
    // An override without the profile is not replaced by another adapter.
    let host = FakeHost::new(vec![vp9_only(IGPU), full(DGPU, 0x7550)]);
    assert!(
        choose(&host, Some(DGPU), Some(IGPU), VideoCodec::Av1, 8)
            .unwrap()
            .is_none()
    );
    assert_eq!(host.opened(), vec![IGPU]);
    // An override naming no adapter is typed.
    let Err(e) = choose(&host, None, Some(0xdead), VideoCodec::Vp9, 8) else {
        panic!("an override naming no adapter chose one");
    };
    assert_eq!(e.code, "GPU_UNAVAILABLE");
    assert_eq!(e.details["reason"], "adapterMissing");
}

#[test]
fn h264_hevc_profiles_never_queried() {
    let adapter = FakeAdapter::gpu(DGPU, 0x1002, 0x7550)
        .listing(H264_VLD_NOFGT, &[SurfaceFormat::Nv12])
        .listing(HEVC_VLD_MAIN, &[SurfaceFormat::Nv12])
        .listing(HEVC_VLD_MAIN10, &[SurfaceFormat::P010])
        .listing(VP9_0, &[SurfaceFormat::Nv12])
        .listing(AV1_0, &[SurfaceFormat::Nv12, SurfaceFormat::P010]);
    let host = FakeHost::new(vec![adapter]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    let profiles: Vec<DxvaProfile> = c.caps.rows.iter().map(|r| r.profile).collect();
    assert_eq!(
        profiles,
        vec![
            DxvaProfile::Vp9Profile0,
            DxvaProfile::Av1Profile0,
            DxvaProfile::Av1Profile0
        ]
    );
    for r in &c.caps.rows {
        assert!(
            matches!(r.codec, VideoCodec::Vp9 | VideoCodec::Av1),
            "{r:?}"
        );
    }
    let banned = [H264_VLD_NOFGT, HEVC_VLD_MAIN, HEVC_VLD_MAIN10];
    let log = host.log();
    assert!(log.iter().any(|q| matches!(q, Query::Profiles(_))));
    for q in &log {
        if let Some(g) = q.profile() {
            assert!(!banned.contains(&g), "queried {g:?}: {q:?}");
            assert!(DxvaProfile::of(g).is_some(), "queried {g:?}: {q:?}");
        }
    }
    // The type has no other profile to name.
    assert_eq!(DxvaProfile::ALL.len(), 3);
}

#[test]
fn p010_only_where_format_checked() {
    let adapter = FakeAdapter::gpu(DGPU, 0x1002, 0x7550).listing(AV1_0, &[SurfaceFormat::Nv12]);
    let host = FakeHost::new(vec![adapter]);
    assert!(
        choose(&host, Some(DGPU), None, VideoCodec::Av1, 10)
            .unwrap()
            .is_none(),
        "no P010 row without CheckVideoDecoderFormat's yes"
    );
    let c = choose(&host, Some(DGPU), None, VideoCodec::Av1, 8)
        .unwrap()
        .unwrap();
    assert_eq!(c.caps.rows.len(), 1);
    assert_eq!(c.caps.rows[0].format, SurfaceFormat::Nv12);
    assert!(c.caps.row(VideoCodec::Av1, 10).is_none());
    assert!(
        host.log()
            .contains(&Query::Format(DGPU, AV1_0, SurfaceFormat::P010)),
        "the P010 answer came from the format check"
    );
    // The device refuses 10-bit surfaces it has no row for.
    let mut d = D3d11va::new(c, VideoCodec::Av1);
    let e = d
        .alloc_surfaces(SurfaceFormat::P010, (1920, 1080), 14)
        .unwrap_err();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["reason"], "bitDepth");
    // With P010 checked, the 10-bit row is there.
    let host = FakeHost::new(vec![full(DGPU, 0x7550)]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Av1, 10)
        .unwrap()
        .unwrap();
    assert_eq!(
        c.caps.row(VideoCodec::Av1, 10).map(|r| r.format),
        Some(SurfaceFormat::P010)
    );
}

#[test]
fn vp9_profile2_uses_p010() {
    // The bench lists NV12 too for VP9 profile 2; 6B-2 decodes it to P010 only.
    let host = FakeHost::new(vec![full(DGPU, 0x7550)]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Vp9, 10)
        .unwrap()
        .unwrap();
    let rows: Vec<_> = c
        .caps
        .rows
        .iter()
        .filter(|r| r.profile == DxvaProfile::Vp9Profile2)
        .collect();
    assert_eq!(rows.len(), 1, "{:?}", c.caps.rows);
    assert_eq!(
        (rows[0].bit_depth, rows[0].format),
        (10, SurfaceFormat::P010)
    );
    assert!(
        !host
            .log()
            .contains(&Query::Format(DGPU, VP9_2, SurfaceFormat::Nv12)),
        "VP9 profile 2 is never asked about NV12"
    );
    let mut d = D3d11va::new(c, VideoCodec::Vp9);
    let ids = d
        .alloc_surfaces(SurfaceFormat::P010, (1920, 1080), 14)
        .unwrap();
    assert_eq!(ids.len(), 14);
    let plan = host.arrays().pop().unwrap();
    assert_eq!(
        (plan.profile, plan.format),
        (DxvaProfile::Vp9Profile2, SurfaceFormat::P010)
    );
    // Profile 2 without P010: no 10-bit VP9 row at all.
    let adapter = FakeAdapter::gpu(DGPU, 0x1002, 0x7550)
        .listing(VP9_0, &[SurfaceFormat::Nv12])
        .listing(VP9_2, &[SurfaceFormat::Nv12]);
    let host = FakeHost::new(vec![adapter]);
    assert!(
        choose(&host, Some(DGPU), None, VideoCodec::Vp9, 10)
            .unwrap()
            .is_none()
    );
    // VP9 12-bit (profile 2) and 4:4:4 have no DXVA profile here.
    assert!(
        D3d11vaCaps::wanted(VideoCodec::Vp9, 12).is_none()
            && D3d11vaCaps::wanted(VideoCodec::H264, 8).is_none()
    );
}

#[test]
fn unencrypted_raw_config_chosen() {
    let configs = vec![
        DecoderConfigDesc {
            index: 0,
            bitstream_raw: 2,
            encryption: DXVA_NO_ENCRYPT,
            min_surfaces: 0,
        },
        DecoderConfigDesc {
            index: 1,
            bitstream_raw: 1,
            encryption: SOME_ENCRYPTION,
            min_surfaces: 0,
        },
        raw_config(2),
        raw_config(3),
    ];
    let host = FakeHost::new(vec![full(DGPU, 0x7550).configs(configs)]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    let mut d = D3d11va::new(c, VideoCodec::Vp9);
    let cfg = d.config(SurfaceFormat::Nv12, (1920, 1080)).unwrap();
    assert_eq!(cfg.index, 2);
    assert_eq!(cfg.encryption, DXVA_NO_ENCRYPT);
    // The configs were asked for this size and the caps' probe size.
    let log = host.log();
    assert!(log.contains(&Query::Configs(
        DGPU,
        VP9_0,
        (1920, 1080),
        SurfaceFormat::Nv12
    )));
    assert!(log.contains(&Query::Configs(
        DGPU,
        VP9_0,
        PROBE_SIZE,
        SurfaceFormat::Nv12
    )));
    // Only encrypted or non-raw configs: no row, and opening is typed.
    let only_bad = vec![DecoderConfigDesc {
        index: 0,
        bitstream_raw: 1,
        encryption: SOME_ENCRYPTION,
        min_surfaces: 0,
    }];
    let host = FakeHost::new(vec![full(DGPU, 0x7550).configs(only_bad.clone())]);
    assert!(
        choose(&host, Some(DGPU), None, VideoCodec::Vp9, 8)
            .unwrap()
            .is_none()
    );
    let mut dev = FakeDevice::standalone(full(DGPU, 0x7550).configs(only_bad));
    let e = choose_config(
        &mut dev,
        DxvaProfile::Vp9Profile0,
        SurfaceFormat::Nv12,
        (64, 64),
    )
    .unwrap_err();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["reason"], "profile");
}

#[test]
fn pool_bounded() {
    let host = FakeHost::new(vec![full(DGPU, 0x7550).max_size((4096, 2304))]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    let mut d = D3d11va::new(c, VideoCodec::Vp9);
    // One texture array of the asked count, aligned for the decoder.
    let ids = d
        .alloc_surfaces(SurfaceFormat::Nv12, (1920, 1080), 14)
        .unwrap();
    assert_eq!(ids, (0..14).map(SurfaceId).collect::<Vec<_>>());
    let plan = host.arrays().pop().unwrap();
    assert_eq!(
        (plan.width, plan.height, plan.count),
        (1920, 1088, 14),
        "{plan:?}"
    );
    assert_eq!(plan.visible, (1920, 1080));
    // Past the bound: refused before any array is made.
    let made = host.arrays().len();
    let e = d
        .alloc_surfaces(SurfaceFormat::Nv12, (1920, 1080), MAX_SURFACES + 1)
        .unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT");
    assert_eq!(e.details["limit"], "surfaces");
    assert_eq!(e.details["max"], MAX_SURFACES);
    assert_eq!(host.arrays().len(), made);
    // Above 4096 × 2304 the bound is lower.
    let host = FakeHost::new(vec![full(DGPU, 0x7550).max_size((8192, 4352))]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Av1, 8)
        .unwrap()
        .unwrap();
    let mut d = D3d11va::new(c, VideoCodec::Av1);
    let e = d
        .alloc_surfaces(SurfaceFormat::Nv12, (7680, 4320), MAX_SURFACES_LARGE + 1)
        .unwrap_err();
    assert_eq!(e.details["max"], MAX_SURFACES_LARGE);
    let ids = d
        .alloc_surfaces(SurfaceFormat::Nv12, (7680, 4320), MAX_SURFACES_LARGE)
        .unwrap();
    assert_eq!(ids.len(), MAX_SURFACES_LARGE);
    // AV1 surfaces are 128-aligned.
    let plan = host.arrays().pop().unwrap();
    assert_eq!((plan.width, plan.height), (7680, 4352));
    // A new allocation replaces the old one: never two arrays at once.
    d.alloc_surfaces(SurfaceFormat::Nv12, (1280, 720), 14)
        .unwrap();
    assert_eq!(host.live_arrays(), 1);
    let log = host.log();
    let last_drop = log.iter().rposition(|q| matches!(q, Query::DropArray(_)));
    let last_make = log
        .iter()
        .rposition(|q| matches!(q, Query::CreateArray(..)));
    assert!(last_drop < last_make, "{log:?}");
    // Past the decoder's own limits (no config for the size): `reason: size`.
    let host = FakeHost::new(vec![full(DGPU, 0x7550).max_size((4096, 2304))]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    let mut d = D3d11va::new(c, VideoCodec::Vp9);
    let e = d
        .alloc_surfaces(SurfaceFormat::Nv12, (8192, 4352), 14)
        .unwrap_err();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["reason"], "size");
}

#[test]
fn warp_refuses_video_device_cleanly() {
    // WARP refuses a D3D11 video device (DXGI_ERROR_UNSUPPORTED): the no-DXVA answer.
    let host = FakeHost::new(vec![FakeAdapter::warp(WARP)]);
    for codec in [VideoCodec::Vp9, VideoCodec::Av1] {
        assert!(choose(&host, Some(WARP), None, codec, 8).unwrap().is_none());
        assert!(choose(&host, None, None, codec, 8).unwrap().is_none());
    }
    // A pinned WARP (the compositor on a host without a GPU driver) falls to a hardware GPU;
    // WARP itself is never tried when it is not pinned.
    let host = FakeHost::new(vec![FakeAdapter::warp(WARP), full(DGPU, 0x7550)]);
    let c = choose(&host, Some(WARP), None, VideoCodec::Av1, 8)
        .unwrap()
        .unwrap();
    assert_eq!((c.adapter.luid, c.other_adapter), (DGPU, true));
    let host = FakeHost::new(vec![FakeAdapter::warp(WARP), vp9_only(IGPU)]);
    assert!(
        choose(&host, Some(IGPU), None, VideoCodec::Av1, 8)
            .unwrap()
            .is_none()
    );
    assert_eq!(host.opened(), vec![IGPU]);
}

#[test]
fn download_deadline_shorter_than_session() {
    for session in [
        Duration::from_millis(400),
        DeadlineRule::DECODE.floor,
        Duration::from_secs(4),
        Duration::from_secs(600),
    ] {
        let d = download_deadline(session);
        assert!(d < session && d > Duration::ZERO, "{session:?} → {d:?}");
    }
    // A copy the GPU never finishes ends at the download deadline, typed as a stall (the
    // session's hang path), well before the session's own deadline would fire.
    let session = Duration::from_millis(400);
    let host = FakeHost::new(vec![full(DGPU, 0x7550).copy_never_done()]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    let mut d = D3d11va::new(c, VideoCodec::Vp9);
    d.alloc_surfaces(SurfaceFormat::Nv12, (64, 64), 14).unwrap();
    let t = Instant::now();
    let e = d
        .download(
            SurfaceId(3),
            (64, 64),
            ColourTags::BT709,
            download_deadline(session),
        )
        .unwrap_err();
    let took = t.elapsed();
    assert!(is_gpu_hang(&e) && !is_device_removed(&e), "{e:?}");
    assert_eq!(e.details["reason"], "stalled");
    assert_eq!(e.details["backend"], "d3d11va");
    assert!(took >= download_deadline(session), "{took:?}");
    assert!(took < session, "{took:?}");
}

#[test]
fn download_is_stride_correct_and_p010_msb_aligned() {
    for (codec, depth, format, size) in [
        (VideoCodec::Vp9, 8, SurfaceFormat::Nv12, (67, 35)),
        (VideoCodec::Av1, 10, SurfaceFormat::P010, (130, 17)),
    ] {
        let host = FakeHost::new(vec![full(DGPU, 0x7550)]);
        let c = choose(&host, Some(DGPU), None, codec, depth)
            .unwrap()
            .unwrap();
        let mut d = D3d11va::new(c, codec);
        d.alloc_surfaces(format, size, 14).unwrap();
        let f = d
            .download(
                SurfaceId(5),
                size,
                ColourTags::BT709,
                Duration::from_secs(1),
            )
            .unwrap();
        let ten = format == SurfaceFormat::P010;
        let bps = if ten { 2 } else { 1 };
        assert_eq!(
            f.format,
            if ten {
                PixelFormat::P010
            } else {
                PixelFormat::Nv12
            }
        );
        assert!(f.hw);
        assert_eq!((f.size.width, f.size.height), size);
        let (w, h) = size;
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let [y, uv, third] = &f.planes;
        assert!(third.data.is_empty());
        assert_eq!((y.width, y.height, y.stride), (w, h, w as usize * bps));
        assert_eq!(
            (uv.width, uv.height, uv.stride),
            (cw, ch, 2 * cw as usize * bps)
        );
        assert_eq!(y.data.len(), y.stride * h as usize);
        assert_eq!(uv.data.len(), uv.stride * ch as usize);
        // Every sample is the fake's for its position in slice 5 (the padding the fake
        // put after each row and between the planes is never copied); P010 keeps its value in
        // the top 10 bits with the low 6 bits zero, whatever the driver left there.
        let at = |p: &fin_codecs::Plane, x: u32, yy: u32| -> u16 {
            let i = yy as usize * p.stride + x as usize * bps;
            if ten {
                u16::from_le_bytes([p.data[i], p.data[i + 1]])
            } else {
                u16::from(p.data[i])
            }
        };
        for yy in 0..h {
            for x in 0..w {
                assert_eq!(at(y, x, yy), sample(format, 5, 0, x, yy), "luma {x},{yy}");
            }
        }
        for yy in 0..ch {
            for x in 0..2 * cw {
                assert_eq!(
                    at(uv, x, yy),
                    sample(format, 5, 1, x, yy),
                    "chroma {x},{yy}"
                );
            }
        }
        if ten {
            assert!(
                y.data
                    .chunks(2)
                    .all(|s| u16::from_le_bytes([s[0], s[1]]) & 0x3f == 0)
            );
        }
        assert!(host.log().contains(&Query::CopyOut(DGPU, 5)));
    }
}

/// A fake device with `plan`'s array (`count` 14) and its decoder made.
fn fake_with_array(format: SurfaceFormat) -> (FakeDevice, ArrayPlan) {
    let mut d = FakeDevice::standalone(full(DGPU, 0x7550));
    let profile = if format == SurfaceFormat::P010 {
        DxvaProfile::Av1Profile0
    } else {
        DxvaProfile::Vp9Profile0
    };
    let plan = plan(profile, format, (67, 35), 14).unwrap();
    d.create_array(&plan).unwrap();
    d.create_decoder(&plan, &raw_config(0)).unwrap();
    (d, plan)
}

#[test]
fn staging_read_only_after_the_copy_of_that_slice() {
    // #979: the staging texture is read only once a copy into it completed, only for the
    // slice copied, and only the rows' samples are handed out (no row padding).
    for format in [SurfaceFormat::Nv12, SurfaceFormat::P010] {
        let (mut d, plan) = fake_with_array(format);
        let mut reads = 0;
        let mut read = |m: &Mapped<'_>| {
            reads += 1;
            let bps = if format == SurfaceFormat::P010 { 2 } else { 1 };
            let rows = (m.luma().len(), m.chroma().len());
            assert_eq!(rows, (plan.height as usize, plan.height as usize / 2));
            let row = plan.width as usize * bps;
            assert!(m.luma().iter().chain(m.chroma()).all(|r| r.len() == row));
            // Each row is slice 5's samples, as the fake wrote them (P010 with low bits set),
            // and nothing past them.
            for (plane, rows) in [(0, m.luma()), (1, m.chroma())] {
                for (y, r) in rows.iter().enumerate() {
                    for x in 0..plan.width {
                        let s = sample(format, 5, plane, x, y as u32);
                        let at = x as usize * bps;
                        let want = if bps == 2 {
                            (s | 0x15).to_le_bytes().to_vec()
                        } else {
                            vec![s as u8]
                        };
                        assert_eq!(&r[at..at + bps], &want[..], "plane {plane} at {x},{y}");
                    }
                }
            }
        };
        // Before any copy: nothing to wait for or read.
        assert!(d.copy_done().is_err());
        let e = d.read_staging(5, &mut read).unwrap_err();
        assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
        d.copy_out(5).unwrap();
        // Issued, not yet complete.
        assert!(d.read_staging(5, &mut read).is_err());
        while !d.copy_done().unwrap() {}
        // Another slice's read; then the slice copied.
        assert!(d.read_staging(4, &mut read).is_err());
        d.read_staging(5, &mut read).unwrap();
        // A copy past the array is refused and changes nothing held.
        assert!(d.copy_out(14).is_err());
        d.read_staging(5, &mut read).unwrap();
        // A second copy replaces the first: neither is read until it completes, then only it.
        d.copy_out(5).unwrap();
        d.copy_out(6).unwrap();
        assert!(d.read_staging(5, &mut read).is_err());
        assert!(d.read_staging(6, &mut read).is_err());
        while !d.copy_done().unwrap() {}
        assert!(d.read_staging(5, &mut read).is_err());
        d.copy_out(5).unwrap();
        while !d.copy_done().unwrap() {}
        // A new array holds nothing.
        d.drop_array();
        d.create_array(&plan).unwrap();
        assert!(d.read_staging(5, &mut read).is_err());
        assert_eq!(reads, 2, "{format:?}");
    }
}

#[test]
fn array_count_past_d3d11s_range_refused_before_anything_is_made() {
    // #979: 2^32 + 1 slices would truncate to 1 as `ArraySize`; refused, as is D3D11's cap
    // plus one, and nothing is made.
    let host = FakeHost::new(vec![full(DGPU, 0x7550)]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    let mut d = D3d11va::new(c, VideoCodec::Vp9);
    let ok = plan(DxvaProfile::Vp9Profile0, SurfaceFormat::Nv12, (64, 64), 1).unwrap();
    for count in [(1usize << 32) + 1, MAX_ARRAY_SIZE as usize + 1, 0] {
        let e = d
            .device_mut()
            .create_array(&ArrayPlan { count, ..ok })
            .unwrap_err();
        assert_eq!(e.code, "DECODE_FAILED", "{count}");
        assert_eq!(e.details["count"], count);
    }
    assert_eq!(host.live_arrays(), 0);
    assert_eq!(array_size(MAX_ARRAY_SIZE as usize).unwrap(), MAX_ARRAY_SIZE);
    // A refused array leaves none behind, as on the real device: the old one is gone too.
    d.alloc_surfaces(SurfaceFormat::Nv12, (64, 64), 4).unwrap();
    assert_eq!(host.live_arrays(), 1);
    let (p, _) = d.array().unwrap();
    let count = (1usize << 32) + 1;
    assert!(
        d.device_mut()
            .create_array(&ArrayPlan { count, ..p })
            .is_err()
    );
    assert_eq!(host.live_arrays(), 0);
    assert!(d.device_mut().copy_out(0).is_err());
}

#[test]
fn picture_larger_than_the_array_refused() {
    // #979 review: a decoder made for a larger picture than the array would write past its
    // surfaces; the plan is refused before the array is made.
    let mut d = FakeDevice::standalone(full(DGPU, 0x7550));
    let ok = plan(DxvaProfile::Vp9Profile0, SurfaceFormat::Nv12, (64, 64), 4).unwrap();
    for visible in [(1920, 1080), (ok.width + 1, 64), (64, ok.height + 1)] {
        let e = d.create_array(&ArrayPlan { visible, ..ok }).unwrap_err();
        assert_eq!(e.details["width"], visible.0, "{e:?}");
        assert_eq!(e.details["arrayWidth"], ok.width, "{e:?}");
    }
    d.create_array(&ok).unwrap();
}

#[test]
fn decoder_calls_in_order_and_listed_configs_only() {
    // #979: buffers are submitted and a frame ended only inside a begun frame; a decoder is
    // made only with a config index the device listed.
    let (mut d, plan) = fake_with_array(SurfaceFormat::Nv12);
    let buffers: [(BufferKind, &[u8]); 1] = [(BufferKind::Bitstream, &[0u8; 16])];
    assert!(d.submit_buffers(&buffers).is_err());
    assert!(d.end_frame().is_err());
    assert!(d.begin_frame(0).unwrap());
    assert!(d.begin_frame(1).is_err(), "a begin inside a frame");
    d.submit_buffers(&buffers).unwrap();
    d.end_frame().unwrap();
    assert!(d.end_frame().is_err(), "a second end");
    assert!(d.submit_buffers(&buffers).is_err());
    // An array made again mid-frame takes the decoder and the frame with it.
    assert!(d.begin_frame(0).unwrap());
    d.create_array(&plan).unwrap();
    assert!(d.submit_buffers(&buffers).is_err());
    assert!(d.end_frame().is_err());
    assert!(d.begin_frame(0).is_err(), "no decoder for the new array");
    d.create_decoder(&plan, &raw_config(0)).unwrap();
    // A decoder made again mid-frame: the old frame is gone.
    assert!(d.begin_frame(0).unwrap());
    d.create_decoder(&plan, &raw_config(0)).unwrap();
    assert!(d.end_frame().is_err());
    // A config the device did not list: refused, and no decoder is left.
    let e = d.create_decoder(&plan, &raw_config(7)).unwrap_err();
    assert_eq!(e.details["config"], 7, "{e:?}");
    assert!(d.begin_frame(0).is_err());
}

#[test]
fn begin_frame_retries_both_busy_codes() {
    // `DecoderBeginFrame` answers a busy surface with `E_PENDING` or
    // `D3DERR_WASSTILLDRAWING`: both are retried under the deadline, nothing else is.
    for hr in [0x8000_000A_u32, 0x8876_021C] {
        assert!(begin_pending(hr as i32), "{hr:#x}");
        assert!(!is_device_removed(&hr_error(
            hr as i32,
            "DecoderBeginFrame"
        )));
    }
    for hr in [0, 0x8007_0057_u32, 0x887A_0005, 0x8876_0868] {
        assert!(!begin_pending(hr as i32), "{hr:#x}");
    }
}

#[test]
fn device_removed_maps_typed() {
    for hr in [0x887A_0005_u32, 0x887A_0006, 0x887A_0007, 0x887A_0020] {
        let e = hr_error(hr as i32, "DecoderBeginFrame");
        assert!(is_device_removed(&e), "{hr:#x}: {e:?}");
        assert_eq!(e.details["backend"], "d3d11va");
    }
    let e = hr_error(0x8007_0057_u32 as i32, "DecoderBeginFrame");
    assert_eq!(e.code, "DECODE_FAILED");
    assert_eq!(e.details["call"], "DecoderBeginFrame");
    // A device lost while copying out is the same typed answer.
    let host = FakeHost::new(vec![full(DGPU, 0x7550).removed_on_copy()]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    let mut d = D3d11va::new(c, VideoCodec::Vp9);
    d.alloc_surfaces(SurfaceFormat::Nv12, (64, 64), 14).unwrap();
    let e = d
        .download(
            SurfaceId(0),
            (64, 64),
            ColourTags::BT709,
            Duration::from_secs(1),
        )
        .unwrap_err();
    assert!(is_device_removed(&e), "{e:?}");
}

/// Compiles only when `T` is not `Send` (two blanket impls make the call ambiguous for a
/// `Send` type): the static-assertions trick, without the crate.
trait AmbiguousIfSend<A> {
    fn not_send() {}
}
impl<T: ?Sized> AmbiguousIfSend<()> for T {}
impl<T: ?Sized + Send> AmbiguousIfSend<u8> for T {}

fn is_send<T: Send>() {}

#[test]
fn d3d11va_backend_is_not_send() {
    // The fake device is `Send` (as the `windows` crate's D3D11 interfaces are), so only the
    // backend's own marker keeps it on its session's thread (Decision 3a, revision 5).
    is_send::<FakeDevice>();
    <D3d11va<FakeDevice> as AmbiguousIfSend<_>>::not_send();
    #[cfg(windows)]
    {
        is_send::<fin_codecs::d3d11va::SysDevice>();
        <D3d11va<fin_codecs::d3d11va::SysDevice> as AmbiguousIfSend<_>>::not_send();
    }
}

/// The Windows GPU bench rows (plan Task 11, hardware half): unverified until the bench runs
/// them with `FIN_REQUIRE_D3D11VA=1`.
#[cfg(windows)]
mod hardware {
    use super::*;
    use fin_codecs::d3d11va::{SysHost, VideoDevice, report_caps};

    /// Whether the hardware rows run (`FIN_REQUIRE_D3D11VA=1`); otherwise a notice.
    fn required(what: &str) -> bool {
        let on = std::env::var("FIN_REQUIRE_D3D11VA").as_deref() == Ok("1");
        if !on {
            eprintln!("skipped {what}: set FIN_REQUIRE_D3D11VA=1 on the Windows GPU bench");
        }
        on
    }

    fn device(codec: VideoCodec, depth: u8) -> D3d11va<fin_codecs::d3d11va::SysDevice> {
        let over = fin_codecs::d3d11va::env_override().unwrap();
        let c = choose(&SysHost, None, over, codec, depth)
            .unwrap()
            .unwrap_or_else(|| {
                panic!("FIN_REQUIRE_D3D11VA=1 but no adapter decodes {codec:?} {depth}-bit")
            });
        D3d11va::new(c, codec)
    }

    #[test]
    fn real_device_caps_recorded() {
        if !required("real_device_caps_recorded") {
            return;
        }
        let all = report_caps(&SysHost).unwrap();
        eprintln!("{}", serde_json::to_string_pretty(&all).unwrap());
        assert!(!all.is_empty(), "no hardware adapter answered");
        // The bench's AMD adapters list every 6B-2 row (Task 4's inventory).
        let rows: Vec<_> = all.iter().flat_map(|a| a.caps.rows.iter()).collect();
        for (codec, depth) in [
            (VideoCodec::Vp9, 8),
            (VideoCodec::Vp9, 10),
            (VideoCodec::Av1, 8),
            (VideoCodec::Av1, 10),
        ] {
            assert!(
                rows.iter()
                    .any(|r| r.codec == codec && r.bit_depth == depth),
                "{codec:?} {depth}-bit missing"
            );
        }
        // Every row has an unencrypted bitstream-raw config at the probe size.
        let mut d = device(VideoCodec::Vp9, 8);
        let cfg = d.config(SurfaceFormat::Nv12, PROBE_SIZE).unwrap();
        assert_eq!((cfg.bitstream_raw, cfg.encryption), (1, DXVA_NO_ENCRYPT));
    }

    /// Fills slice `slice` with the fake's pattern, downloads it and compares every sample.
    fn round_trip(codec: VideoCodec, depth: u8, format: SurfaceFormat, size: (u32, u32)) {
        let mut d = device(codec, depth);
        d.alloc_surfaces(format, size, 14).unwrap();
        d.device_mut().upload_pattern(7).unwrap();
        let f = d
            .download(
                SurfaceId(7),
                size,
                ColourTags::BT709,
                download_deadline(DeadlineRule::DECODE.floor),
            )
            .unwrap();
        let bps = if format == SurfaceFormat::P010 { 2 } else { 1 };
        let (w, h) = size;
        for (plane, rows, samples) in [(0, h, w), (1, h.div_ceil(2), 2 * w.div_ceil(2))] {
            let p = &f.planes[plane];
            for y in 0..rows {
                for x in 0..samples {
                    let i = y as usize * p.stride + x as usize * bps;
                    let got = if bps == 2 {
                        u16::from_le_bytes([p.data[i], p.data[i + 1]])
                    } else {
                        u16::from(p.data[i])
                    };
                    let want = sample(format, 7, plane as u8, x, y);
                    assert_eq!(got, want, "plane {plane} at {x},{y}");
                    if bps == 2 {
                        assert_eq!(got & 0x3f, 0, "P010 low bits at {x},{y}");
                    }
                }
            }
        }
    }

    #[test]
    fn download_nv12_strides() {
        if !required("download_nv12_strides") {
            return;
        }
        // An odd visible size inside a 16-aligned array: the pitch and the chroma offset are
        // the driver's.
        round_trip(VideoCodec::Vp9, 8, SurfaceFormat::Nv12, (1366, 767));
    }

    #[test]
    fn download_p010_msb() {
        if !required("download_p010_msb") {
            return;
        }
        round_trip(VideoCodec::Av1, 10, SurfaceFormat::P010, (1918, 1081));
    }

    #[test]
    fn unsafe_layer_refuses_out_of_order_calls() {
        if !required("unsafe_layer_refuses_out_of_order_calls") {
            return;
        }
        // #979 on the real device: the staging texture is read only after its copy completed,
        // only for that slice, row samples only; decoder calls in order; listed configs only;
        // an array count D3D11 does not take refused before anything is made.
        let mut d = device(VideoCodec::Vp9, 8);
        d.alloc_surfaces(SurfaceFormat::Nv12, (1366, 767), 14)
            .unwrap();
        let (plan, cfg) = d.array().unwrap();
        let dev = d.device_mut();
        let mut never = |_: &Mapped<'_>| panic!("read without a completed copy");
        assert!(dev.copy_done().is_err());
        assert!(dev.read_staging(7, &mut never).is_err());
        dev.copy_out(7).unwrap();
        while !dev.copy_done().unwrap() {}
        assert!(dev.read_staging(6, &mut never).is_err());
        let mut rows = None;
        dev.read_staging(7, &mut |m: &Mapped<'_>| {
            let all = m.luma().iter().chain(m.chroma());
            let widths: Vec<usize> = all.map(|r| r.len()).collect();
            rows = Some((m.luma().len(), m.chroma().len(), widths));
        })
        .unwrap();
        let (luma, chroma, widths) = rows.unwrap();
        assert_eq!(
            (luma, chroma),
            (plan.height as usize, plan.height as usize / 2)
        );
        assert!(
            widths.iter().all(|&w| w == plan.width as usize),
            "{widths:?}"
        );
        assert!(dev.copy_out(14).is_err());

        let buffers: [(BufferKind, &[u8]); 1] = [(BufferKind::Bitstream, &[0u8; 128])];
        assert!(dev.submit_buffers(&buffers).is_err());
        assert!(dev.end_frame().is_err());
        while !dev.begin_frame(0).unwrap() {}
        assert!(dev.begin_frame(1).is_err());
        dev.end_frame().unwrap();
        assert!(dev.end_frame().is_err());

        let unlisted = DecoderConfigDesc { index: 1000, ..cfg };
        let e = dev.create_decoder(&plan, &unlisted).unwrap_err();
        assert_eq!(e.details["config"], 1000, "{e:?}");
        assert!(dev.begin_frame(0).is_err(), "no decoder left");

        // A picture larger than the array, refused before anything is made.
        let visible = (plan.width + 16, plan.height);
        let e = dev
            .create_array(&ArrayPlan { visible, ..plan })
            .unwrap_err();
        assert_eq!(e.details["arrayWidth"], plan.width, "{e:?}");
        // A new array holds no copy: the old slice's read is refused.
        dev.create_array(&plan).unwrap();
        assert!(dev.read_staging(7, &mut never).is_err());

        let count = (1usize << 32) + 1;
        let e = dev.create_array(&ArrayPlan { count, ..plan }).unwrap_err();
        assert_eq!(e.details["count"], count, "{e:?}");
        assert!(dev.copy_out(0).is_err(), "no array left");
    }

    #[test]
    fn device_removed_is_typed() {
        if !required("device_removed_is_typed") {
            return;
        }
        // The `windows` crate's DXGI codes map as the portable list does.
        for hr in fin_codecs::d3d11va::sys_lost_codes() {
            assert!(is_device_removed(&hr_error(hr, "test")), "{hr:#x}");
        }
        // A live device reports no removal. A real removal (TDR) is Task 18's row, forced by
        // the owner.
        let mut d = device(VideoCodec::Vp9, 8);
        assert!(d.device_mut().removed().is_none());
    }
}
